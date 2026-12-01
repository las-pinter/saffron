//! Nightly backups: a consistent copy, its retention, and the sealed secrets.

mod common;

use std::{path::Path, sync::Arc};

use common::{TestApp, portfolio_steps::portfolio};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use saffron_server::{
    backup,
    clock::Clock,
    secrets::{KEY_FILE, SecretBox, totp_purpose},
};
use tempfile::TempDir;

/// The test app over a database file in `data`, backing up into `data/backups`.
///
/// `VACUUM INTO` writes nothing from an in-memory connection, so these tests run a
/// database stored on disk, as the server does.
async fn app_with_data(data: &Path) -> TestApp {
    let mut app = TestApp::with_database(&data.join(saffron_db::DATABASE_FILE)).await;
    app.state = app
        .state
        .clone()
        .with_backup_dir(data.join(backup::BACKUP_DIR))
        .with_key_file(data.join(saffron_server::secrets::KEY_FILE));
    app
}

fn day(text: &str) -> Date {
    text.parse().expect("a date")
}

/// Every table's rows as text, so two databases can be compared as wholes.
async fn content(pool: &sqlx::SqlitePool) -> Vec<String> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master \
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '_sqlx%' \
         ORDER BY name",
    )
    .fetch_all(pool)
    .await
    .expect("tables");
    let mut dump = Vec::new();
    for table in tables {
        let columns: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT name FROM pragma_table_info('{table}') ORDER BY cid"
        )))
        .fetch_all(pool)
        .await
        .expect("columns");
        let expression = columns
            .iter()
            .map(|column| format!("quote(\"{column}\")"))
            .collect::<Vec<_>>()
            .join(" || '|' || ");
        let rows: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT group_concat(row_text, char(10)) \
             FROM (SELECT {expression} AS row_text FROM \"{table}\" ORDER BY 1)"
        )))
        .fetch_one(pool)
        .await
        .expect("rows");
        dump.push(format!("{table}: {rows:?}"));
    }
    dump
}

fn clock_at(text: &str) -> Clock {
    let stamp: Timestamp = text.parse().expect("timestamp");
    Clock::from_fn(move || stamp)
}

#[tokio::test]
async fn a_backup_restores_the_same_database() {
    let data = TempDir::new().expect("temporary directory");
    let app = app_with_data(data.path()).await;
    let cookie = app.setup_admin().await;
    portfolio(&app, &cookie, "Home").await;
    // A crash leaves partial files behind; the next run clears them.
    let backups = data.path().join(backup::BACKUP_DIR);
    std::fs::create_dir_all(&backups).expect("directory");
    std::fs::write(backups.join("saffron-2026-11-24.db.part"), b"half").expect("partial");
    std::fs::write(backups.join("saffron-2026-11-24.db.part-journal"), b"half").expect("journal");

    let path = backup::run(&app.state, day("2026-11-25"))
        .await
        .expect("backup")
        .expect("a backup path");
    let restored = saffron_db::open(&path).await.expect("open the copy");

    assert_eq!(content(&app.state.pool).await, content(&restored).await);
    let sound: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&restored)
        .await
        .expect("integrity check");
    assert_eq!(sound, "ok");
    // The snapshot takes its final name only when complete.
    let leftovers: Vec<String> = std::fs::read_dir(data.path().join(backup::BACKUP_DIR))
        .expect("list")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .to_string()
        })
        .filter(|name| name.contains(".part"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[tokio::test]
async fn the_documented_restore_procedure_works() {
    let data = TempDir::new().expect("temporary directory");
    let app = app_with_data(data.path()).await;
    let cookie = app.setup_admin().await;
    portfolio(&app, &cookie, "Home").await;
    let before = content(&app.state.pool).await;
    let snapshot = backup::run(&app.state, day("2026-11-25"))
        .await
        .expect("backup")
        .expect("a backup path");
    let database = data.path().join(saffron_db::DATABASE_FILE);

    // The README: stop, drop the sidecars, copy the snapshot over the database.
    app.state.pool.close().await;
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", database.display()));
    }
    std::fs::copy(&snapshot, &database).expect("restore");

    let restored = saffron_db::open(&database).await.expect("open the restore");
    assert_eq!(content(&restored).await, before);
}

#[tokio::test]
async fn the_same_day_is_backed_up_once() {
    let data = TempDir::new().expect("temporary directory");
    let app = app_with_data(data.path()).await;
    app.setup_admin().await;

    let first = backup::run(&app.state, day("2026-11-25"))
        .await
        .expect("backup");
    let again = backup::run(&app.state, day("2026-11-25"))
        .await
        .expect("backup");

    assert!(first.is_some());
    assert!(again.is_none(), "an existing copy is not replaced");
}

#[tokio::test]
async fn thirty_copies_are_kept() {
    let data = TempDir::new().expect("temporary directory");
    let backups = data.path().join(backup::BACKUP_DIR);
    std::fs::create_dir_all(&backups).expect("directory");
    for day_of_month in 1..=31 {
        let name = format!("saffron-2026-10-{day_of_month:02}.db");
        std::fs::write(backups.join(name), b"old").expect("old copy");
        let key = format!("secret-2026-10-{day_of_month:02}.key");
        std::fs::write(backups.join(key), [1_u8; 32]).expect("old key");
    }
    // A key with no database of its day is an orphan and goes too.
    std::fs::write(backups.join("secret-2026-12-01.key"), [1_u8; 32]).expect("orphan key");
    std::fs::write(data.path().join(KEY_FILE), [7_u8; 32]).expect("key file");
    let app = app_with_data(data.path()).await;
    app.setup_admin().await;

    backup::run(&app.state, day("2026-11-25"))
        .await
        .expect("backup");

    let names: Vec<String> = std::fs::read_dir(&backups)
        .expect("list")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .to_string()
        })
        .filter(|name| name.starts_with("saffron-"))
        .collect();
    assert_eq!(names.len(), backup::KEEP);
    assert!(!names.contains(&"saffron-2026-10-01.db".to_owned()));
    assert!(!names.contains(&"saffron-2026-10-02.db".to_owned()));
    let keys: Vec<String> = std::fs::read_dir(&backups)
        .expect("list")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .to_string()
        })
        .filter(|name| name.starts_with("secret-"))
        .collect();
    assert_eq!(keys.len(), backup::KEEP);
    assert!(keys.contains(&"secret-2026-10-03.key".to_owned()));
    assert!(!keys.contains(&"secret-2026-10-01.key".to_owned()));
    assert!(
        !keys.contains(&"secret-2026-12-01.key".to_owned()),
        "an orphan key goes"
    );
}

#[tokio::test]
async fn a_replaced_key_does_not_rewrite_an_older_days_copy() {
    let data = TempDir::new().expect("temporary directory");
    let key_path = data.path().join(KEY_FILE);
    std::fs::write(&key_path, [7_u8; 32]).expect("key file");
    let app = app_with_data(data.path()).await;
    app.setup_admin().await;
    backup::run(&app.state, day("2026-11-25"))
        .await
        .expect("backup");
    // The key is replaced (allowed while nobody uses two-factor sign-in).
    std::fs::write(&key_path, [9_u8; 32]).expect("new key");

    backup::run(&app.state, day("2026-11-26"))
        .await
        .expect("backup");
    // A retry of the older day must not touch its key.
    backup::run(&app.state, day("2026-11-25"))
        .await
        .expect("backup");

    let backups = data.path().join(backup::BACKUP_DIR);
    assert_eq!(
        std::fs::read(backups.join("secret-2026-11-25.key")).expect("the old key"),
        [7_u8; 32],
        "an older copy keeps the key that sealed it"
    );
    assert_eq!(
        std::fs::read(backups.join("secret-2026-11-26.key")).expect("the new key"),
        [9_u8; 32]
    );
}

#[tokio::test]
async fn a_sealed_secret_is_not_readable_in_the_copy() {
    let data = TempDir::new().expect("temporary directory");
    let key_path = data.path().join(KEY_FILE);
    let secrets = SecretBox::load_or_create(&key_path, None)
        .await
        .expect("key file");
    let mut app = app_with_data(data.path()).await;
    app.state.secrets = Arc::new(secrets);
    app.setup_admin().await;
    let user = saffron_db::users::by_username(&app.state.pool, "admin")
        .await
        .expect("lookup")
        .expect("the admin");
    let seed = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
    let sealed = app
        .state
        .secrets
        .seal(seed.as_bytes(), &totp_purpose(user.id))
        .expect("seal");
    saffron_db::users::set_totp_pending(&app.state.pool, user.id, Some(&sealed))
        .await
        .expect("store");

    let stored = saffron_db::users::a_sealed_secret(&app.state.pool)
        .await
        .expect("lookup")
        .expect("the stored secret");
    assert_eq!(stored.1, sealed);

    let path = backup::run(&app.state, day("2026-11-25"))
        .await
        .expect("backup")
        .expect("a backup path");
    let bytes = std::fs::read(&path).expect("read the copy");

    assert!(
        !bytes
            .windows(seed.len())
            .any(|window| window == seed.as_bytes()),
        "the seed text must not appear in the database file"
    );

    // Restoring the copy with its key opens the secret it holds.
    let restored = saffron_db::open(&path).await.expect("open the copy");
    let (restored_user, stored) = saffron_db::users::a_sealed_secret(&restored)
        .await
        .expect("lookup")
        .expect("the stored secret");
    let purpose = totp_purpose(restored_user);
    let restored_secrets = SecretBox::load_or_create(
        &data
            .path()
            .join(backup::BACKUP_DIR)
            .join("secret-2026-11-25.key"),
        Some((&stored, &purpose)),
    )
    .await
    .expect("the copied key opens the stored secret");
    assert_eq!(
        restored_secrets.open(&stored, &purpose).expect("open"),
        seed.as_bytes()
    );
}

#[tokio::test]
async fn a_backup_directory_holding_the_key_keeps_it() {
    let data = TempDir::new().expect("temporary directory");
    let key_path = data.path().join(KEY_FILE);
    std::fs::write(&key_path, [7_u8; 32]).expect("key file");
    let mut app = TestApp::with_database(&data.path().join(saffron_db::DATABASE_FILE)).await;
    app.state = app
        .state
        .clone()
        .with_backup_dir(data.path().to_path_buf())
        .with_key_file(key_path.clone());
    app.setup_admin().await;

    assert!(
        backup::run(&app.state, day("2026-11-25"))
            .await
            .expect("backup")
            .is_some()
    );

    assert_eq!(
        std::fs::read(&key_path).expect("the key survives"),
        [7_u8; 32]
    );
    // The day's key copy is still written beside it.
    assert_eq!(
        std::fs::read(data.path().join("secret-2026-11-25.key")).expect("the day's key"),
        [7_u8; 32]
    );
}

#[tokio::test]
async fn the_backup_waits_for_the_local_hour() {
    let data = TempDir::new().expect("temporary directory");
    let mut app = app_with_data(data.path()).await;
    app.setup_admin().await;

    // 02:59 in Helsinki.
    app.state.clock = clock_at("2026-11-25T00:59:00Z");
    assert!(backup::tick(&app.state).await.expect("tick").is_none());

    // 03:00.
    app.state.clock = clock_at("2026-11-25T01:00:00Z");
    let path = backup::tick(&app.state)
        .await
        .expect("tick")
        .expect("a backup");
    assert_eq!(
        path.file_name()
            .expect("name")
            .to_string_lossy()
            .to_string(),
        "saffron-2026-11-25.db"
    );
}

#[tokio::test]
async fn the_backup_follows_the_installation_time_zone() {
    let data = TempDir::new().expect("temporary directory");
    let mut app = app_with_data(data.path()).await;
    app.setup_admin().await;
    app.state.timezone = TimeZone::get("Pacific/Kiritimati").expect("time zone");
    // 03:00 on the 26th at UTC+14.
    app.state.clock = clock_at("2026-11-25T13:00:00Z");

    let path = backup::tick(&app.state)
        .await
        .expect("tick")
        .expect("a backup");

    assert_eq!(
        path.file_name()
            .expect("name")
            .to_string_lossy()
            .to_string(),
        "saffron-2026-11-26.db"
    );
}

#[tokio::test]
async fn a_missing_key_copy_is_written_on_the_next_run() {
    let data = TempDir::new().expect("temporary directory");
    std::fs::write(data.path().join(KEY_FILE), [7_u8; 32]).expect("key file");
    let app = app_with_data(data.path()).await;
    app.setup_admin().await;
    backup::run(&app.state, day("2026-11-25"))
        .await
        .expect("backup");
    // A crash between the snapshot and its key copy leaves the day half done.
    std::fs::remove_file(
        data.path()
            .join(backup::BACKUP_DIR)
            .join("secret-2026-11-25.key"),
    )
    .expect("remove the key copy");

    backup::run(&app.state, day("2026-11-25"))
        .await
        .expect("backup");

    assert_eq!(
        std::fs::read(
            data.path()
                .join(backup::BACKUP_DIR)
                .join("secret-2026-11-25.key")
        )
        .expect("the key copy is back"),
        [7_u8; 32]
    );
}

#[tokio::test]
async fn the_secret_key_is_copied_beside_the_backups() {
    let data = TempDir::new().expect("temporary directory");
    std::fs::write(
        data.path().join(saffron_server::secrets::KEY_FILE),
        [7_u8; 32],
    )
    .expect("key file");
    let app = app_with_data(data.path()).await;
    app.setup_admin().await;

    backup::run(&app.state, day("2026-11-25"))
        .await
        .expect("backup");
    backup::run(&app.state, day("2026-11-26"))
        .await
        .expect("backup");

    let backups_dir = data.path().join(backup::BACKUP_DIR);
    let key = backups_dir.join("secret-2026-11-25.key");
    assert_eq!(std::fs::read(&key).expect("key copy"), [7_u8; 32]);

    // An older copy keeps the key that sealed it.
    assert_eq!(
        std::fs::read(backups_dir.join("secret-2026-11-25.key")).expect("first key"),
        [7_u8; 32]
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &std::path::Path| {
            std::fs::metadata(path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777
        };
        assert_eq!(mode(&key), 0o600);
        assert_eq!(mode(&backups_dir), 0o700);
        assert_eq!(mode(&backups_dir.join("saffron-2026-11-25.db")), 0o600);
    }
}
