//! Market data for fixtures: recorded prices and ECB rates.

use jiff::Timestamp;
use saffron_db::{
    fx::{self, FxRate},
    prices::{self, Price},
};

use super::TestApp;

/// Records `closes` as the prices of `instrument`, ignoring the recording outcome.
pub async fn add_prices(app: &TestApp, instrument: i64, currency: &str, closes: &[(&str, &str)]) {
    let at = "2026-01-01T00:00:00Z"
        .parse::<Timestamp>()
        .expect("timestamp");
    for (date, close) in closes {
        let stored = prices::record(
            &app.state.pool,
            &Price {
                instrument_id: instrument,
                date: date.parse().expect("date"),
                close: close.parse().expect("decimal"),
                currency: currency.to_owned(),
                source: "test".to_owned(),
                as_of: at,
                checked_at: at,
            },
        )
        .await
        .expect("price");
        assert!(stored, "a test price is stored");
    }
}

/// Stores `rates` (units per euro) for `currency`.
pub async fn add_fx(app: &TestApp, currency: &str, rates: &[(&str, &str)]) {
    let entries: Vec<FxRate> = rates
        .iter()
        .map(|(date, per_eur)| FxRate {
            date: date.parse().expect("date"),
            currency: currency.to_owned(),
            per_eur: per_eur.parse().expect("decimal"),
        })
        .collect();
    fx::upsert(&app.state.pool, &entries).await.expect("rates");
}
