-- The on-demand world-event scan: one per portfolio per local day, its events
-- tagged by region, sector, and currency, and the holdings each one matches.
--
-- A finding is stored as the model wrote it (headline and detail) with the tags
-- the server normalised and the matches it computed, so nothing the model says
-- can write to the book. Each scan keeps the facts it was given — the exposure
-- snapshot and the news items it read — beside its answer. A confirmation is the
-- owner's own act, recorded per finding and holding.

CREATE TABLE world_scans (
    id           INTEGER PRIMARY KEY,
    portfolio_id INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    user_id      INTEGER REFERENCES users (id) ON DELETE SET NULL,
    asked_at     TEXT    NOT NULL,
    asked_on     TEXT    NOT NULL,
    model        TEXT    NOT NULL,
    summary      TEXT    NOT NULL,
    facts        TEXT    NOT NULL,
    UNIQUE (portfolio_id, asked_on)
) STRICT;

CREATE TABLE world_scan_findings (
    id          INTEGER PRIMARY KEY,
    scan_id     INTEGER NOT NULL REFERENCES world_scans (id) ON DELETE CASCADE,
    headline    TEXT    NOT NULL,
    detail      TEXT    NOT NULL,
    regions     TEXT    NOT NULL,
    sectors     TEXT    NOT NULL,
    currencies  TEXT    NOT NULL,
    severity    TEXT    NOT NULL CHECK (severity IN ('low', 'medium', 'high')),
    matched     TEXT    NOT NULL
) STRICT;

CREATE INDEX world_scan_findings_scan ON world_scan_findings (scan_id);

CREATE TABLE world_scan_confirmations (
    finding_id    INTEGER NOT NULL REFERENCES world_scan_findings (id) ON DELETE CASCADE,
    instrument_id INTEGER NOT NULL REFERENCES instruments (id) ON DELETE CASCADE,
    confirmed_at  TEXT    NOT NULL,
    PRIMARY KEY (finding_id, instrument_id)
) STRICT, WITHOUT ROWID;
