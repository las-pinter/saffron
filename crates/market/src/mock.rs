//! A local stand-in for the market providers that serves recorded responses,
//! for tests.
//!
//! The Yahoo, FT, and ECB fixtures were recorded from the live endpoints on
//! 2026-11-26 and the OP ones on 2026-12-06, trimmed to the fields Saffron
//! reads. Like Yahoo, it answers 429 to a request without a browser-like
//! `User-Agent`.

use std::{
    net::SocketAddr,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    extract::{Path, Query, RawQuery, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use tokio::{net::TcpListener, task::JoinHandle};

use crate::{MarketError, Providers, ft::Ft, op::Op, yahoo::Yahoo};

const SEARCHES: &[(&str, &str)] = &[
    (
        "fi4000315700",
        include_str!("../fixtures/yahoo/search_FI4000315700.json"),
    ),
    (
        "ie00b4l5y983",
        include_str!("../fixtures/yahoo/search_IE00B4L5Y983.json"),
    ),
    ("nokia", include_str!("../fixtures/yahoo/search_nokia.json")),
    (
        "omxh25",
        include_str!("../fixtures/yahoo/search_omxh25.json"),
    ),
];

const CHARTS: &[(&str, &str)] = &[
    (
        "0P0001DHRJ.F",
        include_str!("../fixtures/yahoo/chart_0P0001DHRJ.F.json"),
    ),
    (
        "IWDA.L",
        include_str!("../fixtures/yahoo/chart_IWDA.L.json"),
    ),
    ("VOD.L", include_str!("../fixtures/yahoo/chart_VOD.L.json")),
    (
        "^OMXH25",
        include_str!("../fixtures/yahoo/chart_OMXH25.json"),
    ),
    // Built by hand: the volatility index the market signal reads.
    ("^VIX", include_str!("../fixtures/yahoo/chart_VIX.json")),
    // Built by hand: a fund whose provider price is a year old.
    (
        "STALE.F",
        include_str!("../fixtures/yahoo/chart_STALE.F.json"),
    ),
    (
        "NOKIA.HE",
        include_str!("../fixtures/yahoo/chart_NOKIA.HE.json"),
    ),
];

const FT_SEARCHES: &[(&str, &str)] = &[
    (
        "FI4000315700",
        include_str!("../fixtures/ft/search_FI4000315700.json"),
    ),
    (
        "IE00B4L5Y983",
        include_str!("../fixtures/ft/search_IE00B4L5Y983_etf.json"),
    ),
];
/// The funds holdings pages, by the symbol each is served for.
const FT_FUND_HOLDINGS: &[(&str, &str)] = &[
    (
        "FI4000315700:EUR",
        include_str!("../fixtures/ft/holdings_fund.html"),
    ),
    // The first security FT's fuzzy search answers for an unknown ISIN. Its
    // holdings page is real, and only the summary page's ISIN says it is not
    // the fund that was asked for.
    ("ASY:LSE", include_str!("../fixtures/ft/holdings_fund.html")),
];
/// The ETF holdings pages. FT serves each kind under its own path, so a symbol
/// asked for at the wrong one finds nothing.
const FT_ETF_HOLDINGS: &[(&str, &str)] = &[(
    "IWDA:LSE:USD",
    include_str!("../fixtures/ft/holdings_etf.html"),
)];
/// The fund and ETF summary pages, by the symbol each is served for, with the
/// ISIN it carries.
const FT_FUND_SUMMARIES: &[(&str, &str)] = &[("FI4000315700:EUR", "FI4000315700")];
const FT_ETF_SUMMARIES: &[(&str, &str)] = &[("IWDA:LSE:USD", "IE00B4L5Y983")];
/// FT sometimes lists one ISIN in several currencies; this answer puts USD first.
const FT_SEARCH_TWO_CURRENCIES: &str =
    include_str!("../fixtures/ft/search_FI4000315700_two_currencies.json");
const ECB_DAILY: &str = include_str!("../fixtures/ecb/daily.xml");
const ECB_HISTORY_CSV: &str = include_str!("../fixtures/ecb/hist_slice.csv");
const FT_SEARCH_FUZZY: &str = include_str!("../fixtures/ft/search_none.json");
const FT_HISTORIES: &[(&str, &str)] = &[
    (
        "118011809",
        include_str!("../fixtures/ft/history_118011809.json"),
    ),
    // The USD share class of the same fund, used by the currency-guard test.
    ("999999", include_str!("../fixtures/ft/history_999999.json")),
];
const FT_HISTORY_EMPTY: &str = include_str!("../fixtures/ft/history_empty.json");
/// What FT answers for a symbol its holdings page does not cover.
const FT_HOLDINGS_EMPTY: &str = "<!doctype html><html><body>No holdings.</body></html>";

const CHART_NOT_FOUND: &str = include_str!("../fixtures/yahoo/chart_not_found.json");
/// A symbol whose chart answers any requested window with daily closes, for
/// tests of the history backfill.
const DEEP: &str = "DEEP.HE";
/// The deep stand-in's first day, 1985-01-01.
const DEEP_FIRST: i64 = 473_385_600;
/// The deep stand-in's last day, 2030-01-01.
const DEEP_LAST: i64 = 1_893_456_000;
const NO_RESULTS: &str = r#"{"count":0,"quotes":[],"news":[]}"#;
/// OP's public fund list, recorded on 2026-12-06, cut to the fields Saffron
/// reads.
const OP_FUNDS: &str = include_str!("../fixtures/op/fundlist.json");

/// A running stand-in. It stops when dropped.
#[derive(Debug)]
pub struct MockMarket {
    addr: SocketAddr,
    shared: Arc<Shared>,
    task: JoinHandle<()>,
}

#[derive(Debug, Default)]
struct Shared {
    requests: AtomicUsize,
    spark_requests: AtomicUsize,
    holdings_requests: AtomicUsize,
    ft_searches: AtomicUsize,
    forced_status: AtomicU16,
    forced_yahoo_status: AtomicU16,
    two_currency_ft: AtomicBool,
    challenge_page: AtomicBool,
    /// The chart windows asked for the deep-history symbol.
    deep_windows: Mutex<Vec<(i64, i64)>>,
}

impl MockMarket {
    /// Starts a stand-in on a free local port.
    ///
    /// # Panics
    ///
    /// When no local port can be bound.
    pub async fn start() -> Self {
        let shared = Arc::new(Shared::default());
        let app = Router::new()
            .route("/v1/finance/search", get(search))
            .route("/v8/finance/chart/{symbol}", get(chart))
            .route("/v8/finance/spark", get(spark))
            .route("/data/searchapi/searchsecurities", get(ft_search))
            .route("/data/equities/ajax/get-historical-prices", get(ft_history))
            .route("/data/funds/tearsheet/holdings", get(ft_fund_holdings))
            .route("/data/etfs/tearsheet/holdings", get(ft_etf_holdings))
            .route("/data/funds/tearsheet/summary", get(ft_fund_summary))
            .route("/data/etfs/tearsheet/summary", get(ft_etf_summary))
            .route("/stats/eurofxref/eurofxref-daily.xml", get(ecb_daily))
            .route("/stats/eurofxref/eurofxref-hist.zip", get(ecb_history))
            .route(
                "/en/private-customers/savings-and-investments/funds/all-funds",
                get(op_page),
            )
            .route("/portal2/fundlist-json.php", get(op_list))
            .with_state(Arc::clone(&shared));
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind a local port");
        let addr = listener.local_addr().expect("local address");
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });
        Self { addr, shared, task }
    }

    /// The base URL to give [`Yahoo::new`].
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// A client for this stand-in with no gap between requests.
    pub fn client(&self) -> Result<Yahoo, MarketError> {
        Yahoo::new(&self.url(), Duration::ZERO)
    }

    /// Every provider pointed at this stand-in, with no gap between requests.
    pub fn providers(&self) -> Result<Providers, MarketError> {
        Ok(Providers {
            yahoo: self.client()?,
            ft: self.ft_client()?,
            ecb: self.ecb_client()?,
            op: self.op_client()?,
        })
    }

    /// An ECB client for this stand-in with no gap between requests.
    pub fn ecb_client(&self) -> Result<crate::ecb::Ecb, MarketError> {
        crate::ecb::Ecb::new(&self.url(), Duration::ZERO)
    }

    /// An FT client for this stand-in with no gap between requests.
    pub fn ft_client(&self) -> Result<Ft, MarketError> {
        Ft::new(&self.url(), Duration::ZERO)
    }

    /// An OP client for this stand-in with no gap between requests.
    pub fn op_client(&self) -> Result<Op, MarketError> {
        Op::new(&self.url(), Duration::ZERO)
    }

    /// Answers the all-funds page without its stored token, as a challenge
    /// page does.
    pub fn serve_challenge_page(&self) {
        self.shared.challenge_page.store(true, Ordering::SeqCst);
    }

    /// Answers every later request with `status` and an empty body.
    pub fn fail_with(&self, status: StatusCode) {
        self.shared
            .forced_status
            .store(status.as_u16(), Ordering::SeqCst);
    }

    /// Lists the OP fund's ISIN in USD before EUR, as FT does for share classes.
    pub fn serve_two_currency_funds(&self) {
        self.shared.two_currency_ft.store(true, Ordering::SeqCst);
    }

    /// Answers every later request normally again.
    pub fn recover(&self) {
        self.shared.forced_status.store(0, Ordering::SeqCst);
        self.shared.forced_yahoo_status.store(0, Ordering::SeqCst);
    }

    /// Answers every later Yahoo request with `status`, leaving FT alone.
    pub fn fail_yahoo_with(&self, status: StatusCode) {
        self.shared
            .forced_yahoo_status
            .store(status.as_u16(), Ordering::SeqCst);
    }

    /// How many batched quote requests it has answered.
    #[must_use]
    pub fn spark_requests(&self) -> usize {
        self.shared.spark_requests.load(Ordering::SeqCst)
    }

    /// How many FT searches it has answered.
    #[must_use]
    pub fn ft_searches(&self) -> usize {
        self.shared.ft_searches.load(Ordering::SeqCst)
    }

    /// How many FT holdings pages it has answered.
    #[must_use]
    pub fn holdings_requests(&self) -> usize {
        self.shared.holdings_requests.load(Ordering::SeqCst)
    }

    /// How many requests it has answered.
    #[must_use]
    pub fn requests(&self) -> usize {
        self.shared.requests.load(Ordering::SeqCst)
    }

    /// The chart windows asked for the deep-history symbol, as `(period1,
    /// period2)` in Unix seconds, in request order.
    #[must_use]
    pub fn deep_windows(&self) -> Vec<(i64, i64)> {
        self.shared
            .deep_windows
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for MockMarket {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Debug, Deserialize)]
struct SearchQuery {
    q: String,
}

async fn search(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Query(query): Query<SearchQuery>,
) -> Response {
    if let Some(refusal) = refusal_yahoo(&shared, &headers) {
        return refusal;
    }
    let key = query.q.trim().to_lowercase();
    let body = SEARCHES
        .iter()
        .find(|(q, _)| *q == key)
        .map_or(NO_RESULTS, |(_, body)| body);
    json(StatusCode::OK, body)
}

#[derive(Debug, Deserialize)]
struct ChartQuery {
    period1: Option<i64>,
    period2: Option<i64>,
}

async fn chart(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Path(symbol): Path<String>,
    Query(query): Query<ChartQuery>,
) -> Response {
    if let Some(refusal) = refusal_yahoo(&shared, &headers) {
        return refusal;
    }
    if symbol.eq_ignore_ascii_case(DEEP) {
        let from = query.period1.unwrap_or(DEEP_FIRST);
        let to = query.period2.unwrap_or(DEEP_LAST);
        shared
            .deep_windows
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((from, to));
        return json_owned(StatusCode::OK, deep_chart(&symbol, from, to));
    }
    // Yahoo matches symbols without regard to case.
    match CHARTS
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(&symbol))
    {
        Some((_, body)) if window_has_close(body, &query) => json(StatusCode::OK, body),
        _ => json(StatusCode::NOT_FOUND, CHART_NOT_FOUND),
    }
}

/// Whether a fixture's series has a close inside the requested window, with
/// `period1` inclusive and `period2` exclusive as Yahoo treats them.
fn window_has_close(body: &str, query: &ChartQuery) -> bool {
    let Some(from) = query.period1 else {
        return true;
    };
    let to = query.period2.unwrap_or(i64::MAX);
    let Ok(chart) = serde_json::from_str::<serde_json::Value>(body) else {
        return true;
    };
    let timestamps = chart["chart"]["result"][0]["timestamp"].as_array();
    let Some(timestamps) = timestamps else {
        return true;
    };
    timestamps
        .iter()
        .any(|at| at.as_i64().is_some_and(|at| at >= from && at < to))
}

/// A Yahoo chart answer holding one daily close of 10 at every weekday midnight
/// in the requested window, cut to the deep stand-in's own span. Weekends have
/// no close, as a real market does, so a window starting on one shows a first
/// close later than its start.
fn deep_chart(symbol: &str, from: i64, to: i64) -> String {
    let mut timestamps = Vec::new();
    let mut day = from.max(DEEP_FIRST);
    let last = to.min(DEEP_LAST);
    // Yahoo treats `period2` as exclusive.
    while day < last {
        if !is_weekend(day) {
            timestamps.push(day);
        }
        day += 86_400;
    }
    let closes = vec![10.0; timestamps.len()];
    serde_json::json!({
        "chart": {
            "result": [{
                "meta": {
                    "symbol": symbol,
                    "currency": "EUR",
                    "exchangeTimezoneName": "Europe/Helsinki"
                },
                "timestamp": timestamps,
                "indicators": {"quote": [{"close": closes}]}
            }]
        }
    })
    .to_string()
}

/// Whether a midnight Unix timestamp falls on a Saturday or Sunday.
fn is_weekend(timestamp: i64) -> bool {
    // 1970-01-01 was a Thursday; with Sunday as 0, Thursday is 4.
    let weekday = (timestamp.div_euclid(86_400) + 4).rem_euclid(7);
    weekday == 0 || weekday == 6
}

#[derive(Debug, Deserialize)]
struct SparkQuery {
    symbols: String,
}

/// Answers the batched quote call with one series per chart fixture, in the
/// shape Yahoo uses: symbol to its timestamps and closes.
async fn spark(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Query(query): Query<SparkQuery>,
) -> Response {
    if let Some(refusal) = refusal_yahoo(&shared, &headers) {
        return refusal;
    }
    shared.spark_requests.fetch_add(1, Ordering::SeqCst);
    let mut series = serde_json::Map::new();
    for symbol in query.symbols.split(',') {
        let Some((_, body)) = CHARTS
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(symbol))
        else {
            continue;
        };
        let Ok(chart) = serde_json::from_str::<serde_json::Value>(body) else {
            continue;
        };
        let result = &chart["chart"]["result"][0];
        series.insert(
            symbol.to_owned(),
            serde_json::json!({
                "symbol": symbol,
                "timestamp": result["timestamp"],
                "close": result["indicators"]["quote"][0]["close"],
            }),
        );
    }
    json_owned(
        StatusCode::OK,
        serde_json::Value::Object(series).to_string(),
    )
}

#[derive(Debug, Deserialize)]
struct FtSearchQuery {
    query: String,
}

/// The holdings request's query: the symbol FT serves the page for.
#[derive(Debug, Deserialize)]
struct FtHoldingsQuery {
    #[serde(default)]
    s: String,
}

async fn ft_search(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Query(query): Query<FtSearchQuery>,
) -> Response {
    shared.ft_searches.fetch_add(1, Ordering::SeqCst);
    if let Some(refusal) = refusal(&shared, &headers) {
        return refusal;
    }
    // FT's search is fuzzy: an unknown ISIN still finds unrelated securities.
    let body = if shared.two_currency_ft.load(Ordering::SeqCst) {
        FT_SEARCH_TWO_CURRENCIES
    } else {
        FT_SEARCHES
            .iter()
            .find(|(isin, _)| *isin == query.query)
            .map_or(FT_SEARCH_FUZZY, |(_, body)| body)
    };
    json(StatusCode::OK, body)
}

#[derive(Debug, Deserialize)]
struct FtHistoryQuery {
    symbol: String,
}

/// A funds holdings page for the symbol asked for; an unknown symbol answers
/// the page's own empty form, as FT does.
async fn ft_fund_holdings(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Query(query): Query<FtHoldingsQuery>,
) -> Response {
    ft_holdings(&shared, &headers, FT_FUND_HOLDINGS, &query.s)
}

/// An ETF holdings page, under the ETF path only.
async fn ft_etf_holdings(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Query(query): Query<FtHoldingsQuery>,
) -> Response {
    ft_holdings(&shared, &headers, FT_ETF_HOLDINGS, &query.s)
}

fn ft_holdings(
    shared: &Shared,
    headers: &HeaderMap,
    fixtures: &[(&'static str, &'static str)],
    symbol: &str,
) -> Response {
    if let Some(refusal) = refusal(shared, headers) {
        return refusal;
    }
    shared.holdings_requests.fetch_add(1, Ordering::SeqCst);
    let body = fixtures
        .iter()
        .find(|(served, _)| *served == symbol)
        .map_or(FT_HOLDINGS_EMPTY, |(_, body)| body);
    html(StatusCode::OK, body)
}

async fn ft_fund_summary(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Query(query): Query<FtHoldingsQuery>,
) -> Response {
    ft_summary(&shared, &headers, FT_FUND_SUMMARIES, &query.s)
}

async fn ft_etf_summary(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Query(query): Query<FtHoldingsQuery>,
) -> Response {
    ft_summary(&shared, &headers, FT_ETF_SUMMARIES, &query.s)
}

/// A summary page that carries the symbol's ISIN, or a placeholder when the
/// symbol is not in the table.
fn ft_summary(
    shared: &Shared,
    headers: &HeaderMap,
    fixtures: &[(&'static str, &'static str)],
    symbol: &str,
) -> Response {
    if let Some(refusal) = refusal(shared, headers) {
        return refusal;
    }
    let isin = fixtures
        .iter()
        .find(|(served, _)| *served == symbol)
        .map_or("unrelated", |(_, isin)| *isin);
    let page = format!(
        r#"<!doctype html><html><body><span class="mod-tearsheet-overview__isin">{isin}</span></body></html>"#
    );
    (StatusCode::OK, [(header::CONTENT_TYPE, "text/html")], page).into_response()
}

async fn ft_history(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Query(query): Query<FtHistoryQuery>,
) -> Response {
    if let Some(refusal) = refusal(&shared, &headers) {
        return refusal;
    }
    let body = FT_HISTORIES
        .iter()
        .find(|(xid, _)| *xid == query.symbol)
        .map_or(FT_HISTORY_EMPTY, |(_, body)| body);
    json(StatusCode::OK, body)
}

fn refusal(shared: &Shared, headers: &HeaderMap) -> Option<Response> {
    refusal_with(shared, headers, shared.forced_status.load(Ordering::SeqCst))
}

/// Yahoo also obeys the switch that forces every provider to fail.
fn refusal_yahoo(shared: &Shared, headers: &HeaderMap) -> Option<Response> {
    let forced = shared.forced_yahoo_status.load(Ordering::SeqCst);
    let forced = match forced {
        0 => shared.forced_status.load(Ordering::SeqCst),
        forced => forced,
    };
    refusal_with(shared, headers, forced)
}

fn refusal_with(shared: &Shared, headers: &HeaderMap, forced: u16) -> Option<Response> {
    shared.requests.fetch_add(1, Ordering::SeqCst);
    if forced != 0 {
        let status = StatusCode::from_u16(forced).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        return Some(status.into_response());
    }
    let browser_like = headers
        .get(header::USER_AGENT)
        .and_then(|agent| agent.to_str().ok())
        .is_some_and(|agent| agent.starts_with("Mozilla/"));
    (!browser_like)
        .then(|| (StatusCode::TOO_MANY_REQUESTS, "Edge: Too Many Requests").into_response())
}

fn html(status: StatusCode, body: &'static str) -> Response {
    (status, [(header::CONTENT_TYPE, "text/html")], body).into_response()
}

fn json(status: StatusCode, body: &'static str) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}

fn json_owned(status: StatusCode, body: String) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}

/// Answers OP's all-funds page with the token and base the client reads. The
/// base points back at this stand-in, so the list request returns here.
async fn op_page(State(shared): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    if let Some(refusal) = refusal(&shared, &headers) {
        return refusal;
    }
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .unwrap_or("127.0.0.1");
    // The challenge page keeps a usable base but stores no token, so only the
    // token check can turn it into a typed error.
    if shared.challenge_page.load(Ordering::SeqCst) {
        let page = format!(
            r#"<script>window.sessionStorage.setItem("public_path", "http://{host}");</script>"#
        );
        return (StatusCode::OK, [(header::CONTENT_TYPE, "text/html")], page).into_response();
    }
    let page = format!(
        r#"<script>window.sessionStorage.setItem("data_token", "&timestamp=1&language=en");window.sessionStorage.setItem("public_path", "http://{host}");</script>"#
    );
    (StatusCode::OK, [(header::CONTENT_TYPE, "text/html")], page).into_response()
}

async fn op_list(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    if let Some(refusal) = refusal(&shared, &headers) {
        return refusal;
    }
    // The live endpoint needs the page's token; a client that loses it must
    // not look like a successful read.
    let query = query.unwrap_or_default();
    let carries_token = [
        "timestamp=",
        "language=fi",
        "y_rahastot=-1",
        "product_card_links=1",
        "group=all",
    ]
    .iter()
    .all(|part| query.contains(part));
    if !carries_token {
        return (StatusCode::BAD_REQUEST, "a fund-list token is required").into_response();
    }
    json(StatusCode::OK, OP_FUNDS)
}

async fn ecb_daily(State(shared): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    if let Some(refusal) = refusal(&shared, &headers) {
        return refusal;
    }
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/xml")],
        ECB_DAILY,
    )
        .into_response()
}

/// Serves the recorded history rows inside a zip, as the ECB does.
async fn ecb_history(State(shared): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    if let Some(refusal) = refusal(&shared, &headers) {
        return refusal;
    }
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    if archive.start_file("eurofxref-hist.csv", options).is_err()
        || std::io::Write::write_all(&mut archive, ECB_HISTORY_CSV.as_bytes()).is_err()
    {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    match archive.finish() {
        Ok(cursor) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/zip")],
            cursor.into_inner(),
        )
            .into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
