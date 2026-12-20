# Formulas and formula alerts

Formulas are named expressions over one portfolio or one holding. A formula can
show as a custom metric, raise an alert when it is true, or do both. The
language is intentionally small: numbers, booleans, and text, with no loops,
variables, dates, network access, or user-defined functions. The same snapshot
and inputs always produce the same value.

Owners and editors create and change formulas; every portfolio member reads
them. A portfolio holds at most 50 formulas, a name is 1 to 80 characters and
unique in its portfolio, a description is at most 500 characters, and an
expression is at most 2,000 characters with an evaluation budget of 10,000
steps.

## Language

Types are number (a decimal), boolean, and text. Grammar, lowest to highest
precedence:

- `or`
- `and`
- `==`, `!=`, `<`, `<=`, `>`, `>=` (numbers or text of the same type)
- `+`, `-`
- `*`, `/`, `%`
- unary `-`, `not`
- literals (`1`, `2.5`, `"text"`, `true`, `false`), field names, function
  calls, and parentheses

`if(condition, then, else)` picks one branch lazily; both branches must have the
same type. Division by zero, overflow, and an exceeded step budget are errors.

Functions:

- `abs(number)`
- `min(number, number, ...)`, `max(number, number, ...)`
- `round(number, places)`: `places` is an integer literal from 0 to 8
- `if(condition, then, else)`
- Portfolio scope only: `portfolio.asset_class_weight("equity")`,
  `portfolio.region_weight("europe")`,
  `portfolio.asset_class_drift("equity")`,
  `portfolio.region_drift("europe")`, `portfolio.max_weight()`,
  `portfolio.top_weight(n)` (`n` largest weights, rounded down)

The asset-class keys are `equity`, `bond`, `cash`, `real_estate`, `commodity`,
`crypto`, and `other`; the region keys are `europe`, `north_america`, `asia`,
`emerging`, `global`, and `other`. The weight functions match these keys
exactly and return zero for an unknown key. A drift function needs a target for
its key: a key with no target, including an unknown one, makes the whole
formula unavailable.

## Portfolio fields

All monetary values are in the portfolio's base currency.

- `portfolio.total_value`, `portfolio.cash_value`,
  `portfolio.invested_value`. The total is the portfolio value; the cash is
  the counted cash only, from savings and cash accounts and from any account
  set to count its cash.
- `portfolio.day_change_value`, `portfolio.day_change_percent`
- `portfolio.holdings_count`
- `portfolio.twr_percent`, `portfolio.xirr_percent`,
  `portfolio.benchmark_percent`, `portfolio.benchmark_gap_pp`
- `portfolio.base_currency` (text)
- `portfolio.asset_class_weight("equity")`, `portfolio.region_weight("europe")`
- `portfolio.asset_class_drift("equity")`, `portfolio.region_drift("europe")`
- `portfolio.max_weight()`, `portfolio.top_weight(n)`

TWR, XIRR, the benchmark, and the benchmark gap cover the last 365 days,
matching the drawdown alert; the metric and the alert always agree. Percent
fields are 0 to 100.

## Holding fields

A holding formula runs once per position of the instrument it is shown against.
Monetary suffixes name the currency: `_base` is the portfolio's, `_account` the
account's, and `_instrument` the instrument's. The type checker cannot see
currency, so mixing units is the author's responsibility.

- `holding.value_base`, `holding.weight_percent`
- `holding.day_change_value_base`, `holding.day_change_percent`
- `holding.quantity`, `holding.unrealised_percent` (unavailable when the cost
  basis is zero)
- `holding.cost_basis_account`, `holding.average_cost_account`,
  `holding.unrealised_account`
- `holding.average_cost_instrument`, `holding.latest_price`
- `holding.account_currency`, `holding.instrument_currency` (text)
- `holding.instrument_kind`, `holding.asset_class`, `holding.region` (text)
- `holding.fall_from_peak_percent`: how far the instrument's latest close sits
  below its highest close in the last five years, in percent of that peak. It
  is measured on the instrument's own prices, so a currency move is never read
  as a fall, and it is unavailable when the window holds no positive close.
- `holding.reason_broken` (boolean): true while the owner has marked the
  reason for holding the instrument broken.

A referenced field with no value — a missing price or exchange rate, no TWR,
and so on — makes the whole formula unavailable with a reason. Missing data is
never treated as zero.

## Examples

```text
portfolio.cash_value / portfolio.total_value * 100 > 20
round(portfolio.twr_percent - portfolio.benchmark_percent, 1) > 2
portfolio.asset_class_drift("equity") < -10
portfolio.max_weight() > 25

holding.weight_percent > 10 and holding.unrealised_percent < 0
holding.quantity * holding.latest_price > 5000
```

The first four are portfolio formulas; the last two are holding formulas.

## Sell-rule templates

The formula editor on a holding offers three ready-made rules. A template only
fills the form; saving stores an ordinary formula the owner can edit or switch
off. Saffron warns and never sells.

| Rule | Expression |
|------|------------|
| Fall from peak | `holding.fall_from_peak_percent >= 20` |
| Weight cap | `holding.weight_percent > 10` |
| Broken reason | `holding.reason_broken` |

The lines above are the starting points, not fixed law: the fall and the cap
are thresholds the owner can change in the expression. The fall rule does not
fire on a holding with no stored peak, and the weight cap fires on no holding
while the portfolio has an unpriced one; the broken-reason rule reads no price
and is unaffected.

## Metrics and alerts

A formula with "show as metric" on appears on the overview (portfolio scope)
or on each holding's page (holding scope). Number shows two decimals, percent
shows two decimals and a percent sign, and currency shows the portfolio's base
currency. An unavailable value shows its reason.

A formula with an alert shows a rule in the formula editor. The alert pass runs
with the other rules after 22:00 in `SAFFRON_TIMEZONE`; a portfolio formula
raises one alert when it is true, and a holding formula raises one per matching
instrument. The existing 24-hour cooldown applies, and the alert carries the
rule's grade (`info` unless asked otherwise; a sell-rule template asks
`act`). A formula that is missing data, fails, or does not evaluate to true
or false is skipped and logged; it never fires on a zero substitute. Alert text
names the formula and, for a holding match, the instrument.

A formula can be both a metric and an alert. Deleting it removes its alert rule
and that rule's alert history.

## AI suggestions

The formula editor's "Ask AI" box sends the field and function reference and
your request to the configured AI provider; no portfolio amounts or holdings
are sent. The reply's expression is checked before it returns, and the
suggestion is never saved on its own. The call is logged with purpose
`formula` and counts against the monthly AI budget.

## API

The routes sit under `/api/portfolios/{portfolio_id}` and follow the portfolio
permissions: reads for members, writes for owners and editors.

```sh
curl http://localhost:8640/api/portfolios/1/formulas -b cookies.txt

curl -X POST http://localhost:8640/api/portfolios/1/formulas \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt \
  -d '{"name":"Cash share","scope":"portfolio","expression":"portfolio.cash_value / portfolio.total_value * 100","format":"percent","show_as_metric":true}'
```

- `GET /formulas?instrument_id={id}`: the definitions and the values they read
  now; `instrument_id` supplies the holdings for holding formulas.
- `POST /formulas`, `PATCH /formulas/{formula_id}`,
  `DELETE /formulas/{formula_id}`.
- `POST /formulas/preview` with `{scope, expression, instrument_id}`: checks
  and evaluates an unsaved expression.
- `POST /formulas/suggest` with `{request, scope, format}`: the AI suggestion.
- `GET /formulas/schema`: each scope's fields and function signatures.

A refused change answers a field-level error such as `invalid_expression`,
`unknown_field`, `type_mismatch`, `formula_too_long`, or `formula_limit`; a
duplicate name is 409 `duplicate_name`.
