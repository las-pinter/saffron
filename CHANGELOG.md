# Changelog

Notable changes per release, newest first. Versions follow semantic
versioning; every release is a tag on `main` and a published container image on
GitHub Container Registry.

## 1.0.0 — 2026-12-01

The first release: a self-hosted portfolio monitor for one household.

### Added

- Accounts, transactions, and FIFO purchase lots for stocks, ETFs, funds, and
  savings and cash accounts, with a CSV importer and a CSV and JSON export.
- Prices from Yahoo Finance with the FT markets fund fallback (off by default)
  and hand-entered prices; ECB daily FX rates; a freshness flag per instrument.
- Performance: value series, time-weighted return, XIRR, benchmark comparison,
  and allocation against per-portfolio targets.
- Alert rules (price, daily move, drawdown, drift, concentration, stale price,
  news impact) with a cooldown, an in-app inbox, and phone pushes through ntfy.
- News from Nasdaq CNS company announcements and Google News, linked to the
  holdings they name, with an optional AI reading per item.
- An AI layer with Anthropic or any OpenAI-compatible provider: buy/hold/sell
  calls with a measured track record and calibration, a morning digest, an ask
  box over read-only grounding tools, and an optional web search that lists the
  pages it used. A monthly budget cap and a per-user privacy mode.
- An editable discovery universe and watchlists, a daily metrics scan, a fit
  score, and an optional daily AI review of the best-fitting candidates.
- A read-only MCP endpoint at `POST /mcp` with per-user hashed tokens.
- Passkey sign-in with a password fallback and optional two-factor codes; a few
  user accounts; private or shared portfolios; sessions, lockout, and per-client
  throttling.
- Nightly `VACUUM INTO` backups with their matching key copies, and encrypted
  stored secrets.
- One container image on GitHub Container Registry, a compose file, and a
  documented install over Tailscale HTTPS.
