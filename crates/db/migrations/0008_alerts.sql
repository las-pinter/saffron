-- Alert rules and the alerts they fired.
--
-- A rule belongs to one portfolio. Price and daily-move rules name one instrument;
-- the portfolio rules (drawdown, drift, concentration, stale price) do not, though a
-- concentration alert names the holding it fired for. `threshold` holds the number
-- the rule compares against; a stale-price rule has none.

CREATE TABLE alert_rules (
    id            INTEGER PRIMARY KEY,
    portfolio_id  INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    kind          TEXT    NOT NULL CHECK (kind IN (
        'price_above', 'price_below', 'daily_move', 'drawdown',
        'drift', 'concentration', 'stale_price')),
    instrument_id INTEGER REFERENCES instruments (id) ON DELETE CASCADE,
    threshold     TEXT,
    enabled       INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at    TEXT    NOT NULL,
    updated_at    TEXT    NOT NULL,
    CHECK (kind NOT IN ('price_above', 'price_below', 'daily_move')
           OR instrument_id IS NOT NULL),
    CHECK (kind IN ('price_above', 'price_below', 'daily_move')
           OR instrument_id IS NULL),
    CHECK ((kind = 'stale_price') = (threshold IS NULL))
) STRICT;

CREATE INDEX alert_rules_portfolio ON alert_rules (portfolio_id);

CREATE TABLE alerts (
    id            INTEGER PRIMARY KEY,
    rule_id       INTEGER NOT NULL REFERENCES alert_rules (id) ON DELETE CASCADE,
    portfolio_id  INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    instrument_id INTEGER REFERENCES instruments (id) ON DELETE SET NULL,
    detail        TEXT,
    value         TEXT    NOT NULL,
    threshold     TEXT,
    fired_at      TEXT    NOT NULL,
    read_at       TEXT
) STRICT;

CREATE INDEX alerts_portfolio ON alerts (portfolio_id, fired_at);
CREATE INDEX alerts_rule ON alerts (rule_id, fired_at);
