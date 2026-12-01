//! The live market endpoint behind the discovery seed. These call the internet,
//! so they only run on request: `just live`.

#[path = "common/mod.rs"]
mod common;

use saffron_server::discovery::seed;

#[tokio::test]
#[ignore = "calls Yahoo Finance; run with `just live`"]
async fn every_seeded_symbol_resolves_on_yahoo() {
    let app = common::TestApp::new().await;
    seed::ensure(&app.state).await.expect("the seed");
    let yahoo = saffron_market::yahoo::Yahoo::live().expect("client");
    let rows = saffron_db::discovery::universe(&app.state.pool)
        .await
        .expect("the universe");
    let mut failures = Vec::new();
    for row in rows {
        let Some(symbol) = row.symbol.as_deref() else {
            failures.push(format!("{}: no Yahoo symbol", row.name));
            continue;
        };
        match yahoo.details(symbol).await {
            Ok(listing) if listing.name.trim().is_empty() => {
                failures.push(format!("{symbol}: the provider has no name"));
            }
            Ok(listing) if listing.currency != row.currency => {
                failures.push(format!(
                    "{symbol}: quoted in {}, not {}",
                    listing.currency, row.currency
                ));
            }
            Ok(_) => {}
            Err(error) => failures.push(format!("{symbol}: {error}")),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
