-- no-transaction
-- News impact analysis, and the `news_impact` alert rule kind.
--
-- One model reading per news item and portfolio: the summary, the sentiment, the
-- impact 1-5 on that portfolio's position, and the confidence. A reading is made
-- once, so a story raises at most one alert.
--
-- SQLite cannot alter a CHECK constraint, so alert_rules is rebuilt with the new
-- kind. Foreign keys are switched off around the rebuild so dropping the old table
-- cannot cascade into its alerts; the file opts out of the migration transaction
-- because the pragma has no effect inside one.

PRAGMA foreign_keys = OFF;

BEGIN;

CREATE TABLE alert_rules_new (
    id            INTEGER PRIMARY KEY,
    portfolio_id  INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    kind          TEXT    NOT NULL CHECK (kind IN (
        'price_above', 'price_below', 'daily_move', 'drawdown',
        'drift', 'concentration', 'stale_price', 'news_impact')),
    instrument_id INTEGER REFERENCES instruments (id) ON DELETE CASCADE,
    threshold     TEXT,
    enabled       INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    push          INTEGER NOT NULL DEFAULT 1 CHECK (push IN (0, 1)),
    created_at    TEXT    NOT NULL,
    updated_at    TEXT    NOT NULL,
    CHECK (kind NOT IN ('price_above', 'price_below', 'daily_move')
           OR instrument_id IS NOT NULL),
    CHECK (kind IN ('price_above', 'price_below', 'daily_move')
           OR instrument_id IS NULL),
    CHECK ((kind = 'stale_price') = (threshold IS NULL)),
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

CREATE TABLE IF NOT EXISTS news_analysis (
    id           INTEGER PRIMARY KEY,
    news_id      INTEGER NOT NULL REFERENCES news (id) ON DELETE CASCADE,
    portfolio_id INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    model        TEXT    NOT NULL,
    summary      TEXT    NOT NULL,
    sentiment    TEXT    NOT NULL CHECK (sentiment IN ('negative', 'neutral', 'positive')),
    impact       INTEGER NOT NULL CHECK (impact BETWEEN 1 AND 5),
    confidence   TEXT    NOT NULL CHECK (confidence IN ('low', 'medium', 'high')),
    created_at   TEXT    NOT NULL,
    UNIQUE (news_id, portfolio_id)
) STRICT;

CREATE INDEX IF NOT EXISTS news_analysis_portfolio
    ON news_analysis (portfolio_id, created_at);

-- An item whose answer failed is counted, so a broken answer cannot be charged
-- on every run or starve the items behind it.
CREATE TABLE IF NOT EXISTS news_analysis_attempts (
    news_id      INTEGER NOT NULL REFERENCES news (id) ON DELETE CASCADE,
    portfolio_id INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    attempts     INTEGER NOT NULL CHECK (attempts > 0),
    last_at      TEXT    NOT NULL,
    PRIMARY KEY (news_id, portfolio_id)
) STRICT;

COMMIT;

PRAGMA foreign_keys = ON;
