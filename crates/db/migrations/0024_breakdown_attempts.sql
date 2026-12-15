-- When a fund's breakdown was last fetched from FT, so a tick asks once a day
-- and a fund FT does not hold does not shadow the batch.
CREATE TABLE breakdown_attempts (
    instrument_id INTEGER PRIMARY KEY REFERENCES instruments (id) ON DELETE CASCADE,
    attempted_at  TEXT    NOT NULL
) STRICT;
