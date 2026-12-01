//! News items and the instruments they name.
//!
//! A story is stored once per normalized title and published day, whichever
//! source found it; each fetch only adds the instrument links it mapped.

use sqlx::{QueryBuilder, SqlitePool};

/// One item as a fetcher found it, before the dedupe key is built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewItem {
    /// The feed: `nasdaq` or `google`.
    pub source: String,
    /// The source's own id, when it has one.
    pub source_id: Option<String>,
    /// The link a reader opens.
    pub url: String,
    /// The headline as the source wrote it.
    pub title: String,
    /// A short description, when the feed carries one.
    pub summary: Option<String>,
    /// The source's category, when it has one.
    pub category: Option<String>,
    /// Who published it, when the feed names them.
    pub publisher: Option<String>,
    /// When the source published it, as RFC 3339 in UTC.
    pub published_at: String,
    /// The publication day in the installation's time zone, `YYYY-MM-DD`.
    pub published_day: String,
}

/// A stored news item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Its row id.
    pub id: i64,
    /// The feed it came from.
    pub source: String,
    /// The source's own id.
    pub source_id: Option<String>,
    /// The link a reader opens.
    pub url: String,
    /// The headline.
    pub title: String,
    /// The short description.
    pub summary: Option<String>,
    /// The source's category.
    pub category: Option<String>,
    /// Who published it.
    pub publisher: Option<String>,
    /// When the source published it.
    pub published_at: String,
}

/// The dedupe key of a headline: lowercase letters and digits, single spaces.
#[must_use]
pub fn title_key(title: &str) -> String {
    let mut key = String::with_capacity(title.len());
    let mut space = true;
    for character in title.chars().flat_map(char::to_lowercase) {
        if character.is_alphanumeric() {
            key.push(character);
            space = false;
        } else if !space {
            key.push(' ');
            space = true;
        }
    }
    key.trim_end().to_owned()
}

/// Stores `item` unless a story with the same title key and day exists.
///
/// Returns the item's id and whether this call stored it.
pub async fn store(
    pool: &SqlitePool,
    item: &NewItem,
    first_seen_at: &str,
) -> Result<(i64, bool), sqlx::Error> {
    let key = title_key(&item.title);
    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO news
            (source, source_id, url, title, title_key, summary, category, publisher,
             published_at, published_day, first_seen_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (title_key, published_day) DO NOTHING
         RETURNING id",
    )
    .bind(&item.source)
    .bind(item.source_id.as_deref())
    .bind(&item.url)
    .bind(&item.title)
    .bind(&key)
    .bind(item.summary.as_deref())
    .bind(item.category.as_deref())
    .bind(item.publisher.as_deref())
    .bind(&item.published_at)
    .bind(&item.published_day)
    .bind(first_seen_at)
    .fetch_optional(pool)
    .await?;
    if let Some(id) = id {
        return Ok((id, true));
    }
    let id = sqlx::query_scalar("SELECT id FROM news WHERE title_key = ? AND published_day = ?")
        .bind(&key)
        .bind(&item.published_day)
        .fetch_one(pool)
        .await?;
    Ok((id, false))
}

/// Links a stored item to `instrument_id`; linking twice changes nothing.
pub async fn link(pool: &SqlitePool, news_id: i64, instrument_id: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO news_instruments (news_id, instrument_id) VALUES (?, ?)
         ON CONFLICT (news_id, instrument_id) DO NOTHING",
    )
    .bind(news_id)
    .bind(instrument_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// One news row with the name of an instrument it names.
type ItemRow = (
    i64,
    String,
    Option<String>,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    i64,
    String,
);

/// The newest items naming one of `instrument_ids`, each with its instruments.
///
/// An item naming several of the instruments appears once, with every name.
pub async fn for_instruments(
    pool: &SqlitePool,
    instrument_ids: &[i64],
    limit: i64,
) -> Result<Vec<(Item, Vec<(i64, String)>)>, sqlx::Error> {
    if instrument_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut query = QueryBuilder::new(
        "WITH picked AS (
            SELECT n.id, n.published_at
            FROM news n
            JOIN news_instruments ni ON ni.news_id = n.id
            WHERE ni.instrument_id IN (",
    );
    let mut separated = query.separated(", ");
    for id in instrument_ids {
        separated.push_bind(*id);
    }
    separated.push_unseparated(
        ")
            GROUP BY n.id
            ORDER BY n.published_at DESC, n.id DESC
            LIMIT ",
    );
    query.push_bind(limit);
    // The outer join repeats the id filter: a story can name an instrument this
    // reader does not hold, and the read stays scoped to the asked-for ones.
    query.push(
        ")
         SELECT n.id, n.source, n.source_id, n.url, n.title, n.summary, n.category,
                n.publisher, n.published_at, i.id, i.name
         FROM picked p
         JOIN news n ON n.id = p.id
         JOIN news_instruments ni ON ni.news_id = n.id
         JOIN instruments i ON i.id = ni.instrument_id
         WHERE ni.instrument_id IN (",
    );
    let mut linked = query.separated(", ");
    for id in instrument_ids {
        linked.push_bind(*id);
    }
    linked.push_unseparated(") ORDER BY n.published_at DESC, n.id DESC, i.name");
    let rows: Vec<ItemRow> = query.build_query_as::<ItemRow>().fetch_all(pool).await?;
    Ok(collect_items(rows))
}

/// Groups joined rows into items, each with the instruments it names.
fn collect_items(rows: Vec<ItemRow>) -> Vec<(Item, Vec<(i64, String)>)> {
    let mut items: Vec<(Item, Vec<(i64, String)>)> = Vec::new();
    for (
        id,
        source,
        source_id,
        url,
        title,
        summary,
        category,
        publisher,
        published_at,
        link_id,
        name,
    ) in rows
    {
        match items.last_mut() {
            Some((item, linked)) if item.id == id => linked.push((link_id, name)),
            _ => items.push((
                Item {
                    id,
                    source,
                    source_id,
                    url,
                    title,
                    summary,
                    category,
                    publisher,
                    published_at,
                },
                vec![(link_id, name)],
            )),
        }
    }
    items
}

/// The newest items naming one of `instrument_ids` that `portfolio_id` has no
/// reading for yet, each with its instruments.
///
/// An item whose answer failed is asked again only after `retry_before`, and at
/// most [`crate::news_analysis::MAX_ATTEMPTS`] times, so a broken answer cannot
/// be charged on every run or starve the items behind it.
pub async fn unanalyzed(
    pool: &SqlitePool,
    portfolio_id: i64,
    instrument_ids: &[i64],
    limit: i64,
    retry_before: &str,
) -> Result<Vec<(Item, Vec<(i64, String)>)>, sqlx::Error> {
    if instrument_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut query = QueryBuilder::new(
        "WITH picked AS (
            SELECT n.id, n.published_at
            FROM news n
            JOIN news_instruments ni ON ni.news_id = n.id
            LEFT JOIN news_analysis a
                ON a.news_id = n.id AND a.portfolio_id = ",
    );
    query.push_bind(portfolio_id);
    query.push(
        "
            LEFT JOIN news_analysis_attempts t
                ON t.news_id = n.id AND t.portfolio_id = ",
    );
    query.push_bind(portfolio_id);
    query.push(
        "
            WHERE ni.instrument_id IN (",
    );
    let mut separated = query.separated(", ");
    for id in instrument_ids {
        separated.push_bind(*id);
    }
    separated.push_unseparated(
        ") AND a.id IS NULL
              AND (t.attempts IS NULL
                   OR (t.attempts < ",
    );
    query.push_bind(crate::news_analysis::MAX_ATTEMPTS);
    query.push(" AND t.last_at <= ");
    query.push_bind(retry_before);
    query.push(
        "))
            GROUP BY n.id
            ORDER BY n.published_at DESC, n.id DESC
            LIMIT ",
    );
    query.push_bind(limit);
    query.push(
        ")
         SELECT n.id, n.source, n.source_id, n.url, n.title, n.summary, n.category,
                n.publisher, n.published_at, i.id, i.name
         FROM picked p
         JOIN news n ON n.id = p.id
         JOIN news_instruments ni ON ni.news_id = n.id
         JOIN instruments i ON i.id = ni.instrument_id
         WHERE ni.instrument_id IN (",
    );
    let mut linked = query.separated(", ");
    for id in instrument_ids {
        linked.push_bind(*id);
    }
    linked.push_unseparated(") ORDER BY n.published_at DESC, n.id DESC, i.name");
    let rows: Vec<ItemRow> = query.build_query_as::<ItemRow>().fetch_all(pool).await?;
    Ok(collect_items(rows))
}

/// Deletes news published before `before`; returns how many rows went.
pub async fn prune(pool: &SqlitePool, before: &str) -> Result<u64, sqlx::Error> {
    let gone = sqlx::query("DELETE FROM news WHERE published_at < ?")
        .bind(before)
        .execute(pool)
        .await?
        .rows_affected();
    Ok(gone)
}
