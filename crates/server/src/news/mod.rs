//! News ingestion: the feeds, the dedupe, the instrument links, and the schedule.
//!
//! Nasdaq CNS carries company announcements per market; Google News RSS carries
//! general news per held instrument. Both run for the instruments the active
//! portfolios hold, store a story once per title and day, and prune after
//! [`KEEP_DAYS`]. Both feeds are public and keyless, so the requests are spaced
//! out and only the headline, a short summary, and the link are kept.

pub mod google;
pub mod impact;
pub mod mapping;
pub mod nasdaq;
pub mod read;

use std::collections::BTreeSet;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use saffron_core::instrument::InstrumentKind;
use saffron_db::{audit, instruments, news, portfolios, settings, time};
use url::Url;

use crate::{book::holdings, error::ApiResult, state::AppState, users::record_audit};

pub use read::{AnalysisView, NewsView, routes};

/// How often the ingestion checks whether a source is due.
pub const TICK: Duration = Duration::from_secs(60);
/// How often Nasdaq announcements are fetched.
pub const NASDAQ_EVERY: SignedDuration = SignedDuration::from_hours(1);
/// How often Google News is fetched, to keep the personal-use volume low.
pub const GOOGLE_EVERY: SignedDuration = SignedDuration::from_hours(2);
/// How long news is kept before the nightly prune.
pub const KEEP_DAYS: i64 = 90;
/// Whether Nasdaq announcements are fetched; on unless set to `off`.
pub const NASDAQ_ENABLED: &str = "news.nasdaq_enabled";
/// Whether Google News is fetched; on unless set to `off`.
pub const GOOGLE_ENABLED: &str = "news.google_enabled";
/// When Nasdaq was last fetched.
pub const NASDAQ_AT: &str = "news.nasdaq_at";
/// When Google News was last fetched.
pub const GOOGLE_AT: &str = "news.google_at";
/// The local day Nasdaq was last read successfully, so a gap is caught up.
pub const NASDAQ_ON: &str = "news.nasdaq_on";
/// The local day the prune last ran.
pub const PRUNED_ON: &str = "news.pruned_on";
/// How many items the read endpoint returns without a limit.
pub const DEFAULT_LIMIT: i64 = 50;
/// The largest read the endpoint answers.
pub const MAX_LIMIT: i64 = 200;
/// How long one feed request may take.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Where the news fetchers read from.
#[derive(Debug, Clone)]
pub struct NewsSources {
    /// The Nasdaq CNS query endpoint.
    pub nasdaq: Url,
    /// The Google News RSS search endpoint.
    pub google: Url,
}

impl Default for NewsSources {
    fn default() -> Self {
        Self {
            nasdaq: Url::parse("https://api.news.eu.nasdaq.com/news/query.action")
                .expect("the Nasdaq endpoint is a URL"),
            google: Url::parse("https://news.google.com/rss/search")
                .expect("the Google News endpoint is a URL"),
        }
    }
}

/// A held instrument the feeds poll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldInstrument {
    /// Its row id.
    pub id: i64,
    /// The name the app shows and the Google query uses.
    pub name: String,
    /// The primary listing's symbol.
    pub symbol: String,
    /// Every exchange the instrument lists on, as the provider names them.
    pub markets: Vec<String>,
}

/// What one tick stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Fetched {
    /// New company announcements.
    pub nasdaq: usize,
    /// New general news items.
    pub google: usize,
    /// News rows pruned.
    pub pruned: u64,
}

/// What one source's run stored, and whether every request reached it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Outcome {
    /// New items stored.
    pub stored: usize,
    /// Whether every request of the run succeeded.
    pub ok: bool,
    /// Whether a market's window ran deeper than the pages a run asks for, so
    /// its oldest notices were skipped.
    pub truncated: bool,
}

/// Runs one ingestion tick: each source that is enabled and due, then the prune.
pub async fn tick(state: &AppState) -> ApiResult<Fetched> {
    let now = state.clock.now();
    let mut fetched = Fetched::default();
    let nasdaq_due =
        enabled(state, NASDAQ_ENABLED).await? && due(state, NASDAQ_AT, now, NASDAQ_EVERY).await?;
    let google_due =
        enabled(state, GOOGLE_ENABLED).await? && due(state, GOOGLE_AT, now, GOOGLE_EVERY).await?;
    let held = if nasdaq_due || google_due {
        held_instruments(state).await?
    } else {
        Vec::new()
    };
    if nasdaq_due {
        let outcome = nasdaq::fetch(state, &held, now).await?;
        fetched.nasdaq = outcome.stored;
        report(state, "news.nasdaq", &outcome).await;
        // The mark is written either way, so a broken feed is retried after the
        // interval, not on every tick; the day is written by a run that reached
        // every market, because the next run catches up from it.
        settings::set(&state.pool, NASDAQ_AT, &time::to_text(now)).await?;
        if outcome.ok {
            let day = now
                .to_zoned_datetime(state.timezone.clone())
                .date()
                .to_string();
            settings::set(&state.pool, NASDAQ_ON, &day).await?;
        }
    }
    if google_due {
        let outcome = google::fetch(state, &held).await?;
        fetched.google = outcome.stored;
        report(state, "news.google", &outcome).await;
        settings::set(&state.pool, GOOGLE_AT, &time::to_text(now)).await?;
    }
    fetched.pruned = prune(state, now).await?;
    Ok(fetched)
}

/// Whether `source` is on; an unset key means on.
pub async fn enabled(state: &AppState, key: &str) -> ApiResult<bool> {
    Ok(settings::get(&state.pool, key).await?.as_deref() != Some("off"))
}

/// Whether `key`'s last run is at least `every` before `now`.
async fn due(
    state: &AppState,
    key: &str,
    now: Timestamp,
    every: SignedDuration,
) -> ApiResult<bool> {
    let Some(last) = settings::get(&state.pool, key).await? else {
        return Ok(true);
    };
    let Ok(last) = last.parse::<Timestamp>() else {
        return Ok(true);
    };
    Ok(now - last >= every)
}

/// Logs a failed source and audits the run.
async fn report(state: &AppState, action: &str, outcome: &Outcome) {
    if !outcome.ok {
        tracing::warn!(
            action,
            "a news source failed; it runs again after its interval"
        );
    }
    let detail = serde_json::json!({
        "stored": outcome.stored,
        "ok": outcome.ok,
        "truncated": outcome.truncated,
    })
    .to_string();
    record_audit(
        state,
        audit::Entry {
            user_id: None,
            action,
            target: None,
            detail: Some(&detail),
        },
    )
    .await;
}

/// Prunes news older than [`KEEP_DAYS`], once per local day.
async fn prune(state: &AppState, now: Timestamp) -> ApiResult<u64> {
    let day = now
        .to_zoned_datetime(state.timezone.clone())
        .date()
        .to_string();
    if settings::get(&state.pool, PRUNED_ON).await?.as_deref() == Some(day.as_str()) {
        return Ok(0);
    }
    let before = time::to_text(now - SignedDuration::from_hours(KEEP_DAYS * 24));
    let gone = news::prune(&state.pool, &before).await?;
    settings::set(&state.pool, PRUNED_ON, &day).await?;
    Ok(gone)
}

/// The instruments held by any active portfolio.
pub(crate) async fn held_instruments(state: &AppState) -> ApiResult<Vec<HeldInstrument>> {
    let mut ids = BTreeSet::new();
    for portfolio_id in portfolios::active_ids(&state.pool).await? {
        ids.extend(held_ids(state, portfolio_id).await?);
    }
    let mut held = Vec::new();
    for id in ids {
        let Some(instrument) = instruments::get(&state.pool, id).await? else {
            continue;
        };
        if !matches!(instrument.kind, InstrumentKind::Stock | InstrumentKind::Etf) {
            continue;
        }
        let Some(listing) = instrument
            .listings
            .iter()
            .find(|listing| listing.is_primary)
            .or_else(|| instrument.listings.first())
        else {
            continue;
        };
        let markets = instrument
            .listings
            .iter()
            .filter_map(|listing| listing.exchange.clone())
            .collect();
        held.push(HeldInstrument {
            id,
            name: instrument.name,
            symbol: listing.symbol.clone(),
            markets,
        });
    }
    Ok(held)
}

/// The instrument ids one portfolio holds.
pub(crate) async fn portfolio_instruments(
    state: &AppState,
    portfolio_id: i64,
) -> ApiResult<Vec<i64>> {
    Ok(held_ids(state, portfolio_id).await?.into_iter().collect())
}

/// The ids of the instruments `portfolio_id` holds above zero quantity.
async fn held_ids(state: &AppState, portfolio_id: i64) -> ApiResult<BTreeSet<i64>> {
    let mut ids = BTreeSet::new();
    for account in holdings::load(state, portfolio_id).await? {
        for holding in account.holdings {
            if holdings::is_held(&holding.quantity) {
                ids.insert(holding.instrument_id);
            }
        }
    }
    Ok(ids)
}

/// The client the feeds share; reqwest is built without a TLS provider.
fn http() -> ApiResult<reqwest::Client> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    reqwest::Client::builder()
        .user_agent(concat!("saffron/", env!("CARGO_PKG_VERSION")))
        .timeout(TIMEOUT)
        .build()
        .map_err(|error| {
            crate::error::ApiError::internal(format!("cannot build the news client: {error}"))
        })
}

/// Starts the ingestion loop.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            match tick(&state).await {
                Ok(fetched) if fetched != Fetched::default() => {
                    tracing::info!(?fetched, "news ingested");
                }
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "the news tick failed"),
            }
        }
    });
}
