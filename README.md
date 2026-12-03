# Saffron

Saffron is a self-hosted portfolio monitor for individuals and households. It
records savings, stocks, ETFs, and funds with their purchase lots, tracks
prices, computes performance, watches the news, and tells you what needs
attention. An optional AI layer gives grounded opinions on your holdings and
keeps a track record of how those opinions turned out. An MCP endpoint lets AI
agents query your data, and a write-scoped token can also record transactions
and manual prices.

The first data-coverage target is what a Finnish investor can buy through a
local bank (Finnish funds, Nasdaq Helsinki stocks, UCITS ETFs, US stocks), with
EUR as the base currency. Nothing country-specific is hard-coded: currencies,
exchanges, and data providers are configuration.

> **Status:** v1.0.0. Sign-in with passkeys, the holdings book, prices and FX,
> performance, alerts, news, the AI layer, discovery, and the MCP endpoint all
> work; see [CHANGELOG.md](CHANGELOG.md) for what each release adds.

## Features

- Accounts, transactions, and purchase lots (FIFO), cash and savings accounts
- Prices and FX rates with freshness tracking; manual entry as a fallback
- Performance: time-weighted return, XIRR, benchmark comparison, allocation
  drift against your targets
- Alerts in the app and as phone push notifications through ntfy
- News monitoring for your holdings
- AI analysis with any supported provider (Anthropic, OpenAI-compatible,
  Ollama): daily digest, buy/hold/sell/watch opinions with a measured track
  record, and an ask box; optional web search, off by default
- Daily discovery scan of a curated, editable set of instruments
- MCP server for AI agents: read tools by default, and write-scoped tokens that
  can add transactions and enter manual prices
- A few user accounts with private or shared portfolios; passkey login
- One Docker container with SQLite, meant to run behind a VPN such as Tailscale

Saffron never places orders and is not financial advice.

## Design

The UI design guide and static mockups are in [`docs/design/`](docs/design/).

## Install

Requirements: Docker with the compose plugin, and an address to reach Saffron
on. A local trial works on `http://localhost:8640`; anything else needs HTTPS,
through Tailscale (the recommended path, below) or your own reverse proxy.
Saffron does not expect to be exposed to the internet.

```sh
mkdir saffron && cd saffron
curl -fO https://raw.githubusercontent.com/las-pinter/saffron/main/compose.yaml
```

The compose file pulls the published image,
`ghcr.io/las-pinter/saffron:latest` (pin a version such as `:1.0.0` for a
release), and keeps the data in the `saffron-data` volume. If the GitHub
package is private on your account, sign in first with `docker login ghcr.io`.

### The address and HTTPS

The address the browser opens is fixed at startup: the sign-in cookies, the
cross-site request check, and the passkeys are bound to it, so set it before the
first start. With Tailscale, publish the loopback port over HTTPS and read the
address it answers on:

```sh
tailscale serve --bg localhost:8640
tailscale serve status   # the https://<host>.<tailnet>.ts.net address
```

Then set that address in `compose.yaml`; the service block reads:

```yaml
services:
  saffron:
    environment:
      SAFFRON_PUBLIC_URL: "https://<host>.<tailnet>.ts.net"
      SAFFRON_TRUSTED_PROXIES: "172.16.0.0/12"
```

Passkeys need a host name rather than an IP address. A reverse proxy of your own
does the same with your own HTTPS host name. A local trial needs no HTTPS at
all: leave `SAFFRON_PUBLIC_URL` unset, and Saffron answers
`http://localhost:8640`.

Behind the published port every request reaches the container from Docker's
network gateway, so the second variable trusts that gateway range (`172.16.0.0/12`
covers the default bridge networks; read your own with
`docker network inspect <network>`); without it, the per-client sign-in brake
treats every client as one.

### Start it

```sh
docker compose up -d
docker compose logs saffron | grep setup   # the one-time setup link
```

Saffron listens on `127.0.0.1:8640` on the host. The container runs as a
non-root user on a read-only root filesystem, and `saffron healthcheck` is its
built-in health probe. A change to `SAFFRON_PUBLIC_URL` needs
`docker compose up -d` again to take effect.

### First sign-in

The log prints a one-time link that creates the administrator account. Open the
printed `/setup#token=...` link in the browser and fill in the form. A fresh
server can also be set up without the web interface, with the token from that
link:

```sh
curl -X POST https://<host>.<tailnet>.ts.net/api/auth/setup \
  -H 'Origin: https://<host>.<tailnet>.ts.net' \
  -H 'Content-Type: application/json' \
  -d '{"token":"<token>","username":"admin","display_name":"Admin","password":"<at least 12 characters>"}'
```

Every browser-style write to `/api` must carry the configured origin in its
`Origin` header, so the curl examples below send `http://localhost:8640`; with
an HTTPS address, send that address in both the URL and the `Origin` header
instead. Reads need no origin, and the MCP endpoint authenticates with its bearer
token alone.

### Upgrading

```sh
docker compose pull && docker compose up -d
```

The data lives in the volume, so an upgrade keeps it. Take the backups below
before a version jump you care about. A pinned `image:` tag stays on its version:
edit it to the new one, then run the same two commands.

A host without Docker runs the same binary: `just setup` once (Rust, Node 22
with pnpm, `just`), then `just build`, which bundles the web app and compiles it;
start it with `SAFFRON_DATA_DIR=data SAFFRON_PUBLIC_URL=<address>
target/release/saffron`. A bare `cargo build --release` on a fresh checkout has
no `web/dist`, and the binary then serves a page that says the UI was not built.

### Settings

All optional, as environment variables (see `compose.yaml`):

| Variable                  | Default                                        | Purpose                                                                                                                                                                                                                     |
| ------------------------- | ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SAFFRON_PUBLIC_URL`      | `http://localhost:8640`                        | The HTTPS URL the browser uses. Required for any access other than localhost: cookies, the cross-site request check, and passkeys are bound to it. Passkeys need a host name here; with an IP address they are unavailable. |
| `SAFFRON_TRUSTED_PROXIES` | none                                           | Comma-separated addresses or CIDR ranges of proxies whose `X-Forwarded-For` header names the client, for per-client sign-in throttling.                                                                                     |
| `SAFFRON_BIND`            | `127.0.0.1:8640` (`0.0.0.0:8640` in the image) | Listen address.                                                                                                                                                                                                             |
| `SAFFRON_DATA_DIR`        | `data` (`/data` in the image)                  | Database directory.                                                                                                                                                                                                         |
| `SAFFRON_TIMEZONE`        | `Europe/Helsinki`                              | The installation's IANA time zone: the daily fund price refresh falls due here after 20:00, and a hand-entered price counts towards this zone's calendar day.                                                               |
| `SAFFRON_BACKUP_DIR`      | `backups` inside the data directory            | Where the nightly copies are written.                                                                                                                                                                                       |

### Alerts

A portfolio's rules watch one condition each — a price above or below, a
holding's daily move, the portfolio's drawdown, an asset class's drift, a
holding's concentration, a stale price, or a news item's impact — and a rule
raises at most one alert per 24 hours. The daily pass runs after 22:00 in
`SAFFRON_TIMEZONE`; a day the server was down through is caught up at the first
tick of the day after it, so a restart does not lose a day's alerts. An
evaluation can also be asked for by hand, without touching the day's mark:

```sh
curl -X POST http://localhost:8640/api/portfolios/1/alerts/run \
  -H 'Origin: http://localhost:8640' -b cookies.txt
```

### Alert pushes (ntfy)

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
Every rule pushes unless its `push` is turned off; a failed push is logged and
the alert stays in the inbox.

### News sources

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

### News impact

With an AI provider configured, a portfolio that carries a `news_impact` alert
rule has its newest unread items analysed once a local day after 06:00, at most
twenty per day. The model returns a short summary, a sentiment, an impact from
1 to 5 on the position, and a confidence; the reading is stored once per item
and portfolio. An impact at or above the rule's threshold (a whole number from
1 to 5) raises one alert through the usual inbox and push path. A portfolio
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

### Finnish tax estimate

`GET /api/portfolios/{id}/tax?year=YYYY` works out one year's capital income
from the book, following the Finnish rules: each sale's gain under the actual
cost or the deemed acquisition cost (20% of the sale price under ten years,
40% from ten years), whichever deducts more; a Finnish listed company's
dividend at 85% taxable with 25.5% withheld; a fund or ETF distribution as
capital income
in full; an equity savings account taxed only through a withdrawal's or a
close's profit share; capital losses carried to the five following years; and
the 1,000 euro small-disposal tests. The 30/34 bands apply at 30,000 euro;
`other_capital_income` places the 34% band without joining the figures. Every
event is converted to EUR at its own day's ECB rate. The answer covers this
portfolio only, and its `notices` list what the estimate could not include,
the rules the app does not enforce, and the assumptions it reads.
An equity savings account needs a price for a withdrawal's or a close's fair
value; a missing one is refused with 409 `tax_needs_price`, and a missing
currency rate with 409 `fx_missing`.

### AI calls and track record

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
benchmark (the portfolio's choice, or the default when none is chosen or the chosen one has no price), with both
returns converted to the portfolio's currency by the stored ECB rates: a buy is
right when the instrument beats the benchmark, a sell when it lags, and a hold
when it stays within 2 percentage points; the band is judged on unrounded
returns, so a shown difference of 2.0 can still miss it. A horizon that has not passed or has no price
nearby is left unscored. The record also gives the hit rate of every
confidence band over the scored horizons.

### Daily digest and ask box

With `digest_on` enabled through the settings API (the example below) and an AI
provider configured, every active
portfolio gets a morning brief at 07:00 in the installation zone: its value and
holdings, the alerts that fired, the newest news with their readings, and the
newest calls. The brief is stored (the newest and the last thirty are returned by
`GET /api/portfolios/{id}/digest` and `/digest/history`) and pushed once when
ntfy is configured. The job is off until an administrator turns it on, and it
writes one brief per portfolio per local day: a transient failure is retried
on the next tick, a permanent one (no provider, no budget, a blank brief)
marks the day, and a stored day is never written twice:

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

### Discovery

The universe is the set of instruments worth a look: OMX Helsinki's large
names, ten major UCITS funds, and the OP fund resolved by ISIN, written once
per installation at startup. The seed is a starting point; an administrator adds an
instrument by id, sets or clears its total expense ratio, or removes it, and the
list is never reseeded on that installation. Each portfolio keeps its own
watchlist beside the universe, which its editors change:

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
universe and the watchlists name, from the stored price history. `GET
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
turns it on, and it is the only path that spends: a retry never pays for the same
day twice:

```sh
curl -X PATCH http://localhost:8640/api/settings \
  -H 'Origin: http://localhost:8640' -H 'Content-Type: application/json' \
  -b cookies.txt -d '{"discovery_on":true}'
```

### AI web search

Off by default. An administrator picks a provider that offers search (Anthropic;
an OpenAI-compatible endpoint has none), each user switches it on under Settings,
and every question in the ask box opts in once more. The pages an answer used are
listed with it as links, and one search adds EUR 0.01 to the call log beside its
tokens, inside the monthly cap. The scheduled digest never searches. A model that
refuses the search tool answers 400 `search_unavailable`, so a newer model or an
alias on a proxy needs no setting change.

### MCP for AI agents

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

Add `"scope":"write"` to mint a write token.

Point the client at `http://<host>:8640/mcp` with
`Authorization: Bearer <token>`. Every tool call is logged with its token and
outcome; `DELETE /api/mcp/tokens/{id}` revokes a token, and a revoked token
answers 401.

### AI provider

The AI features call one configured provider: Anthropic, or any
OpenAI-compatible endpoint such as OpenAI or a local Ollama. Both are
configured under Settings → AI assistant; the keys are sealed with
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

`ai_anthropic_base` and `ai_openai_base` replace the endpoint roots, so a proxy
or a local gateway can stand in. A remote endpoint must use https: a plain-http
address is refused as `insecure_url` unless it is a local or private host
(localhost, a bare service name, `.lan`, `.home.arpa`, `.local`, `.internal`, or
a loopback, private, link-local, or Tailscale address). `GET /api/ai/status`
still answers, naming the reason in `endpoint_error`, so the settings form can
be opened to repair it; the ask box and the jobs refuse the call meanwhile.

### Backups

Saffron copies its database every day at 03:00 in `SAFFRON_TIMEZONE`, the first
tick after that hour, into `saffron-YYYY-MM-DD.db` under the backup directory.
The copy is SQLite's `VACUUM INTO`, a consistent snapshot taken while the server
keeps running. The newest thirty copies are kept, each with a copy of
`secret.key` named for its day (`secret-YYYY-MM-DD.key`), so an older copy keeps
the key that sealed it even after the key is replaced.

Back up the whole data directory as well. Besides the database, it holds
`secret.key`, the key that encrypts stored secrets such as two-factor seeds.
Keep the two together: Saffron refuses to start when the database holds such
secrets but `secret.key` is missing or is not the key that sealed them. A
database copy alone does not reveal a sealed secret.

To restore, stop the server and delete `saffron.db-wal` and `saffron.db-shm`
first: a `-wal` left by a crash would otherwise replay old pages over the
restored file. Then copy `saffron-YYYY-MM-DD.db` over `<data dir>/saffron.db`, copy the
matching `secret-YYYY-MM-DD.key` over `<data dir>/secret.key`, and start the
server.

```sh
rm -f data/saffron.db-wal data/saffron.db-shm
cp data/backups/saffron-2026-11-28.db data/saffron.db
install -m 600 data/backups/secret-2026-11-28.key data/secret.key
```

These paths assume a host run with `SAFFRON_DATA_DIR=data`. In the compose
deployment the data lives in the `saffron-data` volume: run the same steps in a
helper container that mounts it, or copy through `docker cp` and give the files
the container's user (uid 65532).

## Development

Requirements: Rust (the version in `rust-toolchain.toml`), Node 22 with pnpm,
[just](https://github.com/casey/just), cargo-nextest, and cargo-deny. On Linux,
the end-to-end tests also need Chromium and its system libraries; `just setup`
installs Chromium, and `pnpm --dir web exec playwright install --with-deps
chromium` adds the system packages (it needs sudo).

```sh
just setup     # install web dependencies, git hooks, and the Playwright browser
just run       # API server on http://127.0.0.1:8640
just dev-web   # web dev server, proxies /api to the API server
just gate      # the full quality gate: format, types, lint, tests, end-to-end tests, deny, build
```

Work happens on `dev`; `main` receives changes only through pull requests from
`dev`. Commit subjects follow Conventional Commits.

## License

[MIT](LICENSE)
