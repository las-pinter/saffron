//! Pushes an alert to the phone through an ntfy server.
//!
//! One installation-wide server and topic carry every push; an alert goes there
//! when its grade is `act`. The inbox is written either way, so a failed push costs a
//! log line and nothing else.

use std::time::Duration;

use axum::http::StatusCode;
use saffron_db::{
    alerts::{self, Alert},
    settings,
};
use url::Url;

use crate::{
    alerts::{Grade, RuleKind},
    error::{ApiError, ApiResult},
    secrets::SecretBox,
    state::AppState,
};

/// How much of a digest a push carries.
const PUSH_CHARS: usize = 800;

/// The most `act` alerts pushed in one local day across the installation; the
/// rest stay in the inbox.
pub const ACT_PUSHES_PER_DAY: i64 = 3;

/// Where the ntfy server is.
pub const NTFY_URL: &str = "ntfy.url";
/// The topic the alerts go to.
pub const NTFY_TOPIC: &str = "ntfy.topic";
/// The sealed API token, when the server needs one.
pub const NTFY_TOKEN: &str = "ntfy.token";
/// The sealing purpose of the token, so it cannot be read as another secret.
pub const TOKEN_PURPOSE: &str = "ntfy.token";

const TIMEOUT: Duration = Duration::from_secs(10);

/// One configured ntfy destination.
#[derive(Clone)]
pub struct Ntfy {
    /// The server's base URL.
    pub base: Url,
    /// The topic, possibly with subtopics.
    pub topic: String,
    /// The token to send, when the server wants one.
    pub token: Option<String>,
}

impl std::fmt::Debug for Ntfy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Ntfy")
            .field("base", &self.base)
            .field("topic", &self.topic)
            .field("token", &self.token.as_ref().map(|_| "<set>"))
            .finish()
    }
}

/// The configured destination, or `None` until an administrator sets a URL and a
/// topic.
pub async fn configured(state: &AppState) -> ApiResult<Option<Ntfy>> {
    let url = crate::settings::text(state, NTFY_URL).await?;
    let topic = crate::settings::text(state, NTFY_TOPIC).await?;
    if url.is_empty() || topic.is_empty() {
        return Ok(None);
    }
    let base = Url::parse(&url)
        .map_err(|error| ApiError::internal(format!("stored ntfy URL is unusable: {error}")))?;
    let token = match settings::get(&state.pool, NTFY_TOKEN).await? {
        Some(sealed) => Some(
            String::from_utf8(
                state
                    .secrets
                    .open(&sealed, TOKEN_PURPOSE)
                    .map_err(ApiError::internal)?,
            )
            .map_err(|_| ApiError::internal("the stored ntfy token is not text"))?,
        ),
        None => None,
    };
    Ok(Some(Ntfy { base, topic, token }))
}

/// Sends one notification; an unconfigured server is refused with a message the
/// administrator can act on.
pub async fn send(state: &AppState, title: &str, message: &str) -> ApiResult<()> {
    let Some(ntfy) = configured(state).await? else {
        return Err(ApiError::bad_request(
            "notify_not_configured",
            "set the ntfy server and topic first",
        ));
    };
    post(&http()?, &ntfy, title, message).await
}

/// Pushes one digest when ntfy is configured; a failure is logged, never
/// returned, because the digest is already stored.
pub async fn push_digest(state: &AppState, portfolio_name: &str, text: &str) {
    push_text(state, &format!("Saffron: {portfolio_name} brief"), text).await;
}

/// Pushes one stored text, cut to [`PUSH_CHARS`], when ntfy is configured. It
/// is not an alert, so it spends none of the day's `act` pushes; a failure is
/// logged, never returned.
pub async fn push_text(state: &AppState, title: &str, text: &str) {
    let destination = match configured(state).await {
        Ok(Some(destination)) => destination,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(%error, "cannot read the ntfy settings");
            return;
        }
    };
    let Ok(http) = http() else {
        tracing::warn!("cannot build the notification client");
        return;
    };
    let body = match text.char_indices().nth(PUSH_CHARS) {
        Some((end, _)) => &text[..end],
        None => text,
    };
    if let Err(error) = post(&http, &destination, title, body).await {
        tracing::warn!(%error, %title, "the push failed");
    }
}

/// Posts one notification to `ntfy`.
async fn post(http: &reqwest::Client, ntfy: &Ntfy, title: &str, message: &str) -> ApiResult<()> {
    let mut url = ntfy.base.clone();
    url.path_segments_mut()
        .map_err(|()| ApiError::internal("the ntfy URL cannot take a topic"))?
        .pop_if_empty()
        .extend(ntfy.topic.split('/'));
    let mut request = http
        .post(url)
        .header("Title", title)
        .body(message.to_owned());
    if let Some(token) = &ntfy.token {
        request = request.bearer_auth(token);
    }
    let response = request.send().await.map_err(|error| {
        ApiError::new(
            StatusCode::BAD_GATEWAY,
            "notify_failed",
            format!(
                "the notification server could not be reached: {}",
                error.without_url()
            ),
        )
    })?;
    let status = response.status();
    if !status.is_success() {
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "notify_failed",
            format!("the notification server answered HTTP {status}"),
        ));
    }
    Ok(())
}

/// Pushes each `act` alert while the day's push cap allows; a failure is
/// logged, never returned, because the alert is already in the inbox.
pub async fn deliver(state: &AppState, portfolio_name: &str, fired: &[Alert]) {
    let acting: Vec<&Alert> = fired
        .iter()
        .filter(|alert| Grade::parse(&alert.grade) == Some(Grade::Act))
        .collect();
    if acting.is_empty() {
        return;
    }
    // Without a destination nothing is sent, so no slot is spent.
    let destination = match configured(state).await {
        Ok(Some(destination)) => destination,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(%error, "cannot read the ntfy settings");
            return;
        }
    };
    let claimed = match claim(state, &acting).await {
        Ok(claimed) => claimed,
        Err(error) => {
            tracing::warn!(%error, "cannot claim the day's push slots");
            return;
        }
    };
    let acting: Vec<&Alert> = acting
        .into_iter()
        .filter(|alert| claimed.contains(&alert.id))
        .collect();
    if acting.is_empty() {
        tracing::info!("the day's act pushes are spent; the alerts stay in the inbox");
        return;
    }
    let Ok(http) = http() else {
        tracing::warn!("cannot build the notification client");
        return;
    };
    // A slow or dead server must cost one timeout per pass, not one per alert.
    let mut tasks = tokio::task::JoinSet::new();
    for alert in acting {
        let destination = destination.clone();
        let http = http.clone();
        let portfolio_name = portfolio_name.to_owned();
        let alert = alert.clone();
        tasks.spawn(async move { deliver_one(&http, &destination, &portfolio_name, &alert).await });
    }
    while let Some(result) = tasks.join_next().await {
        match result {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!(%error, "alert push failed"),
            Err(error) => tracing::warn!(%error, "an alert push did not finish"),
        }
    }
}

/// Claims a slot of today's push cap for each of `acting`, returning the ids
/// that got one. The day is the installation's local day; a slot is spent when
/// it is claimed, so a push that then fails still counts.
async fn claim(state: &AppState, acting: &[&Alert]) -> ApiResult<Vec<i64>> {
    let now = state.clock.now();
    let today = now
        .to_zoned_datetime(state.timezone.clone())
        .start_of_day()
        .map_err(|error| ApiError::internal(format!("the local day has no start: {error}")))?;
    let tomorrow = today
        .tomorrow()
        .map_err(|error| ApiError::internal(format!("the local day has no end: {error}")))?;
    let from = saffron_db::time::to_text(today.timestamp());
    let until = saffron_db::time::to_text(tomorrow.timestamp());
    let ids: Vec<i64> = acting.iter().map(|alert| alert.id).collect();
    Ok(alerts::claim_pushes(
        &state.pool,
        &ids,
        (&from, &until),
        ACT_PUSHES_PER_DAY,
        &saffron_db::time::to_text(now),
    )
    .await?)
}

/// Pushes one alert.
async fn deliver_one(
    http: &reqwest::Client,
    destination: &Ntfy,
    portfolio_name: &str,
    alert: &Alert,
) -> ApiResult<()> {
    let instrument = alert
        .instrument_name
        .as_deref()
        .zip(alert.instrument_currency.as_deref());
    let (title, message) = text_of(portfolio_name, alert, instrument);
    post(http, destination, &title, &message).await
}

/// The title and the body of a push for `alert`, each measure named.
#[must_use]
pub fn text_of(
    portfolio_name: &str,
    alert: &Alert,
    instrument: Option<(&str, &str)>,
) -> (String, String) {
    let phrase = match RuleKind::parse(&alert.kind) {
        Some(RuleKind::PriceAbove | RuleKind::PriceBelow) => "Price alert",
        Some(RuleKind::DailyMove) => "Daily move",
        Some(RuleKind::Drawdown) => "Drawdown",
        Some(RuleKind::Drift) => "Allocation drift",
        Some(RuleKind::Concentration) => "Concentration",
        Some(RuleKind::StalePrice) => "Stale price",
        Some(RuleKind::NewsImpact) => "News impact",
        Some(RuleKind::MarketFall) => "Market fall",
        Some(RuleKind::MarketVix) => "Volatility index",
        Some(RuleKind::Formula) => "Formula alert",
        Some(RuleKind::RiskLevel) => "Risk level",
        Some(RuleKind::OutlookFall) => "Outlook",
        None => "Alert",
    };
    let target = instrument
        .map(|(name, _)| name)
        .or(alert.detail.as_deref())
        .unwrap_or("the portfolio");
    let currency = instrument.map(|(_, currency)| currency);
    let threshold = alert.threshold.as_deref().unwrap_or_default();
    let value = &alert.value;
    let body = match RuleKind::parse(&alert.kind) {
        Some(RuleKind::PriceAbove) => {
            format!(
                "{portfolio_name}: {target} is {value}{}, above {threshold}",
                currency
                    .map(|currency| format!(" {currency}"))
                    .unwrap_or_default()
            )
        }
        Some(RuleKind::PriceBelow) => {
            format!(
                "{portfolio_name}: {target} is {value}{}, below {threshold}",
                currency
                    .map(|currency| format!(" {currency}"))
                    .unwrap_or_default()
            )
        }
        Some(RuleKind::DailyMove) => {
            format!("{portfolio_name}: {target} moved {value}% today (threshold {threshold}%)")
        }
        Some(RuleKind::Drawdown) => {
            format!("{portfolio_name}: {value}% below the year's peak (threshold {threshold}%)")
        }
        Some(RuleKind::Drift) => {
            format!(
                "{portfolio_name}: {target} is {value} pp from its target (threshold {threshold} pp)"
            )
        }
        Some(RuleKind::Concentration) => {
            format!("{portfolio_name}: {target} has a weight of {value}% (threshold {threshold}%)")
        }
        Some(RuleKind::StalePrice) => {
            format!("{portfolio_name}: the price of {target} is {value} business days old")
        }
        Some(RuleKind::NewsImpact) => {
            format!("{portfolio_name}: {target} (impact {value}/5)")
        }
        Some(RuleKind::MarketFall) => {
            format!(
                "{portfolio_name}: {target} fell {value}% over five trading days (threshold {threshold}%)"
            )
        }
        Some(RuleKind::MarketVix) => {
            format!(
                "{portfolio_name}: the volatility index closed at {value} (threshold {threshold})"
            )
        }
        Some(RuleKind::RiskLevel) => {
            // The detail is `figure:level`, as the risk-level source writes it.
            let detail = alert.detail.as_deref().unwrap_or_default();
            let (figure, level) = detail.split_once(':').unwrap_or((detail, ""));
            let figure = figure.replace('_', " ");
            format!("{portfolio_name}: {figure} turned {level} at {value} (line {threshold})")
        }
        Some(RuleKind::OutlookFall) => {
            format!(
                "{portfolio_name}: the outlook for {target} gives a {value}% chance of a 20% fall within a year (threshold {threshold}%)"
            )
        }
        Some(RuleKind::Formula) => {
            let formula = alert.detail.as_deref().unwrap_or("formula");
            if instrument.is_some() {
                format!("{portfolio_name}: {target} matched the formula {formula}")
            } else {
                format!("{portfolio_name}: the formula {formula} matched")
            }
        }
        None => format!("{portfolio_name}: {target} — {value}"),
    };
    (format!("Saffron: {phrase}"), body)
}

/// A client for the notification server. reqwest is built without a TLS provider,
/// so aws-lc is installed here as the market clients do.
fn http() -> ApiResult<reqwest::Client> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    reqwest::Client::builder()
        .user_agent(concat!("saffron/", env!("CARGO_PKG_VERSION")))
        .timeout(TIMEOUT)
        .build()
        .map_err(|error| ApiError::internal(format!("cannot build the notifier: {error}")))
}

/// Seals `token` for storage; the plaintext never reaches the database.
pub fn seal_token(secrets: &SecretBox, token: &str) -> ApiResult<String> {
    secrets
        .seal(token.as_bytes(), TOKEN_PURPOSE)
        .map_err(ApiError::internal)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alert(kind: &str, value: &str, threshold: Option<&str>) -> Alert {
        Alert {
            id: 1,
            rule_id: 1,
            kind: kind.to_owned(),
            portfolio_id: 1,
            instrument_id: None,
            detail: None,
            instrument_name: None,
            instrument_currency: None,
            value: value.to_owned(),
            threshold: threshold.map(str::to_owned),
            fired_at: "2026-11-25T12:00:00Z".to_owned(),
            read_at: None,
            grade: "act".to_owned(),
        }
    }

    #[test]
    fn every_alert_kind_has_its_title_and_its_measure() {
        let cases = [
            (
                "price_above",
                "60",
                Some("58"),
                None,
                true,
                "Saffron: Price alert",
                "Home: Nokia is 60 EUR, above 58",
            ),
            (
                "price_below",
                "60",
                Some("65"),
                None,
                true,
                "Saffron: Price alert",
                "Home: Nokia is 60 EUR, below 65",
            ),
            (
                "daily_move",
                "9.09",
                Some("5"),
                None,
                true,
                "Saffron: Daily move",
                "Home: Nokia moved 9.09% today (threshold 5%)",
            ),
            (
                "drawdown",
                "40",
                Some("25"),
                None,
                false,
                "Saffron: Drawdown",
                "Home: 40% below the year's peak (threshold 25%)",
            ),
            (
                "drift",
                "12.3",
                Some("5"),
                Some("equity"),
                false,
                "Saffron: Allocation drift",
                "Home: equity is 12.3 pp from its target (threshold 5 pp)",
            ),
            (
                "concentration",
                "100",
                Some("50"),
                None,
                true,
                "Saffron: Concentration",
                "Home: Nokia has a weight of 100% (threshold 50%)",
            ),
            (
                "stale_price",
                "11",
                None,
                Some("2026-11-10"),
                false,
                "Saffron: Stale price",
                "Home: the price of 2026-11-10 is 11 business days old",
            ),
            (
                "news_impact",
                "5",
                Some("4"),
                Some("Nokia wins the order"),
                false,
                "Saffron: News impact",
                "Home: Nokia wins the order (impact 5/5)",
            ),
            (
                "formula",
                "1",
                None,
                Some("Watch drift"),
                true,
                "Saffron: Formula alert",
                "Home: Nokia matched the formula Watch drift",
            ),
            (
                "formula",
                "1",
                None,
                Some("Watch drift"),
                false,
                "Saffron: Formula alert",
                "Home: the formula Watch drift matched",
            ),
        ];
        for (kind, value, threshold, detail, named, title, body) in cases {
            let mut alert = alert(kind, value, threshold);
            alert.detail = detail.map(str::to_owned);
            let instrument = named.then_some(("Nokia", "EUR"));
            let (got_title, got_body) = text_of("Home", &alert, instrument);
            assert_eq!(got_title, title, "{kind}");
            assert_eq!(got_body, body, "{kind}");
        }
    }

    #[test]
    fn the_market_signals_have_their_push_text() {
        for (kind, value, threshold, detail, named, title, body) in [
            (
                "market_fall",
                "8.4",
                Some("7"),
                None,
                true,
                "Saffron: Market fall",
                "Home: Nokia fell 8.4% over five trading days (threshold 7%)",
            ),
            (
                "market_vix",
                "35",
                Some("30"),
                Some("^VIX"),
                false,
                "Saffron: Volatility index",
                "Home: the volatility index closed at 35 (threshold 30)",
            ),
        ] {
            let mut alert = alert(kind, value, threshold);
            alert.detail = detail.map(str::to_owned);
            let instrument = named.then_some(("Nokia", "EUR"));
            let (got_title, got_body) = text_of("Home", &alert, instrument);
            assert_eq!(got_title, title, "{kind}");
            assert_eq!(got_body, body, "{kind}");
        }
    }

    #[test]
    fn the_risk_and_outlook_sources_have_their_push_text() {
        for (kind, value, threshold, detail, named, title, body) in [
            (
                "risk_level",
                "42.5",
                Some("40"),
                Some("largest_holding:red"),
                false,
                "Saffron: Risk level",
                "Home: largest holding turned red at 42.5 (line 40)",
            ),
            (
                "outlook_fall",
                "62",
                Some("50"),
                None,
                true,
                "Saffron: Outlook",
                "Home: the outlook for Nokia gives a 62% chance of a 20% fall within a year (threshold 50%)",
            ),
        ] {
            let mut alert = alert(kind, value, threshold);
            alert.detail = detail.map(str::to_owned);
            let instrument = named.then_some(("Nokia", "EUR"));
            let (got_title, got_body) = text_of("Home", &alert, instrument);
            assert_eq!(got_title, title, "{kind}");
            assert_eq!(got_body, body, "{kind}");
        }
    }

    #[test]
    fn a_redacted_destination_keeps_its_token_secret() {
        let ntfy = Ntfy {
            base: Url::parse("https://ntfy.sh").expect("url"),
            topic: "saffron".to_owned(),
            token: Some("tk_secret".to_owned()),
        };

        let shown = format!("{ntfy:?}");

        assert!(!shown.contains("tk_secret"), "{shown}");
        assert!(shown.contains("<set>"), "{shown}");
    }
}
