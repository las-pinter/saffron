# Saffron design guide

This guide describes the look and behavior of the Saffron web UI. It is the
reference for anyone, human or AI agent, building frontend code. The mockups in
[`mockups/`](mockups/) are static HTML pages with sample data. Open them in any
browser; they need no build step and no runtime.

## Status

- **Layout:** the "calm wealth app" direction is chosen: generous spacing,
  large clear numbers, details one click away.
- **Theme:** **saffron night** (dark) is the chosen look and the default.
- **Light theme:** **saffron dusk**, a warm, dimmed light theme, is designed
  (tokens below) and chosen from the account menu, remembered per browser. The
  first bright draft was rejected as too bright; the parchment ground and the
  deeper saffron avoid that glare.
- **Rejected:** a dense, terminal-style dashboard.

## Mockups

| Page | File | Shows |
|------|------|-------|
| Overview | [`mockups/overview.html`](mockups/overview.html) | Portfolio value and chart vs benchmark, items that need attention, holdings table, allocation vs target, AI digest preview, tax card, news |
| Holding detail | [`mockups/holding.html`](mockups/holding.html) | Price chart with buy markers, purchase lots (FIFO), position stats, AI view card, earlier AI calls with outcomes, news with impact, alert rules |
| AI desk | [`mockups/ai-desk.html`](mockups/ai-desk.html) | Daily digest, open AI calls, track record and confidence calibration, AI spend vs monthly cap, question box, connected MCP agents |
| Discover | [`mockups/discover.html`](mockups/discover.html) | Daily scan of the investable universe, universe filter chips, ranked candidates, detail panel with portfolio-fit preview |
| Phone overview | [`mockups/phone-overview.html`](mockups/phone-overview.html) | 390 × 844 phone layout: portfolio value, attention list, top holdings, bottom tab bar |

All names, numbers, news, and AI calls in the mockups are sample data for
layout only.

## Color tokens: saffron night

The palette takes its colors from the saffron plant: red-brown dried threads,
crimson stigmas, golden color, and the lilac crocus flower.

| Token | Hex | Use |
|-------|-----|-----|
| `bg` | `#1A0F0A` | Page background |
| `surface` | `#26160F` | Cards, header, table areas |
| `surface-sunken` | `#20130C` | Inputs, inset tiles |
| `border` | `#4A2C1D` | Card and control borders |
| `divider` | `#3A2217` | Table row lines, progress-bar tracks, chart grid |
| `text` | `#F6E7D3` | Primary text |
| `text-secondary` | `#E3CBAE` | Secondary text, table cells |
| `text-muted` | `#C4A585` | Labels, captions, metadata |
| `text-faint` | `#A88A6C` | Decorative only (e.g. cents after a big number); never for content that must be read |
| `accent` | `#F5B32E` | Saffron gold: primary buttons, links, active chips, chart line, progress fills |
| `accent-strong` | `#F5A020` | Chart area fill (at 22% → 0% opacity) |
| `accent-soft` | `#4D2410` | Active navigation background, logo disc |
| `accent-on-soft` | `#FFC861` | Text on `accent-soft` |
| `on-accent` | `#1A0F0A` | Text on `accent` |
| `crimson` | `#E8552B` | Brand mark (logo stigmas), notification badge |
| `on-crimson` | `#1A0F0A` | Text on the notification badge |
| `ai-surface` | `#4A1A0C` | Background of AI opinion cards (digest, AI view) |
| `ai-track` | `#5E2E1A` | Progress tracks inside AI cards |
| `ai-text` | `#FBEBD6` | Text on `ai-surface` |
| `ai-text-muted` | `#D2B08C` / `#EBD3B5` | Metadata on `ai-surface` |
| `gain` | `#7BD3A6` | Positive change, always with ▲ |
| `loss` | `#FF8FA0` | Negative change, always with ▼ |
| `loss-soft` | `#40161F` | Background of loss/news alerts |
| `gain-soft` | `#163326` | Background of "Buy" tags |
| `warn-soft` | `#42260E` | Background of drift alerts and the selected table row |
| `crocus` | `#C3AEF5` | "Idea" and "Watch" tags, bond allocation bar |
| `crocus-soft` | `#2B1F3D` | Background of idea alerts and "Watch" tags |

Rules:

- Gains and losses always carry an arrow (▲ / ▼) or sign as well as color.
  Meaning never depends on color alone.
- Loss is rose, not red-orange, so it is never confused with the saffron accent
  or the crimson brand color.
- Text contrast is at least 4.5:1 against its background, including small
  labels. `text-faint` is decorative only.
- Define the tokens as CSS custom properties; saffron dusk redefines the same
  roles.

## Color tokens: saffron dusk (light)

The same roles as saffron night, redefined on a warm parchment ground. The
accent and the status colors are deeper than their dark-theme siblings, because
a bright gold or pastel green on parchment misses 4.5:1; `on-crimson` exists
because the badge's text cannot follow `foreground` in both themes.

| Token | Hex | Use |
|-------|-----|-----|
| `bg` | `#F1E8DA` | Page background (dimmed parchment, not white) |
| `surface` | `#FAF4EA` | Cards, header, table areas |
| `surface-sunken` | `#EAE0CF` | Inputs, inset tiles |
| `border` | `#D4C3AB` | Card and control borders |
| `divider` | `#E1D4C1` | Table row lines, progress-bar tracks, chart grid |
| `text` | `#2A190E` | Primary text |
| `text-secondary` | `#45301F` | Secondary text, table cells |
| `text-muted` | `#6B5240` | Labels, captions, metadata |
| `text-faint` | `#8A745C` | Decorative only; never for content that must be read |
| `accent` | `#8A520F` | Deep saffron: primary buttons, links, active chips, chart line, progress fills |
| `accent-strong` | `#B06A12` | Chart area fill (at 22% → 0% opacity) |
| `accent-soft` | `#F2DFC0` | Active navigation background, logo disc |
| `accent-on-soft` | `#6B3F0B` | Text on `accent-soft` |
| `on-accent` | `#FDF6EA` | Text on `accent` |
| `crimson` | `#B33A1C` | Brand mark (logo stigmas), notification badge |
| `on-crimson` | `#FDF6EA` | Text on the notification badge |
| `ai-surface` | `#F7E6C9` | Background of AI opinion cards (digest, AI view) |
| `ai-track` | `#E4C79E` | Progress tracks inside AI cards |
| `ai-text` | `#3A2410` | Text on `ai-surface` |
| `ai-text-muted` | `#6E4A2A` | Metadata on `ai-surface` |
| `gain` | `#1F6B45` | Positive change, always with ▲ |
| `gain-soft` | `#DDF0E3` | Background of "Buy" tags |
| `loss` | `#A32638` | Negative change, always with ▼ |
| `loss-soft` | `#F8E0E4` | Background of loss/news alerts |
| `warn-soft` | `#F6E4C4` | Background of drift alerts and the selected table row |
| `crocus` | `#6B4FA8` | "Idea" and "Watch" tags, bond allocation bar |
| `crocus-soft` | `#E9E0F7` | Background of idea alerts and "Watch" tags |

Rules:

- The theme is chosen in the account menu and remembered per browser; saffron
  night is the default, and a stored choice is applied before the first paint.
- Both themes pass the same contrast and color-rule checks: text at least 4.5:1,
  meaning never carried by color alone.

## Typography

- **UI text:** Inter, 14 px base, 400/500/600/700.
- **Headings and big numbers:** Inter Tight, 600, letter-spacing −0.02 em
  (−0.03 em at 40 px and above).
- **All numbers:** `font-variant-numeric: tabular-nums`, so columns align.
- **Scale:** page title 30–32 px; portfolio value 48 px (phone 40 px); card title
  18 px; table text 14 px; captions 12 px.

## Number, date, and money format

- Base currency EUR. Amounts use the Finnish/European format: `€84 210,40`
  (narrow space for thousands, comma for decimals). Format through `Intl`
  with the user's locale; do not hand-build strings.
- Calendar days use `DD/MM/YYYY` (for example `04/12/2026`), formatted through
  `Intl` with the `en-GB` day format; times stay in the user's locale. A day is
  entered in a text field as `DD/MM/YYYY`, not a native date input: the browser
  draws a native control in its own day order, and the page cannot change it.
  The field also parses `D/M/YYYY` and eight digits, and normalizes to
  `DD/MM/YYYY` on blur.
- Percentages: `+1,22 %`. Percentage-point differences: `−1,3 pp`.
- Every price and every computed figure shown with an AI opinion carries an
  "as of" time (e.g. "prices as of 17:35 EET", "NAV 23 Nov" for funds).

## Layout

- Max content width 1320 px, 32 px page padding, 24 px gap between cards.
- Two-column body: main column (`flex: 999 1 640px`) and side column
  (`flex: 1 1 360px`). On narrow screens the side column wraps below.
- Cards: `surface` background, 1 px `border`, 16 px radius, 24 px padding
  (28 px for hero cards).
- Wide tables scroll horizontally inside their card; the page never scrolls
  sideways.
- Phone: single column, 20 px side padding, bottom tab bar with five tabs
  (Overview, Holdings, Tax, Discover, AI desk); touch targets at least 44 px.

## Navigation

Top bar: logo, then Overview, Holdings, Tax, Discover, AI desk; search
(ticker, ISIN, or fund name), alerts bell with unread count, account menu.
The active item uses `accent-soft` background with `accent-on-soft` text.

## Components

- **Attention item:** a tag (News / Drift / Idea), a one-line title, one or two
  lines of explanation including the AI view where relevant, and one action
  link ("Review", "Plan rebalance", "See why"). Background tinted by type
  (`loss-soft`, `warn-soft`, `crocus-soft`).
- **AI view card:** `ai-surface` background. Shows the call (Buy / Hold / Sell /
  Watch) large, a confidence bar, three short reasons, what would change the
  call, a collapsible "Data the AI used" section, and the line "Opinion, not
  financial advice."
- **AI call tag:** Buy (`gain-soft` / `gain`), Hold (`divider` / `text`), Sell
  (`loss-soft` / `loss`), Watch (`crocus-soft` / `crocus`).
- **Track-record item:** call, confidence, date, and the outcome after 1, 3, or
  12 months, marked ✓ right, ✗ wrong, or ≈ neutral.
- **Allocation bar:** a filled bar for the actual share with a thin vertical
  marker at the target share, and "actual / target" text.
- **Chart:** portfolio line in `accent` over a fading `accent-strong` area;
  benchmark as a dashed `text-muted` line; deposits as a stepped `divider` area.
  Every chart labels its value axis and dates. The plot is a focusable `group`
  with a `role="status"` readout: hover or tap selects a point, and the arrow
  keys, Home, and End move it, so the values need no pointer.
- **Range selector:** 1M, 3M, YTD, 1Y, All, as toggle buttons with
  `aria-pressed`.
- **Filter chips:** pill buttons; the active chip uses `accent` with `on-accent`
  text.
- **News item:** headline link, an AI summary with the impact on the user's
  position, then source, time, and sentiment (▲ Positive / ▼ Negative /
  ● Neutral).

## Content rules for AI output in the UI

- Every AI opinion is labeled as an opinion, not financial advice.
- Numbers in AI text are computed by Saffron and passed to the model; the UI
  shows which data the AI used and its "as of" time.
- Saffron never places orders. Actions are "record a transaction", "add to
  watchlist", "add alert rule", or "ask a follow-up".

## Accessibility

- Use real `<button>`, `<a href>`, `<input>` with `<label>`, and `<table>` with
  `<th scope>`. Icon-only buttons have `aria-label`.
- Decorative SVG has `aria-hidden="true"`.
- Visible focus outlines on all interactive elements.
- Respect `prefers-reduced-motion`.
