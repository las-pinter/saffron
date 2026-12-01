-- News items from the feeds, linked to the instruments they name.
--
-- A story is stored once: the dedupe key is the normalized title and the day it
-- was published, whichever source found it first. An item may name several held
-- instruments, so the link lives in its own table.

CREATE TABLE news (
    id            INTEGER PRIMARY KEY,
    source        TEXT NOT NULL CHECK (source IN ('nasdaq', 'google')),
    source_id     TEXT,
    url           TEXT NOT NULL,
    title         TEXT NOT NULL,
    title_key     TEXT NOT NULL,
    summary       TEXT,
    category      TEXT,
    publisher     TEXT,
    published_at  TEXT NOT NULL,
    published_day TEXT NOT NULL,
    first_seen_at TEXT NOT NULL,
    UNIQUE (title_key, published_day)
) STRICT;

CREATE INDEX news_published ON news (published_at DESC);

CREATE TABLE news_instruments (
    news_id       INTEGER NOT NULL REFERENCES news (id) ON DELETE CASCADE,
    instrument_id INTEGER NOT NULL REFERENCES instruments (id) ON DELETE CASCADE,
    PRIMARY KEY (news_id, instrument_id)
) STRICT;

CREATE INDEX news_instruments_instrument ON news_instruments (instrument_id);
