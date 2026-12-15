-- The weekly risk review: one per portfolio and week, written on Sunday evening.
--
-- `week` is the Sunday's local date. `facts` is the review's figures as JSON: the
-- risk figures and the exposure beside last week's, and the week's alerts by
-- kind and grade. The AI note and the model that wrote it are absent together,
-- when no provider answered. The unique key is what keeps a second run from
-- writing the week again.

CREATE TABLE weekly_reviews (
    id           INTEGER PRIMARY KEY,
    portfolio_id INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    week         TEXT    NOT NULL CHECK (length(week) = 10),
    facts        TEXT    NOT NULL,
    note         TEXT,
    model        TEXT,
    created_at   TEXT    NOT NULL,
    UNIQUE (portfolio_id, week),
    CHECK ((note IS NULL) = (model IS NULL))
) STRICT;
