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
            "alert_rules",
            "alerts",
            "audit_log",
            "calls",
            "digests",
            "discovery_notes",
            "fx_rates",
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
            "passkeys",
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
        ]
    );
}

#[tokio::test]
async fn the_unused_import_key_column_is_gone() {
    let pool = db().await;

    let columns: Vec<String> =
        sqlx::query_scalar("SELECT name FROM pragma_table_info('transactions') ORDER BY name")
            .fetch_all(&pool)
            .await
            .expect("columns");

    assert!(
        !columns.iter().any(|column| column == "import_key"),
        "{columns:?}"
    );
    assert!(
        columns.iter().any(|column| column == "fx_rate"),
        "the rebuild keeps the other columns: {columns:?}"
    );
}

#[tokio::test]
async fn dropping_import_key_keeps_existing_transactions() {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("database");
    sqlx::raw_sql(include_str!("../migrations/0001_initial.sql"))
        .execute(&pool)
        .await
        .expect("initial schema");
    for statement in [
        "INSERT INTO users (id, username, display_name, created_at) VALUES (1, 'u', 'U', '2026-01-01T00:00:00Z')",
        "INSERT INTO portfolios (id, owner_id, name, base_currency, created_at) VALUES (1, 1, 'Main', 'EUR', '2026-01-01T00:00:00Z')",
        "INSERT INTO accounts (id, portfolio_id, name, kind, currency, created_at) VALUES (1, 1, 'Book', 'book_entry', 'EUR', '2026-01-01T00:00:00Z')",
        "INSERT INTO transactions (id, account_id, kind, trade_date, amount, currency, note, import_key, created_at, updated_at)
         VALUES (1, 1, 'deposit', '2026-01-02', '100', 'EUR', 'kept', 'key-1', '2026-01-02T00:00:00Z', '2026-01-02T00:00:00Z')",
    ] {
        sqlx::query(statement)
            .execute(&pool)
            .await
            .expect("fixture row");
    }

    sqlx::raw_sql(include_str!("../migrations/0007_drop_import_key.sql"))
        .execute(&pool)
        .await
        .expect("the migration");

    let row: (String, String, Option<String>) =
        sqlx::query_as("SELECT kind, amount, note FROM transactions WHERE id = 1")
            .fetch_one(&pool)
            .await
            .expect("the transaction survived");
    assert_eq!(
        row,
        (
            "deposit".to_owned(),
            "100".to_owned(),
            Some("kept".to_owned())
        )
    );
    let columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pragma_table_info('transactions') WHERE name = 'import_key'",
    )
    .fetch_one(&pool)
    .await
    .expect("columns");
    assert_eq!(columns, 0);
    let indexes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sqlite_master WHERE type = 'index'
         AND name IN ('transactions_account_date', 'transactions_instrument')",
    )
    .fetch_one(&pool)
    .await
    .expect("indexes");
    assert_eq!(indexes, 2, "the rebuild recreates both indexes");
}

#[tokio::test]
async fn the_news_impact_migration_keeps_the_stored_rules_and_alerts() {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("database");
    for migration in [
        include_str!("../migrations/0001_initial.sql"),
        include_str!("../migrations/0002_login_throttling.sql"),
        include_str!("../migrations/0003_totp.sql"),
        include_str!("../migrations/0004_passkeys.sql"),
        include_str!("../migrations/0005_price_refresh.sql"),
        include_str!("../migrations/0006_performance.sql"),
        include_str!("../migrations/0007_drop_import_key.sql"),
        include_str!("../migrations/0008_alerts.sql"),
        include_str!("../migrations/0009_alert_push.sql"),
        include_str!("../migrations/0010_news.sql"),
        include_str!("../migrations/0011_ai_calls.sql"),
    ] {
        sqlx::raw_sql(migration)
            .execute(&pool)
            .await
            .expect("a migration through 0011");
    }
    for statement in [
        "INSERT INTO users (id, username, display_name, created_at)
         VALUES (1, 'u', 'U', '2026-01-01T00:00:00Z')",
        "INSERT INTO portfolios (id, owner_id, name, base_currency, created_at)
         VALUES (1, 1, 'Main', 'EUR', '2026-01-01T00:00:00Z')",
        "INSERT INTO alert_rules
            (id, portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (1, 1, 'drawdown', '25', 1, 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        "INSERT INTO alerts (id, rule_id, portfolio_id, value, threshold, fired_at)
         VALUES (1, 1, 1, '30', '25', '2026-01-02T00:00:00Z')",
    ] {
        sqlx::query(statement)
            .execute(&pool)
            .await
            .expect("a fixture row");
    }

    sqlx::raw_sql(include_str!("../migrations/0012_news_analysis.sql"))
        .execute(&pool)
        .await
        .expect("the news impact migration");

    let rule: (String, Option<String>, i64) =
        sqlx::query_as("SELECT kind, threshold, push FROM alert_rules WHERE id = 1")
            .fetch_one(&pool)
            .await
            .expect("the rule survived");
    assert_eq!(rule, ("drawdown".to_owned(), Some("25".to_owned()), 0));
    let alerts: i64 = sqlx::query_scalar("SELECT count(*) FROM alerts WHERE id = 1")
        .fetch_one(&pool)
        .await
        .expect("the alert survived");
    assert_eq!(alerts, 1);

    sqlx::query(
        "INSERT INTO alert_rules
            (portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (1, 'news_impact', '4', 1, 1, '2026-01-03T00:00:00Z', '2026-01-03T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .expect("a news-impact rule");
    for statement in [
        "INSERT INTO alert_rules
            (portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (1, 'news_impact', '0', 1, 1, '2026-01-03T00:00:00Z', '2026-01-03T00:00:00Z')",
        "INSERT INTO alert_rules
            (portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (1, 'news_impact', '6', 1, 1, '2026-01-03T00:00:00Z', '2026-01-03T00:00:00Z')",
        "INSERT INTO alert_rules
            (portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (1, 'news_impact', '4.5', 1, 1, '2026-01-03T00:00:00Z',
                 '2026-01-03T00:00:00Z')",
        "INSERT INTO alert_rules
            (portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (1, 'news_impact', NULL, 1, 1, '2026-01-03T00:00:00Z', '2026-01-03T00:00:00Z')",
    ] {
        let refused = sqlx::query(statement).execute(&pool).await;
        assert!(refused.is_err(), "{statement}: {refused:?}");
    }

    sqlx::query("DELETE FROM alert_rules WHERE id = 1")
        .execute(&pool)
        .await
        .expect("delete the rule");
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM alerts")
        .fetch_one(&pool)
        .await
        .expect("alerts left");
    assert_eq!(left, 0, "the re-pointed foreign key still cascades");

    // A crash between the file's COMMIT and the migrator's own record re-runs the
    // whole file, so a second apply must succeed.
    sqlx::raw_sql(include_str!("../migrations/0012_news_analysis.sql"))
        .execute(&pool)
        .await
        .expect("the migration is re-runnable");
}

#[tokio::test]
async fn the_single_rule_migration_keeps_the_rule_that_was_alerting() {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("database");
    for migration in [
        include_str!("../migrations/0001_initial.sql"),
        include_str!("../migrations/0002_login_throttling.sql"),
        include_str!("../migrations/0003_totp.sql"),
        include_str!("../migrations/0004_passkeys.sql"),
        include_str!("../migrations/0005_price_refresh.sql"),
        include_str!("../migrations/0006_performance.sql"),
        include_str!("../migrations/0007_drop_import_key.sql"),
        include_str!("../migrations/0008_alerts.sql"),
        include_str!("../migrations/0009_alert_push.sql"),
        include_str!("../migrations/0010_news.sql"),
        include_str!("../migrations/0011_ai_calls.sql"),
        include_str!("../migrations/0012_news_analysis.sql"),
        include_str!("../migrations/0013_calls.sql"),
        include_str!("../migrations/0014_digests.sql"),
        include_str!("../migrations/0015_discovery.sql"),
        include_str!("../migrations/0016_mcp.sql"),
    ] {
        sqlx::raw_sql(migration)
            .execute(&pool)
            .await
            .expect("a migration through 0016");
    }
    for statement in [
        "INSERT INTO users (id, username, display_name, created_at)
         VALUES (1, 'u', 'U', '2026-01-01T00:00:00Z')",
        "INSERT INTO portfolios (id, owner_id, name, base_currency, created_at)
         VALUES (1, 1, 'Main', 'EUR', '2026-01-01T00:00:00Z')",
        // A disabled low-impact rule, the enabled rule the API once kept for the
        // editor, and a second enabled rule with the lowest impact of the two.
        "INSERT INTO alert_rules
            (id, portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (1, 1, 'news_impact', '1', 0, 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        "INSERT INTO alert_rules
            (id, portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (2, 1, 'news_impact', '4', 1, 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        "INSERT INTO alert_rules
            (id, portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (3, 1, 'news_impact', '2', 1, 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        "INSERT INTO alerts (id, rule_id, portfolio_id, value, threshold, fired_at)
         VALUES (1, 1, 1, '2', '1', '2026-01-02T00:00:00Z')",
        "INSERT INTO alerts (id, rule_id, portfolio_id, value, threshold, fired_at)
         VALUES (2, 2, 1, '4', '4', '2026-01-02T00:00:00Z')",
        "INSERT INTO alerts (id, rule_id, portfolio_id, value, threshold, fired_at)
         VALUES (3, 3, 1, '2', '2', '2026-01-02T00:00:00Z')",
    ] {
        sqlx::query(statement)
            .execute(&pool)
            .await
            .expect("a fixture row");
    }

    sqlx::raw_sql(include_str!("../migrations/0017_one_news_impact_rule.sql"))
        .execute(&pool)
        .await
        .expect("the single-rule migration");

    // The enabled rule with the lowest impact survives, so every alert the old
    // set could raise is still raised.
    let rules: Vec<(i64, Option<String>, i64)> =
        sqlx::query_as("SELECT id, threshold, enabled FROM alert_rules WHERE kind = 'news_impact'")
            .fetch_all(&pool)
            .await
            .expect("the rules");
    assert_eq!(rules, [(3, Some("2".to_owned()), 1)]);
    // The history survives and points at the survivor, so the cascade drops no
    // alert the owner had already been shown.
    let alerts: Vec<(i64, i64)> = sqlx::query_as("SELECT id, rule_id FROM alerts ORDER BY id")
        .fetch_all(&pool)
        .await
        .expect("the alerts");
    assert_eq!(alerts, [(1, 3), (2, 3), (3, 3)]);

    let refused = sqlx::query(
        "INSERT INTO alert_rules
            (portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (1, 'news_impact', '3', 1, 1, '2026-01-03T00:00:00Z', '2026-01-03T00:00:00Z')",
    )
    .execute(&pool)
    .await;
    assert!(refused.is_err(), "a second rule is refused: {refused:?}");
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
async fn an_alert_rule_pushes_by_default_and_its_flag_is_a_boolean() {
    let pool = db().await;
    let user = insert_user(&pool, "owner").await;
    let portfolio = insert_portfolio(&pool, user).await.expect("portfolio");

    // A rule stored without a flag pushes: existing rules keep working.
    let rule = insert_rule(&pool, portfolio, "drawdown", None, Some("10"))
        .await
        .expect("rule");
    let push: i64 = sqlx::query_scalar("SELECT push FROM alert_rules WHERE id = ?")
        .bind(rule)
        .fetch_one(&pool)
        .await
        .expect("push");
    assert_eq!(push, 1);

    let bad = sqlx::query(
        "INSERT INTO alert_rules (portfolio_id, kind, threshold, push, created_at, updated_at)
         VALUES (?, 'drawdown', '10', 2, ?, ?)",
    )
    .bind(portfolio)
    .bind(NOW)
    .bind(NOW)
    .execute(&pool)
    .await
    .map(|done| done.rows_affected().cast_signed());
    assert!(is_constraint_violation(&bad), "push = 2 was accepted");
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
