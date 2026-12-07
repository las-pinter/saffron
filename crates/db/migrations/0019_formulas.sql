-- no-transaction
-- Formulas, and the `formula` alert rule kind.
--
-- A formula belongs to one portfolio: a safe expression over a fixed context,
-- shown as a metric and/or watched as an alert. A formula alert rule stores no
-- threshold and no instrument; its formula decides what it compares. At most one
-- rule watches a formula.
--
-- SQLite cannot alter a CHECK constraint, so alert_rules is rebuilt with the new
-- kind and the formula link. Foreign keys are switched off around the rebuild so
-- dropping the old table cannot cascade into its alerts; the file opts out of the
-- migration transaction because the pragma has no effect inside one.

PRAGMA foreign_keys = OFF;

BEGIN;

CREATE TABLE IF NOT EXISTS formulas (
    id             INTEGER PRIMARY KEY,
    portfolio_id   INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    name           TEXT    NOT NULL,
    scope          TEXT    NOT NULL CHECK (scope IN ('portfolio', 'holding')),
    expression     TEXT    NOT NULL,
    description    TEXT    NOT NULL DEFAULT '',
    format         TEXT    NOT NULL CHECK (format IN ('number', 'percent', 'currency')),
    show_as_metric INTEGER NOT NULL DEFAULT 1 CHECK (show_as_metric IN (0, 1)),
    created_by     INTEGER REFERENCES users (id) ON DELETE SET NULL,
    created_at     TEXT    NOT NULL,
    updated_at     TEXT    NOT NULL,
    UNIQUE (portfolio_id, name)
) STRICT;

CREATE TABLE alert_rules_new (
    id            INTEGER PRIMARY KEY,
    portfolio_id  INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    kind          TEXT    NOT NULL CHECK (kind IN (
        'price_above', 'price_below', 'daily_move', 'drawdown',
        'drift', 'concentration', 'stale_price', 'news_impact', 'formula')),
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
    (id, portfolio_id, kind, instrument_id, threshold, enabled, push, created_at, updated_at)
SELECT id, portfolio_id, kind, instrument_id, threshold, enabled, push, created_at, updated_at
FROM alert_rules;

DROP TABLE alert_rules;
ALTER TABLE alert_rules_new RENAME TO alert_rules;

CREATE INDEX alert_rules_portfolio ON alert_rules (portfolio_id);
CREATE UNIQUE INDEX alert_rules_one_news_impact
    ON alert_rules (portfolio_id) WHERE kind = 'news_impact';
CREATE UNIQUE INDEX alert_rules_one_formula
    ON alert_rules (formula_id) WHERE formula_id IS NOT NULL;

COMMIT;

PRAGMA foreign_keys = ON;
