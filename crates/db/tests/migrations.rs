//! Upgrade paths: each rebuild migration keeps the rows an earlier schema stored.

use saffron_db::open_in_memory;
use sqlx::SqlitePool;

/// Every migration through 0018, in order; 0019 is applied on top by its own test.
const THROUGH_0018: &[&str] = &[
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
    include_str!("../migrations/0017_one_news_impact_rule.sql"),
    include_str!("../migrations/0018_mcp_write_scope.sql"),
];

async fn db() -> SqlitePool {
    open_in_memory().await.expect("in-memory database")
}

/// A pool with no schema yet, ready for a partial migration prefix.
async fn upgrade_pool() -> SqlitePool {
    sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("database")
}

/// Apply the given migrations in order, each in its own statement batch.
async fn apply_through(pool: &SqlitePool, migrations: &[&'static str]) {
    for &migration in migrations {
        sqlx::raw_sql(migration)
            .execute(pool)
            .await
            .expect("a migration");
    }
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
    let pool = upgrade_pool().await;
    apply_through(&pool, &THROUGH_0018[..1]).await;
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
    let pool = upgrade_pool().await;
    apply_through(&pool, &THROUGH_0018[..11]).await;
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
    let pool = upgrade_pool().await;
    apply_through(&pool, &THROUGH_0018[..16]).await;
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
async fn the_history_depth_migration_clears_the_one_year_mark() {
    let pool = upgrade_pool().await;
    apply_through(&pool, THROUGH_0018).await;
    sqlx::raw_sql(include_str!("../migrations/0019_formulas.sql"))
        .execute(&pool)
        .await
        .expect("the formula migration");
    // A listing the one-year backfill marked done, with its close stored.
    sqlx::raw_sql(
        "INSERT INTO instruments (id, kind, name, currency, created_at)
         VALUES (1, 'stock', 'A stock', 'EUR', '2026-01-01T00:00:00Z');
         INSERT INTO instrument_listings
             (instrument_id, provider, symbol, currency, history_done_at)
         VALUES (1, 'yahoo', 'OLD.HE', 'EUR', '2026-01-02T00:00:00Z');
         INSERT INTO prices
             (instrument_id, date, close, currency, source, as_of, checked_at)
         VALUES (1, '2026-01-02', '1.5', 'EUR', 'yahoo',
                 '2026-01-02T00:00:00Z', '2026-01-02T00:00:00Z');",
    )
    .execute(&pool)
    .await
    .expect("a one-year install");

    sqlx::raw_sql(include_str!("../migrations/0020_history_depth.sql"))
        .execute(&pool)
        .await
        .expect("the depth migration");

    let mark: Option<String> = sqlx::query_scalar(
        "SELECT history_done_at FROM instrument_listings WHERE provider = 'yahoo' AND symbol = 'OLD.HE'",
    )
    .fetch_one(&pool)
    .await
    .expect("the mark");
    assert_eq!(mark, None, "the old mark is cleared for the longer walk");

    let close: String = sqlx::query_scalar("SELECT close FROM prices WHERE instrument_id = 1")
        .fetch_one(&pool)
        .await
        .expect("the stored close");
    assert_eq!(close, "1.5", "existing closes survive the upgrade");
}

#[tokio::test]
async fn the_formula_migration_keeps_the_stored_rules_and_alerts() {
    let pool = upgrade_pool().await;
    apply_through(&pool, THROUGH_0018).await;
    for statement in [
        "INSERT INTO users (id, username, display_name, created_at)
         VALUES (1, 'u', 'U', '2026-01-01T00:00:00Z')",
        "INSERT INTO portfolios (id, owner_id, name, base_currency, created_at)
         VALUES (1, 1, 'Main', 'EUR', '2026-01-01T00:00:00Z')",
        "INSERT INTO instruments (id, kind, name, isin, currency, created_at)
         VALUES (1, 'stock', 'Nokia', 'FI0000000001', 'EUR', '2026-01-01T00:00:00Z')",
        "INSERT INTO alert_rules
            (id, portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (1, 1, 'drawdown', '25', 1, 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        "INSERT INTO alert_rules
            (id, portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (2, 1, 'stale_price', NULL, 1, 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        "INSERT INTO alert_rules
            (id, portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (3, 1, 'news_impact', '4', 1, 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        "INSERT INTO alert_rules
            (id, portfolio_id, kind, instrument_id, threshold, enabled, push, created_at, updated_at)
         VALUES (4, 1, 'price_above', 1, '10', 0, 1, '2026-01-01T00:00:00Z',
                 '2026-01-02T00:00:00Z')",
        "INSERT INTO alerts (id, rule_id, portfolio_id, value, threshold, fired_at)
         VALUES (1, 1, 1, '30', '25', '2026-01-02T00:00:00Z')",
    ] {
        sqlx::query(statement)
            .execute(&pool)
            .await
            .expect("a fixture row");
    }

    sqlx::raw_sql(include_str!("../migrations/0019_formulas.sql"))
        .execute(&pool)
        .await
        .expect("the formula migration");

    let rules: Vec<(String, Option<String>, Option<i64>, i64)> =
        sqlx::query_as("SELECT kind, threshold, formula_id, push FROM alert_rules ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("the rules survived");
    assert_eq!(
        rules,
        vec![
            ("drawdown".to_owned(), Some("25".to_owned()), None, 0),
            ("stale_price".to_owned(), None, None, 1),
            ("news_impact".to_owned(), Some("4".to_owned()), None, 1),
            ("price_above".to_owned(), Some("10".to_owned()), None, 1),
        ]
    );
    // A typed rule keeps its instrument, its disabled state, and its timestamps.
    let typed: (Option<i64>, i64, String, String) = sqlx::query_as(
        "SELECT instrument_id, enabled, created_at, updated_at FROM alert_rules WHERE id = 4",
    )
    .fetch_one(&pool)
    .await
    .expect("the price rule survived");
    assert_eq!(
        typed,
        (
            Some(1),
            0,
            "2026-01-01T00:00:00Z".to_owned(),
            "2026-01-02T00:00:00Z".to_owned()
        )
    );
    let alerts: (i64, i64) =
        sqlx::query_as("SELECT count(*), max(rule_id) FROM alerts WHERE id = 1")
            .fetch_one(&pool)
            .await
            .expect("the alert survived");
    assert_eq!(alerts, (1, 1), "the alert still names its rule");
    let indexes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sqlite_master WHERE type = 'index'
         AND name IN ('alert_rules_portfolio', 'alert_rules_one_news_impact',
                      'alert_rules_one_formula')",
    )
    .fetch_one(&pool)
    .await
    .expect("the indexes");
    assert_eq!(indexes, 3, "the rebuild recreates every index");

    // A crash between the file's COMMIT and its migration record re-runs the
    // whole file, so a second apply must succeed while no formula rule exists.
    sqlx::raw_sql(include_str!("../migrations/0019_formulas.sql"))
        .execute(&pool)
        .await
        .expect("the formula migration is re-runnable");
}

/// Every migration whose file name sorts before `last`, in order.
async fn apply_before(pool: &SqlitePool, last: &str) {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(folder)
        .expect("the migrations directory")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "sql"))
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().as_ref() < last)
        })
        .collect();
    paths.sort();
    for path in paths {
        let text = std::fs::read_to_string(&path).expect("a migration file");
        sqlx::raw_sql(sqlx::AssertSqlSafe(text))
            .execute(pool)
            .await
            .expect("a migration");
    }
}

#[tokio::test]
async fn the_market_migration_keeps_the_stored_rules_and_seeds_the_signals() {
    let pool = upgrade_pool().await;
    apply_before(&pool, "0027").await;
    for statement in [
        "INSERT INTO users (id, username, display_name, created_at)
         VALUES (1, 'u', 'U', '2026-01-01T00:00:00Z')",
        "INSERT INTO portfolios (id, owner_id, name, base_currency, created_at)
         VALUES (1, 1, 'Main', 'EUR', '2026-01-01T00:00:00Z')",
        "INSERT INTO instruments (id, kind, name, isin, currency, created_at)
         VALUES (1, 'stock', 'Nokia', 'FI0000000001', 'EUR', '2026-01-01T00:00:00Z')",
        "INSERT INTO alert_rules
            (id, portfolio_id, kind, instrument_id, threshold, enabled, push, created_at, updated_at)
         VALUES (1, 1, 'price_above', 1, '10', 0, 1, '2026-01-01T00:00:00Z',
                 '2026-01-02T00:00:00Z')",
        "INSERT INTO alerts (id, rule_id, portfolio_id, value, threshold, fired_at)
         VALUES (1, 1, 1, '30', '10', '2026-01-02T00:00:00Z')",
    ] {
        sqlx::query(statement)
            .execute(&pool)
            .await
            .expect("a fixture row");
    }

    sqlx::raw_sql(include_str!("../migrations/0027_market_rules.sql"))
        .execute(&pool)
        .await
        .expect("the market migration");

    // The stored rule keeps its id, instrument, disabled state, and timestamps,
    // and its alert still names it.
    let kept: (String, Option<i64>, i64, String) = sqlx::query_as(
        "SELECT kind, instrument_id, enabled, updated_at FROM alert_rules WHERE id = 1",
    )
    .fetch_one(&pool)
    .await
    .expect("the stored rule survived");
    assert_eq!(
        kept,
        (
            "price_above".to_owned(),
            Some(1),
            0,
            "2026-01-02T00:00:00Z".to_owned()
        )
    );
    let alerts: i64 = sqlx::query_scalar("SELECT count(*) FROM alerts WHERE rule_id = 1")
        .fetch_one(&pool)
        .await
        .expect("the alert");
    assert_eq!(alerts, 1, "the alert survived the rebuild");

    // Each portfolio gains one rule of each signal, on and pushing, with the
    // default threshold.
    let signals: Vec<(String, String, i64, i64)> = sqlx::query_as(
        "SELECT kind, threshold, enabled, push FROM alert_rules
         WHERE kind IN ('market_fall', 'market_vix') ORDER BY kind",
    )
    .fetch_all(&pool)
    .await
    .expect("the seeded signals");
    assert_eq!(
        signals,
        vec![
            ("market_fall".to_owned(), "7".to_owned(), 1, 1),
            ("market_vix".to_owned(), "30".to_owned(), 1, 1),
        ]
    );

    let indexes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sqlite_master WHERE type = 'index'
         AND name IN ('alert_rules_portfolio', 'alert_rules_one_news_impact',
                      'alert_rules_one_formula', 'alert_rules_one_market_fall',
                      'alert_rules_one_market_vix')",
    )
    .fetch_one(&pool)
    .await
    .expect("the indexes");
    assert_eq!(indexes, 5, "the rebuild recreates every index");

    // A second rule of one signal is refused by the partial index.
    let second = sqlx::query(
        "INSERT INTO alert_rules (portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (1, 'market_fall', '5', 1, 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await;
    assert!(second.is_err(), "one signal rule per portfolio");

    // A crash between the file's COMMIT and its migration record re-runs the
    // whole file, so a second apply must succeed and seed nothing more.
    sqlx::raw_sql(include_str!("../migrations/0027_market_rules.sql"))
        .execute(&pool)
        .await
        .expect("the market migration is re-runnable");
    let signals: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM alert_rules WHERE kind IN ('market_fall', 'market_vix')",
    )
    .fetch_one(&pool)
    .await
    .expect("the signals after a second apply");
    assert_eq!(signals, 2);
}

#[tokio::test]
async fn the_grade_migration_grades_the_stored_rules_and_alerts() {
    let pool = upgrade_pool().await;
    apply_before(&pool, "0029").await;
    for statement in [
        "INSERT INTO users (id, username, display_name, created_at)
         VALUES (1, 'u', 'U', '2026-01-01T00:00:00Z')",
        "INSERT INTO portfolios (id, owner_id, name, base_currency, created_at)
         VALUES (1, 1, 'Main', 'EUR', '2026-01-01T00:00:00Z')",
        "INSERT INTO portfolios (id, owner_id, name, base_currency, created_at)
         VALUES (2, 1, 'Quiet', 'EUR', '2026-01-01T00:00:00Z')",
        // Each portfolio watches both signals; portfolio 2 has muted its pushes.
        "INSERT INTO alert_rules
            (portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (1, 'market_fall', '7', 1, 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                (1, 'market_vix', '30', 1, 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                (2, 'market_fall', '7', 1, 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                (2, 'market_vix', '30', 1, 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        "INSERT INTO alert_rules
            (id, portfolio_id, kind, threshold, enabled, push, created_at, updated_at)
         VALUES (101, 1, 'drawdown', '10', 1, 1, '2026-01-01T00:00:00Z',
                 '2026-01-01T00:00:00Z'),
                (102, 1, 'news_impact', '4', 1, 1, '2026-01-01T00:00:00Z',
                 '2026-01-01T00:00:00Z'),
                (103, 2, 'news_impact', '4', 1, 0, '2026-01-01T00:00:00Z',
                 '2026-01-01T00:00:00Z')",
        "INSERT INTO alerts (id, rule_id, portfolio_id, value, threshold, fired_at)
         VALUES (1, 101, 1, '12', '10', '2026-01-02T00:00:00Z'),
                (2, 102, 1, '5', '4', '2026-01-02T00:00:00Z'),
                (3, 102, 1, '4', '4', '2026-01-02T00:00:00Z')",
    ] {
        sqlx::query(statement)
            .execute(&pool)
            .await
            .expect("a fixture row");
    }

    sqlx::raw_sql(include_str!("../migrations/0029_alert_grades.sql"))
        .execute(&pool)
        .await
        .expect("the grade migration");

    let rules: Vec<(i64, String, String, Option<String>)> = sqlx::query_as(
        "SELECT portfolio_id, kind, grade, lower_grade FROM alert_rules
         ORDER BY portfolio_id, kind",
    )
    .fetch_all(&pool)
    .await
    .expect("the graded rules");
    let graded = |portfolio: i64, kind: &str, grade: &str, lower: Option<&str>| {
        (
            portfolio,
            kind.to_owned(),
            grade.to_owned(),
            lower.map(str::to_owned),
        )
    };
    assert_eq!(
        rules,
        vec![
            graded(1, "drawdown", "info", None),
            graded(1, "market_fall", "act", None),
            graded(1, "market_vix", "act", None),
            graded(1, "news_impact", "act", Some("watch")),
            graded(2, "market_fall", "watch", None),
            graded(2, "market_vix", "watch", None),
            graded(2, "news_impact", "watch", Some("watch")),
        ]
    );

    // A news alert below impact 5 takes the rule's lower grade.
    let alerts: Vec<(i64, String, Option<String>)> =
        sqlx::query_as("SELECT id, grade, pushed_at FROM alerts ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("the graded alerts");
    assert_eq!(
        alerts,
        vec![
            (1, "info".to_owned(), None),
            (2, "act".to_owned(), None),
            (3, "watch".to_owned(), None),
        ]
    );

    let push: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pragma_table_info('alert_rules') WHERE name = 'push'",
    )
    .fetch_one(&pool)
    .await
    .expect("the columns");
    assert_eq!(push, 0, "the grade replaces the push flag");
}

#[tokio::test]
async fn the_risk_and_outlook_migration_keeps_the_rules_and_seeds_the_sources() {
    let pool = upgrade_pool().await;
    apply_before(&pool, "0030").await;
    for statement in [
        "INSERT INTO users (id, username, display_name, created_at)
         VALUES (1, 'u', 'U', '2026-01-01T00:00:00Z')",
        "INSERT INTO portfolios (id, owner_id, name, base_currency, created_at)
         VALUES (1, 1, 'Main', 'EUR', '2026-01-01T00:00:00Z')",
        "INSERT INTO alert_rules
            (id, portfolio_id, kind, threshold, enabled, grade, lower_grade, created_at,
             updated_at)
         VALUES (1, 1, 'news_impact', '4', 0, 'watch', 'info', '2026-01-01T00:00:00Z',
                 '2026-01-02T00:00:00Z')",
        "INSERT INTO alerts (id, rule_id, portfolio_id, value, threshold, fired_at, grade)
         VALUES (1, 1, 1, '5', '4', '2026-01-02T00:00:00Z', 'watch')",
    ] {
        sqlx::query(statement)
            .execute(&pool)
            .await
            .expect("a fixture row");
    }
    let migration = include_str!("../migrations/0030_risk_and_outlook_rules.sql");

    sqlx::raw_sql(migration)
        .execute(&pool)
        .await
        .expect("the risk and outlook migration");

    let kept: (String, i64, String, Option<String>) =
        sqlx::query_as("SELECT kind, enabled, grade, lower_grade FROM alert_rules WHERE id = 1")
            .fetch_one(&pool)
            .await
            .expect("the stored rule survived");
    assert_eq!(
        kept,
        (
            "news_impact".to_owned(),
            0,
            "watch".to_owned(),
            Some("info".to_owned())
        )
    );
    let alerts: i64 = sqlx::query_scalar("SELECT count(*) FROM alerts WHERE rule_id = 1")
        .fetch_one(&pool)
        .await
        .expect("the alert");
    assert_eq!(alerts, 1, "the alert survived the rebuild");

    let seeded: Vec<(String, Option<String>, String, Option<String>)> = sqlx::query_as(
        "SELECT kind, threshold, grade, lower_grade FROM alert_rules
         WHERE kind IN ('risk_level', 'outlook_fall') ORDER BY kind",
    )
    .fetch_all(&pool)
    .await
    .expect("the seeded sources");
    assert_eq!(
        seeded,
        vec![
            (
                "outlook_fall".to_owned(),
                Some("50".to_owned()),
                "watch".to_owned(),
                None
            ),
            (
                "risk_level".to_owned(),
                None,
                "watch".to_owned(),
                Some("info".to_owned())
            ),
        ]
    );

    // A risk-level rule always carries its amber grade.
    let ungraded = sqlx::query(
        "INSERT INTO alert_rules (portfolio_id, kind, grade, created_at, updated_at)
         VALUES (1, 'risk_level', 'watch', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await;
    assert!(ungraded.is_err(), "a risk rule without a lower grade");

    // A crash between the file's COMMIT and its migration record re-runs it.
    sqlx::raw_sql(migration)
        .execute(&pool)
        .await
        .expect("the migration is re-runnable");
    let sources: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM alert_rules WHERE kind IN ('risk_level', 'outlook_fall')",
    )
    .fetch_one(&pool)
    .await
    .expect("the sources after a second apply");
    assert_eq!(sources, 2);
}
