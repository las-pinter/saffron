-- A fund's breakdown: its weight in each region, sector, and currency, and its
-- largest holdings. A hand entry replaces a dimension whole; an automatic
-- fetch adds rows with its own source and never over a hand entry.
--
-- One row per instrument, dimension, and key. A dimension the instrument has no
-- rows for is not broken down, and the exposure map counts the whole holding in
-- its asset class and region instead.

CREATE TABLE instrument_breakdown (
    instrument_id INTEGER NOT NULL REFERENCES instruments (id) ON DELETE CASCADE,
    dimension     TEXT    NOT NULL CHECK (dimension IN ('region', 'sector', 'currency', 'holding')),
    key           TEXT    NOT NULL CHECK (length(key) > 0),
    -- Percent of the fund, as text so it keeps its exact decimal.
    weight        TEXT    NOT NULL,
    source        TEXT    NOT NULL CHECK (source IN ('hand', 'ft')),
    -- The day the source states the figures are from; NULL when it states none.
    as_of         TEXT,
    PRIMARY KEY (instrument_id, dimension, key)
) STRICT, WITHOUT ROWID;
