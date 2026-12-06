//! OP fund data: the public all-funds page carries a session token, and the
//! fund-list endpoint behind it answers every OP fund with its name, ISIN, NAV,
//! NAV date, and investment region. The endpoints are undocumented and need no account.

use std::{str::FromStr, time::Duration};

use jiff::{Timestamp, civil::Date, tz::TimeZone};
use rust_decimal::Decimal;
use serde::Deserialize;
use url::Url;

use crate::{MarketError, client::Client};
use saffron_core::instrument::Isin;

/// The name Saffron stores for this provider.
pub const PROVIDER: &str = "op";
/// Where the live page and fund list are.
pub const LIVE_URL: &str = "https://www.op.fi";
/// The public all-funds page that carries the session token.
pub const PAGE_SEGMENTS: &[&str] = &[
    "en",
    "private-customers",
    "savings-and-investments",
    "funds",
    "all-funds",
];
/// The currency every OP fund is valued in.
pub const CURRENCY: &str = "EUR";
/// The list language. The owner searches the Finnish fund names, so the list
/// is read in Finnish even though the page is the English one.
pub const LANGUAGE: &str = "fi";
/// The shortest time between two requests to the live endpoints.
pub const LIVE_GAP: Duration = Duration::from_secs(1);
/// The fund list's fixed query, after the page's token.
const LIST_QUERY: &str = "&y_rahastot=-1&product_card_links=1&group=all";

/// One fund from OP's public list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpFund {
    /// The fund's name, trimmed.
    pub name: String,
    /// Its ISIN, which is also the symbol Saffron stores for it.
    pub isin: String,
    /// The latest NAV.
    pub price: Decimal,
    /// The day that NAV belongs to.
    pub date: Date,
    /// OP's code for the region the fund invests in, such as `EUROPE` or
    /// `GLOBAL`.
    pub region: Option<String>,
}

/// An OP funds client.
#[derive(Debug)]
pub struct Op {
    client: Client,
}

impl Op {
    /// A client for the live page and fund list.
    pub fn live() -> Result<Self, MarketError> {
        Self::new(LIVE_URL, LIVE_GAP)
    }

    /// A client for the endpoints at `base`, spacing requests `gap` apart.
    pub fn new(base: &str, gap: Duration) -> Result<Self, MarketError> {
        Ok(Self {
            client: Client::new(base, gap)?,
        })
    }

    /// Every fund on the public list, by name. One page read and one list read.
    pub async fn funds(&self) -> Result<Vec<OpFund>, MarketError> {
        let page = self
            .client
            .get_bytes(self.client.url(PAGE_SEGMENTS))
            .await?;
        let page = String::from_utf8_lossy(&page);
        let (base, token) = base_and_token(&page)?;
        let list: FundList = self.client.get_json(list_url(&base, &token)?).await?;
        parse(&list)
    }
}

/// The fund-list base and token the page's inline script stores.
fn base_and_token(page: &str) -> Result<(String, String), MarketError> {
    let base = stored(page, "public_path").ok_or_else(|| {
        MarketError::BadResponse("the OP page carries no fund-list base".to_owned())
    })?;
    let token = stored(page, "data_token").ok_or_else(|| {
        MarketError::BadResponse("the OP page carries no fund-list token".to_owned())
    })?;
    Ok((base, token))
}

/// The value `setItem("<key>", "<value>")` stores in the page. The call is the
/// anchor, so an earlier `getItem` or other reference to the key cannot be
/// mistaken for the stored value.
fn stored(page: &str, key: &str) -> Option<String> {
    let call = format!("setItem(\"{key}\"");
    let after = &page[page.find(&call)? + call.len()..];
    // The first quote after the call opens the stored value.
    let start = after.find('"')? + 1;
    let rest = &after[start..];
    let end = rest.find('"')?;
    (!rest[..end].is_empty()).then(|| rest[..end].to_owned())
}

/// The fund-list URL for `base`, with the page's token ahead of the fixed query.
fn list_url(base: &str, token: &str) -> Result<Url, MarketError> {
    let base = Url::parse(base).map_err(|error| {
        MarketError::BadResponse(format!("the OP fund-list base is not a URL: {error}"))
    })?;
    if !matches!(base.scheme(), "http" | "https") {
        return Err(MarketError::BadResponse(format!(
            "the OP fund-list base uses {}",
            base.scheme()
        )));
    }
    let mut url = base.join("portal2/fundlist-json.php").map_err(|error| {
        MarketError::BadResponse(format!("the OP fund-list URL cannot be built: {error}"))
    })?;
    url.set_query(Some(&format!("{}{LIST_QUERY}", with_language(token))));
    Ok(url)
}

/// The token with its language set to [`LANGUAGE`], so one token serves a
/// list in the language the owner searches in.
fn with_language(token: &str) -> String {
    let mut found = false;
    let mut parts: Vec<String> = token
        .trim_start_matches('&')
        .split('&')
        .map(|part| {
            if part.starts_with("language=") {
                found = true;
                format!("language={LANGUAGE}")
            } else {
                part.to_owned()
            }
        })
        .collect();
    if !found {
        parts.push(format!("language={LANGUAGE}"));
    }
    parts.join("&")
}

#[derive(Debug, Deserialize)]
struct FundList {
    #[serde(default)]
    inst: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
struct Entry {
    #[serde(default)]
    name: String,
    #[serde(default)]
    isin: String,
    #[serde(default)]
    price: Option<String>,
    #[serde(default)]
    datetime_price: Option<String>,
    #[serde(default)]
    fund_region_code: Option<String>,
}

/// The funds whose name, ISIN, NAV, and NAV date all read. An entry that does
/// not read is skipped; a list with no readable fund is an error, so a changed
/// answer cannot look like OP having no funds. The region is optional: a fund
/// without one is still readable.
fn parse(list: &FundList) -> Result<Vec<OpFund>, MarketError> {
    let mut funds: Vec<OpFund> = list.inst.iter().filter_map(fund_of).collect();
    if funds.is_empty() {
        return Err(MarketError::BadResponse(
            "no readable fund in the OP list".to_owned(),
        ));
    }
    funds.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(funds)
}

fn fund_of(entry: &Entry) -> Option<OpFund> {
    let name = entry.name.trim();
    if name.is_empty() {
        return None;
    }
    let isin = Isin::parse(entry.isin.trim())?;
    let price = Decimal::from_str(entry.price.as_deref()?.trim()).ok()?;
    if price <= Decimal::ZERO {
        return None;
    }
    let date = date_of(entry.datetime_price.as_deref()?)?;
    Some(OpFund {
        name: name.to_owned(),
        isin: isin.as_str().to_owned(),
        price,
        date,
        region: entry
            .fund_region_code
            .as_deref()
            .map(str::trim)
            .filter(|code| !code.is_empty())
            .map(ToOwned::to_owned),
    })
}

/// The NAV day: OP gives its midnight as Unix seconds.
fn date_of(text: &str) -> Option<Date> {
    let seconds: i64 = text.trim().parse().ok()?;
    let timestamp = Timestamp::from_second(seconds).ok()?;
    Some(timestamp.to_zoned_datetime(TimeZone::UTC).date())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> &'static str {
        concat!(
            r#"<link rel="stylesheet" href="https://marketdata.op.fi/x.css"/>"#,
            r#"<script>window.sessionStorage.setItem("data_token", "&timestamp=1&pid=0&uid=588&gid=0&challenge_r=abc&language=en");"#,
            r#"window.sessionStorage.setItem("public_path", "https://marketdata.op.fi");</script>"#
        )
    }

    fn list(body: &str) -> FundList {
        serde_json::from_str(body).expect("a fund list fixture")
    }

    #[test]
    fn the_token_and_the_base_are_read_from_the_page() {
        assert_eq!(
            base_and_token(page()).expect("a token and base").0,
            "https://marketdata.op.fi"
        );
        assert_eq!(
            base_and_token(page()).expect("a token and base").1,
            "&timestamp=1&pid=0&uid=588&gid=0&challenge_r=abc&language=en"
        );
    }

    #[test]
    fn an_earlier_reference_to_the_key_is_not_the_stored_value() {
        let page = concat!(
            r#"<script>if (!sessionStorage.getItem("data_token")) { }"#,
            r#"sessionStorage.setItem("data_token", "&timestamp=1&language=en");</script>"#
        );

        assert_eq!(
            stored(page, "data_token").as_deref(),
            Some("&timestamp=1&language=en")
        );
    }

    #[test]
    fn a_page_without_the_token_is_a_bad_response() {
        // A challenge page has no stored token, and its answer is typed, not
        // a panic. The base alone is not enough.
        let page = r#"<script>window.sessionStorage.setItem("public_path", "https://marketdata.op.fi");</script>"#;

        assert!(matches!(
            base_and_token(page),
            Err(MarketError::BadResponse(_))
        ));
        assert!(matches!(
            base_and_token("<html>challenge</html>"),
            Err(MarketError::BadResponse(_))
        ));
    }

    #[test]
    fn the_list_url_carries_the_token_and_the_fixed_query() {
        let url = list_url("https://marketdata.op.fi", "&timestamp=1&challenge_r=abc")
            .expect("a list URL");

        assert_eq!(url.path(), "/portal2/fundlist-json.php");
        assert_eq!(
            url.query(),
            Some(
                "timestamp=1&challenge_r=abc&language=fi&y_rahastot=-1&product_card_links=1&group=all"
            )
        );
    }

    #[test]
    fn the_token_language_is_set_to_finnish() {
        assert_eq!(
            with_language("&timestamp=1&language=en"),
            "timestamp=1&language=fi"
        );
        assert_eq!(with_language("&timestamp=1"), "timestamp=1&language=fi");
    }

    #[test]
    fn a_base_that_is_not_http_is_a_bad_response() {
        assert!(matches!(
            list_url("file:///etc/passwd", "&timestamp=1"),
            Err(MarketError::BadResponse(_))
        ));
        assert!(matches!(
            list_url("not a url", "&timestamp=1"),
            Err(MarketError::BadResponse(_))
        ));
    }

    #[test]
    fn a_fund_is_reduced_to_its_fields() {
        let body = r#"{"header":{"day":"2026-12-03"},"inst":[
            {"name":"OP-Forest Owner","isin":"FI4000108436","price":"213.79","datetime_price":"1790726400","risk_level":6},
            {"name":"OP-America","isin":"FI4000088042","price":"319.96","datetime_price":"1796256000"}
        ]}"#;

        let funds = parse(&list(body)).expect("funds");

        assert_eq!(funds.len(), 2);
        assert_eq!(funds[0].name, "OP-America");
        assert_eq!(funds[0].isin, "FI4000088042");
        assert_eq!(
            funds[0].price,
            Decimal::from_str("319.96").expect("decimal")
        );
        assert_eq!(funds[0].date, jiff::civil::date(2026, 12, 3));
        assert_eq!(funds[1].name, "OP-Forest Owner");
        assert_eq!(funds[1].date, jiff::civil::date(2026, 9, 30));
    }

    #[test]
    fn the_region_code_is_read_when_it_is_there() {
        let body = r#"{"inst":[
            {"name":"A","isin":"FI4000088042","price":"1","datetime_price":"1796256000","fund_region_code":"NORDIC"},
            {"name":"B","isin":"FI4000108436","price":"1","datetime_price":"1796256000","fund_region_code":"  "},
            {"name":"C","isin":"FI4000315700","price":"1","datetime_price":"1796256000"}
        ]}"#;

        let funds = parse(&list(body)).expect("funds");

        assert_eq!(funds[0].region.as_deref(), Some("NORDIC"));
        assert_eq!(funds[1].region, None);
        assert_eq!(funds[2].region, None);
    }

    #[test]
    fn an_unreadable_entry_is_skipped() {
        let body = r#"{"inst":[
            {"name":"OP-America","isin":"FI4000088042","price":"319.96","datetime_price":"1796256000"},
            {"name":"Bad ISIN","isin":"NOPE","price":"1","datetime_price":"1796256000"},
            {"name":"No price","isin":"FI4000088042"},
            {"name":"Zero","isin":"FI4000088042","price":"0","datetime_price":"1796256000"}
        ]}"#;

        assert_eq!(parse(&list(body)).expect("funds").len(), 1);
    }

    #[test]
    fn a_list_with_no_readable_fund_is_a_bad_response() {
        assert!(matches!(
            parse(&list(r#"{"inst":[]}"#)),
            Err(MarketError::BadResponse(_))
        ));
        assert!(matches!(
            parse(&list(r#"{"inst":[{"name":"Bad"}]}"#)),
            Err(MarketError::BadResponse(_))
        ));
    }
}
