//! Keys and values that belong to one user, such as the AI privacy mode.

use sqlx::SqlitePool;

/// The value stored for `user_id` under `key`.
pub async fn get(
    pool: &SqlitePool,
    user_id: i64,
    key: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT value FROM user_settings WHERE user_id = ? AND key = ?")
        .bind(user_id)
        .bind(key)
        .fetch_optional(pool)
        .await
}

/// Stores `value` for `user_id` under `key`.
pub async fn set(
    pool: &SqlitePool,
    user_id: i64,
    key: &str,
    value: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO user_settings (user_id, key, value) VALUES (?, ?, ?)
         ON CONFLICT (user_id, key) DO UPDATE SET value = excluded.value",
    )
    .bind(user_id)
    .bind(key)
    .bind(value)
    .execute(pool)
    .await?;
    Ok(())
}

/// Removes `user_id`'s value under `key`.
pub async fn remove(pool: &SqlitePool, user_id: i64, key: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM user_settings WHERE user_id = ? AND key = ?")
        .bind(user_id)
        .bind(key)
        .execute(pool)
        .await?;
    Ok(())
}
