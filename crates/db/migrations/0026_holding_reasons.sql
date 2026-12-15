-- The owner's written reason for holding one portfolio's instrument, and the
-- day it was marked broken.
CREATE TABLE holding_reasons (
    portfolio_id  INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    instrument_id INTEGER NOT NULL REFERENCES instruments (id) ON DELETE CASCADE,
    reason        TEXT    NOT NULL,
    broken_at     TEXT,
    updated_at    TEXT    NOT NULL,
    PRIMARY KEY (portfolio_id, instrument_id)
) STRICT, WITHOUT ROWID;
