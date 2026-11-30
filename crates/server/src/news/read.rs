//! The read endpoint: the newest news of a portfolio's held instruments.

use std::collections::BTreeMap;

use axum::{Json, extract::State, routing::get};
use saffron_db::{
    news::{self, Item},
    news_analysis,
};
use serde::{Deserialize, Serialize};

use crate::{
    error::ApiResult, portfolios::guard::PortfolioAccess, request::QueryParam, state::AppState,
};

use super::{DEFAULT_LIMIT, MAX_LIMIT, impact, portfolio_instruments};

/// Serves one GET for the read endpoint.
#[derive(Debug, Deserialize)]
pub struct NewsQuery {
    #[serde(default)]
    limit: Option<i64>,
    /// Only the items that name this instrument.
    #[serde(default)]
    instrument_id: Option<i64>,
}

/// `GET /api/portfolios/{portfolio_id}/news`: the newest news of held instruments.
pub async fn list(
    State(state): State<AppState>,
    access: PortfolioAccess,
    QueryParam(query): QueryParam<NewsQuery>,
) -> ApiResult<Json<Vec<NewsView>>> {
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    Ok(Json(
        for_portfolio(&state, access.0.portfolio.id, limit, query.instrument_id).await?,
    ))
}

/// The newest news of `portfolio_id`'s held instruments, for the endpoint and
/// the grounding tools, each item with its reading when one exists.
pub(crate) async fn for_portfolio(
    state: &AppState,
    portfolio_id: i64,
    limit: i64,
    instrument: Option<i64>,
) -> ApiResult<Vec<NewsView>> {
    let mut held = portfolio_instruments(state, portfolio_id).await?;
    if let Some(id) = instrument {
        held.retain(|held_id| *held_id == id);
        if held.is_empty() {
            return Ok(Vec::new());
        }
    }
    let items = news::for_instruments(&state.pool, &held, limit).await?;
    let ids: Vec<i64> = items.iter().map(|(item, _)| item.id).collect();
    let mut readings: BTreeMap<i64, AnalysisView> =
        news_analysis::analyses(&state.pool, portfolio_id, &ids)
            .await?
            .into_iter()
            .map(|analysis| (analysis.news_id, AnalysisView::from(analysis)))
            .collect();
    Ok(items
        .into_iter()
        .map(|(item, linked)| {
            let analysis = readings.remove(&item.id);
            NewsView::of(item, linked, analysis)
        })
        .collect())
}

/// The routes about news, nested at `/portfolios/{portfolio_id}`.
pub fn routes() -> axum::Router<AppState> {
    axum::Router::new()
        .route("/news", get(list))
        .merge(impact::routes())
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
    /// The model's reading for this portfolio, when one has been made.
    pub analysis: Option<AnalysisView>,
}

/// The model's reading of one item for the portfolio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalysisView {
    /// One or two sentences on what it means for the position.
    pub summary: String,
    /// `negative`, `neutral`, or `positive`.
    pub sentiment: String,
    /// How much it changes the outlook, 1 to 5.
    pub impact: i64,
    /// `low`, `medium`, or `high`.
    pub confidence: String,
    /// The model that read it.
    pub model: String,
    /// When it was stored.
    pub created_at: String,
}

impl From<news_analysis::Analysis> for AnalysisView {
    fn from(analysis: news_analysis::Analysis) -> Self {
        Self {
            summary: analysis.summary,
            sentiment: analysis.sentiment.as_str().to_owned(),
            impact: analysis.impact,
            confidence: analysis.confidence.as_str().to_owned(),
            model: analysis.model,
            created_at: analysis.created_at,
        }
    }
}

/// One instrument an item names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentLink {
    /// Its row id.
    pub id: i64,
    /// Its name.
    pub name: String,
}

impl NewsView {
    /// The item with its instruments and its reading.
    fn of(item: Item, linked: Vec<(i64, String)>, analysis: Option<AnalysisView>) -> Self {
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
            analysis,
        }
    }
}
