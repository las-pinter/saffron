-- no-transaction
-- The market-signal alert rule kinds, and the two rules every portfolio starts
-- with.
--
-- `market_fall` watches the portfolio's benchmark over five trading days;
-- `market_vix` watches the volatility index's close. Both are ordinary rules
-- with one per portfolio, so the rule API edits their thresholds and the alert
-- pass carries the same cooldown and push.
--
-- SQLite cannot alter a CHECK constraint, so alert_rules is rebuilt with the two
-- kinds. Foreign keys are switched off around the rebuild so dropping the old
-- table cannot cascade into its alerts; the file opts out of the migration
-- transaction because the pragma has no effect inside one.

PRAGMA foreign_keys = OFF;

BEGIN;

CREATE TABLE alert_rules_new (
    id            INTEGER PRIMARY KEY,
    portfolio_id  INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    kind          TEXT    NOT NULL CHECK (kind IN (
        'price_above', 'price_below', 'daily_move', 'drawdown',
        'drift', 'concentration', 'stale_price', 'news_impact', 'formula',
        'market_fall', 'market_vix')),
    instrument_id INTEGER REFERENCES instruments (id) ON DELETE CASCADE,
    formula_id    INTEGER REFERENCES formulas (id) ON DELETE CASCADE,
    threshold     TEXT,
    enabled       INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    push          INTEGER NOT NULL DEFAULT 1 CHECK (push IN (0, 1)),
    created_at    TEXT    NOT NULL,
    updated_at    TEXT    NOT NULL,
    CHECK (kind NOT IN ('price_above', 'price_below', 'daily_move')
           OR instrument_id IS NOT NULL),
    CHECK (kind IN ('price_above', 'price_below', 'daily_move')
           OR instrument_id IS NULL),
    -- A stale-price rule takes no threshold; a formula rule carries none either.
    CHECK (kind = 'formula' OR (kind = 'stale_price') = (threshold IS NULL)),
    -- A formula rule names its formula and no threshold.
    CHECK (kind <> 'formula' OR (formula_id IS NOT NULL AND threshold IS NULL)),
    CHECK (kind = 'formula' OR formula_id IS NULL),
    -- A news-impact rule's threshold is the smallest impact that alerts.
    CHECK (kind <> 'news_impact'
           OR (threshold IS NOT NULL AND threshold IN ('1', '2', '3', '4', '5')))
) STRICT;

INSERT INTO alert_rules_new
    (id, portfolio_id, kind, instrument_id, formula_id, threshold, enabled, push,
     created_at, updated_at)
SELECT id, portfolio_id, kind, instrument_id, formula_id, threshold, enabled,
       push, created_at, updated_at
FROM alert_rules;

DROP TABLE alert_rules;
ALTER TABLE alert_rules_new RENAME TO alert_rules;

CREATE INDEX alert_rules_portfolio ON alert_rules (portfolio_id);
CREATE UNIQUE INDEX alert_rules_one_news_impact
    ON alert_rules (portfolio_id) WHERE kind = 'news_impact';
CREATE UNIQUE INDEX alert_rules_one_formula
    ON alert_rules (formula_id) WHERE formula_id IS NOT NULL;
-- One rule per market signal per portfolio.
CREATE UNIQUE INDEX alert_rules_one_market_fall
    ON alert_rules (portfolio_id) WHERE kind = 'market_fall';
CREATE UNIQUE INDEX alert_rules_one_market_vix
    ON alert_rules (portfolio_id) WHERE kind = 'market_vix';

-- The two signals are on from the start with their default thresholds: the
-- benchmark falling 7% over five trading days, and the index closing above 30.
-- These numbers mirror `alerts::MARKET_DEFAULTS` in the server crate, which
-- seeds a portfolio created later.
INSERT INTO alert_rules
    (portfolio_id, kind, instrument_id, threshold, enabled, push, created_at, updated_at)
SELECT
    portfolios.id,
    'market_fall',
    NULL,
    '7',
    1,
    1,
    strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
    strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
FROM portfolios
WHERE NOT EXISTS (
    SELECT 1 FROM alert_rules
    WHERE alert_rules.portfolio_id = portfolios.id
      AND alert_rules.kind = 'market_fall'
);

INSERT INTO alert_rules
    (portfolio_id, kind, instrument_id, threshold, enabled, push, created_at, updated_at)
SELECT
    portfolios.id,
    'market_vix',
    NULL,
    '30',
    1,
    1,
    strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
    strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
FROM portfolios
WHERE NOT EXISTS (
    SELECT 1 FROM alert_rules
    WHERE alert_rules.portfolio_id = portfolios.id
      AND alert_rules.kind = 'market_vix'
);

COMMIT;

PRAGMA foreign_keys = ON;
