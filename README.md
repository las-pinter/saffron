# Saffron

Saffron is a self-hosted portfolio monitor for individuals and households. It
records savings, stocks, ETFs, and funds with their purchase lots, tracks prices
and exchange rates, computes performance, watches the news, and tells you what
needs attention. An optional AI layer gives grounded opinions on your holdings
and keeps a track record of how those opinions turned out. An MCP endpoint lets
AI agents query your data, and a write-scoped token can also record
transactions and enter manual prices.

Saffron is built for a Finnish investor first — OP funds, Nasdaq Helsinki
stocks, UCITS ETFs, US stocks, and a Finnish capital-income estimate — but
nothing country-specific is hard-coded: currencies, exchanges, and data
providers are configuration.

> **Status:** v1.7.0 — the portfolio value counts what you hold: a buy adds its
> value without a recorded deposit, and each account chooses whether its cash
> counts. See the
> [release notes](https://github.com/las-pinter/saffron/releases).
> Saffron never places orders and is not financial advice.

## Contents

- [What it does](#what-it-does)
- [Quick start](#quick-start)
- [Configuration](#configuration)
- [Using Saffron](#using-saffron)
- [Managing the installation](#managing-the-installation)
- [Troubleshooting](#troubleshooting)
- [Development](#development)
- [License](#license)

## What it does

- **A book you own.** Accounts, transactions, and FIFO purchase lots, with cash
  and savings accounts; CSV import and export.
- **Prices that stay current.** Stocks and ETFs refresh every 15 minutes inside
  their exchange window, fund NAVs once an evening, and FX follows the ECB; a
  hand-entered price is always possible and never overwritten.
- **Performance you can check.** Time-weighted return, XIRR, a benchmark
  comparison, and allocation drift against your targets.
- **An inbox that matters.** Alerts for prices, daily moves, drawdown, drift,
  concentration, stale prices, news impact, and the two market signals (a
  benchmark fall and a volatility-index high), in the app and on your phone
  through ntfy.
- **Formulas you write.** Safe expressions for custom metrics on the overview
  or a holding, and for alert conditions that inherit the same inbox, grades,
  and cooldown; AI can draft one from a plain-language request. See
  [`docs/FORMULAS.md`](docs/FORMULAS.md).
- **News for what you hold.** Nasdaq company announcements hourly and Google
  News every two hours, with optional AI readings of how a story touches your
  position.
- **AI that shows its work.** A daily digest, a buy/hold/sell/watch opinion with
  a measured track record, a risk outlook scored against the data once its
  horizon passes, an ask box that answers from your own data, an on-demand
  scan of world events matched to what you hold, and a weekly risk review that
  sets each risk figure beside last week's.
  Works with Anthropic, OpenAI, a local Ollama, or OpenCode Go.
- **Discovery.** A curated, editable universe and a daily scan ranked by fit to
  your portfolio.
- **Agents with bounded access.** An MCP endpoint with read-only tokens by
  default, and write tokens that add transactions and manual prices — every
  call audited.
- **A Finnish tax estimate.** The year's capital income from your own book, with
  the rule behind every figure and notices for what the app cannot enforce.
- **One container.** SQLite on a volume, non-root, read-only root filesystem,
  meant to run behind a VPN such as Tailscale.

The detailed feature guide is in [`docs/FEATURES.md`](docs/FEATURES.md).

## Quick start

Requirements: Docker with the compose plugin, and an address to reach Saffron
on. A local trial works on `http://localhost:8640`; anything else needs HTTPS,
through Tailscale (recommended) or your own reverse proxy. Saffron does not
expect to be exposed to the internet.

```sh
mkdir saffron && cd saffron
curl -fO https://raw.githubusercontent.com/las-pinter/saffron/main/compose.yaml
```

The compose file pulls `ghcr.io/las-pinter/saffron:latest` (pin a version such
as `:1.7.0` for a release) and keeps your data in the `saffron-data` volume.
`:dev` follows the dev branch and is published only after its gate passes; it
is unreviewed code, so keep that deployment on loopback or a tailnet. If the
GitHub package is private on your account, run `docker login ghcr.io` first.

1. **Choose the address.** It is fixed at startup — the sign-in cookies, the
   cross-site request check, and the passkeys are bound to it — so set it before
   the first start.
   - _Tailscale:_ `tailscale serve --bg localhost:8640`, then
     `tailscale serve status` for the `https://<host>.<tailnet>.ts.net` address,
     and put it in `compose.yaml`:

     ```yaml
     services:
       saffron:
         environment:
           SAFFRON_PUBLIC_URL: "https://<host>.<tailnet>.ts.net"
           SAFFRON_TRUSTED_PROXIES: "172.16.0.0/12"
     ```

   - _Local trial:_ leave `SAFFRON_PUBLIC_URL` unset; Saffron answers
     `http://localhost:8640`.

2. **Start it.**

   ```sh
   docker compose up -d
   docker compose logs saffron | grep setup   # the one-time setup link
   ```

3. **Create the administrator.** Open the printed `/setup#token=...` link and
   fill in the form. The token is one-time; restart the container for a fresh
   one if it has expired.

4. **Sign in.** With `SAFFRON_PUBLIC_URL` set to an HTTPS host name, add a
   passkey or use the password you chose. Create a portfolio and add your first
   transactions under **Holdings**.

That is a working installation. The rest of this file covers configuration and
day-to-day management.

## Configuration

Saffron reads a handful of environment variables; `compose.yaml` sets sensible
defaults and documents each one. All are optional.

| Variable                  | Default                                        | Purpose                                                                                                                                                                                                               |
| ------------------------- | ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SAFFRON_PUBLIC_URL`      | `http://localhost:8640`                        | The URL the browser uses. Required for any access other than localhost: cookies, the cross-site request check, and passkeys are bound to it. Passkeys need a host name here; with an IP address they are unavailable. |
| `SAFFRON_TRUSTED_PROXIES` | none                                           | Comma-separated addresses or CIDR ranges of proxies whose `X-Forwarded-For` header names the client, for per-client sign-in throttling.                                                                               |
| `SAFFRON_BIND`            | `127.0.0.1:8640` (`0.0.0.0:8640` in the image) | Listen address.                                                                                                                                                                                                       |
| `SAFFRON_DATA_DIR`        | `data` (`/data` in the image)                  | Database directory.                                                                                                                                                                                                   |
| `SAFFRON_TIMEZONE`        | `Europe/Helsinki`                              | The installation's IANA time zone: the evening fund price refresh, the daily alert pass, the digest, and the discovery scan all follow it, and a hand-entered price counts towards this zone's calendar day.          |
| `SAFFRON_BACKUP_DIR`      | `backups` inside the data directory            | Where the nightly copies are written.                                                                                                                                                                                 |

Behind a published port every request reaches the container from Docker's
network gateway, so set `SAFFRON_TRUSTED_PROXIES` to that gateway range
(`172.16.0.0/12` covers the default bridge networks; read yours with
`docker network inspect <network>`). Without it, the per-client sign-in brake
treats every client as one.

Changing `SAFFRON_PUBLIC_URL` needs `docker compose up -d` again to take
effect.

### Running from source

A host without Docker runs the same binary: `just setup` once (Rust, Node 22
with pnpm, `just`), then `just build`, which bundles the web app and compiles
it. Start it with:

```sh
SAFFRON_DATA_DIR=data SAFFRON_PUBLIC_URL=<address> target/release/saffron
```

A bare `cargo build --release` on a fresh checkout has no `web/dist`, and the
binary then serves a page that says the UI was not built.

## Using Saffron

### Portfolios and people

The first account is the administrator; they create the other users under
**Settings → Users** (there is no public sign-up). A portfolio belongs to one
user and can be shared with another as a **viewer** (reads everything) or an
**editor** (also writes). A viewer cannot mark alerts read or change the book.

### The book

**Holdings** carries the accounts, the positions with values, and the
transactions with an add/edit form. Accounts are created, renamed, closed, and
reopened there. The form offers the portfolio's recent and held instruments
before the search, and a transaction can be started from an instrument's page
or from its position row, with the instrument and account already filled in. A
transfer of units between accounts keeps the original purchase day; a CSV
import previews every row and reports duplicates before anything is written.

### Performance, alerts, news, AI, tax

Each portfolio shows its own slice: the overview with portfolio value, performance,
benchmark, and allocation; alerts in the bell and the inbox; news for the
instruments you hold; the AI desk with the digest, calls, track record, and ask
box; the discover page; and the tax estimate for a chosen year.

The charts label their value axis and dates; hover or tap a point for the exact
value behind it. An administrator can also run scheduled work on demand:
**Refresh prices** on the overview asks the providers for every listing at once,
and **Scan now** on the discover page runs the daily scan before its 08:00 slot.
The AI desk's **Write today's brief** button runs the digest on demand.

Features that spend money (AI calls, the digest, the discovery review, news
impact) are off until an administrator enables them in **Settings →
Installation**, and every one is capped by the monthly AI budget.

The full reference — every alert rule, the news sources, the tax rules, the
MCP tools, and the API recipes for all of it — is in
[`docs/FEATURES.md`](docs/FEATURES.md).

## Managing the installation

### Upgrades

```sh
docker compose pull && docker compose up -d
```

The data lives in the volume, so an upgrade keeps it; take a backup before a
version jump you care about. A pinned `image:` tag stays on its version — edit
it to the new one, then run the same two commands.

### Backups and restore

Saffron copies its database every day at 03:00 in `SAFFRON_TIMEZONE`, the first
tick after that hour, into `saffron-YYYY-MM-DD.db` under the backup directory.
The copy is SQLite's `VACUUM INTO`, a consistent snapshot taken while the server
keeps running. The newest thirty copies are kept, each with a copy of
`secret.key` named for its day (`secret-YYYY-MM-DD.key`), so an older copy
keeps the key that sealed it even after the key is replaced.

Back up the whole data directory as well: besides the database it holds
`secret.key`, which encrypts stored secrets such as two-factor seeds. Keep the
two together — Saffron refuses to start when the database holds such secrets
but `secret.key` is missing or is not the key that sealed them. A database copy
alone does not reveal a sealed secret.

To restore, stop the server and delete `saffron.db-wal` and `saffron.db-shm`
first: a `-wal` left by a crash would otherwise replay old pages over the
restored file. Then copy the snapshot over `saffron.db`, copy the matching key
over `secret.key`, and start the server.

```sh
rm -f data/saffron.db-wal data/saffron.db-shm
cp data/backups/saffron-2026-11-28.db data/saffron.db
install -m 600 data/backups/secret-2026-11-28.key data/secret.key
```

These paths assume a host run with `SAFFRON_DATA_DIR=data`. In the compose
deployment the data lives in the `saffron-data` volume: run the same steps in a
helper container that mounts it, or copy through `docker cp` and give the files
the container's user (uid 65532).

### Health and logs

The container carries its own health probe (`saffron healthcheck`), so
`docker compose ps` shows `healthy` when the API answers. Logs go to the
container's stdout:

```sh
docker compose logs -f --tail 200 saffron
```

Saffron listens on `127.0.0.1:8640` on the host and runs as a non-root user on
a read-only root filesystem.

### Security

Saffron is designed to sit behind a VPN such as Tailscale, not on the open
internet. It still enforces secure cookies, an origin check on every
browser-style write, security headers, Argon2id password hashes, optional
TOTP, rate-limited sign-in, and passkeys; AI keys and other stored secrets are
sealed with `secret.key`. The MCP endpoint authenticates with per-user bearer
tokens, and every tool call is logged.

## Troubleshooting

| Symptom                                         | Cause and fix                                                                                                                             |
| ----------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| The page says the UI was not built              | The binary came from `cargo build` without `just build`. Run `just build`.                                                                |
| No setup link in the log                        | The link prints only on a fresh database, once. `docker compose logs saffron \| grep setup`; a fresh token needs a fresh instance.        |
| Passkeys are unavailable                        | `SAFFRON_PUBLIC_URL` must be an HTTPS host name (not an IP, not plain HTTP). Set it and run `docker compose up -d`.                       |
| Everyone is throttled as one client             | The container sees the Docker gateway as the client. Set `SAFFRON_TRUSTED_PROXIES` to your network's range and restart.                   |
| Sign-in works, then every request is signed out | The address changed after the cookies were issued. `SAFFRON_PUBLIC_URL` must stay fixed; sign in again once the correct value is set.     |
| The tax estimate answers 409 `fx_missing`       | The ECB has no rate for a currency on the day a row needs it. Add the missing day's rate or correct the row's currency.                   |
| The tax estimate answers 409 `tax_needs_price`  | An equity savings account's withdrawal or close needs a price on or before that day. Enter the price by hand.                             |
| The container is unhealthy                      | Check `docker compose logs saffron`; the probe fails only when the API stops answering. The data directory must be writable by uid 65532. |
| A restored backup still shows old data          | A stale `saffron.db-wal` was left beside the restored file. Delete `saffron.db-wal` and `saffron.db-shm` before starting.                 |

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

The design guide and mockups are in [`docs/design/`](docs/design/).

## License

[MIT](LICENSE)
