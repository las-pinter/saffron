-- Daily digests: one AI-written brief per portfolio and local day. A manual run
-- replaces the day's digest rather than stacking a second one.

CREATE TABLE digests (
    id           INTEGER PRIMARY KEY,
    portfolio_id INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    -- The local civil date, YYYY-MM-DD.
    day          TEXT    NOT NULL CHECK (length(day) = 10),
    text         TEXT    NOT NULL,
    model        TEXT    NOT NULL,
    created_at   TEXT    NOT NULL,
    UNIQUE (portfolio_id, day)
) STRICT;

