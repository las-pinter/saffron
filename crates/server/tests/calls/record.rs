//! The call track record: on-read scores, the price window, and calibration.

use jiff::ToSpan;
use saffron_db::calls::{self, Direction, NewCall};
use saffron_db::news_analysis::Confidence;
use serde_json::json;

use crate::support::{ask, fixture, price, track};

#[tokio::test]
async fn the_track_record_scores_a_past_call_against_the_benchmark() {
    let f = fixture().await;
    let stored = calls::insert(
        &f.app.state.pool,
        &NewCall {
            portfolio_id: f.portfolio,
            instrument_id: f.nokia,
            user_id: None,
            direction: Direction::Buy,
            confidence: Confidence::High,
            reasons: vec!["Beats the benchmark".to_owned()],
            invalidation: "Margins fall".to_owned(),
            data_used: vec!["prices".to_owned()],
            price: "50".to_owned(),
            price_date: "2026-10-25".to_owned(),
            currency: "EUR".to_owned(),
            benchmark_instrument_id: f.world,
            benchmark_price: "100".to_owned(),
            benchmark_price_date: "2026-10-25".to_owned(),
            benchmark_currency: "EUR".to_owned(),
            called_at: "2026-10-25T09:00:00Z".to_owned(),
            called_on: "2026-10-25".to_owned(),
            model: "gpt-4.1".to_owned(),
        },
    )
    .await
    .expect("insert")
    .expect("the call");
    assert_eq!(stored.direction, Direction::Buy);

    let record = track(&f).await;

    let call = &record["calls"][0];
    assert_eq!(
        call["scores"].as_array().expect("scores").len(),
        1,
        "{record}"
    );
    let score = &call["scores"][0];
    assert_eq!(score["months"], 1, "{record}");
    assert_eq!(score["instrument_percent"], "20", "{record}");
    assert_eq!(score["benchmark_percent"], "0", "{record}");
    assert_eq!(score["correct"], true, "{record}");
    let high = &record["calibration"][2];
    assert_eq!(high["confidence"], "high", "{record}");
    assert_eq!(high["scored"], 1, "{record}");
    assert_eq!(high["correct"], 1, "{record}");
    assert_eq!(high["hit_percent"], "100", "{record}");
}

#[tokio::test]
async fn the_track_record_reads_the_stored_prices() {
    let f = fixture().await;
    // A call made today has no horizon yet, so the record says so plainly.
    ask(&f).await;
    price(&f.app, f.nokia, "2026-11-25", "61").await;

    let record = track(&f).await;

    assert_eq!(record["calls"][0]["scores"], json!([]), "{record}");
}

#[tokio::test]
async fn the_record_scores_calls_from_different_days() {
    let f = fixture().await;
    for (day, price) in [("2026-09-25", "45"), ("2026-10-25", "50")] {
        calls::insert(
            &f.app.state.pool,
            &NewCall {
                portfolio_id: f.portfolio,
                instrument_id: f.nokia,
                user_id: None,
                direction: Direction::Buy,
                confidence: Confidence::High,
                reasons: vec!["Beats the benchmark".to_owned()],
                invalidation: "Margins fall".to_owned(),
                data_used: vec!["prices".to_owned()],
                price: price.to_owned(),
                price_date: day.to_owned(),
                currency: "EUR".to_owned(),
                benchmark_instrument_id: f.world,
                benchmark_price: "100".to_owned(),
                benchmark_price_date: day.to_owned(),
                benchmark_currency: "EUR".to_owned(),
                called_at: format!("{day}T09:00:00Z"),
                called_on: day.to_owned(),
                model: "gpt-4.1".to_owned(),
            },
        )
        .await
        .expect("insert")
        .expect("the call");
    }

    let record = track(&f).await;

    for call in record["calls"].as_array().expect("calls") {
        assert_eq!(
            call["scores"].as_array().expect("scores").len(),
            1,
            "both calls score their first month: {record}"
        );
    }
    assert_eq!(record["calibration"][2]["scored"], 2, "{record}");
}

#[tokio::test]
async fn a_usd_instrument_is_scored_in_the_portfolio_currency() {
    let f = fixture().await;
    let usd = saffron_db::instruments::create(
        &f.app.state.pool,
        saffron_db::instruments::NewInstrument {
            kind: saffron_core::instrument::InstrumentKind::Stock,
            name: "Usd Stock",
            isin: None,
            currency: "USD",
        },
        saffron_db::instruments::NewListing {
            provider: "yahoo",
            symbol: "USD.N",
            exchange: Some("NYSE"),
            currency: "USD",
            timezone: Some("America/New_York"),
        },
        "2026-11-20T09:00:00Z".parse().expect("time"),
    )
    .await
    .expect("the instrument");
    crate::support::price_in(&f.app, usd, "2026-10-25", "90", "USD").await;
    for (day, per_eur) in [("2026-10-25", "1.1"), ("2026-11-25", "1.25")] {
        sqlx::query(
            "INSERT INTO fx_rates (date, currency, per_eur, source) VALUES (?, 'USD', ?, 'ecb')",
        )
        .bind(day)
        .bind(per_eur)
        .execute(&f.app.state.pool)
        .await
        .expect("a rate");
    }
    crate::support::price_in(&f.app, usd, "2026-11-25", "100", "USD").await;
    calls::insert(
        &f.app.state.pool,
        &NewCall {
            portfolio_id: f.portfolio,
            instrument_id: usd,
            user_id: None,
            direction: Direction::Buy,
            confidence: Confidence::High,
            reasons: vec!["Beats the benchmark".to_owned()],
            invalidation: "Margins fall".to_owned(),
            data_used: vec!["prices".to_owned()],
            price: "90".to_owned(),
            price_date: "2026-10-25".to_owned(),
            currency: "USD".to_owned(),
            benchmark_instrument_id: f.world,
            benchmark_price: "100".to_owned(),
            benchmark_price_date: "2026-10-25".to_owned(),
            benchmark_currency: "EUR".to_owned(),
            called_at: "2026-10-25T09:00:00Z".to_owned(),
            called_on: "2026-10-25".to_owned(),
            model: "gpt-4.1".to_owned(),
        },
    )
    .await
    .expect("insert")
    .expect("the call");

    let record = track(&f).await;
    let score = &record["calls"][0]["scores"][0];

    assert_eq!(score["benchmark_percent"], "0", "{record}");
    assert_eq!(
        score["correct"], false,
        "in EUR the USD price fell against the benchmark: {record}"
    );
}

#[tokio::test]
async fn calibration_reads_calls_past_the_listing_cap() {
    let f = fixture().await;
    let start = "2026-01-01".parse::<jiff::civil::Date>().expect("date");
    for offset in 0..=200 {
        let day = start.checked_add(offset.days()).expect("a day").to_string();
        calls::insert(
            &f.app.state.pool,
            &NewCall {
                portfolio_id: f.portfolio,
                instrument_id: f.nokia,
                user_id: None,
                direction: Direction::Buy,
                confidence: Confidence::High,
                reasons: vec!["Beats the benchmark".to_owned()],
                invalidation: "Margins fall".to_owned(),
                data_used: vec!["prices".to_owned()],
                price: "50".to_owned(),
                price_date: "2026-10-25".to_owned(),
                currency: "EUR".to_owned(),
                benchmark_instrument_id: f.world,
                benchmark_price: "100".to_owned(),
                benchmark_price_date: "2026-10-25".to_owned(),
                benchmark_currency: "EUR".to_owned(),
                called_at: format!("{day}T09:00:00Z"),
                called_on: day,
                model: "gpt-4.1".to_owned(),
            },
        )
        .await
        .expect("insert")
        .expect("the call");
    }

    let record = track(&f).await;

    assert_eq!(record["calls"].as_array().expect("calls").len(), 200);
    assert_eq!(record["calibration"][2]["scored"], 201, "{record}");
}

#[tokio::test]
async fn a_foreign_benchmark_is_converted() {
    let f = fixture().await;
    let usd_benchmark = saffron_db::instruments::create(
        &f.app.state.pool,
        saffron_db::instruments::NewInstrument {
            kind: saffron_core::instrument::InstrumentKind::Etf,
            name: "Usd benchmark",
            isin: None,
            currency: "USD",
        },
        saffron_db::instruments::NewListing {
            provider: "yahoo",
            symbol: "USB.DE",
            exchange: Some("Xetra"),
            currency: "USD",
            timezone: Some("Europe/Berlin"),
        },
        "2026-11-20T09:00:00Z".parse().expect("time"),
    )
    .await
    .expect("the benchmark");
    crate::support::price_in(&f.app, usd_benchmark, "2026-10-25", "80", "USD").await;
    for (day, per_eur) in [("2026-10-25", "1.1"), ("2026-11-25", "1.25")] {
        sqlx::query(
            "INSERT INTO fx_rates (date, currency, per_eur, source) VALUES (?, 'USD', ?, 'ecb')",
        )
        .bind(day)
        .bind(per_eur)
        .execute(&f.app.state.pool)
        .await
        .expect("a rate");
    }
    crate::support::price_in(&f.app, usd_benchmark, "2026-11-25", "100", "USD").await;
    calls::insert(
        &f.app.state.pool,
        &NewCall {
            portfolio_id: f.portfolio,
            instrument_id: f.nokia,
            user_id: None,
            direction: Direction::Buy,
            confidence: Confidence::High,
            reasons: vec!["Beats the benchmark".to_owned()],
            invalidation: "Margins fall".to_owned(),
            data_used: vec!["prices".to_owned()],
            price: "50".to_owned(),
            price_date: "2026-10-25".to_owned(),
            currency: "EUR".to_owned(),
            benchmark_instrument_id: usd_benchmark,
            benchmark_price: "80".to_owned(),
            benchmark_price_date: "2026-10-25".to_owned(),
            benchmark_currency: "USD".to_owned(),
            called_at: "2026-10-25T09:00:00Z".to_owned(),
            called_on: "2026-10-25".to_owned(),
            model: "gpt-4.1".to_owned(),
        },
    )
    .await
    .expect("insert")
    .expect("the call");

    let record = track(&f).await;
    let score = &record["calls"][0]["scores"][0];

    assert_eq!(score["benchmark_percent"], "10", "{record}");
    assert_eq!(
        score["correct"], true,
        "in EUR the benchmark rose 10% against the call's 20%: {record}"
    );
}
