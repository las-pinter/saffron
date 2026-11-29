-- AI calls: one row per provider call, with the tokens, cost, and outcome.
--
-- No prompt or answer text is stored, so the log never duplicates portfolio
-- figures. A refused row records a call the monthly cap stopped before it was
-- sent; `cost_eur` is zero for it. `price_known` is 0 when the model had no
-- price, so the call cost nothing but the log says so.

CREATE TABLE ai_calls (
    id            INTEGER PRIMARY KEY,
    at            TEXT    NOT NULL,
    user_id       INTEGER REFERENCES users (id) ON DELETE SET NULL,
    provider      TEXT    NOT NULL,
    model         TEXT    NOT NULL,
    purpose       TEXT    NOT NULL,
    input_tokens  INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    cost_eur      TEXT    NOT NULL,
    duration_ms   INTEGER NOT NULL DEFAULT 0,
    status        TEXT    NOT NULL CHECK (status IN ('ok', 'error', 'refused')),
    error_code    TEXT,
    price_known   INTEGER NOT NULL DEFAULT 1 CHECK (price_known IN (0, 1))
) STRICT;

CREATE INDEX ai_calls_at ON ai_calls (at);
CREATE INDEX ai_calls_user_at ON ai_calls (user_id, at);
