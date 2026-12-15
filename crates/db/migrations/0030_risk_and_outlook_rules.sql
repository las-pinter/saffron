-- no-transaction
-- Two more alert sources, each one rule per portfolio: `risk_level` fires when
-- one of the portfolio's risk figures enters amber or red, and `outlook_fall`
-- fires when a stored outlook gives a 1-year chance of a 20% fall above the
-- rule's threshold, in percent.
--
-- A risk-level rule compares against the portfolio's own amber and red lines,
-- so it stores no threshold, and it grades two ways: red at `grade`, amber at
-- `lower_grade`. `alert_risk_levels` keeps the level each figure was last seen
-- at, so a figure that stays red does not alert again, and one that recovers
-- can.
--
-- SQLite cannot alter a CHECK constraint, so alert_rules is rebuilt. Foreign
-- keys are switched off around the rebuild so dropping the old table cannot
-- cascade into its alerts; the file opts out of the migration transaction
-- because the pragma has no effect inside one, and every step can run twice.

PRAGMA foreign_keys = OFF;

BEGIN;

CREATE TABLE alert_rules_new (
    id            INTEGER PRIMARY KEY,
    portfolio_id  INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    kind          TEXT    NOT NULL CHECK (kind IN (
        'price_above', 'price_below', 'daily_move', 'drawdown',
        'drift', 'concentration', 'stale_price', 'news_impact', 'formula',
        'market_fall', 'market_vix', 'risk_level', 'outlook_fall')),
    instrument_id INTEGER REFERENCES instruments (id) ON DELETE CASCADE,
    formula_id    INTEGER REFERENCES formulas (id) ON DELETE CASCADE,
    threshold     TEXT,
    enabled       INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    grade         TEXT    NOT NULL DEFAULT 'info' CHECK (grade IN ('info', 'watch', 'act')),
    lower_grade   TEXT    CHECK (lower_grade IS NULL OR lower_grade IN ('info', 'watch', 'act')),
    created_at    TEXT    NOT NULL,
    updated_at    TEXT    NOT NULL,
    CHECK (kind NOT IN ('price_above', 'price_below', 'daily_move')
           OR instrument_id IS NOT NULL),
    CHECK (kind IN ('price_above', 'price_below', 'daily_move')
           OR instrument_id IS NULL),
    -- A stale-price or risk-level rule takes no threshold; a formula rule
    -- carries none either.
    CHECK (kind = 'formula'
           OR (kind IN ('stale_price', 'risk_level')) = (threshold IS NULL)),
    -- A formula rule names its formula and no threshold.
    CHECK (kind <> 'formula' OR (formula_id IS NOT NULL AND threshold IS NULL)),
    CHECK (kind = 'formula' OR formula_id IS NULL),
    -- A news-impact rule's threshold is the smallest impact that alerts.
    CHECK (kind <> 'news_impact'
           OR (threshold IS NOT NULL AND threshold IN ('1', '2', '3', '4', '5'))),
    -- Only the two-grade kinds carry a lower grade, and they always do.
    CHECK ((kind IN ('news_impact', 'risk_level')) = (lower_grade IS NOT NULL))
) STRICT;

INSERT INTO alert_rules_new
    (id, portfolio_id, kind, instrument_id, formula_id, threshold, enabled, grade,
     lower_grade, created_at, updated_at)
SELECT id, portfolio_id, kind, instrument_id, formula_id, threshold, enabled, grade,
       lower_grade, created_at, updated_at
FROM alert_rules;

DROP TABLE alert_rules;
ALTER TABLE alert_rules_new RENAME TO alert_rules;

CREATE INDEX alert_rules_portfolio ON alert_rules (portfolio_id);
CREATE UNIQUE INDEX alert_rules_one_news_impact
    ON alert_rules (portfolio_id) WHERE kind = 'news_impact';
CREATE UNIQUE INDEX alert_rules_one_formula
    ON alert_rules (formula_id) WHERE formula_id IS NOT NULL;
CREATE UNIQUE INDEX alert_rules_one_market_fall
    ON alert_rules (portfolio_id) WHERE kind = 'market_fall';
CREATE UNIQUE INDEX alert_rules_one_market_vix
    ON alert_rules (portfolio_id) WHERE kind = 'market_vix';
CREATE UNIQUE INDEX alert_rules_one_risk_level
    ON alert_rules (portfolio_id) WHERE kind = 'risk_level';
CREATE UNIQUE INDEX alert_rules_one_outlook_fall
    ON alert_rules (portfolio_id) WHERE kind = 'outlook_fall';

CREATE TABLE IF NOT EXISTS alert_risk_levels (
    rule_id INTEGER NOT NULL REFERENCES alert_rules (id) ON DELETE CASCADE,
    figure  TEXT    NOT NULL,
    level   TEXT    NOT NULL CHECK (level IN ('green', 'amber', 'red')),
    PRIMARY KEY (rule_id, figure)
) STRICT, WITHOUT ROWID;

-- Every portfolio watches both from the start: a red figure is watched and an
-- amber one informs, and a 1-year fall chance above 50% is watched. These
-- values mirror `alerts::STARTING_RULES` in the server crate, which seeds a
-- portfolio created later.
INSERT INTO alert_rules
    (portfolio_id, kind, threshold, enabled, grade, lower_grade, created_at, updated_at)
SELECT portfolios.id, 'risk_level', NULL, 1, 'watch', 'info',
       strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
FROM portfolios
WHERE NOT EXISTS (
    SELECT 1 FROM alert_rules
    WHERE alert_rules.portfolio_id = portfolios.id AND alert_rules.kind = 'risk_level'
);

INSERT INTO alert_rules
    (portfolio_id, kind, threshold, enabled, grade, lower_grade, created_at, updated_at)
SELECT portfolios.id, 'outlook_fall', '50', 1, 'watch', NULL,
       strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
FROM portfolios
WHERE NOT EXISTS (
    SELECT 1 FROM alert_rules
    WHERE alert_rules.portfolio_id = portfolios.id AND alert_rules.kind = 'outlook_fall'
);

COMMIT;

PRAGMA foreign_keys = ON;
