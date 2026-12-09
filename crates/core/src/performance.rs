//! Portfolio performance over a date range: a daily value series, a time-weighted
//! return, a money-weighted return (XIRR), a benchmark, and allocation.
//!
//! Values are worked out in the portfolio's base currency. A holding is valued at
//! its newest price on or before the day, carried forward; cash is valued at face
//! in its account's currency. Rates are ECB units per euro, so a value in another
//! currency goes through the euro.
//!
//! Conventions, settled with the owner:
//! - An external flow (a deposit or a withdrawal) lands at the end of its day, so
//!   the day's time-weighted return is `(V_end - flow) / V_start - 1`.
//! - An unpaired transfer crosses the book's edge and counts as an external flow
//!   too: a transfer in at its stated value, a transfer out at the value the
//!   valuation removed.
//! - XIRR uses actual days over 365 and the window's opening value as its first
//!   flow, so it measures the requested range.
//! - A day whose starting value is zero has no return and is skipped.
//! - A holding or a currency with no price or rate counts as zero and is named in
//!   the report, so a gap is visible rather than invented.

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use rust_decimal::Decimal;

use crate::book::{self, Account, Book, BookError, Kind, Transaction, TransferPairs};

/// The asset classes an instrument can carry.
pub const ASSET_CLASSES: [&str; 7] = [
    "equity",
    "bond",
    "cash",
    "real_estate",
    "commodity",
    "crypto",
    "other",
];

/// The regions an instrument can carry.
pub const REGIONS: [&str; 6] = [
    "europe",
    "north_america",
    "asia",
    "emerging",
    "global",
    "other",
];

/// A dated close or net asset value, in the instrument's own currency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Close {
    /// The trading day.
    pub date: Date,
    /// The close or NAV.
    pub value: Decimal,
}

/// What the engine needs to value a portfolio.
#[derive(Debug, Clone, Default)]
pub struct Market {
    /// Closes by instrument, oldest first.
    pub prices: BTreeMap<i64, Vec<Close>>,
    /// The currency each held instrument is priced in.
    pub currencies: BTreeMap<i64, String>,
    /// ECB days, oldest first: units of each currency per euro.
    pub fx: Vec<(Date, BTreeMap<String, Decimal>)>,
}

/// How an instrument is classified for allocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstrumentInfo {
    /// One of [`ASSET_CLASSES`].
    pub asset_class: String,
    /// One of [`REGIONS`].
    pub region: String,
}

/// Target weights per dimension, in percent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Targets {
    /// By asset class.
    pub asset_class: BTreeMap<String, Decimal>,
    /// By region.
    pub region: BTreeMap<String, Decimal>,
}

/// Everything the engine reads.
#[derive(Debug)]
pub struct Input<'a> {
    /// The portfolio's accounts.
    pub accounts: &'a [Account],
    /// Its transactions.
    pub transactions: &'a [Transaction],
    /// The ISO 4217 currency values are reported in.
    pub base_currency: &'a str,
    /// Prices and rates.
    pub market: &'a Market,
    /// Classification by instrument.
    pub instruments: &'a BTreeMap<i64, InstrumentInfo>,
    /// The benchmark instrument, when one is configured and priced.
    pub benchmark: Option<i64>,
    /// The target weights, when the portfolio has them.
    pub targets: Option<&'a Targets>,
    /// The first day of the range.
    pub from: Date,
    /// The last day of the range.
    pub to: Date,
}

/// One day of the value series.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    /// The day.
    pub date: Date,
    /// The portfolio's value at its close.
    pub value: Decimal,
    /// The net external flow on that day, positive for money arriving: a
    /// deposit or an unpaired transfer in.
    pub flow: Decimal,
}

/// One day of the benchmark series, normalized to 100 at the start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BenchmarkPoint {
    /// The day.
    pub date: Date,
    /// The benchmark index, 100 at the range's start.
    pub value: Decimal,
}

/// One dimension of the allocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Share {
    /// The asset class or region.
    pub key: String,
    /// Its market value in the base currency.
    pub value: Decimal,
    /// Its share of the invested value, in percent; an overdrawn bucket shows
    /// no share.
    pub weight_percent: Decimal,
    /// The target share, when a target is set.
    pub target_percent: Option<Decimal>,
    /// `weight_percent - target_percent`, in percentage points.
    pub drift_pp: Option<Decimal>,
}

/// What one account holds of one instrument at the end of the range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldingValue {
    /// The account.
    pub account_id: i64,
    /// The security.
    pub instrument_id: i64,
    /// Units held.
    pub quantity: Decimal,
    /// Its market value in the base currency.
    pub value: Decimal,
    /// Its market value in the account's currency, when the rates exist.
    pub account_value: Option<Decimal>,
    /// The account's currency.
    pub account_currency: String,
    /// Its share of the portfolio's net value, in percent; when the net value
    /// is smaller than the holdings' value, its share of the holdings' value.
    pub weight_percent: Decimal,
    /// The change against the previous close, in the base currency.
    pub day_change_value: Option<Decimal>,
    /// The change against the previous close, in percent.
    pub day_change_percent: Option<Decimal>,
    /// What the units cost, in the account currency.
    pub cost_basis: Decimal,
    /// Cost per unit, in the account currency.
    pub average_cost: Option<Decimal>,
    /// The average cost in the price's currency, when the rates exist.
    pub average_cost_instrument: Option<Decimal>,
    /// The account-currency value less [`Self::cost_basis`].
    pub unrealised: Option<Decimal>,
}

/// The allocation at the end of the range.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allocation {
    /// By asset class.
    pub asset_class: Vec<Share>,
    /// By region.
    pub region: Vec<Share>,
}

/// The engine's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// The daily values.
    pub points: Vec<Point>,
    /// The time-weighted return, in percent.
    pub twr_percent: Option<Decimal>,
    /// The money-weighted return (XIRR), in percent.
    pub xirr_percent: Option<Decimal>,
    /// The benchmark's return over the range, in percent.
    pub benchmark_percent: Option<Decimal>,
    /// Account cash at the close of the range, in the base currency; `None`
    /// when a cash balance has no rate.
    pub cash_value: Option<Decimal>,
    /// The benchmark index, 100 at the range's start.
    pub benchmark: Vec<BenchmarkPoint>,
    /// The allocation at the end of the range.
    pub allocation: Allocation,
    /// What every account holds at the end of the range.
    pub holdings: Vec<HoldingValue>,
    /// Instruments that had no price at some point and counted as zero.
    pub unpriced_instruments: Vec<i64>,
    /// Currencies that had no rate and counted as zero.
    pub unpriced_currencies: Vec<String>,
    /// Instruments the end-of-range holdings could not be valued without a price.
    pub unpriced_instruments_at_end: Vec<i64>,
    /// Currencies the end-of-range holdings could not be valued without a rate.
    pub unpriced_currencies_at_end: Vec<String>,
}

/// Reads the performance report of `input`.
pub fn read(input: &Input<'_>) -> Result<Report, BookError> {
    if input.to < input.from {
        return Ok(Report {
            points: Vec::new(),
            twr_percent: None,
            xirr_percent: None,
            benchmark_percent: None,
            cash_value: None,
            benchmark: Vec::new(),
            allocation: Allocation::default(),
            holdings: Vec::new(),
            unpriced_instruments: Vec::new(),
            unpriced_currencies: Vec::new(),
            unpriced_instruments_at_end: Vec::new(),
            unpriced_currencies_at_end: Vec::new(),
        });
    }
    let mut gaps = Gaps::default();
    // The book at the range's close also holds the transfer pairings of every
    // day in the range: pairing only ever looks at one day.
    let (book, pairs) =
        book::read_until_with_transfers(input.accounts, input.transactions, input.to)?;
    let mut points = Vec::new();
    let mut day = input.from;
    loop {
        let day_book = book::read_until(input.accounts, input.transactions, day)?;
        let value = value_of(&day_book, input, day, &mut gaps);
        let flow = flow_of(input, day, &pairs, &mut gaps);
        points.push(Point {
            date: day,
            value,
            flow,
        });
        if day == input.to {
            break;
        }
        day = day.tomorrow().map_err(|_| BookError::Invalid {
            transaction: 0,
            reason: format!("the range cannot pass {day}"),
        })?;
    }
    let (benchmark, benchmark_percent) = benchmark_of(input);
    let total = points.last().map_or(Decimal::ZERO, |point| point.value);
    // The holdings row list names the gaps of its own valuation, not the range's:
    // a holding whose first price is today is priced, though earlier days were not.
    let mut end_gaps = Gaps::default();
    let holdings = holdings_of(&book, input, total, &mut end_gaps);
    Ok(Report {
        twr_percent: twr(&points),
        xirr_percent: xirr(input, &points, &pairs, &mut gaps),
        points,
        benchmark_percent,
        benchmark,
        cash_value: cash_value_of(&book, input),
        allocation: allocation_of(&book, input, &mut gaps),
        holdings,
        unpriced_instruments: gaps.instruments.into_iter().collect(),
        unpriced_currencies: gaps.currencies.into_iter().collect(),
        unpriced_instruments_at_end: end_gaps.instruments.into_iter().collect(),
        unpriced_currencies_at_end: end_gaps.currencies.into_iter().collect(),
    })
}

/// Where valuation had to use zero.
#[derive(Debug, Default)]
struct Gaps {
    instruments: BTreeSet<i64>,
    currencies: BTreeSet<String>,
}

/// The value of `book` at the close of `day`, in the base currency.
fn value_of(book: &Book, input: &Input<'_>, day: Date, gaps: &mut Gaps) -> Decimal {
    let mut total = Decimal::ZERO;
    for state in book.accounts.values() {
        if !state.cash.is_zero() {
            match to_base(
                input.market,
                state.cash,
                &state.currency,
                input.base_currency,
                day,
            ) {
                Some(cash) => total += cash,
                None => {
                    gaps.currencies.insert(state.currency.clone());
                }
            }
        }
        for (instrument, holding) in &state.holdings {
            let Some(close) = close_on(input.market, *instrument, day) else {
                gaps.instruments.insert(*instrument);
                continue;
            };
            let Some(currency) = input.market.currencies.get(instrument) else {
                gaps.instruments.insert(*instrument);
                continue;
            };
            let value = holding.quantity * close;
            match to_base(input.market, value, currency, input.base_currency, day) {
                Some(value) => total += value,
                None => {
                    gaps.currencies.insert(currency.clone());
                }
            }
        }
    }
    total
}

/// What every account holds at the close of `input.to`, valued in the base currency.
fn holdings_of(
    book: &Book,
    input: &Input<'_>,
    total: Decimal,
    gaps: &mut Gaps,
) -> Vec<HoldingValue> {
    let day = input.to;
    let previous = day.yesterday().ok();
    let before_book = previous
        .and_then(|yesterday| book::read_until(input.accounts, input.transactions, yesterday).ok());
    let mut rows = Vec::new();
    for (account_id, state) in &book.accounts {
        // Cash is part of the report's value, so a missing rate names the currency
        // here too, even though cash has no row of its own.
        if !state.cash.is_zero()
            && to_base(
                input.market,
                state.cash,
                &state.currency,
                input.base_currency,
                day,
            )
            .is_none()
        {
            gaps.currencies.insert(state.currency.clone());
        }
        for (instrument, holding) in &state.holdings {
            let Some(close) = close_on(input.market, *instrument, day) else {
                gaps.instruments.insert(*instrument);
                continue;
            };
            let Some(currency) = input.market.currencies.get(instrument) else {
                gaps.instruments.insert(*instrument);
                continue;
            };
            let own = holding.quantity * close;
            let Some(value) = to_base(input.market, own, currency, input.base_currency, day) else {
                gaps.currencies.insert(currency.clone());
                continue;
            };
            let account_value = to_base(input.market, own, currency, &state.currency, day);
            // Today's change covers only the units held through the day, so a buy or
            // sale on the latest day does not read as a price move.
            let previous_value = previous.and_then(|yesterday| {
                let before = close_on(input.market, *instrument, yesterday)?;
                // An unreadable book is no move at all, not a zero move.
                let before_book = before_book.as_ref()?;
                let yesterday_quantity = before_book
                    .accounts
                    .get(account_id)
                    .and_then(|state| state.holdings.get(instrument))
                    .map_or(Decimal::ZERO, |holding| holding.quantity);
                let units = yesterday_quantity.min(holding.quantity);
                let own = units * before;
                let value = to_base(input.market, own, currency, input.base_currency, yesterday)?;
                Some((value, before, units))
            });
            let day_change_value = previous_value.and_then(|(before_value, _, units)| {
                let now = units * close;
                let now = to_base(input.market, now, currency, input.base_currency, day)?;
                Some(now - before_value)
            });
            // The percent follows the same converted values as the change, so a
            // currency move between the two days is part of the move, not hidden.
            let day_change_percent = previous_value
                .filter(|(before, _, units)| *before > Decimal::ZERO && *units > Decimal::ZERO)
                .and_then(|(before, _, _)| {
                    day_change_value.and_then(|change| change.checked_div(before))
                })
                .map(|ratio| ratio * Decimal::from(100));
            rows.push(HoldingValue {
                account_id: *account_id,
                instrument_id: *instrument,
                quantity: holding.quantity,
                value,
                account_value,
                account_currency: state.currency.clone(),
                weight_percent: Decimal::ZERO,
                day_change_value,
                day_change_percent,
                cost_basis: holding.cost_basis,
                average_cost: holding.average_cost(),
                average_cost_instrument: holding
                    .average_cost()
                    .and_then(|cost| to_base(input.market, cost, &state.currency, currency, day)),
                unrealised: account_value.map(|value| value - holding.cost_basis),
            });
        }
    }
    rows.sort_by(|left, right| {
        right
            .value
            .cmp(&left.value)
            .then(left.instrument_id.cmp(&right.instrument_id))
            .then(left.account_id.cmp(&right.account_id))
    });
    // Overdrawn cash makes the net value smaller than the holdings, and an
    // overdrawn portfolio can even have a negative net value. Counting the
    // debt would flip or inflate the shares, so the denominator is the larger
    // of the net value and the holdings' value.
    let holdings: Decimal = rows
        .iter()
        .filter(|row| row.value > Decimal::ZERO)
        .map(|row| row.value)
        .sum();
    let denominator = total.max(holdings);
    if denominator > Decimal::ZERO {
        for row in &mut rows {
            // A negative value (a provider's bad close) has no share, matching
            // the allocation's clamp, so the percent stays within 0 and 100.
            if row.value > Decimal::ZERO {
                row.weight_percent = row.value / denominator * Decimal::from(100);
            }
        }
    }
    rows
}

/// The net external flow of `day`, positive for money arriving.
///
/// A deposit or withdrawal moves cash; a transfer row with no partner moves
/// units across the book's edge and is valued by [`transfer_value`].
fn flow_of(input: &Input<'_>, day: Date, pairs: &TransferPairs, gaps: &mut Gaps) -> Decimal {
    let mut flow = Decimal::ZERO;
    for transaction in input.transactions {
        if transaction.date != day {
            continue;
        }
        let value = match transaction.kind {
            Kind::Deposit | Kind::Withdrawal => cash_flow(input, transaction, gaps),
            Kind::TransferIn | Kind::TransferOut if !pairs.is_paired(transaction.id) => {
                transfer_value(input, transaction, day, gaps)
            }
            _ => continue,
        };
        if let Some(value) = value {
            flow += value;
        }
    }
    flow
}

/// The cash a deposit or withdrawal moves into or out of the portfolio, in the
/// base currency: positive when it arrives.
fn cash_flow(input: &Input<'_>, transaction: &Transaction, gaps: &mut Gaps) -> Option<Decimal> {
    let account = account_of(input, transaction.account_id)?;
    let amount = cash_moved(transaction, account, gaps)?;
    let amount = if transaction.kind == Kind::Deposit {
        amount
    } else {
        -amount
    };
    let Some(value) = to_base(
        input.market,
        amount,
        &account.currency,
        input.base_currency,
        transaction.date,
    ) else {
        gaps.currencies.insert(account.currency.clone());
        return None;
    };
    Some(value)
}

/// The external value of an unpaired transfer, in the base currency, positive
/// when units arrive.
///
/// A transfer in is valued at the price its row states, through its `fx_rate`
/// into the account's currency. A transfer out is valued at the day's close,
/// the value the valuation stopped holding; the engine ignores a stated price
/// for it too, so a move is never read as a return.
fn transfer_value(
    input: &Input<'_>,
    transaction: &Transaction,
    day: Date,
    gaps: &mut Gaps,
) -> Option<Decimal> {
    let quantity = transaction.quantity?;
    if transaction.kind == Kind::TransferOut {
        let instrument = transaction.instrument_id?;
        let Some(close) = close_on(input.market, instrument, day) else {
            gaps.instruments.insert(instrument);
            return None;
        };
        let Some(currency) = input.market.currencies.get(&instrument) else {
            gaps.instruments.insert(instrument);
            return None;
        };
        let Some(value) = to_base(
            input.market,
            quantity.checked_mul(close)?,
            currency,
            input.base_currency,
            day,
        ) else {
            gaps.currencies.insert(currency.clone());
            return None;
        };
        return Some(-value);
    }
    let price = transaction.price?;
    let account = account_of(input, transaction.account_id)?;
    let amount = quantity.checked_mul(price)?;
    let amount = if transaction.currency == account.currency {
        amount
    } else {
        let rate = transaction.fx_rate.filter(|rate| *rate > Decimal::ZERO);
        let Some(rate) = rate else {
            gaps.currencies.insert(transaction.currency.clone());
            return None;
        };
        amount.checked_mul(rate)?
    };
    let Some(value) = to_base(
        input.market,
        amount,
        &account.currency,
        input.base_currency,
        day,
    ) else {
        gaps.currencies.insert(account.currency.clone());
        return None;
    };
    Some(value)
}

/// The account a transaction belongs to.
fn account_of<'i>(input: &'i Input<'_>, id: i64) -> Option<&'i Account> {
    input.accounts.iter().find(|account| account.id == id)
}

/// The cash a deposit or withdrawal moves in its account's currency, as the book
/// records it: fees included, and a foreign amount converted at its `fx_rate`. A
/// fee is therefore part of the period's return, not external money.
fn cash_moved(transaction: &Transaction, account: &Account, gaps: &mut Gaps) -> Option<Decimal> {
    let amount = transaction.amount?;
    let net = match transaction.kind {
        Kind::Deposit => amount.checked_sub(transaction.fee)?,
        Kind::Withdrawal => amount.checked_add(transaction.fee)?,
        _ => return None,
    };
    if transaction.currency == account.currency {
        return Some(net);
    }
    match transaction.fx_rate {
        Some(rate) if rate > Decimal::ZERO => net.checked_mul(rate),
        _ => {
            gaps.currencies.insert(transaction.currency.clone());
            None
        }
    }
}

/// Units of `currency` per euro; the euro is the table's own unit.
fn per_eur(day: &BTreeMap<String, Decimal>, currency: &str) -> Option<Decimal> {
    if currency == "EUR" {
        Some(Decimal::ONE)
    } else {
        day.get(currency).copied()
    }
}

/// The newest close of `instrument` on or before `day`.
fn close_on(market: &Market, instrument: i64, day: Date) -> Option<Decimal> {
    let closes = market.prices.get(&instrument)?;
    let index = closes.partition_point(|close| close.date <= day);
    index.checked_sub(1).map(|index| closes[index].value)
}

/// The ECB day on or before `day`.
fn fx_on(market: &Market, day: Date) -> Option<&BTreeMap<String, Decimal>> {
    let index = market.fx.partition_point(|(date, _)| *date <= day);
    (index > 0).then(|| &market.fx[index - 1].1)
}

/// `amount` in `currency` valued in `base` on `day`.
fn to_base(
    market: &Market,
    amount: Decimal,
    currency: &str,
    base: &str,
    day: Date,
) -> Option<Decimal> {
    if currency == base {
        return Some(amount);
    }
    let day_rates = fx_on(market, day)?;
    let rate = per_eur(day_rates, currency)?;
    let base_rate = per_eur(day_rates, base)?;
    amount.checked_div(rate)?.checked_mul(base_rate)
}

/// The time-weighted return in percent, chaining each day's return.
fn twr(points: &[Point]) -> Option<Decimal> {
    if points.len() < 2 {
        return None;
    }
    let mut growth = 1.0f64;
    for pair in points.windows(2) {
        let (start, end) = (as_f64(pair[0].value), as_f64(pair[1].value));
        if start > 0.0 {
            growth *= (end - as_f64(pair[1].flow)) / start;
        }
    }
    percent(growth - 1.0)
}

/// The money-weighted return in percent, solved by scanning for a sign change and
/// bisecting.
fn xirr(
    input: &Input<'_>,
    points: &[Point],
    pairs: &TransferPairs,
    gaps: &mut Gaps,
) -> Option<Decimal> {
    let start = points.first()?.value;
    let end = points.last()?.value;
    let mut flows: Vec<(i64, f64)> = Vec::new();
    if start > Decimal::ZERO {
        flows.push((0, -as_f64(start)));
    }
    for transaction in input.transactions {
        if transaction.date <= input.from || transaction.date > input.to {
            continue;
        }
        // XIRR takes the investor's side: money paid in is negative, money taken
        // out positive. An arriving transfer is an investment and a leaving one a
        // return of money, so each takes the deposit or withdrawal sign.
        let value = match transaction.kind {
            Kind::Deposit | Kind::Withdrawal => {
                cash_flow(input, transaction, gaps).map(|value| -value)
            }
            Kind::TransferIn | Kind::TransferOut if !pairs.is_paired(transaction.id) => {
                transfer_value(input, transaction, transaction.date, gaps).map(|value| -value)
            }
            _ => continue,
        };
        let Some(value) = value else {
            continue;
        };
        let days = input
            .from
            .until(transaction.date)
            .map_or(0, |span| i64::from(span.get_days()));
        flows.push((days, as_f64(value)));
    }
    if end > Decimal::ZERO {
        let days = input
            .from
            .until(input.to)
            .map_or(0, |span| i64::from(span.get_days()));
        flows.push((days, as_f64(end)));
    }
    if flows.len() < 2 || !has_both_signs(&flows) {
        return None;
    }
    let root = solve(&flows)?;
    percent(root)
}

/// Whether the flows have at least one of each sign.
fn has_both_signs(flows: &[(i64, f64)]) -> bool {
    flows.iter().any(|(_, flow)| *flow < 0.0) && flows.iter().any(|(_, flow)| *flow > 0.0)
}

/// Finds a rate where the net present value of `flows` is zero. The scan is dense
/// near zero and moves on a widening grid for the very high rates a short range
/// with an ordinary gain implies.
fn solve(flows: &[(i64, f64)]) -> Option<f64> {
    let mut low = None;
    let mut high = None;
    let mut previous: Option<(f64, f64)> = None;
    let rates = (-200..=1000).map(|step| f64::from(step) / 100.0).chain([
        20.0,
        50.0,
        100.0,
        1_000.0,
        10_000.0,
        100_000.0,
        1_000_000.0,
    ]);
    for rate in rates {
        let value = npv(flows, rate);
        if !value.is_finite() {
            continue;
        }
        if value == 0.0 {
            return Some(rate);
        }
        if let Some((last_rate, last_value)) = previous
            && last_value.signum() != value.signum()
        {
            low = Some(last_rate);
            high = Some(rate);
            break;
        }
        previous = Some((rate, value));
    }
    let (mut low, mut high) = (low?, high?);
    for _ in 0..200 {
        let mid = f64::midpoint(low, high);
        let value = npv(flows, mid);
        let low_value = npv(flows, low);
        if value.signum() == low_value.signum() {
            low = mid;
        } else {
            high = mid;
        }
    }
    Some(f64::midpoint(low, high))
}

/// Net present value of `flows`, discounted from `day` days after the start.
#[expect(
    clippy::cast_precision_loss,
    reason = "a day count is far below 2^53, so f64 holds it exactly"
)]
fn npv(flows: &[(i64, f64)], rate: f64) -> f64 {
    flows
        .iter()
        .map(|(days, flow)| {
            let exponent = (*days as f64) / 365.0;
            flow / (1.0 + rate).powf(exponent)
        })
        .sum()
}

/// The benchmark series, normalized to 100 at the range's start.
fn benchmark_of(input: &Input<'_>) -> (Vec<BenchmarkPoint>, Option<Decimal>) {
    let Some(instrument) = input.benchmark else {
        return (Vec::new(), None);
    };
    let Some(currency) = input.market.currencies.get(&instrument) else {
        // A benchmark without a price is not a holding gap; the series is simply
        // absent, and the report already says so by leaving the benchmark empty.
        return (Vec::new(), None);
    };
    let Some(first) = close_on(input.market, instrument, input.from) else {
        return (Vec::new(), None);
    };
    let Some(first) = to_base(
        input.market,
        first,
        currency,
        input.base_currency,
        input.from,
    ) else {
        // A missing benchmark rate leaves the series empty; it never enters
        // the portfolio's own gap lists.
        return (Vec::new(), None);
    };
    if first <= Decimal::ZERO {
        return (Vec::new(), None);
    }
    let mut points = Vec::new();
    let mut day = input.from;
    loop {
        if let Some(close) = close_on(input.market, instrument, day)
            && let Some(value) = to_base(input.market, close, currency, input.base_currency, day)
        {
            points.push(BenchmarkPoint {
                date: day,
                value: (value / first * Decimal::from(100)).round_dp(4),
            });
        }
        if day == input.to {
            break;
        }
        let Ok(next) = day.tomorrow() else {
            break;
        };
        day = next;
    }
    let percent = points
        .last()
        .map(|point| (point.value - Decimal::from(100)).round_dp(4));
    (points, percent)
}

/// Account cash at the close of the range, in the base currency; `None` when
/// a cash balance has no rate.
fn cash_value_of(book: &Book, input: &Input<'_>) -> Option<Decimal> {
    let mut total = Decimal::ZERO;
    for state in book.accounts.values() {
        if state.cash.is_zero() {
            continue;
        }
        total += to_base(
            input.market,
            state.cash,
            &state.currency,
            input.base_currency,
            input.to,
        )?;
    }
    Some(total)
}

/// The allocation at the close of the range, by asset class and region.
fn allocation_of(book: &Book, input: &Input<'_>, gaps: &mut Gaps) -> Allocation {
    let mut classes: BTreeMap<String, Decimal> = BTreeMap::new();
    let mut regions: BTreeMap<String, Decimal> = BTreeMap::new();
    for state in book.accounts.values() {
        if !state.cash.is_zero() {
            match to_base(
                input.market,
                state.cash,
                &state.currency,
                input.base_currency,
                input.to,
            ) {
                Some(cash) => {
                    *classes.entry("cash".to_owned()).or_default() += cash;
                    *regions.entry("global".to_owned()).or_default() += cash;
                }
                None => {
                    gaps.currencies.insert(state.currency.clone());
                }
            }
        }
        for (instrument, holding) in &state.holdings {
            let value = close_on(input.market, *instrument, input.to)
                .zip(input.market.currencies.get(instrument))
                .and_then(|(close, currency)| {
                    to_base(
                        input.market,
                        holding.quantity * close,
                        currency,
                        input.base_currency,
                        input.to,
                    )
                });
            let Some(value) = value else {
                gaps.instruments.insert(*instrument);
                continue;
            };
            let info = input.instruments.get(instrument);
            let class = info.map_or("other", |info| info.asset_class.as_str());
            let region = info.map_or("other", |info| info.region.as_str());
            *classes.entry(class.to_owned()).or_default() += value;
            *regions.entry(region.to_owned()).or_default() += value;
        }
    }
    let targets = input.targets;
    Allocation {
        asset_class: shares(classes, targets.map(|targets| &targets.asset_class)),
        region: shares(regions, targets.map(|targets| &targets.region)),
    }
}

/// Turns values into weighted shares with their targets. A target with no value
/// is still shown, at zero, so its drift stays visible.
fn shares(
    mut values: BTreeMap<String, Decimal>,
    targets: Option<&BTreeMap<String, Decimal>>,
) -> Vec<Share> {
    if let Some(targets) = targets {
        for key in targets.keys() {
            values.entry(key.clone()).or_insert(Decimal::ZERO);
        }
    }
    // Shares are taken over the invested value only: an overdrawn cash bucket
    // shows no share rather than a negative one, and the shares stay 0 to 100.
    // With an all-positive book this is the same denominator as the holding
    // rows; a negative row or bucket can make the two diverge.
    let invested: Decimal = values
        .values()
        .filter(|value| **value > Decimal::ZERO)
        .copied()
        .sum();
    let mut shares: Vec<Share> = values
        .iter()
        .map(|(key, value)| {
            let weight = if *value > Decimal::ZERO && invested > Decimal::ZERO {
                (*value / invested * Decimal::from(100)).round_dp(4)
            } else {
                Decimal::ZERO
            };
            let target = targets.and_then(|targets| targets.get(key).copied());
            Share {
                key: key.clone(),
                value: *value,
                weight_percent: weight,
                target_percent: target,
                drift_pp: target.map(|target| (weight - target).round_dp(4)),
            }
        })
        .collect();
    shares.sort_by(|left, right| {
        right
            .value
            .cmp(&left.value)
            .then_with(|| left.key.cmp(&right.key))
    });
    shares
}

/// A decimal as `f64`, which is enough for a rate reported to two decimals.
fn as_f64(value: Decimal) -> f64 {
    value.to_string().parse().unwrap_or_default()
}

/// `ratio` as a percentage, when it is a finite number.
fn percent(ratio: f64) -> Option<Decimal> {
    if !ratio.is_finite() {
        return None;
    }
    Decimal::from_f64_retain(ratio * 100.0).map(|value| value.round_dp(4))
}
