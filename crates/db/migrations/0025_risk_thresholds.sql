-- A portfolio's own amber and red lines for its risk figures; a figure with no
-- row reads its default.
CREATE TABLE portfolio_risk_thresholds (
    portfolio_id INTEGER NOT NULL REFERENCES portfolios (id) ON DELETE CASCADE,
    figure       TEXT    NOT NULL,
    amber        TEXT    NOT NULL,
    red          TEXT    NOT NULL,
    PRIMARY KEY (portfolio_id, figure)
) STRICT, WITHOUT ROWID;
