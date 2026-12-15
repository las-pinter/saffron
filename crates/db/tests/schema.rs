//! The schema enforces what the application relies on: types, references, and rules.

use std::str::FromStr;

use rust_decimal::Decimal;
use saffron_db::{decimal, open, open_in_memory};
use sqlx::SqlitePool;

const NOW: &str = "2026-11-25T12:00:00Z";

async fn db() -> SqlitePool {
    open_in_memory().await.expect("in-memory database")
}

async fn insert_user(pool: &SqlitePool, username: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO users (username, display_name, created_at) VALUES (?, ?, ?) RETURNING id",
    )
    .bind(username)
    .bind(username)
    .bind(NOW)
    .fetch_one(pool)
    .await
    .expect("insert user")
}

async fn insert_portfolio(pool: &SqlitePool, owner_id: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO portfolios (owner_id, name, base_currency, created_at)
         VALUES (?, 'Main', 'EUR', ?) RETURNING id",
    )
    .bind(owner_id)
    .bind(NOW)
    .fetch_one(pool)
    .await
}

async fn insert_account(
    pool: &SqlitePool,
    portfolio_id: i64,
    kind: &str,
    currency: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO accounts (portfolio_id, name, kind, currency, created_at)
         VALUES (?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(portfolio_id)
    .bind(format!("{kind} account"))
    .bind(kind)
    .bind(currency)
    .bind(NOW)
    .fetch_one(pool)
    .await
}

async fn insert_instrument(pool: &SqlitePool, isin: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO instruments (kind, name, isin, currency, created_at)
         VALUES ('stock', 'Nokia', ?, 'EUR', ?) RETURNING id",
    )
    .bind(isin)
    .bind(NOW)
    .fetch_one(pool)
    .await
    .expect("insert instrument")
}

async fn insert_transaction(
    pool: &SqlitePool,
    account_id: i64,
    instrument_id: Option<i64>,
    kind: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO transactions
             (account_id, instrument_id, kind, trade_date, amount, currency, created_at, updated_at)
         VALUES (?, ?, ?, '2026-11-20', '100', 'EUR', ?, ?) RETURNING id",
    )
    .bind(account_id)
    .bind(instrument_id)
    .bind(kind)
    .bind(NOW)
    .bind(NOW)
    .fetch_one(pool)
    .await
}

async fn insert_rule(
    pool: &SqlitePool,
    portfolio_id: i64,
    kind: &str,
    instrument_id: Option<i64>,
    threshold: Option<&str>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO alert_rules
             (portfolio_id, kind, instrument_id, threshold, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(portfolio_id)
    .bind(kind)
    .bind(instrument_id)
    .bind(threshold)
    .bind(NOW)
    .bind(NOW)
    .fetch_one(pool)
    .await
}

async fn insert_alert(
    pool: &SqlitePool,
    rule_id: i64,
    portfolio_id: i64,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO alerts (rule_id, portfolio_id, value, fired_at)
         VALUES (?, ?, '1', ?) RETURNING id",
    )
    .bind(rule_id)
    .bind(portfolio_id)
    .bind(NOW)
    .fetch_one(pool)
    .await
}

/// A portfolio with one book-entry account, ready for transactions.
async fn account_fixture(pool: &SqlitePool) -> i64 {
    let user = insert_user(pool, "owner").await;
    let portfolio = insert_portfolio(pool, user)
        .await
        .expect("insert portfolio");
    insert_account(pool, portfolio, "book_entry", "EUR")
        .await
        .expect("insert account")
}

fn is_constraint_violation(result: &Result<i64, sqlx::Error>) -> bool {
    matches!(result, Err(sqlx::Error::Database(error)) if error.message().contains("constraint"))
}

#[tokio::test]
async fn migrations_create_every_table() {
    let pool = db().await;

    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '_sqlx_%'
         ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .expect("read the schema");

    assert_eq!(
        tables,
        [
            "accounts",
            "ai_calls",
            "alert_risk_levels",
            "alert_rules",
            "alerts",
            "audit_log",
            "breakdown_attempts",
            "calls",
            "digests",
            "discovery_notes",
            "formulas",
            "fx_rates",
            "holding_reasons",
            "instrument_breakdown",
            "instrument_listings",
            "instruments",
            "login_failures",
            "login_locks",
            "mcp_calls",
            "mcp_tokens",
            "news",
            "news_analysis",
            "news_analysis_attempts",
            "news_instruments",
            "outlook_horizons",
            "outlooks",
            "passkeys",
            "portfolio_risk_thresholds",
            "portfolio_shares",
            "portfolio_targets",
            "portfolios",
            "prices",
            "scan_results",
            "sessions",
            "settings",
            "transactions",
            "universe",
            "user_settings",
            "users",
            "watchlist",
            "weekly_reviews",
            "world_scan_confirmations",
            "world_scan_findings",
            "world_scans",
        ]
    );
}

/// A portfolio formula with the given name.
async fn insert_formula(pool: &SqlitePool, portfolio_id: i64, name: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO formulas
            (portfolio_id, name, scope, expression, description, format,
             show_as_metric, created_by, created_at, updated_at)
         VALUES (?, ?, 'portfolio', 'portfolio.day_change_percent > 1', '',
                 'percent', 1, NULL, ?, ?) RETURNING id",
    )
    .bind(portfolio_id)
    .bind(name)
    .bind(NOW)
    .bind(NOW)
    .fetch_one(pool)
    .await
    .expect("insert formula")
}

#[tokio::test]
async fn a_formula_rule_names_its_formula_once() {
    let pool = db().await;
    let user = insert_user(&pool, "owner").await;
    let portfolio = insert_portfolio(&pool, user).await.expect("portfolio");
    let formula = insert_formula(&pool, portfolio, "Watch drift").await;
    let other = insert_formula(&pool, portfolio, "Another").await;
    let instrument = insert_instrument(&pool, "FI0000000001").await;

    let insert_formula_rule =
        |formula_id: Option<i64>, instrument_id: Option<i64>, threshold: Option<&'static str>| {
            sqlx::query_scalar::<_, i64>(
                "INSERT INTO alert_rules
                (portfolio_id, kind, instrument_id, formula_id, threshold, created_at, updated_at)
             VALUES (?, 'formula', ?, ?, ?, ?, ?) RETURNING id",
            )
            .bind(portfolio)
            .bind(instrument_id)
            .bind(formula_id)
            .bind(threshold)
            .bind(NOW)
            .bind(NOW)
            .fetch_one(&pool)
        };
    let rule = insert_formula_rule(Some(formula), None, None)
        .await
        .expect("a formula rule takes its formula and no instrument or threshold");
    let alert = insert_alert(&pool, rule, portfolio)
        .await
        .expect("an alert");

    // The second formula is unwatched, so each refusal below is the rule it names.
    for (formula_id, instrument_id, threshold) in [
        (Some(formula), None, None),
        (None, None, None),
        (Some(other), None, Some("10")),
        (Some(other), Some(instrument), None),
    ] {
        let refused = insert_formula_rule(formula_id, instrument_id, threshold).await;
        assert!(
            is_constraint_violation(&refused),
            "{formula_id:?} {instrument_id:?} {threshold:?} was accepted"
        );
    }
    let refused = sqlx::query(
        "INSERT INTO alert_rules (portfolio_id, kind, formula_id, threshold, created_at, updated_at)
         VALUES (?, 'drawdown', ?, '10', ?, ?)",
    )
    .bind(portfolio)
    .bind(other)
    .bind(NOW)
    .bind(NOW)
    .execute(&pool)
    .await
    .map(|done| done.rows_affected().cast_signed());
    assert!(
        is_constraint_violation(&refused),
        "a typed rule with a formula was accepted"
    );

    sqlx::query("DELETE FROM formulas WHERE id = ?")
        .bind(formula)
        .execute(&pool)
        .await
        .expect("delete the formula");
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM alert_rules WHERE kind = 'formula'")
        .fetch_one(&pool)
        .await
        .expect("formula rules left");
    assert_eq!(left, 0, "the rule cascades from its formula");
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM alerts WHERE id = ?")
        .bind(alert)
        .fetch_one(&pool)
        .await
        .expect("alerts left");
    assert_eq!(left, 0, "the alert cascades from the rule");
}

#[tokio::test]
async fn a_formula_checks_its_portfolio_name_and_shape() {
    let pool = db().await;
    let owner = insert_user(&pool, "owner").await;
    let author = insert_user(&pool, "author").await;
    let portfolio = insert_portfolio(&pool, owner).await.expect("portfolio");
    insert_formula(&pool, portfolio, "Watch drift").await;

    // A name is unique only within its portfolio.
    let other_owner = insert_user(&pool, "other").await;
    let other = insert_portfolio(&pool, other_owner)
        .await
        .expect("second portfolio");
    insert_formula(&pool, other, "Watch drift").await;

    let insert =
        |name: &'static str, scope: &'static str, format: &'static str, created_by: Option<i64>| {
            sqlx::query_scalar::<_, i64>(
                "INSERT INTO formulas
                (portfolio_id, name, scope, expression, format, show_as_metric,
                 created_by, created_at, updated_at)
             VALUES (?, ?, ?, '1', ?, 0, ?, ?, ?) RETURNING id",
            )
            .bind(portfolio)
            .bind(name)
            .bind(scope)
            .bind(format)
            .bind(created_by)
            .bind(NOW)
            .bind(NOW)
            .fetch_one(&pool)
        };
    for (name, scope, format) in [
        ("Watch drift", "portfolio", "number"),
        ("Unique", "global", "number"),
        ("Unique", "portfolio", "text"),
    ] {
        let refused = insert(name, scope, format, None).await;
        assert!(
            is_constraint_violation(&refused),
            "{name} {scope} {format} was accepted"
        );
    }
    let refused = sqlx::query(
        "INSERT INTO formulas
            (portfolio_id, name, scope, expression, format, show_as_metric,
             created_at, updated_at)
         VALUES (?, 'Unique', 'portfolio', '1', 'number', 2, ?, ?)",
    )
    .bind(portfolio)
    .bind(NOW)
    .bind(NOW)
    .execute(&pool)
    .await
    .map(|done| done.rows_affected().cast_signed());
    assert!(
        is_constraint_violation(&refused),
        "a show_as_metric of 2 was accepted"
    );

    let authored = insert("Authored", "holding", "currency", Some(author))
        .await
        .expect("a holding formula with a creator");
    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(author)
        .execute(&pool)
        .await
        .expect("delete the author");
    let creator: Option<i64> = sqlx::query_scalar("SELECT created_by FROM formulas WHERE id = ?")
        .bind(authored)
        .fetch_one(&pool)
        .await
        .expect("the creator");
    assert_eq!(creator, None, "deleting the author keeps the formula");

    sqlx::query("DELETE FROM portfolios WHERE id = ?")
        .bind(portfolio)
        .execute(&pool)
        .await
        .expect("delete the portfolio");
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM formulas WHERE portfolio_id = ?")
        .bind(portfolio)
        .fetch_one(&pool)
        .await
        .expect("formulas left");
    assert_eq!(left, 0, "the formulas cascade from their portfolio");
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM formulas WHERE portfolio_id = ?")
        .bind(other)
        .fetch_one(&pool)
        .await
        .expect("formulas kept");
    assert_eq!(kept, 1, "another portfolio's formula is untouched");
}

#[tokio::test]
async fn foreign_keys_are_enforced() {
    let pool = db().await;

    let result = insert_portfolio(&pool, 999).await;

    assert!(is_constraint_violation(&result), "result: {result:?}");
}

#[tokio::test]
async fn deleting_a_user_deletes_their_portfolios() {
    let pool = db().await;
    let user = insert_user(&pool, "leaving").await;
    insert_portfolio(&pool, user)
        .await
        .expect("insert portfolio");

    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(user)
        .execute(&pool)
        .await
        .expect("delete user");

    let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM portfolios")
        .fetch_one(&pool)
        .await
        .expect("count portfolios");
    assert_eq!(remaining, 0);
}

#[tokio::test]
async fn usernames_are_unique_ignoring_case() {
    let pool = db().await;
    insert_user(&pool, "Las").await;

    let result: Result<i64, _> = sqlx::query_scalar(
        "INSERT INTO users (username, display_name, created_at) VALUES ('las', 'x', ?) RETURNING id",
    )
    .bind(NOW)
    .fetch_one(&pool)
    .await;

    assert!(is_constraint_violation(&result), "result: {result:?}");
}

#[tokio::test]
async fn account_kind_must_be_known() {
    let pool = db().await;
    let user = insert_user(&pool, "owner").await;
    let portfolio = insert_portfolio(&pool, user)
        .await
        .expect("insert portfolio");

    let result = insert_account(&pool, portfolio, "crypto_wallet", "EUR").await;

    assert!(is_constraint_violation(&result), "result: {result:?}");
}

#[tokio::test]
async fn currency_must_be_an_upper_case_code() {
    let pool = db().await;
    let user = insert_user(&pool, "owner").await;
    let portfolio = insert_portfolio(&pool, user)
        .await
        .expect("insert portfolio");

    let result = insert_account(&pool, portfolio, "savings", "eur").await;

    assert!(is_constraint_violation(&result), "result: {result:?}");
}

#[tokio::test]
async fn strict_tables_reject_a_blob_in_a_text_column() {
    let pool = db().await;

    // display_name has no CHECK, so only STRICT can refuse the blob.
    let result: Result<i64, _> = sqlx::query_scalar(
        "INSERT INTO users (username, display_name, created_at)
         VALUES ('typed', X'00', ?) RETURNING id",
    )
    .bind(NOW)
    .fetch_one(&pool)
    .await;

    assert!(
        matches!(&result, Err(sqlx::Error::Database(error)) if error.message().contains("cannot store")),
        "result: {result:?}"
    );
}

#[tokio::test]
async fn buy_requires_an_instrument() {
    let pool = db().await;
    let account = account_fixture(&pool).await;

    let result = insert_transaction(&pool, account, None, "buy").await;

    assert!(is_constraint_violation(&result), "result: {result:?}");
}

#[tokio::test]
async fn deposit_must_not_reference_an_instrument() {
    let pool = db().await;
    let account = account_fixture(&pool).await;
    let instrument = insert_instrument(&pool, "FI0009000681").await;

    let result = insert_transaction(&pool, account, Some(instrument), "deposit").await;

    assert!(is_constraint_violation(&result), "result: {result:?}");
}

#[tokio::test]
async fn buy_with_an_instrument_is_accepted() {
    let pool = db().await;
    let account = account_fixture(&pool).await;
    let instrument = insert_instrument(&pool, "FI0009000681").await;

    let result = insert_transaction(&pool, account, Some(instrument), "buy").await;

    assert!(result.is_ok(), "result: {result:?}");
}

#[tokio::test]
async fn an_instrument_with_transactions_cannot_be_deleted() {
    let pool = db().await;
    let account = account_fixture(&pool).await;
    let instrument = insert_instrument(&pool, "FI0009000681").await;
    insert_transaction(&pool, account, Some(instrument), "buy")
        .await
        .expect("insert buy");

    let result = sqlx::query("DELETE FROM instruments WHERE id = ?")
        .bind(instrument)
        .execute(&pool)
        .await;

    assert!(
        matches!(&result, Err(sqlx::Error::Database(error)) if error.message().contains("FOREIGN KEY")),
        "result: {result:?}"
    );
}

#[tokio::test]
async fn an_instrument_has_at_most_one_primary_listing() {
    let pool = db().await;
    let instrument = insert_instrument(&pool, "FI0009000681").await;
    let insert_primary = |symbol: &'static str| {
        sqlx::query_scalar(
            "INSERT INTO instrument_listings (instrument_id, provider, symbol, currency, is_primary)
             VALUES (?, 'yahoo', ?, 'EUR', 1) RETURNING id",
        )
        .bind(instrument)
        .bind(symbol)
        .fetch_one(&pool)
    };
    insert_primary("NOKIA.HE").await.expect("first primary");

    let result: Result<i64, _> = insert_primary("NOKIA.ST").await;

    assert!(is_constraint_violation(&result), "result: {result:?}");
}

#[tokio::test]
async fn an_alert_rule_checks_its_instrument_and_threshold() {
    let pool = db().await;
    let user = insert_user(&pool, "owner").await;
    let portfolio = insert_portfolio(&pool, user).await.expect("portfolio");
    let instrument = insert_instrument(&pool, "FI0000000001").await;

    // A price rule needs its instrument and its threshold; a portfolio rule takes
    // neither, and a stale-price rule takes no threshold.
    for (kind, instrument_id, threshold) in [
        ("price_above", None, Some("10")),
        ("price_above", Some(instrument), None),
        ("drawdown", Some(instrument), Some("10")),
        ("stale_price", None, Some("3")),
    ] {
        let result = insert_rule(&pool, portfolio, kind, instrument_id, threshold).await;
        assert!(
            is_constraint_violation(&result),
            "{kind} {instrument_id:?} {threshold:?} was accepted"
        );
    }

    for (kind, instrument_id, threshold) in [
        ("price_above", Some(instrument), Some("10")),
        ("drawdown", None, Some("10")),
        ("stale_price", None, None),
    ] {
        assert!(
            insert_rule(&pool, portfolio, kind, instrument_id, threshold)
                .await
                .is_ok(),
            "{kind} {instrument_id:?} {threshold:?} was refused"
        );
    }
}

#[tokio::test]
async fn an_alert_rule_is_info_by_default_and_its_grades_are_named() {
    let pool = db().await;
    let user = insert_user(&pool, "owner").await;
    let portfolio = insert_portfolio(&pool, user).await.expect("portfolio");

    let rule = insert_rule(&pool, portfolio, "drawdown", None, Some("10"))
        .await
        .expect("rule");
    let grade: String = sqlx::query_scalar("SELECT grade FROM alert_rules WHERE id = ?")
        .bind(rule)
        .fetch_one(&pool)
        .await
        .expect("grade");
    assert_eq!(grade, "info");

    for column in ["grade", "lower_grade"] {
        let bad = sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO alert_rules (portfolio_id, kind, threshold, {column}, created_at, updated_at)
             VALUES (?, 'drawdown', '10', 'urgent', ?, ?)"
        )))
        .bind(portfolio)
        .bind(NOW)
        .bind(NOW)
        .execute(&pool)
        .await
        .map(|done| done.rows_affected().cast_signed());
        assert!(
            is_constraint_violation(&bad),
            "{column} 'urgent' was accepted"
        );
    }
}

#[tokio::test]
async fn deleting_a_rule_deletes_its_alerts() {
    let pool = db().await;
    let user = insert_user(&pool, "owner").await;
    let portfolio = insert_portfolio(&pool, user).await.expect("portfolio");
    let rule = insert_rule(&pool, portfolio, "drawdown", None, Some("10"))
        .await
        .expect("rule");
    insert_alert(&pool, rule, portfolio).await.expect("alert");

    sqlx::query("DELETE FROM alert_rules WHERE id = ?")
        .bind(rule)
        .execute(&pool)
        .await
        .expect("delete the rule");

    let alerts: i64 = sqlx::query_scalar("SELECT count(*) FROM alerts")
        .fetch_one(&pool)
        .await
        .expect("count alerts");
    assert_eq!(alerts, 0);
}

#[tokio::test]
async fn decimal_text_round_trips_through_the_database() {
    let pool = db().await;
    let value = Decimal::from_str("1234567.000123").expect("valid decimal");
    sqlx::query("INSERT INTO settings (key, value) VALUES ('amount', ?)")
        .bind(decimal::to_text(value))
        .execute(&pool)
        .await
        .expect("store decimal");

    let stored: String = sqlx::query_scalar("SELECT value FROM settings WHERE key = 'amount'")
        .fetch_one(&pool)
        .await
        .expect("read decimal");

    assert_eq!(decimal::from_text(&stored), Ok(value));
}

#[tokio::test]
async fn open_creates_the_directory_and_keeps_data_across_reopen() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("nested/saffron.db");
    let first = open(&path).await.expect("first open");
    insert_user(&first, "persisted").await;
    first.close().await;

    let second = open(&path).await.expect("second open");
    let username: String = sqlx::query_scalar("SELECT username FROM users")
        .fetch_one(&second)
        .await
        .expect("read user");

    assert_eq!(username, "persisted");
    second.close().await;
}

#[tokio::test]
async fn open_reports_a_parent_that_is_a_file() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, b"not a directory").expect("write the blocker file");

    let result = open(&blocker.join("saffron.db")).await;

    assert!(
        matches!(result, Err(saffron_db::StorageError::CreateDir { .. })),
        "result: {result:?}"
    );
}

#[tokio::test]
async fn open_reports_a_database_path_that_is_a_directory() {
    let dir = tempfile::tempdir().expect("temporary directory");

    let result = open(dir.path()).await;

    assert!(
        matches!(result, Err(saffron_db::StorageError::CreateFile { .. })),
        "result: {result:?}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn created_directory_and_database_are_private() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("temporary directory");
    let data_dir = dir.path().join("data");
    let path = data_dir.join("saffron.db");

    let pool = open(&path).await.expect("open");

    let mode =
        |p: &std::path::Path| std::fs::metadata(p).expect("metadata").permissions().mode() & 0o777;
    assert_eq!(mode(&data_dir), 0o700);
    assert_eq!(mode(&path), 0o600);
    pool.close().await;
}

#[cfg(unix)]
#[tokio::test]
async fn write_ahead_log_files_are_private() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("saffron.db");
    let pool = open(&path).await.expect("open");

    insert_user(&pool, "writer").await;

    let mode = |suffix: &str| {
        let sidecar = dir.path().join(format!("saffron.db{suffix}"));
        std::fs::metadata(&sidecar)
            .expect("sidecar exists while the pool is open")
            .permissions()
            .mode()
            & 0o777
    };
    assert_eq!((mode("-wal"), mode("-shm")), (0o600, 0o600));
    pool.close().await;
}
