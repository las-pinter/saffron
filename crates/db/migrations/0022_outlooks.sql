-- AI outlooks: the model's risks, bull, base, and bear scenarios, and its
-- probabilities for three events at the 1, 3, and 5 year horizons, frozen with
-- the prices and data odds it saw.
--
-- One row per request; each horizon's three probabilities live in the child
-- table so a passed horizon can be scored on its own. The instrument cannot be
-- deleted away from an outlook, as from a call: the row keeps what was scored.

CREATE TABLE outlooks (
    id                      INTEGER PRIMARY KEY,
    portfolio_id            INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    instrument_id           INTEGER NOT NULL REFERENCES instruments (id) ON DELETE RESTRICT,
    user_id                 INTEGER REFERENCES users (id) ON DELETE SET NULL,
    -- JSON array of strings: the risks the model named.
    risks                   TEXT    NOT NULL,
    bull                    TEXT    NOT NULL,
    base                    TEXT    NOT NULL,
    bear                    TEXT    NOT NULL,
    price                   TEXT    NOT NULL,
    price_date              TEXT    NOT NULL,
    currency                TEXT    NOT NULL CHECK (length(currency) = 3 AND currency = upper(currency)),
    benchmark_instrument_id INTEGER NOT NULL REFERENCES instruments (id) ON DELETE RESTRICT,
    benchmark_price         TEXT    NOT NULL,
    benchmark_price_date    TEXT    NOT NULL,
    benchmark_currency      TEXT    NOT NULL CHECK (length(benchmark_currency) = 3 AND benchmark_currency = upper(benchmark_currency)),
    -- The stand-in index the data odds rested on, when a horizon used one.
    stand_in_symbol         TEXT,
    asked_at                TEXT    NOT NULL,
    asked_on                TEXT    NOT NULL CHECK (length(asked_on) = 10),
    model                   TEXT    NOT NULL,
    UNIQUE (portfolio_id, instrument_id, asked_on)
) STRICT;

CREATE INDEX outlooks_portfolio ON outlooks (portfolio_id, asked_at);

CREATE TABLE outlook_horizons (
    outlook_id       INTEGER NOT NULL REFERENCES outlooks (id) ON DELETE CASCADE,
    years            INTEGER NOT NULL CHECK (years > 0),
    -- The data odds the prompt carried, so the figures the model saw are kept
    -- even after a backfill changes the stored history.
    periods          INTEGER NOT NULL CHECK (periods >= 0),
    positive_percent TEXT    NOT NULL,
    beat_percent     TEXT,
    beat_periods     INTEGER,
    fell_percent     TEXT    NOT NULL,
    best_percent     TEXT,
    median_percent   TEXT,
    worst_percent    TEXT,
    -- Where the figures came from: the instrument, its stand-in, or neither.
    source           TEXT    NOT NULL CHECK (source IN ('instrument', 'stand_in', 'none')),
    stand_in_symbol  TEXT,
    -- The model's chance, in 0..1, that the event happens inside the horizon.
    positive         REAL    NOT NULL CHECK (positive BETWEEN 0 AND 1),
    beats_benchmark  REAL    NOT NULL CHECK (beats_benchmark BETWEEN 0 AND 1),
    falls_20         REAL    NOT NULL CHECK (falls_20 BETWEEN 0 AND 1),
    PRIMARY KEY (outlook_id, years)
) STRICT;
