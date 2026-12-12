//! FT markets: daily fund prices (NAVs), the fallback when Yahoo has none.
//!
//! The endpoints are undocumented; they serve the markets.ft.com pages and need
//! no account. A fund is found by ISIN, which gives its FT symbol
//! (`FI4000315700:EUR`) and its internal id (`xid`); the history endpoint takes
//! the id and answers with HTML table rows inside JSON.

use std::{str::FromStr, time::Duration};

use jiff::{
    civil::{Date, Time},
    tz::TimeZone,
};
use rust_decimal::Decimal;
use saffron_core::instrument::Isin;
use serde::Deserialize;

use crate::{DailyClose, MarketError, Quote, client::Client};

/// The name Saffron stores for this provider.
pub const PROVIDER: &str = "ft";
/// Where the live endpoints are.
pub const LIVE_URL: &str = "https://markets.ft.com";
/// The shortest time between two requests to the live endpoints.
pub const LIVE_GAP: Duration = Duration::from_secs(1);
/// How many of FT's primary search results one breakdown may check.
pub const MAX_PRIMARY_TRIES: usize = 3;
/// How far back [`Ft::latest`] looks for the newest NAV.
pub const LATEST_WINDOW_DAYS: i64 = 14;

/// A fund as FT lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FtFund {
    /// FT's symbol, `<ISIN>:<currency>`.
    pub symbol: String,
    /// FT's internal id, which the history endpoint takes.
    pub xid: String,
    /// The fund's name.
    pub name: String,
    /// The ISO 4217 currency of its NAV.
    pub currency: String,
}

/// An FT markets client.
#[derive(Debug)]
pub struct Ft {
    client: Client,
}

impl Ft {
    /// A client for the live endpoints.
    pub fn live() -> Result<Self, MarketError> {
        Self::new(LIVE_URL, LIVE_GAP)
    }

    /// A client for the endpoints at `base`, spacing requests `gap` apart.
    pub fn new(base: &str, gap: Duration) -> Result<Self, MarketError> {
        Ok(Self {
            client: Client::new(base, gap)?,
        })
    }

    /// The fund with `isin`. FT's search is fuzzy, so only a result whose symbol
    /// is that ISIN counts.
    pub async fn find_fund(&self, isin: &Isin) -> Result<FtFund, MarketError> {
        let prefix = format!("{}:", isin.as_str());
        let security = self
            .securities(isin)
            .await?
            .into_iter()
            .find(|security| security.symbol.starts_with(&prefix))
            .ok_or(MarketError::NotFound)?;
        let currency = security
            .symbol
            .rsplit(':')
            .next()
            .filter(|code| code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_uppercase()))
            .ok_or_else(|| {
                MarketError::BadResponse(format!("FT symbol {} names no currency", security.symbol))
            })?
            .to_owned();
        Ok(FtFund {
            symbol: security.symbol,
            xid: security.xid,
            name: security.name,
            currency,
        })
    }

    /// The fund's breakdown: its region and sector weights and its ten largest
    /// holdings. An ETF is served under its own path, so the search answer's
    /// asset class picks it.
    pub async fn breakdown(&self, isin: &Isin) -> Result<FtBreakdown, MarketError> {
        let security = self.search(isin).await?;
        let path: &[&str] = if security.asset_class == "ETFs" {
            &["data", "etfs", "tearsheet", "holdings"]
        } else {
            &["data", "funds", "tearsheet", "holdings"]
        };
        let mut url = self.client.url(path);
        url.query_pairs_mut().append_pair("s", &security.symbol);
        let page = self.client.get_bytes(url).await?;
        let page = String::from_utf8_lossy(&page);
        parse_breakdown(&page)
    }

    /// The security FT lists for `isin`. A share class's symbol begins with the
    /// ISIN, which identifies it outright; an ETF's symbol does not, so its
    /// summary page must carry the ISIN before the answer counts. FT's search is
    /// fuzzy, and an unrelated security's page would otherwise be read as this
    /// fund's breakdown.
    async fn search(&self, isin: &Isin) -> Result<Security, MarketError> {
        let mut securities = self.securities(isin).await?;
        let prefix = format!("{}:", isin.as_str());
        if let Some(at) = securities
            .iter()
            .position(|security| security.symbol.starts_with(&prefix))
        {
            return Ok(securities.swap_remove(at));
        }
        // FT's fuzzy answer can list unrelated primaries first, so each is
        // checked against the ISIN its page states, up to a bound.
        for security in securities
            .into_iter()
            .filter(|security| security.is_primary)
            .filter(|security| matches!(security.asset_class.as_str(), "Funds" | "ETFs"))
            .take(MAX_PRIMARY_TRIES)
        {
            let summary: &[&str] = if security.asset_class == "ETFs" {
                &["data", "etfs", "tearsheet", "summary"]
            } else {
                &["data", "funds", "tearsheet", "summary"]
            };
            let mut url = self.client.url(summary);
            url.query_pairs_mut().append_pair("s", &security.symbol);
            let page = match self.client.get_bytes(url).await {
                Ok(page) => page,
                Err(MarketError::NotFound) => continue,
                Err(error) => return Err(error),
            };
            let page = String::from_utf8_lossy(&page);
            if page.contains(isin.as_str()) {
                return Ok(security);
            }
        }
        Err(MarketError::NotFound)
    }

    /// FT's raw search answer for `isin`.
    async fn securities(&self, isin: &Isin) -> Result<Vec<Security>, MarketError> {
        let mut url = self.client.url(&["data", "searchapi", "searchsecurities"]);
        url.query_pairs_mut().append_pair("query", isin.as_str());
        let found: SearchResponse = self.client.get_json(url).await?;
        Ok(found.data.security)
    }

    /// The fund's NAVs from `from` to `to`, oldest first.
    pub async fn history(
        &self,
        fund: &FtFund,
        from: Date,
        to: Date,
    ) -> Result<Vec<DailyClose>, MarketError> {
        let mut url = self
            .client
            .url(&["data", "equities", "ajax", "get-historical-prices"]);
        url.query_pairs_mut()
            .append_pair("startDate", &from.strftime("%Y/%m/%d").to_string())
            .append_pair("endDate", &to.strftime("%Y/%m/%d").to_string())
            .append_pair("symbol", &fund.xid);
        let answer: HistoryResponse = self.client.get_json(url).await?;
        let mut closes = parse_rows(&answer.html)?;
        closes.sort_by_key(|close| close.date);
        closes.dedup_by_key(|close| close.date);
        Ok(closes)
    }

    /// The fund's newest NAV in the [`LATEST_WINDOW_DAYS`] up to `today`.
    pub async fn latest(&self, fund: &FtFund, today: Date) -> Result<Quote, MarketError> {
        let from = today
            .checked_sub(jiff::Span::new().days(LATEST_WINDOW_DAYS))
            .map_err(|error| MarketError::BadResponse(error.to_string()))?;
        let newest = self
            .history(fund, from, today)
            .await?
            .pop()
            .ok_or(MarketError::NotFound)?;
        // FT gives a NAV date, not a time: the price counts from that day's start.
        let as_of = TimeZone::UTC
            .to_timestamp(newest.date.to_datetime(Time::midnight()))
            .map_err(|error| MarketError::BadResponse(error.to_string()))?;
        Ok(Quote {
            symbol: fund.symbol.clone(),
            date: newest.date,
            close: newest.close,
            currency: fund.currency.clone(),
            as_of,
            timezone: None,
        })
    }
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    data: SearchData,
}

#[derive(Debug, Default, Deserialize)]
struct SearchData {
    #[serde(default)]
    security: Vec<Security>,
}

#[derive(Debug, Deserialize)]
struct Security {
    symbol: String,
    xid: String,
    name: String,
    /// `Funds` or `ETFs`; the holdings page sits under one path or the other.
    #[serde(default, rename = "assetClass")]
    asset_class: String,
    #[serde(default, rename = "isPrimary")]
    is_primary: bool,
}

/// A fund's breakdown as FT's holdings page serves it: the weights it can read,
/// with the day the page states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FtBreakdown {
    /// Region weights in Saffron's region vocabulary.
    pub regions: Vec<(String, Decimal)>,
    /// Sector weights under FT's own sector names.
    pub sectors: Vec<(String, Decimal)>,
    /// The ten largest holdings.
    pub holdings: Vec<(String, Decimal)>,
    /// The day the page states its figures are from.
    pub as_of: Option<Date>,
}

#[derive(Debug, Deserialize)]
struct HistoryResponse {
    #[serde(default)]
    html: String,
}

/// Reads `<tr>` rows of date, open, high, low, close, volume. The date cell
/// holds a long form (`Wednesday, November 25, 2026`) and a short form; the long
/// one comes first.
/// Reads every price row, skipping rows that do not hold a price. Markup with
/// rows but no readable price is an error, so a changed page cannot look like a
/// fund without NAVs.
fn parse_rows(html: &str) -> Result<Vec<DailyClose>, MarketError> {
    let candidates: Vec<&str> = html
        .split("<tr>")
        .filter(|row| row.contains("<td"))
        .collect();
    let closes: Vec<DailyClose> = candidates
        .iter()
        .filter_map(|row| parse_row(row).ok())
        .collect();
    if !candidates.is_empty() && closes.is_empty() {
        return Err(MarketError::BadResponse(
            "no readable price row in the FT history".to_owned(),
        ));
    }
    Ok(closes)
}

fn parse_row(row: &str) -> Result<DailyClose, MarketError> {
    let cells: Vec<String> = row
        .split("<td")
        .skip(1)
        .map(|cell| first_text(cell.split_once('>').map_or("", |(_, rest)| rest)))
        .collect();
    let bad = || MarketError::BadResponse(format!("unreadable FT price row: {row:.200}"));
    let [date, _, _, _, close, ..] = cells.as_slice() else {
        return Err(bad());
    };
    let date = jiff::fmt::strtime::parse("%A, %B %d, %Y", date)
        .and_then(|parsed| parsed.to_date())
        .map_err(|_| bad())?;
    let close = Decimal::from_str(&close.replace(',', "")).map_err(|_| bad())?;
    Ok(DailyClose { date, close })
}

/// The first run of text in `html`, outside any tag.
fn first_text(html: &str) -> String {
    let mut text = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => {
                if !text.trim().is_empty() {
                    break;
                }
                in_tag = true;
            }
            '>' => in_tag = false,
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    text.trim().to_owned()
}

/// FT's region labels, and the Saffron region each falls in. The page lists
/// aggregate rows (`Americas`, `Greater Asia`, `Greater Europe`) beside their
/// parts; only the parts are mapped, so the weights are not counted twice. A
/// label not listed here counts as `other`.
const REGION_PARTS: &[(&str, &str)] = &[
    ("United States", "north_america"),
    ("Canada", "north_america"),
    ("United Kingdom", "europe"),
    ("Eurozone", "europe"),
    ("Europe - ex Euro", "europe"),
    ("Europe ex Euro", "europe"),
    ("Japan", "asia"),
    ("Australasia", "asia"),
    ("Developed Asia", "asia"),
    ("Emerging Asia", "emerging"),
    ("Emerging Markets", "emerging"),
    ("Emerging Europe", "emerging"),
    ("Latin America", "emerging"),
    ("Middle East & Africa", "emerging"),
    ("Middle East", "emerging"),
];

/// Reads the holdings page: the sector table, the region table, and the table
/// of companies. The region rows are folded into Saffron's regions.
fn parse_breakdown(html: &str) -> Result<FtBreakdown, MarketError> {
    let mut sectors: Option<Vec<(String, Decimal)>> = None;
    let mut regions: Option<Vec<(String, Decimal)>> = None;
    let mut holdings: Option<Vec<(String, Decimal)>> = None;
    let mut as_of = None;
    for (at, table) in tables(html) {
        // The allocation table comes first and names the asset types; the
        // top-ten header table carries the total, not a list.
        if table.contains(">Type<")
            || first_row_key(table).is_some_and(|key| key == "Type")
            || table.contains("as a per cent of portfolio")
        {
            continue;
        }
        if table.contains(">Company<") {
            holdings = Some(readable_rows(table, 2));
            continue;
        }
        let rows = readable_rows(table, 1);
        if rows.is_empty() {
            continue;
        }
        // The two weight tables share FT's "Sector % Net assets" header; a
        // region one is recognised by its labels, since its first row may be a
        // place this reader does not know and would otherwise read as a sector.
        if rows.iter().any(|(label, _)| is_region_label(label)) {
            regions = Some(rows);
        } else {
            sectors = Some(rows);
        }
        if as_of.is_none() {
            as_of = stated_day(&html[at..]);
        }
    }
    // Both weight tables must read: a page missing one has changed, and keeping
    // the stored rows beats replacing a dimension with nothing.
    let (Some(sectors), Some(regions)) = (
        sectors.filter(|rows| !rows.is_empty()),
        regions.filter(|rows| !rows.is_empty()),
    ) else {
        return Err(MarketError::BadResponse(
            "the FT holdings page carries no readable sector and region tables".to_owned(),
        ));
    };
    let Some(holdings) = holdings.filter(|rows| !rows.is_empty()) else {
        return Err(MarketError::BadResponse(
            "the FT holdings page carries no readable holdings table".to_owned(),
        ));
    };
    Ok(FtBreakdown {
        regions: fold_regions(regions),
        sectors,
        holdings,
        as_of,
    })
}

/// Every `<table>` in `html`, with where it starts.
fn tables(html: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut rest = html;
    let mut offset = 0;
    while let Some(start) = rest.find("<table") {
        let from = start + offset;
        let Some(end) = html[from..].find("</table>") else {
            break;
        };
        found.push((from, &html[from..from + end]));
        offset = from + end;
        rest = &html[offset..];
    }
    found
}

/// The first cell of a table's first row, whether the row is a `<th>` header or
/// a `<td>` holding.
fn first_row_key(table: &str) -> Option<String> {
    let row = table.split("<tr").nth(1)?;
    let cell = if row.contains("<th") {
        row.split("<th").nth(1)?.split_once('>')?.1
    } else {
        row.split("<td").nth(1)?.split_once('>')?.1
    };
    let text = first_text(cell);
    (!text.is_empty()).then_some(text)
}

/// A table's rows as key and percentage at `weight_at`, skipping rows that do
/// not read.
fn readable_rows(table: &str, weight_at: usize) -> Vec<(String, Decimal)> {
    table
        .split("<tr")
        .filter(|row| row.contains("<td"))
        // FT marks an aggregate row (Americas beside its countries) with this
        // class; only its parts are weighed.
        .filter(|row| !row.contains("mod-weightings__regions__table__row--colored"))
        .filter_map(|row| {
            let cells: Vec<String> = row
                .split("<td")
                .skip(1)
                .map(|cell| first_text(cell.split_once('>').map_or("", |(_, rest)| rest)))
                .collect();
            let (key, weight) = (cells.first()?, cells.get(weight_at)?);
            let weight = weight.strip_suffix('%')?.trim().replace(',', "");
            let weight = if weight.is_empty() {
                Decimal::ZERO
            } else {
                Decimal::from_str(&weight).ok()?
            };
            (!key.is_empty()).then(|| (key.trim().to_owned(), weight))
        })
        .collect()
}

/// Whether `label` is one of FT's region rows: a place this reader maps, or one
/// of its aggregates.
fn is_region_label(label: &str) -> bool {
    REGION_PARTS.iter().any(|(part, _)| *part == label)
        || matches!(label, "Americas" | "Greater Asia" | "Greater Europe")
}

/// Folds FT's region rows into Saffron's regions. Aggregate rows are skipped and
/// an unknown part counts as `other`.
fn fold_regions(rows: Vec<(String, Decimal)>) -> Vec<(String, Decimal)> {
    let mut folded: Vec<(String, Decimal)> = Vec::new();
    for (label, weight) in rows {
        if matches!(
            label.as_str(),
            "Americas" | "Greater Asia" | "Greater Europe"
        ) {
            continue;
        }
        let region = REGION_PARTS
            .iter()
            .find(|(part, _)| *part == label)
            .map_or("other", |(_, region)| *region);
        if let Some(row) = folded.iter_mut().find(|(name, _)| name == region) {
            row.1 += weight;
        } else {
            folded.push((region.to_owned(), weight));
        }
    }
    folded.retain(|(_, weight)| *weight > Decimal::ZERO);
    folded.sort_by_key(|(_, weight)| std::cmp::Reverse(*weight));
    folded
}

/// The day a holdings page states after a table, such as `As of Oct 31 2026`.
fn stated_day(html: &str) -> Option<Date> {
    let at = html.find("As of ")? + "As of ".len();
    let text: String = html[at..]
        .chars()
        .take_while(|c| *c != '<' && *c != '.')
        .collect();
    let text = text.trim();
    jiff::fmt::strtime::parse("%b %d %Y", text)
        .and_then(|parsed| parsed.to_date())
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fund_page() -> &'static str {
        include_str!("../fixtures/ft/holdings_fund.html")
    }

    fn etf_page() -> &'static str {
        include_str!("../fixtures/ft/holdings_etf.html")
    }

    #[test]
    fn a_fund_page_gives_its_regions_sectors_and_holdings() {
        let breakdown = parse_breakdown(fund_page()).expect("a breakdown");

        assert_eq!(
            breakdown.holdings.first(),
            Some(&(
                "Apple Inc.".to_owned(),
                Decimal::from_str("6.35").expect("decimal")
            ))
        );
        assert_eq!(breakdown.holdings.len(), 10);
        assert!(
            breakdown
                .sectors
                .iter()
                .any(|(sector, weight)| sector == "Technology"
                    && *weight == Decimal::from_str("30.93").expect("decimal"))
        );
        assert_eq!(breakdown.as_of, Some(jiff::civil::date(2026, 10, 31)));
        // The United States row folds into north_america, and the aggregate
        // "Americas" row is not counted again.
        let north_america = breakdown
            .regions
            .iter()
            .find(|(region, _)| region == "north_america")
            .expect("north america");
        assert_eq!(
            north_america.1,
            Decimal::from_str("76.41").expect("decimal")
        );
        let total: Decimal = breakdown.regions.iter().map(|(_, weight)| *weight).sum();
        assert!(
            total <= Decimal::ONE_HUNDRED,
            "the regions sum past 100: {total}"
        );
    }

    #[test]
    fn an_etf_page_gives_its_breakdown_too() {
        let breakdown = parse_breakdown(etf_page()).expect("a breakdown");

        assert_eq!(breakdown.holdings.len(), 10);
        assert!(
            !breakdown.regions.is_empty(),
            "the ETF regions were not read"
        );
        assert!(
            breakdown
                .sectors
                .iter()
                .any(|(sector, _)| sector == "Financial Services")
        );
        assert_eq!(breakdown.as_of, Some(jiff::civil::date(2026, 12, 2)));
    }

    #[test]
    fn an_aggregate_region_row_is_not_counted_beside_its_parts() {
        let html = concat!(
            r#"<table><tr class="mod-weightings__regions__table__row--colored"><td>Emerging Markets</td><td>20.00%</td></tr>"#,
            "<tr><td>Emerging Asia</td><td>12.00%</td></tr>",
            "<tr><td>Latin America</td><td>8.00%</td></tr>",
            "<tr><td>United States</td><td>80.00%</td></tr></table>",
            "<table><tr><td>Technology</td><td>100.00%</td></tr></table>",
            "<table><thead><th>Company</th></thead>",
            "<tr><td>Apple Inc.</td><td>1.00%</td><td>6.00%</td></tr></table>"
        );

        let breakdown = parse_breakdown(html).expect("a breakdown");

        let emerging = breakdown
            .regions
            .iter()
            .find(|(region, _)| region == "emerging")
            .expect("emerging");
        assert_eq!(emerging.1, Decimal::from_str("20.00").expect("decimal"));
        let total: Decimal = breakdown.regions.iter().map(|(_, weight)| *weight).sum();
        assert_eq!(total, Decimal::ONE_HUNDRED);
    }

    #[test]
    fn a_region_table_that_leads_with_an_unknown_place_is_still_a_region_table() {
        let html = concat!(
            "<table><tr><td>Kazakhstan</td><td>4.00%</td></tr>",
            "<tr><td>United States</td><td>96.00%</td></tr></table>",
            "<table><tr><td>Technology</td><td>100.00%</td></tr></table>",
            "<table><thead><th>Company</th></thead>",
            "<tr><td>Apple Inc.</td><td>1.00%</td><td>6.00%</td></tr></table>"
        );

        let breakdown = parse_breakdown(html).expect("a breakdown");

        assert_eq!(breakdown.sectors.len(), 1, "{:?}", breakdown.sectors);
        assert_eq!(breakdown.sectors[0].0, "Technology");
        assert!(
            breakdown
                .regions
                .iter()
                .any(|(region, weight)| region == "other"
                    && *weight == Decimal::from_str("4.00").expect("decimal"))
        );
        assert!(
            breakdown
                .regions
                .iter()
                .any(|(region, _)| region == "north_america")
        );
    }

    #[test]
    fn a_page_without_its_holdings_table_is_a_bad_response() {
        let html = concat!(
            "<table><tr><td>United States</td><td>100.00%</td></tr></table>",
            "<table><tr><td>Technology</td><td>100.00%</td></tr></table>"
        );

        assert!(matches!(
            parse_breakdown(html),
            Err(MarketError::BadResponse(_))
        ));
    }

    #[test]
    fn a_page_without_one_weight_table_is_a_bad_response() {
        let html = "<table><tr><td>Technology</td><td>100.00%</td></tr></table>";

        assert!(matches!(
            parse_breakdown(html),
            Err(MarketError::BadResponse(_))
        ));
    }

    #[test]
    fn a_page_with_no_table_is_a_bad_response() {
        assert!(matches!(
            parse_breakdown("<html><body>nothing here</body></html>"),
            Err(MarketError::BadResponse(_))
        ));
    }

    #[test]
    fn the_long_date_is_read_from_a_row() {
        let row = r#"<td class="x"><span class="a">Monday, March 2, 2026</span><span class="b">Mon, Mar 2, 2026</span></td><td>1</td><td>1</td><td>1</td><td>1,234.50</td><td>0</td></tr>"#;

        let parsed = parse_row(row).expect("row");

        assert_eq!(
            parsed,
            DailyClose {
                date: jiff::civil::date(2026, 3, 2),
                close: Decimal::from_str("1234.50").expect("decimal"),
            }
        );
    }

    #[test]
    fn a_short_row_is_a_bad_response() {
        let row = "<td>Monday, March 2, 2026</td><td>1</td></tr>";

        assert!(matches!(parse_row(row), Err(MarketError::BadResponse(_))));
    }

    #[test]
    fn rows_that_do_not_parse_make_the_page_a_bad_response() {
        let html = "<tr><td>nonsense</td></tr><tr><td>more nonsense</td></tr>";

        assert!(matches!(parse_rows(html), Err(MarketError::BadResponse(_))));
    }

    #[test]
    fn an_unreadable_row_beside_a_good_one_is_skipped() {
        let html = concat!(
            "<tr><td>Monday, March 2, 2026</td><td>1</td><td>1</td><td>1</td><td>2.5</td><td>0</td></tr>",
            "<tr><td>nonsense</td></tr>"
        );

        assert_eq!(parse_rows(html).expect("rows").len(), 1);
    }
}
