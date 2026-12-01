//! Nightly database backups: one consistent copy per day, thirty kept.
//!
//! The copy is SQLite's own `VACUUM INTO`, which writes a compact snapshot that is
//! consistent even while the server keeps running. The secret key cannot be
//! rebuilt, so the same directory receives a copy of it under the day's name;
//! restoring means copying the two files back into the data directory.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use jiff::civil::Date;

use crate::{
    error::{ApiError, ApiResult},
    state::AppState,
};

/// Directory of the backups inside the data directory.
pub const BACKUP_DIR: &str = "backups";
/// How many daily copies are kept.
pub const KEEP: usize = 30;
/// The local hour the day's backup waits for.
pub const HOUR: i8 = 3;
/// How often the loop checks whether the day's backup is due.
pub const TICK: Duration = Duration::from_secs(60);

const PREFIX: &str = "saffron-";
const SUFFIX: &str = ".db";
const KEY_PREFIX: &str = "secret-";
const KEY_SUFFIX: &str = ".key";
const PART: &str = ".part";

/// Backs up once the local day has reached [`HOUR`], unless today's copy exists.
pub async fn tick(state: &AppState) -> ApiResult<Option<PathBuf>> {
    if state.backup_dir.is_none() {
        return Ok(None);
    }
    let local = state.clock.now().to_zoned_datetime(state.timezone.clone());
    if local.hour() < HOUR {
        return Ok(None);
    }
    run(state, local.date()).await
}

/// Writes the backup of `day` unless it already exists, then prunes old copies.
pub async fn run(state: &AppState, day: Date) -> ApiResult<Option<PathBuf>> {
    let Some(directory) = state.backup_dir.as_ref() else {
        return Ok(None);
    };
    tokio::fs::create_dir_all(directory)
        .await
        .map_err(|error| {
            ApiError::internal(format!("cannot create the backup directory: {error}"))
        })?;
    restrict(directory, 0o700).await?;
    let target = directory.join(format!("{PREFIX}{day}{SUFFIX}"));
    if tokio::fs::try_exists(&target).await.unwrap_or(false) {
        // The day is done, but its key copy may be missing (the key was not
        // configured then, or the copy was deleted): finish it and prune.
        copy_key(state, directory, day).await?;
        prune(directory).await?;
        return Ok(None);
    }
    // A snapshot interrupted by a crash leaves a partial file and its journal
    // behind; neither is a copy, and both would block a new attempt.
    clear_partials(directory).await;
    // The snapshot lands under a temporary name and takes its final name only
    // when complete, so an existing name always means a copy that can be restored.
    let partial = directory.join(format!("{PREFIX}{day}{SUFFIX}{PART}"));
    // The container runs read-only with no temporary directory, and `VACUUM`
    // rebuilds every index through a sorter that would spill to a file; keep it
    // in memory on this one connection, where the pragma applies.
    let mut connection = state
        .pool
        .acquire()
        .await
        .map_err(|error| ApiError::internal(format!("cannot reach the database: {error}")))?;
    let previous: i64 = sqlx::query_scalar("PRAGMA temp_store")
        .fetch_one(&mut *connection)
        .await?;
    sqlx::query("PRAGMA temp_store = MEMORY")
        .execute(&mut *connection)
        .await?;
    sqlx::query("VACUUM INTO ?")
        .bind(partial.to_string_lossy().to_string())
        .execute(&mut *connection)
        .await?;
    // The connection goes back to the pool; put its setting back as it was.
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "PRAGMA temp_store = {previous}"
    )))
    .execute(&mut *connection)
    .await?;
    drop(connection);
    restrict(&partial, 0o600).await?;
    // The key is written before the snapshot takes its name, so an existing
    // database copy implies its key copy, or that the key is not configured.
    copy_key(state, directory, day).await?;
    if let Err(error) = tokio::fs::rename(&partial, &target).await {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(ApiError::internal(format!(
            "cannot finish the backup: {error}"
        )));
    }
    prune(directory).await?;
    Ok(Some(target))
}

/// Starts the nightly backup loop until the process ends.
pub fn spawn(state: AppState) {
    if state.backup_dir.is_none() {
        tracing::warn!("backups are off: no backup directory is configured");
        return;
    }
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            match tick(&state).await {
                Ok(Some(path)) => tracing::info!(path = %path.display(), "database backed up"),
                Ok(None) => {}
                Err(error) => tracing::warn!(%error, "database backup failed"),
            }
        }
    });
}

/// Copies the key under the day's name, so a copy can pair with its database even
/// after the key is replaced; without the key, sealed secrets cannot open.
async fn copy_key(state: &AppState, directory: &Path, day: Date) -> ApiResult<()> {
    let Some(key) = state.key_file.as_ref() else {
        return Ok(());
    };
    if !tokio::fs::try_exists(key).await.unwrap_or(false) {
        tracing::warn!(path = %key.display(), "the secret key is missing; the backup has no key copy");
        return Ok(());
    }
    let target = directory.join(format!("{KEY_PREFIX}{day}{KEY_SUFFIX}"));
    // A day's key is written once, with the key that sealed that day's copy; a
    // later key must never overwrite it.
    if tokio::fs::try_exists(&target).await.unwrap_or(false) {
        return Ok(());
    }
    // Copying a file onto itself truncates it; the day's name makes that unlikely,
    // and a path that lands on the key itself is left alone.
    if same_file(&target, key).await {
        return Ok(());
    }
    let partial = directory.join(format!("{KEY_PREFIX}{day}{KEY_SUFFIX}{PART}"));
    let _ = tokio::fs::remove_file(&partial).await;
    tokio::fs::copy(key, &partial)
        .await
        .map_err(|error| ApiError::internal(format!("cannot copy the secret key: {error}")))?;
    restrict(&partial, 0o600).await?;
    if let Err(error) = tokio::fs::rename(&partial, &target).await {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(ApiError::internal(format!(
            "cannot finish the key copy: {error}"
        )));
    }
    Ok(())
}

/// Whether two paths name the same file. The day's key name never equals the key
/// itself, so only the paths and their resolved forms are compared; a shared
/// directory does not make two files the same.
async fn same_file(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    match (
        tokio::fs::canonicalize(left).await,
        tokio::fs::canonicalize(right).await,
    ) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

/// Gives `path` mode `mode` on Unix; elsewhere it does nothing.
async fn restrict(path: &Path, mode: u32) -> ApiResult<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        tokio::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .await
            .map_err(|error| {
                ApiError::internal(format!("cannot protect {}: {error}", path.display()))
            })?;
    }
    #[cfg(not(unix))]
    let _ = (path, mode);
    Ok(())
}

/// Removes unfinished snapshots and key copies; they are never restorable.
async fn clear_partials(directory: &Path) {
    let Ok(mut entries) = tokio::fs::read_dir(directory).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().to_string();
        let ours = name.starts_with(PREFIX) || name.starts_with(KEY_PREFIX);
        if ours
            && name.contains(PART)
            && let Err(error) = tokio::fs::remove_file(entry.path()).await
        {
            tracing::warn!(name = %name, %error, "cannot clear a partial backup");
        }
    }
}

/// Removes the copies older than the newest [`KEEP`], keeping each database with
/// the key of its day.
async fn prune(directory: &Path) -> ApiResult<()> {
    let mut databases: Vec<Date> = Vec::new();
    let mut keys: Vec<Date> = Vec::new();
    let mut entries = tokio::fs::read_dir(directory).await.map_err(|error| {
        ApiError::internal(format!("cannot read the backup directory: {error}"))
    })?;
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|error| ApiError::internal(format!("cannot read the backup directory: {error}")))?
    {
        let name = entry.file_name().to_string_lossy().to_string();
        if let Some(day) = day_of(&name, PREFIX, SUFFIX) {
            databases.push(day);
        } else if let Some(day) = day_of(&name, KEY_PREFIX, KEY_SUFFIX) {
            keys.push(day);
        }
    }
    databases.sort_unstable();
    let kept: std::collections::BTreeSet<Date> =
        databases.iter().rev().take(KEEP).copied().collect();
    for day in databases.iter().filter(|day| !kept.contains(day)) {
        remove(directory.join(format!("{PREFIX}{day}{SUFFIX}"))).await;
    }
    // A key whose day is not kept is an orphan: its copy would never restore.
    for day in &keys {
        if !kept.contains(day) {
            remove(directory.join(format!("{KEY_PREFIX}{day}{KEY_SUFFIX}"))).await;
        }
    }
    Ok(())
}

/// The day inside a `prefix<date>suffix` file name.
fn day_of(name: &str, prefix: &str, suffix: &str) -> Option<Date> {
    name.strip_prefix(prefix)?
        .strip_suffix(suffix)?
        .parse::<Date>()
        .ok()
}

async fn remove(path: PathBuf) {
    if let Err(error) = tokio::fs::remove_file(&path).await {
        tracing::warn!(path = %path.display(), %error, "cannot prune a backup");
    }
}
