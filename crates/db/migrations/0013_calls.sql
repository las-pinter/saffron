-- AI investment calls: what the model said about one instrument, with the
-- prices it saw, so the track record can be scored without trusting later data.
--
-- A call is frozen: the instrument price, the portfolio benchmark and its price,
-- and the model's reasons are stored as they were when the call was made. At
-- most one call per instrument and local day; the unique constraint holds the
-- slot even when two requests race.

CREATE TABLE calls (
    id                      INTEGER PRIMARY KEY,
    portfolio_id            INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    -- A called instrument cannot be deleted, as one with transactions cannot:
    -- the track record keeps the rows it was scored from.
    instrument_id           INTEGER NOT NULL REFERENCES instruments (id) ON DELETE RESTRICT,
    user_id                 INTEGER REFERENCES users (id) ON DELETE SET NULL,
    direction               TEXT    NOT NULL CHECK (direction IN ('buy', 'hold', 'sell')),
    confidence              TEXT    NOT NULL CHECK (confidence IN ('low', 'medium', 'high')),
    -- JSON arrays of strings: the reasons and the data items the model used.
    reasons                 TEXT    NOT NULL,
    invalidation            TEXT    NOT NULL,
    data_used               TEXT    NOT NULL,
    price                   TEXT    NOT NULL,
    -- The trading day the price was taken from, and its currency.
    price_date              TEXT    NOT NULL,
    currency                TEXT    NOT NULL CHECK (length(currency) = 3 AND currency = upper(currency)),
    -- The benchmark is referenced but never deleted away with a call.
    benchmark_instrument_id INTEGER NOT NULL REFERENCES instruments (id) ON DELETE RESTRICT,
    benchmark_price         TEXT    NOT NULL,
    benchmark_price_date    TEXT    NOT NULL,
    benchmark_currency      TEXT    NOT NULL CHECK (length(benchmark_currency) = 3 AND benchmark_currency = upper(benchmark_currency)),
    called_at               TEXT    NOT NULL,
    -- The local civil date of the call, YYYY-MM-DD, so a day is the owner's day.
    called_on               TEXT    NOT NULL CHECK (length(called_on) = 10),
    model                   TEXT    NOT NULL,
    UNIQUE (portfolio_id, instrument_id, called_on)
) STRICT;

CREATE INDEX calls_portfolio ON calls (portfolio_id, called_at);
