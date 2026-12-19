//! State shared by every request.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex as StdMutex},
};

use jiff::{civil::Date, tz::TimeZone};
use saffron_market::{History, Providers};
use sqlx::SqlitePool;

use tokio::sync::{Mutex, Semaphore};
use webauthn_rs::prelude::Webauthn;

use crate::{
    auth::{
        ceremony::CeremonyStore, client::TrustedProxy, origin::PublicOrigin, setup::SetupToken,
    },
    clock::Clock,
    secrets::SecretBox,
};

/// Stand-in index history keyed by symbol, with the local day it was fetched
/// and the earliest close it reaches.
pub type StandInHistoryCache = HashMap<String, (Date, Date, Arc<History>)>;

/// Handles to the database and the services the handlers need.
#[derive(Debug, Clone)]
pub struct AppState {
    /// The database.
    pub pool: SqlitePool,
    /// The origin the browser uses.
    pub origin: Arc<PublicOrigin>,
    /// The source of the current time.
    pub clock: Clock,
    /// Seals secrets stored in the database.
    pub secrets: Arc<SecretBox>,
    /// The passkey relying party; `None` when the origin cannot have one.
    pub webauthn: Option<Arc<Webauthn>>,
    /// Passkey ceremonies between their start and finish calls.
    pub ceremonies: CeremonyStore,
    /// The first-run setup token.
    pub setup: Arc<SetupToken>,
    /// Proxies whose `X-Forwarded-For` header names the client.
    pub trusted_proxies: Arc<[TrustedProxy]>,
    /// Held while a password is checked and the outcome recorded, so parallel
    /// guesses cannot overshoot the lockout, and only one Argon2 verification runs at
    /// a time.
    pub sign_in_gate: Arc<Mutex<()>>,
    /// Bounds how many sign-ins may wait for [`Self::sign_in_gate`].
    pub sign_in_queue: Arc<Semaphore>,
    /// The market data providers.
    pub market: Arc<Providers>,
    /// The OP fund list shared by lookups and the refresh.
    pub op_list: Arc<crate::op::OpList>,
    /// The time zone of scheduled jobs such as the daily fund refresh.
    pub timezone: TimeZone,
    /// Where nightly backups are written; `None` turns backups off.
    pub backup_dir: Option<PathBuf>,
    /// The secret key file, copied beside each backup; `None` disables the copy.
    pub key_file: Option<PathBuf>,
    /// Held while a book write reads the portfolio, checks it, and stores the row,
    /// so two overlapping writes cannot both pass the check and break the book.
    pub book_writes: Arc<Mutex<()>>,
    /// Held while a pass checks a rule's cooldown and inserts the alert, so two
    /// passes cannot both clear the same cooldown.
    pub alert_runs: Arc<Mutex<()>>,
    /// Held while a news impact run reads its batch, so the daily run and a
    /// manual one cannot both pay for the same items.
    pub news_impact_runs: Arc<Mutex<()>>,
    /// Held while one call is asked for, so two presses for the same instrument
    /// cannot both spend a request on the same day.
    pub call_runs: Arc<Mutex<()>>,
    /// Held while one digest is written, so a manual and a daily run cannot
    /// both spend on the same portfolio.
    pub digest_runs: Arc<Mutex<()>>,
    /// Held while a discovery review is written, so a retry cannot spend twice
    /// on the same day.
    pub discovery_runs: Arc<Mutex<()>>,
    /// Held while one outlook is asked for, so two presses cannot both spend on
    /// the same instrument and day.
    pub outlook_runs: Arc<Mutex<()>>,
    /// One world scan at a time, so a second press waits for the first.
    pub world_scan_runs: Arc<Mutex<()>>,
    /// Held while prices are refreshed, so a manual refresh and the scheduled
    /// tick cannot ask the providers over each other.
    pub refresh_runs: Arc<Mutex<()>>,
    /// Per fund, the first and last day of a price gap FT had no NAV for, so a
    /// holiday is not asked for at every refresh. A restart asks once more.
    pub unfilled_gaps: Arc<StdMutex<HashMap<i64, (Date, Date)>>>,
    /// Held while the discovery scan runs, so a manual press and the daily pass
    /// cannot scan the same instruments over each other.
    pub scan_runs: Arc<Mutex<()>>,
    /// Where the news fetchers read from.
    pub news: crate::news::NewsSources,
    /// Held while an AI call checks the month's spend and records its own, so two
    /// calls cannot both pass the cap.
    pub ai_calls: Arc<Mutex<()>>,
    /// Stand-in index history keyed by symbol and kept for the local day it was
    /// fetched, so repeat page views reuse it.
    pub stand_in_history: Arc<StdMutex<StandInHistoryCache>>,
}

/// The time zone of scheduled jobs unless `SAFFRON_TIMEZONE` names another.
pub const DEFAULT_TIMEZONE: &str = "Europe/Helsinki";

/// Sign-ins that may wait for their turn at once; more are refused with 429.
pub const MAX_QUEUED_SIGN_INS: usize = 16;

impl AppState {
    /// State over `pool` for `origin`, sealing secrets with `secrets` and reading
    /// market data from `market`. Scheduled jobs run in [`DEFAULT_TIMEZONE`].
    #[must_use]
    pub fn new(
        pool: SqlitePool,
        origin: PublicOrigin,
        clock: Clock,
        secrets: SecretBox,
        market: Providers,
    ) -> Self {
        Self {
            pool,
            webauthn: origin.relying_party().map(Arc::new),
            ceremonies: CeremonyStore::default(),
            origin: Arc::new(origin),
            clock,
            secrets: Arc::new(secrets),
            setup: Arc::new(SetupToken::default()),
            trusted_proxies: Arc::new([]),
            sign_in_gate: Arc::new(Mutex::new(())),
            sign_in_queue: Arc::new(Semaphore::new(MAX_QUEUED_SIGN_INS)),
            market: Arc::new(market),
            op_list: Arc::new(crate::op::OpList::default()),
            timezone: TimeZone::get(DEFAULT_TIMEZONE).unwrap_or(TimeZone::UTC),
            backup_dir: None,
            key_file: None,
            book_writes: Arc::new(Mutex::new(())),
            alert_runs: Arc::new(Mutex::new(())),
            news_impact_runs: Arc::new(Mutex::new(())),
            call_runs: Arc::new(Mutex::new(())),
            digest_runs: Arc::new(Mutex::new(())),
            discovery_runs: Arc::new(Mutex::new(())),
            outlook_runs: Arc::new(Mutex::new(())),
            world_scan_runs: Arc::new(Mutex::new(())),
            refresh_runs: Arc::new(Mutex::new(())),
            unfilled_gaps: Arc::new(StdMutex::new(HashMap::new())),
            scan_runs: Arc::new(Mutex::new(())),
            news: crate::news::NewsSources::default(),
            ai_calls: Arc::new(Mutex::new(())),
            stand_in_history: Arc::new(StdMutex::new(HashMap::new())),
        }
    }

    /// Writes nightly backups to `directory`.
    #[must_use]
    pub fn with_backup_dir(mut self, directory: PathBuf) -> Self {
        self.backup_dir = Some(directory);
        self
    }

    /// Copies the secret key at `path` beside each backup.
    #[must_use]
    pub fn with_key_file(mut self, path: PathBuf) -> Self {
        self.key_file = Some(path);
        self
    }

    /// Runs scheduled jobs in `timezone`.
    #[must_use]
    pub fn with_timezone(mut self, timezone: TimeZone) -> Self {
        self.timezone = timezone;
        self
    }

    /// Believes `X-Forwarded-For` from `proxies`.
    #[must_use]
    pub fn with_trusted_proxies(mut self, proxies: Vec<TrustedProxy>) -> Self {
        self.trusted_proxies = proxies.into();
        self
    }
}
