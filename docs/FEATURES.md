# Saffron feature guide

This is the detailed reference behind the README: every alert rule, the news
sources, the tax rules, the AI features, discovery, and the MCP endpoint, with
the API recipes for each. The README covers installation and management.

Every browser-style write to `/api` must carry the configured origin in its
`Origin` header, so the examples below send `http://localhost:8640`; with an
HTTPS address, send that address in both the URL and the `Origin` header
instead. Reads need no origin, and the MCP endpoint authenticates with its
bearer token alone.

- [Overview](#overview)
- [Prices and exchange rates](#prices-and-exchange-rates)
- [Alerts](#alerts)
- [Market signals](#market-signals)
- [Formulas and formula alerts](#formulas-and-formula-alerts)
- [Alert pushes through ntfy](#alert-pushes-through-ntfy)
- [Alert grades](#alert-grades)
- [Risk-level and outlook alerts](#risk-level-and-outlook-alerts)
- [News sources](#news-sources)
- [News impact](#news-impact)
- [Finnish tax estimate](#finnish-tax-estimate)
- [What selling would cost](#what-selling-would-cost)
- [Data odds](#data-odds)
- [Fund breakdowns](#fund-breakdowns)
- [Exposure map](#exposure-map)
- [Risk figures](#risk-figures)
- [Weekly risk review](#weekly-risk-review)
- [Stress tests](#stress-tests)
- [Holding reasons](#holding-reasons)
- [World events](#world-events)
- [AI calls and track record](#ai-calls-and-track-record)
- [AI outlooks](#ai-outlooks)
- [Daily digest and ask box](#daily-digest-and-ask-box)
- [Discovery](#discovery)
- [AI web search](#ai-web-search)
- [MCP for AI agents](#mcp-for-ai-agents)
- [AI provider](#ai-provider)
- [Setting up without the browser](#setting-up-without-the-browser)

## Overview

The overview shows the portfolio value, today's change, its TWR and XIRR
over the chosen range, the gap to the benchmark, the indexed chart, the holdings
table, the allocation against your targets, and the exposure map. Every figure
carries an info button with a plain-language explanation of what it is and how
it is computed; the text is static, needs no AI call, and closes on Escape or
an outside click.

The range picker (YTD, 1M, 3M, 1Y, all) sets the window for TWR, XIRR, the
benchmark gap, and the chart; today's change always compares the latest close
with the previous one.

The portfolio value is what the holdings are worth. An account's cash counts in
it only when the account is set to count its cash: the setting is off for a new
account, so a buy recorded without the deposit that paid for it adds the
holding's value instead of overdrawing the cash. A savings or cash account holds
nothing but cash and always counts it. Turning the setting on or off recomputes
the account's whole history.

The setting starts off for an account that existed before it, too. After the
upgrade, an account whose deposits are recorded leaves its cash out of the
value, and its returns move by its buys and sales, until its "Count this
account's cash in the portfolio value" switch on the Holdings page is turned
on.

Money put in or taken out is external, never investment return: TWR removes it
from the period's growth and XIRR takes it as dated cash flows. Where an
account's cash counts, money moves by deposit and withdrawal; its trades and
income only move value between its cash and its holdings. Where it does not, a
buy is money put in (its cost with the fee), a sale money taken out (its
proceeds after the fee), a dividend or interest is paid out as return, and a
standalone fee is money put in that the value never receives, so it lowers the
return; its deposits and withdrawals change nothing. A sale's proceeds therefore
leave the value until a new buy is recorded. The equity savings tax reads an
account's deposits and cash whatever the setting says.

An unpaired transfer in counts at the price its row states; an unpaired
transfer out counts at the day's close, the value the portfolio stopped
holding. A transfer out paired with a transfer in of the same instrument and
quantity on the same day stays inside the book and is no flow at all.

An owner or editor changes the setting on the Holdings page or through the
API; the change is audited. A savings or cash account refuses
`"tracks_cash": false` with 400 `cash_always_counts`, and a request with
neither a name nor the setting answers 400 `nothing_to_change`:

```sh
curl -X PATCH http://localhost:8640/api/portfolios/1/accounts/3 \
  -H 'Content-Type: application/json' -b cookies.txt \
  -d '{"tracks_cash": true}'
```

## Prices and exchange rates

Stocks and ETFs refresh during their exchange window, funds get their NAV in the
evening, and the ECB reference rates arrive once each working day. A fund's
evening NAV comes from FT, and from OP's own public fund list for a fund OP
carries (the "Use OP fund data" switch, on by default). An instrument no
provider lists can be added by hand in the instrument picker, with a name,
kind, currency, and an optional ISIN; it has no provider listing, and its page
takes a price by hand for a chosen day. A price entered by hand is never
replaced by a provider for that day. A Yahoo-listed instrument's daily closes
are backfilled up to twenty years in ten-year chunks: the first ticks after an
upgrade extend existing instruments too, and each tick asks for the next older
chunk from the oldest provider close already stored, so a restart resumes where
it stopped. A fund carried only by FT or OP keeps its shorter history. When a
fund misses weekdays between two prices of the last year, its next refresh asks
FT for them while the FT switch is on; a day that has a price keeps it.

OP and FT find a fund by its ISIN, so a fund added by name or symbol has only
Yahoo's price until its ISIN is known. Its page then offers an ISIN field: Saffron
looks the ISIN up at OP and FT, as far as their switches are on, names the fund
it found, and saves the ISIN once you confirm it. The fund's transactions stay
as they are. An ISIN that no source lists, that another instrument has, or that
is priced in another currency is refused, and a saved ISIN cannot be changed.

An administrator can ask for every listing now instead of waiting for its slot,
and the answer names each instrument that got no usable price; the scheduled
tick keeps its own windows:

```sh
curl -X POST http://localhost:8640/api/prices/refresh \
  -H 'Origin: http://localhost:8640' -b cookies.txt
```

## Alerts

A portfolio's rules watch one condition each — a price above or below, a
holding's daily move, the portfolio's drawdown, an asset class's drift, a
holding's concentration, a stale price, a news item's impact, or one of the two
market signals — and a rule raises at most one alert per 24 hours. The daily
pass runs after 22:00 in `SAFFRON_TIMEZONE`; a day the server was down through
is caught up at the first tick of the day after it, so a restart does not lose
a day's alerts. An
evaluation can also be asked for by hand, without touching the day's mark:

```sh
curl -X POST http://localhost:8640/api/portfolios/1/alerts/run \
  -H 'Origin: http://localhost:8640' -b cookies.txt
```

## Market signals

Every portfolio starts with two market rules of its own. One watches the
portfolio's benchmark (its chosen one, or the default) and fires when it has
fallen at least 7% from its close five trading days earlier. The other watches
the CBOE volatility index (`^VIX`) and fires when it closes above 30. Both are
ordinary rules: their thresholds are edited in the alert panel, they can be
switched off, and they follow the same 24-hour cooldown. Both start at grade
`act`, so a fired signal reaches the phone.

The reading ends at the newest close before today, so a dip that recovers by
the close is not a fall, and the index is read the same way. A portfolio with no
stored benchmark closes, and an installation whose provider gives no `^VIX`
close, raise nothing for that signal rather than an error. A benchmark whose
newest close is more than a week old raises nothing either, so a stalled refresh
does not keep repeating an old fall. The benchmark is the portfolio's chosen
one, or the default fund when none was chosen.

The index is read from a stored `^VIX` instrument while its close is fresh, and
from the provider's own series otherwise, as the stand-in indexes are. That
series is fetched once a day and shared by every portfolio. A second rule of
the same signal is refused, so one signal never fires twice for one portfolio;
deleting it and adding it again brings it back with the threshold chosen, and a
portfolio is stored together with its two signals, so it never lacks one.

## Formulas and formula alerts

A formula is a safe expression over one portfolio or one holding. It can show
as a custom metric on the overview or a holding's page, raise an alert when it
is true, or do both; a formula alert uses the same inbox, grade, 22:00 pass,
and 24-hour cooldown as the typed rules, and starts at grade `info`. Owners
and editors write them; every member reads. The editor offers a server-checked
preview, the scope's field and function reference, and an AI request that
fills the expression but never saves on its own.

A new holding formula can start from one of three ready-made sell rules: a
fall from the peak (20% or more below the highest close in five years), a
weight cap (more than 10% of the portfolio), and a broken reason. A template
only fills the form with its name, its description, its format, its line, and
its alert at grade `act`; saving stores an ordinary formula the owner can
change or switch off. Saffron warns and never sells. The fall rule skips a
holding with no stored peak, and the weight cap skips every holding while the
portfolio has an unpriced one, because the share cannot be measured; the
broken-reason rule reads no price and fires either way.

The full reference — the language, every field and function, the 2,000
character and 50 formula limits, the one-year performance window, and the API
recipes — is in [`FORMULAS.md`](FORMULAS.md).

## Alert pushes through ntfy

Alerts always land in the in-app inbox. An administrator can also send them to a
phone through [ntfy](https://ntfy.sh): an administrator fills in the server, the
topic, and an optional token under Settings → Installation. The API takes the
same values:

```sh
curl -X PATCH http://localhost:8640/api/settings \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt \
  -d '{"ntfy_url":"https://ntfy.sh","ntfy_topic":"saffron-alerts","ntfy_token":"<optional>"}'
```

The token is sealed with `secret.key`, like the two-factor seeds, and never
comes back from the API. `POST /api/settings/ntfy/test` sends one test message.
Only an alert of grade `act` is pushed (see [Alert grades](#alert-grades)); a
failed push is logged and the alert stays in the inbox.

## Alert grades

Every rule carries a grade that says how far its alerts travel:

| Grade | Reaches |
|-------|---------|
| `info` | the inbox |
| `watch` | the inbox and the daily digest |
| `act` | the inbox, the digest, and the phone |

A new rule starts at its kind's default: the two market signals and a news
impact of 5 are `act`; a news impact below 5, a risk figure turning red, and a
falling outlook are `watch`; a risk figure turning amber and every other kind,
custom formulas included, are `info`. A sell-rule template asks for `act`. Two
kinds carry a second grade: the news-impact rule (impact 5, and lower
impacts) and the risk-level rule (red, and amber); no other kind takes a lower
grade. The alert panel and the formula editor change a rule's grade, and the
API takes `grade` (and `lower_grade` for those two kinds) on `POST` and `PATCH
.../alerts/rules`, and `alert.grade` on a formula.

## Risk-level and outlook alerts

Every portfolio also starts with two more rules, one of each per portfolio.

The risk-level rule watches the [risk figures](#risk-figures) against the
portfolio's own amber and red lines and takes no threshold of its own. The
22:00 pass raises an alert when a figure enters a worse level than the rule
last saw it at: green to amber, amber to red, or green straight to red. A
figure that stays at its level stays quiet, and one that recovers and turns
again alerts again. On its first pass the rule has seen no level yet, so a
figure already amber or red alerts then. The alert names the figure and the
level, carries the figure's value and the line it crossed, and is graded
`watch` for red and `info` for amber unless the rule says otherwise.

The outlook-fall rule is raised when an [AI outlook](#ai-outlooks) is stored,
not by the daily pass, since outlooks are asked for on demand. It reads only
the 1-year chance of a 20% fall, because the longer horizons carry higher odds
by their length alone, and alerts when that chance, in percent, is above the
rule's threshold (50 by default, below 100). The alert names the instrument,
is graded `watch`, and is raised in the portfolio the outlook was asked from.

At most three `act` alerts are pushed in one local day (`SAFFRON_TIMEZONE`),
counted across every portfolio of the installation, since they share one ntfy
topic; a fourth stays in the inbox and the digest. A slot is spent when the
push is attempted, so a push the server refuses still counts, and nothing is
counted while ntfy is not configured. The daily digest lists the `watch` and
`act` alerts of the last 24 hours; `info` alerts stay out of it.

An alert keeps the grade it was raised with, so re-grading a rule does not
rewrite the inbox; the inbox marks the `watch` and `act` alerts. Rules stored
before grades existed took their kind's default, except that a market signal or
news rule whose push was off became `watch`, so nothing started pushing that
did not push before; rules of the other kinds stopped pushing.

## News sources

Saffron fetches company announcements from Nasdaq CNS every hour and general
news from Google News every two hours, for the stocks and ETFs the active
portfolios hold. One Nasdaq run asks from the day of the last successful run —
that day again, because it may have been read only in part — and pages through
a busy market's notices, so up to a week of missed days is caught up. Both are
on by default; an administrator turns either off under Settings → Installation,
and the API takes the same switches:

```sh
curl -X PATCH http://localhost:8640/api/settings \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt \
  -d '{"news_nasdaq":false,"news_google":true}'
```

News older than 90 days is pruned; `GET /api/portfolios/{id}/news` lists the
newest items of a portfolio's held instruments, each with its AI reading when
one exists.

## News impact

With an AI provider configured, a portfolio that carries a `news_impact` alert
rule has its newest unread items analysed once a local day after 06:00, at most
twenty per day. The model returns a short summary, a sentiment, an impact from
1 to 5 on the position, and a confidence; the reading is stored once per item
and portfolio. An impact at or above the rule's threshold (a whole number from
1 to 5) raises one alert through the usual inbox, graded `act` for an impact of
5 and `watch` below it unless the rule says otherwise. A portfolio
carries one news-impact rule; a second is refused with 409 `rule_exists`. The
prompt carries the position value and weight in the portfolio owner's privacy
setting, whoever asks for the run. A portfolio without the rule is not
analysed, so the feature costs nothing until it is turned on. A run can also be
triggered by hand; it reads up to twenty unread items without touching the
day's mark:

```sh
curl -X POST http://localhost:8640/api/portfolios/1/news/impact/run \
  -H 'Origin: http://localhost:8640' -b cookies.txt
```

## Finnish tax estimate

`GET /api/portfolios/{id}/tax?year=YYYY` works out one year's capital income
from the book, following the Finnish rules: each sale's gain under the actual
cost or the deemed acquisition cost (20% of the sale price under ten years,
40% from ten years), whichever deducts more; a Finnish listed company's
dividend at 85% taxable with 25.5% withheld; a fund or ETF distribution as
capital income in full; an equity savings account taxed only through a
withdrawal's or a close's profit share; capital losses carried to the five
following years; and the 1,000 euro small-disposal tests. The 30/34 bands apply
at 30,000 euro; `other_capital_income` places the 34% band without joining the
figures. Every event is converted to EUR at its own day's ECB rate.

The answer covers one portfolio, and its `notices` list what the estimate could
not include, the rules the app does not enforce, and the assumptions it reads —
for example an equity savings account's second open account, units the rules do
not allow inside one, or contributed cash past the 100,000 euro limit. An
equity savings account needs a price for a withdrawal's or a close's fair value;
a missing one is refused with 409 `tax_needs_price`, and a missing currency rate
with 409 `fx_missing`.

The estimate applies the 2026 rules and says so in its notices when it answers
for another year.

## What selling would cost

`GET /api/portfolios/{id}/instruments/{instrument_id}/sell-cost` answers what
selling a number of units of one holding on the run day would cost in tax and
fees.

```sh
curl 'http://localhost:8640/api/portfolios/1/instruments/5/sell-cost?account_id=3&quantity=10&price=20&fee=5' \
  -b cookies.txt
```

The answer gives the proceeds before the fee, the actual and the deemed
acquisition cost of the units, the gain under the better deduction, which
deduction it takes (`actual`, `deemed`, or `mixed`), the tax the sale would add
to the year, the 1,000 euro small-disposal room before and after it, whether
the small-disposal tests leave the sale out of the year, and the lots it would
consume, oldest first. The tax is the marginal one: the year is estimated
twice, with and without the sale, so the bands and the carried losses count,
and it is negative when the sale lowers the year's tax. The sale is not stored,
so the year's other sales decide the room — the sales the estimate covers:
a stored sale of a bond, a cryptocurrency, or another kind outside the estimate
leaves the room as it is.

The request's price and fee are in the account's currency. The units come from
the account's own FIFO lots, and the sale converts at the day's ECB rate, while
each lot's cost converts at its own acquisition day's rate, exactly as a stored
sale is. Every figure in the answer is in euro; its price is one unit in euro,
rounded to cents, so the quantity times it is the proceeds before the fee to
within rounding. The quantity must be positive and the price and fee not
negative; the fee is optional and counts as zero when absent. An optional
`other_capital_income` places the year's other income in the bands, as it does
for the estimate. The account is required and must be an id; a run day outside
the estimate's rule years answers 400 `invalid_year`, and a missing or
malformed `account_id` answers 400 `invalid_sale`. An account the portfolio
does not have answers 404; a quantity past the account's holding answers 409
`not_enough_units`, a sale of an instrument the account holds none of answers
409 `not_held`, and a day without an ECB rate answers 409 `fx_missing`. A sale
the year's estimate would leave out answers 409 `outside_estimate`: a sale
inside an equity savings account, and one of a bond, a cryptocurrency, or
another kind the estimate does not cover.

Each holding page shows these figures in a "What would selling cost?" card,
prefilled with the account's holding and, when the latest close is in the
account's currency, that close, and priced again as the units, price, or fee
change; a holding in several accounts picks the account first. The transaction
form shows the same figures below its fields while a new sale is entered,
priced for today and saying so when the form's day differs from the day the
engine priced, and withholds them while the row is entered in a currency other
than the account's. Editing a stored sale shows no preview, since the book
already holds that sale and the engine would price a second sale on top of it.

## Data odds

An instrument's page shows how its price behaved in the past, over periods of
the same length as a one, three, and five year horizon: how many periods the
stored history holds, the share that ended above where they started, the share
that beat the portfolio's benchmark — the chosen one, or the default one when
no choice is priced — the share that fell 20% or more below
their starting price at some point inside the period, and the best, median, and
worst return. Every stored close starts a period; a period ends at the first
close on or after its calendar anniversary. The figures are price return in the
portfolio's base currency, so dividends are not included. A horizon with no
complete period reads "not enough history for this horizon yet".

When the instrument's own history is shorter than a horizon, a broad index
stands in, chosen by the instrument's asset class and region, and that horizon
says which index it used: "based on \<index\>, not this instrument". An owner
or editor can type another Yahoo ticker for the instrument, or put the default
back; the choice is per instrument. A horizon the instrument's own history
covers never uses the stand-in.

These are past periods, not a forecast: the period count is shown beside every
figure.

## Fund breakdowns

A fund or ETF carries a breakdown of where its money sits: its weight in each
region, each sector, and each currency, and its largest holdings. The breakdown
belongs to the instrument, so every portfolio holding the fund reads the same
one, and any signed-in user may enter it by hand; the write is audited.

```sh
curl -X PUT http://localhost:8640/api/instruments/5/breakdown \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt -d '{
    "regions": [{"key": "north_america", "weight": "70"}, {"key": "europe", "weight": "30"}],
    "sectors": [{"key": "technology", "weight": "100"}],
    "currencies": [{"key": "USD", "weight": "70"}, {"key": "EUR", "weight": "30"}],
    "holdings": [{"key": "Apple Inc.", "weight": "6.35"}]
  }'
```

A region must be one of the regions an instrument can carry (europe,
north_america, asia, emerging, global, other); a currency is a three-letter
uppercase code; a sector and a holding name are free text, up to 64 characters.
The region, sector, and currency weights each must sum to 100% within half a
point, and a body that fails is refused whole, so no partial entry lands. A
holding list is a partial list and has no sum rule; more than 20 are refused,
and any other dimension refuses more than 100 weights.

Each dimension in the body replaces what was stored for it, whatever its
source; a dimension the body leaves out keeps its weights, and an empty list
clears that dimension.

```sh
curl http://localhost:8640/api/instruments/5/breakdown -b cookies.txt
```

The answer carries the four lists, each with its own source (`hand` or `ft`)
and the day that source states, and `not_broken_down`. A fund with no breakdown at all reads `not_broken_down: true`
beside its asset class and region; a dimension with no weights is itself not
broken down, so a fund entered in some dimensions keeps the class and region
fallback for the rest. A body with an unknown field is refused whole,
so a misspelled dimension cannot read as "leave it alone".

Once a day, while the FT provider switch is on, the refresh asks FT markets for
the breakdown of every fund and ETF that has an ISIN: the region weights (folded into Saffron's regions), the sector
weights under FT's names, and the ten largest holdings, each with the day the
page states. The fetch never replaces a dimension entered by hand; a dimension
nobody entered by hand is replaced whole by what FT answers. A failed fetch, or
a fund FT does not hold, or a page whose sector and region tables do not both
read, leaves the stored weights as they are and waits a day before another try. A fuzzy search answer only counts when the fund's ISIN appears
on the security's own FT page, so a match from another fund is never read as
this one's breakdown. FT has no currency table, so currency weights come from a
hand entry alone.

## Exposure map

The overview shows where a portfolio's money sits: its weight by asset class,
region, sector, and currency, the largest companies it holds through its funds,
and the funds it cannot break down.

```sh
curl http://localhost:8640/api/portfolios/1/exposure -b cookies.txt
```

Each holding's value is spread by its stored breakdown, and the portfolio's cash
is its own asset class in the global region and the base currency; the percents
are of the portfolio's value, so the allocation card and the map share one
basis. A fund with a region breakdown
spreads across those regions, and its top holdings add the named companies at
their weight inside the fund, so a company is shown as its share of the whole
portfolio. A fund with no breakdown counts whole in its own asset class and
region and is listed under `not_broken_down` with its share, so a coarse map is
never mistaken for a fine one. A sector with no weights reads `unknown`, and so
does a fund's currency until someone enters one, since no free source publishes
fund currency weights; a stock's currency is its own, and a holding's region
falls back to the region it is classified as.

The map follows the same rules as the breakdowns it is built from: a hand entry
is kept over a fetched one, a fetched weight is replaced not accrued, and a fund
with no weights at all stays not broken down.

## Risk figures

A portfolio carries seven risk figures, each coloured green, amber, or red
against an amber and a red line:

| Figure | Default amber / red |
|--------|---------------------|
| `largest_holding` — the largest share one instrument holds, summed over the accounts holding it | 20% / 30% |
| `largest_region` — the largest region's share | 70% / 85% |
| `largest_sector` — the largest sector's share | 30% / 45% |
| `outside_base_currency` — the weight in currencies other than the portfolio's | 60% / 80% |
| `equity_above_target` — how far equity sits above its target, in percentage points | 5 / 10 |
| `volatility` — the one-year annualised volatility of the portfolio's value | 18% / 25% |
| `drawdown` — the largest fall from a peak in five years | 25% / 40% |

```sh
curl http://localhost:8640/api/portfolios/1/risk -b cookies.txt
```

Every figure carries its value, its unit (`percent` or `percentage_points`), its
colour, the amber and red lines in force, and whether those lines are the
portfolio's own. A figure with nothing to measure reads `value: null` and green:
an empty portfolio is not a warning.

The sector figure leaves out weights that no breakdown explains, so a fund
nobody has broken down cannot turn a sector red on its own, which means it only
covers instruments that carry sector weights: a fund's fetched or hand-entered
breakdown, or a stock's hand entry. The region figure
counts such a fund in the region its instrument is classified as and reads the
largest named region; `global`, where cash and a world-wide fund sit, is left
out, since neither is concentration on one area. The currency figure counts an
unknown currency as outside the base currency, since it is not the base one.
Volatility and drawdown read the daily value series with the day's external flow
taken out, so a deposit is never read as a return; the series carries a close
forward over weekends and holidays, so volatility is annualised over the year's
calendar days. The figures are measured on the part of the book the map can
value: a holding with no price and a cash balance with no rate are left out of
both, and the exposure map names the currencies it could not convert.

An owner or editor sets one figure's lines at a time; the write is audited, and
the answer is the whole set of figures with the new colour.

```sh
curl -X PUT http://localhost:8640/api/portfolios/1/risk/thresholds/largest_holding \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt -d '{"amber": "25", "red": "35"}'
```

Both lines are decimal text, neither negative, and the red line must sit above
the amber one; a body that fails, or names a field that is not one of the two,
is refused whole. A figure is amber at or above its amber line and red at or
above its red line, so a value exactly on a line takes that colour. The lines
belong to the portfolio, not to the installation, and a figure with no stored
line keeps its default.

The overview shows the figures in a Risk card. Each row gives the figure's
value, a colour word beside it, so the colour is never the only signal, and an
info note with what the figure measures and the lines in force, saying whether
they are this portfolio's own or the defaults. A figure with nothing to measure
shows a dash and reads green.

## Weekly risk review

With the weekly review turned on (Settings → Installation, or `review_on`
through the settings API; it is off until an administrator turns it on), every
active portfolio gets a review each Sunday after 22:30 in the installation zone,
after the 22:00 alert pass, so that pass's alerts count in the week. A review
stores:

- the seven [risk figures](#risk-figures) with their colours, each beside its
  value and colour in the previous review;
- every [exposure](#exposure-map) share by asset class, region, sector, and
  currency, beside the previous review's;
- the week's alerts, counted by kind and grade;
- a short AI note, when a provider answers.

```sh
curl -X PATCH http://localhost:8640/api/settings \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt -d '{"review_on": true}'
curl http://localhost:8640/api/portfolios/1/reviews -b cookies.txt
```

The note is written from those percent figures and counts alone, so no amount
reaches the prompt whatever a user's privacy mode. It names what changed and
never says to buy or sell. A first review has nothing to compare with: its note
reads the largest share of each kind, and later ones read the shares that moved
by a percentage point or more. With no provider configured, or when the call
fails, the review keeps the figures only. A review is stored once per portfolio
and Sunday, so a repeated pass neither writes nor pays again, and a Sunday the
server was down is not made up on Monday.

Each new review is pushed once through [ntfy](#alert-pushes-through-ntfy), as
the daily brief is: the number of red and amber figures, the figures whose
colour changed, the week's alert count, and the note. It is not an alert, so it
spends none of the three `act` pushes a day.

The overview shows the newest review in a Weekly review card below the risk
figures: each figure with last week's value and colour, the exposure that moved
a point or more, the week's alerts by kind and grade, and the note labelled with
its model as speculation, not a forecast. Earlier reviews fold into one line
each.

## Stress tests

The overview answers what a past crisis and a custom shock would cost: the
portfolio's value is held as it is today and each holding is repriced by how far
it fell in that window. The replay is a price return, so dividends are not in
it.

```sh
curl http://localhost:8640/api/portfolios/1/stress -b cookies.txt
```

Three windows are replayed: the 2008 financial crisis (the calendar year 2008),
the 2020 Covid fall (19 February to 23 March), and the 2022 rate shock (the
calendar year 2022). Each answer gives its days, the book's value, the change in
the base currency, and that change as a percent of the value.

A holding's return runs from the last close on or before the window's start to
the last close on or before its end, converted to the base currency on each day,
so the window's own FX move counts. The percent is of the book's value, or of
the holdings' value when an overdrawn book's net value sits below it, so a loss
never reads as a gain. A close older than about a year before the
window is not the price it entered at, so a holding whose history does not reach
the window replays on its stand-in index instead, and the answer names the index
it used. A holding that neither its own history nor a stand-in can measure is
named under `unmeasured` and counts as no change, so the loss reads as partial
rather than invented. Cash does not move: a crisis does not reprice it.

```sh
curl -X POST http://localhost:8640/api/portfolios/1/stress/shock \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt -d '{"kind": "currency", "key": "USD", "shock": "-15"}'
```

A custom shock changes one bucket of the exposure map — a region, a sector, or a
currency — so only that share of the book moves. The answer gives the bucket's
share of the value, the change, and the change as a percent; a bucket the
portfolio does not hold moves nothing. The shock is between -100 and 100
percent, and a body that names another kind, a non-decimal shock, or a field
that is not one of the three is refused whole.

## Holding reasons

A holding can carry the reason its owner holds it, in their own words, so a
decision made in a calm week is still there when the price falls.

```sh
curl http://localhost:8640/api/portfolios/1/instruments/5/reason -b cookies.txt
```

A holding with no reason answers `reason: null` rather than an error, so the
page shows the empty state instead of a failure. The reason belongs to the portfolio and the instrument,
not to an account: the same fund held in two accounts is one decision. Its text
is trimmed, may run to 1000 characters, and a blank one is refused.

```sh
curl -X PUT http://localhost:8640/api/portfolios/1/instruments/5/reason \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt -d '{"reason": "A cheap stake in the network business.", "broken": false}'
```

`broken: true` marks the reason as no longer holding and records the day it was
marked; `broken: false` restores it. Editing the words of a broken reason keeps
the day it was marked, so a change of wording does not silently re-open a
decision, and restoring clears the day but keeps the words. Each write is
audited. A viewer reads the reason and cannot change it.

```sh
curl -X DELETE http://localhost:8640/api/portfolios/1/instruments/5/reason -b cookies.txt
```

Removing a reason answers 204, and 404 when none was written.

## World events

An owner or editor can ask the model to scan the news and the web for world
events that could matter to the portfolio. The scan is never scheduled: it runs
only when asked for, at most once per portfolio and local day.

```sh
curl -X POST http://localhost:8640/api/portfolios/1/scan \
  -H 'Origin: http://localhost:8640' -b cookies.txt
```

A second scan on the same day answers `409` with `scan_exists`, and a viewer of
the portfolio is refused. The prompt carries the exposure map's region, sector,
and currency buckets, the holdings with their weights, the reasons the owner
wrote for holding them, and the holdings' recent news; privacy mode leaves the
amounts out, keeps the weights, and masks every digit in a written reason, so
an amount typed into one cannot leave. The answer has a summary and up to eight
events, each with a headline, a note, its tags, and a severity of low, medium,
or high. A tag is a lower-case key with spaces turned into underscores, at most
three per dimension; a region outside the closed list and a tag longer than 40
characters are dropped. An answer
with more than eight events, an over-long headline, an unknown severity, or no
summary is not a scan at all.

An event is matched to a holding whose own region, sector, or currency key the
event names, read exactly as the exposure map reads it: a dimension with a
breakdown uses its keys, and one without falls back to the instrument's
classified region, its currency (a fund's reads `unknown`), or `unknown` for a
sector. A fund with weights is therefore matched on its weights and not on its
classification. The map's `unknown` sentinel names no exposure: it is never
offered to the model, and an event tagged `unknown` matches nothing. The stored
scan carries, for each matched holding, its share of the portfolio — the
holding's weight, not the share the event touches — and it keeps the facts it
was given — the exposure snapshot, the
news items it read, and which holdings had a written reason. The model's text
is stored as data: nothing it writes reaches the book, and a headline that
reads like an instruction changes nothing. The scan has its own reply budget
and counts against the monthly cap like every other job; it searches the web
when an administrator has enabled search, with the provider's own search tool
where the provider has one and Exa otherwise, and runs without search when the
switch is off.

```sh
curl http://localhost:8640/api/portfolios/1/scan -b cookies.txt
```

The read answers the newest stored scan, `404` when none was asked for, and a
viewer may read it.

```sh
curl -X POST http://localhost:8640/api/portfolios/1/scans/4/findings/9/confirm \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt -d '{"instrument_id": 5}'
```

Confirming a finding for one matched holding marks that holding's reason
broken and keeps the reason's words, because the mark is the owner's own act
and not the model's; a holding with no written reason is refused with `409` and
`reason_missing`, since there is nothing to break. The confirmation and the
broken mark are written together, so a failed write leaves neither, and a
repeat confirmation answers with the scan again rather than an error. The
confirmation is audited. A holding the finding does not name is refused with
`409` and `finding_not_matched`. A confirmed finding reads `confirmed: true` on
the next read. Saffron never sells anything.

The overview shows the newest scan in a World events card: the summary, the day
and the model, each event with its severity, tags, and matched holdings with
their shares, and a Confirm button beside each holding for an owner or editor;
a region tag reads with the exposure map's own name, such as "North America".
A holding whose reason is marked broken reads "reason marked broken", and one
with no written reason reads "no written reason to break" and offers no
confirmation. The mark follows the reason as it stands now, so restoring or
deleting the reason clears it. The card calls the model's reading speculation,
not a forecast. A viewer reads the events and sees no button, neither the scan
nor a confirmation. The read also says whether the stored scan is the
installation day's, so the button's "one a day" waits on the server's own day
rather than the browser's.

## AI calls and track record

An owner or editor can ask the AI for one call on any instrument the
installation knows, held or not. The model returns a call (buy, hold, or
sell), a confidence (low, medium, or high), a few reasons, one invalidation
condition, and the data it used; the call is stored with the instrument's
close and the portfolio benchmark's close at that moment. An answer that does
not parse is asked once more, then dropped. There is at most one call per
instrument and portfolio per local day, and a repeat is refused before any
request is spent:

```sh
curl -X POST http://localhost:8640/api/portfolios/1/instruments/5/call \
  -H 'Origin: http://localhost:8640' -b cookies.txt
```

`GET /api/portfolios/{id}/calls` returns the track record. Each call is scored
on read from the call's own price day at 1, 3, and 12 months against the frozen
benchmark (the portfolio's choice, or the default when none is chosen or the
chosen one has no price), with both returns converted to the portfolio's
currency by the stored ECB rates: a buy is right when the instrument beats the
benchmark, a sell when it lags, and a hold when it stays within 2 percentage
points; the band is judged on unrounded returns, so a shown difference of 2.0
can still miss it. A horizon that has not passed or has no price nearby is left
unscored. The record also gives the hit rate of every confidence band over the
scored horizons.

## AI outlooks

An owner or editor can ask the model for one outlook on an instrument:

```sh
curl -X POST http://localhost:8640/api/portfolios/1/instruments/5/outlook \
  -H 'Origin: http://localhost:8640' -b cookies.txt
```

The prompt carries the instrument's price, the portfolio benchmark, the data
odds for one, three, and five years with the stand-in index each horizon used,
and the instrument's recent news. The answer names up to eight risks, writes a
bull, base, and bear scenario, and states its own probability, between 0 and 1,
for three events at each horizon: the return is above zero, the instrument
beats the benchmark, and it falls twenty percent or more from its starting
price inside the horizon. An answer that does not parse is asked once more,
then dropped and not stored.

The outlook is stored with the prices at the time, so a passed horizon can be
scored later, one per portfolio and instrument per local day. Privacy mode leaves the price and the
currency out of the prompt. The job has its own reply budget and counts against
the monthly cap, which refuses the request before the provider is called.

An outlook is speculation, not a forecast: it is asked for on demand only, and
it never gives a buy or sell verdict.

A horizon is scored once it has passed: the instrument's and the benchmark's
actual returns over the horizon decide whether the return was above zero,
whether the instrument beat the benchmark, and whether it fell twenty percent
or more from its starting price inside the horizon. Each of the model's three
probabilities is scored with the Brier score, shown beside the score of the
data odds it was given for the same events; a lower number is better. A horizon
that has not passed, or that has no close near its end, reads "unscored".

`GET /api/portfolios/{id}/instruments/{instrument_id}/outlook` returns the
newest stored outlook with each passed horizon's score.

The instrument page shows that outlook in a card beside the data odds: the day
it was asked, the model, the risks, the three scenarios, and each horizon's
three chances, with the model's Brier score and the data odds' score for a
passed horizon, "no data odds to score for this horizon" when the snapshot had
none, and "unscored" as above. The card calls itself speculation and not a
forecast. An owner or editor gets "Ask for an outlook", and the button reads
"Ask again" and is disabled once the day's one ask is used; a viewer sees the
stored outlook and no button. A failed read shows its error and never the empty
state.

## Daily digest and ask box

With `digest_on` enabled through the settings API (the example below) and an AI
provider configured, every active portfolio gets a morning brief at 07:00 in the
installation zone: its value, its cash, and its holdings, the `watch` and `act`
alerts that fired, the newest news with their readings, and the newest calls.
The facts name cash when it is non-zero, and say when a cash balance has no
rate, so a total that differs from the holdings is explained rather than read
as a data error. The brief is stored (the newest and the last thirty are
returned by `GET /api/portfolios/{id}/digest` and `/digest/history`) and pushed
once when ntfy is configured. The job is off until an administrator turns it
on, and it writes one brief per portfolio per local day: a transient failure
is retried on the next tick, a permanent one (no provider, no budget, a blank
brief) marks the day, and a stored day is never written twice:

```sh
curl -X PATCH http://localhost:8640/api/settings \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt -d '{"digest_on":true}'
```

An editor can write today's brief on demand, replacing an earlier one:

```sh
curl -X POST http://localhost:8640/api/portfolios/1/digest/run \
  -H 'Origin: http://localhost:8640' -b cookies.txt
```

The ask box answers a question about one portfolio from the read-only grounding
tools, at most six tool calls deep; the answer names what it used. Each
question stands alone: nothing is stored, and the page keeps the conversation.
Privacy mode refuses the box because tool results would carry the owner's
amounts:

```sh
curl -X POST http://localhost:8640/api/portfolios/1/ask \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt -d '{"question":"How much cash do I hold?"}'
```

## Discovery

The universe is the set of instruments worth a look: OMX Helsinki's large
names, ten major UCITS funds, and the OP fund resolved by ISIN, written once
per installation at startup. The seed is a starting point; an administrator
adds an instrument by id, sets or clears its total expense ratio, or removes
it, and the list is never reseeded on that installation. Each portfolio keeps
its own watchlist beside the universe, which its editors change:

```sh
curl -X POST http://localhost:8640/api/universe \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt -d '{"instrument_id":1,"fee_percent":"0.2"}'
curl -X POST http://localhost:8640/api/portfolios/1/discover/watchlist \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt -d '{"instrument_id":5}'
```

At 08:00 in the installation zone the scan computes the six-month return and
the largest fall from a peak inside the window for every instrument the
universe and the watchlists name, from the stored price history. An
administrator can run it before that slot; the day stays open, so the 08:00
pass still runs the scan and its review:

```sh
curl -X POST http://localhost:8640/api/discover/scan \
  -H 'Origin: http://localhost:8640' -b cookies.txt
```

`GET
/api/portfolios/{id}/discover` ranks the candidates by a fit score in percent,
computed on read from the stored metrics: 30 points for the six-month return's
percentile among the candidates, 20 for the fee (a fee of 1.5 percent or more
scores zero), 20 for the drawdown (40 percent or deeper scores zero), and 30 for
how much the candidate's asset class closes the portfolio's gap to its target
(ten points or more closes it fully). An unknown fee or a class without a target
scores half of its part.

With `discovery_on` enabled and an AI provider configured, one review per
portfolio is written after the scan, at most once per local day: the model
names the ten best-fitting candidates and writes a note on each, stored for
that day and shown beside the candidate. The job is off until an administrator
turns it on, and it is the only path that spends: a retry never pays for the
same day twice:

```sh
curl -X PATCH http://localhost:8640/api/settings \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt -d '{"discovery_on":true}'
```

## AI web search

Off by default. Search comes from one of two places: a provider with its own
search (Anthropic; OpenAI-compatible endpoints and OpenCode Go have none), or
Exa, which works with every provider. An administrator stores the Exa key under
Settings and may point the endpoint at a proxy; the key is sealed at rest and
never read back.

In the ask box, each user switches search on under Settings and every question
opts in once more. The daily brief, the news reading, an instrument outlook, and
a world-event scan run without a signed-in user's switch, so an administrator
switch, "Let the AI jobs search the web", decides whether they may search. The
brief and the news reading search through Exa; the outlook and the scan use the
provider's own search when the provider has one and fall back to Exa otherwise.
A question spends at most three searches, a brief at most three, a news item at
most one, an outlook at most two, and a scan at most three Exa searches.

The pages an answer used are listed with it as links. Every search is one `exa`
row in the call log, costed at the stored price per search (default EUR 0.005,
at most EUR 1) inside the monthly cap; a failed search costs nothing. The
provider's own search keeps its own fee.

The search tool belongs to the AI features: an MCP token lists the read tools
alone and never `web_search`. Fetched page text is untrusted data and is
defused like the stored news; a model that cannot call tools simply never
searches.

## MCP for AI agents

Saffron answers the same read tools at `POST /mcp` as the AI features use:
`portfolio_summary`, `holdings`, `performance`, `lots`, `prices`, and `news`,
each with `as_of` and `source` in its answer. The transport is streamable HTTP
with one JSON-RPC 2.0 request per call (`initialize`, `ping`, `tools/list`,
`tools/call`); no server-initiated stream is offered.

A token is per user and reaches only that user's portfolios. Every token has a
scope: a `read` token (the default) lists the six read tools alone, while a
`write` token also gets `add_transaction`, `edit_transaction`, and
`enter_price`. The write tools run the same checks as the web app: a
transaction needs the editor role and refuses an archived portfolio, a manual
price may come from any member, and every write is audited. A read token that
calls a write tool gets the unknown-tool error, so it cannot tell the tool
exists.

Create a token in the AI desk's connected-agents panel (tick "Allow changes"
for a write token), or with the API; the secret is answered once and only its
hash is stored:

```sh
curl -X POST http://localhost:8640/api/mcp/tokens \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt -d '{"name":"Claude Desktop"}'
```

Add `"scope":"write"` to mint a write token. Point the client at
`http://<host>:8640/mcp` with `Authorization: Bearer <token>`. Every tool call
is logged with its token and outcome; `DELETE /api/mcp/tokens/{id}` revokes a
token, and a revoked token answers 401.

## AI provider

The AI features call one configured provider: Anthropic, any
OpenAI-compatible endpoint such as OpenAI or a local Ollama, or OpenCode Go.
All are configured under Settings → AI assistant; the keys are sealed with
`secret.key` and never come back from the API.

```sh
curl -X PATCH http://localhost:8640/api/settings \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt \
  -d '{"ai_provider":"anthropic","ai_anthropic_model":"claude-sonnet-5-5",
       "ai_anthropic_key":"<key>","ai_cap_eur":"10"}'
```

A built-in table prices each call in EUR per million tokens (an
administrator may override a model under `ai_prices`); calls go into
`GET /api/ai/calls`, with the month's spend on `GET /api/ai/status`. When
the monthly cap is spent, every AI call is refused with `ai_cap_reached`
until the next month or a higher cap. A user may turn on privacy mode
(`PATCH /api/ai/privacy`), which keeps every EUR amount out of that user's
AI prompts and leaves only weights.

Each job has its own reply budget, in output tokens: the daily brief 2,000, an
instrument call 1,200, a news reading 1,000, the ask box 2,000, the discovery
review 2,000, a formula suggestion 800, an instrument outlook 1,500, a
world-event scan 2,000, and a weekly review note 800. The matching field under
Settings → AI assistant (or the `ai_reply_budget_*` settings) overrides it; an
empty field uses the default, and a value outside 1 to 8,000 is refused as
`invalid_reply_budget`. A reply
that stops at its budget is refused with `ai_reply_truncated`, naming the
budget, instead of being shown half-written; a model that answers with
reasoning alone is refused with `ai_reasoning_only`. A truncated or
reasoning-only brief is skipped for the day, so a deterministic failure never
buys the same call every minute. Reasoning models usually need a larger budget
than plain chat models, because their thinking counts against it.

OpenCode Go is a third provider with its own model, key, and
`ai_opencode_base` (default `https://opencode.ai/inference/go/openai/v1`). It
speaks the OpenAI chat format through Go's gateway and sends the
`x-opencode-client`, `x-opencode-session`, and client User-Agent headers Go
asks for; the session id is stable across the tool rounds of one question. Go bills a subscription, but
Saffron still prices its tokens from the table: a priced Go model counts against
the EUR monthly budget, an unpriced one is logged at zero cost, and the cap
gates Go calls like any other provider. The provider documents Go for
coding-agent traffic, so its terms are worth checking before a finance app uses
it.

```sh
curl -X PATCH http://localhost:8640/api/settings \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt \
  -d '{"ai_provider":"opencode-go","ai_opencode_model":"<model>",
       "ai_opencode_key":"<go key>"}'
```

`ai_anthropic_base`, `ai_openai_base`, and `ai_opencode_base` replace the
endpoint roots, so a proxy or a local gateway can stand in. A remote endpoint
must use https: a plain-http address is refused as `insecure_url` unless it is
a local or private host
(localhost, a bare service name, `.lan`, `.home.arpa`, `.local`, `.internal`, or
a loopback, private, link-local, or Tailscale address). `GET /api/ai/status`
still answers, naming the reason in `endpoint_error`, so the settings form can
be opened to repair it; the ask box and the jobs refuse the call meanwhile.

## Setting up without the browser

A fresh server can also be set up from the command line, with the token from
the setup link:

```sh
curl -X POST https://<host>.<tailnet>.ts.net/api/auth/setup \
  -H 'Origin: https://<host>.<tailnet>.ts.net' \
  -H 'Content-Type: application/json' \
  -d '{"token":"<token>","username":"admin","display_name":"Admin","password":"<at least 12 characters>"}'
```
