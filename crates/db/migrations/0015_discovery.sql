-- Discovery: the investable universe, each portfolio's watchlist, the daily
-- scan metrics, and the AI review's notes.

CREATE TABLE universe (
    instrument_id INTEGER PRIMARY KEY REFERENCES instruments (id) ON DELETE CASCADE,
    -- The total expense ratio in percent; unknown for many stocks and funds.
    fee_percent   TEXT,
    created_at    TEXT NOT NULL
) STRICT;

CREATE TABLE watchlist (
    portfolio_id  INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    instrument_id INTEGER NOT NULL REFERENCES instruments (id) ON DELETE CASCADE,
    created_at    TEXT NOT NULL,
    PRIMARY KEY (portfolio_id, instrument_id)
) STRICT;

-- The newest scan per instrument: the six-month return, the largest fall from
-- a peak inside the window, and the day the figures were taken from.
CREATE TABLE scan_results (
    instrument_id INTEGER PRIMARY KEY REFERENCES instruments (id) ON DELETE CASCADE,
    day           TEXT    NOT NULL CHECK (length(day) = 10),
    return_6m     TEXT    NOT NULL,
    drawdown      TEXT    NOT NULL,
    as_of         TEXT    NOT NULL,
    checked_at    TEXT    NOT NULL
) STRICT;

-- One AI note per candidate per portfolio per local day.
CREATE TABLE discovery_notes (
    portfolio_id  INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    day           TEXT    NOT NULL CHECK (length(day) = 10),
    instrument_id INTEGER NOT NULL REFERENCES instruments (id) ON DELETE CASCADE,
    note          TEXT    NOT NULL,
    model         TEXT    NOT NULL,
    created_at    TEXT    NOT NULL,
    PRIMARY KEY (portfolio_id, day, instrument_id)
) STRICT;
