//! The read endpoint: the newest news of a portfolio's held instruments.

use axum::{Json, extract::State, routing::get};
use saffron_db::news::{self, Item};
use serde::{Deserialize, Serialize};

use crate::{
    error::ApiResult, portfolios::guard::PortfolioAccess, request::QueryParam, state::AppState,
};

use super::{DEFAULT_LIMIT, MAX_LIMIT, portfolio_instruments};

/// Serves one GET for the read endpoint.
#[derive(Debug, Deserialize)]
pub struct NewsQuery {
    #[serde(default)]
    limit: Option<i64>,
}

/// `GET /api/portfolios/{portfolio_id}/news`: the newest news of held instruments.
pub async fn list(
    State(state): State<AppState>,
    access: PortfolioAccess,
    QueryParam(query): QueryParam<NewsQuery>,
) -> ApiResult<Json<Vec<NewsView>>> {
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let held = portfolio_instruments(&state, access.0.portfolio.id).await?;
    let items = news::for_instruments(&state.pool, &held, limit).await?;
    Ok(Json(items.into_iter().map(NewsView::from).collect()))
}

/// The routes about news, nested at `/portfolios/{portfolio_id}`.
pub fn routes() -> axum::Router<AppState> {
    axum::Router::new().route("/news", get(list))
}

/// One news item as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsView {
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
    /// A short description.
    pub summary: Option<String>,
    /// The source's category.
    pub category: Option<String>,
    /// Who published it.
    pub publisher: Option<String>,
    /// When it was published.
    pub published_at: String,
    /// The instruments it names.
    pub instruments: Vec<InstrumentLink>,
}

/// One instrument an item names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentLink {
    /// Its row id.
    pub id: i64,
    /// Its name.
    pub name: String,
}

impl From<(Item, Vec<(i64, String)>)> for NewsView {
    fn from((item, linked): (Item, Vec<(i64, String)>)) -> Self {
        Self {
            id: item.id,
            source: item.source,
            source_id: item.source_id,
            url: item.url,
            title: item.title,
            summary: item.summary,
            category: item.category,
            publisher: item.publisher,
            published_at: item.published_at,
            instruments: linked
                .into_iter()
                .map(|(id, name)| InstrumentLink { id, name })
                .collect(),
        }
    }
}
