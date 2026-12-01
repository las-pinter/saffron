-- MCP: per-user bearer tokens and the log of their tool calls.

CREATE TABLE mcp_tokens (
    id           INTEGER PRIMARY KEY,
    user_id      INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name         TEXT    NOT NULL,
    -- SHA-256 of the bearer token; the token itself is shown once and never stored.
    token_hash   BLOB    NOT NULL UNIQUE,
    created_at   TEXT    NOT NULL,
    last_used_at TEXT,
    revoked_at   TEXT
) STRICT;

CREATE INDEX mcp_tokens_user ON mcp_tokens (user_id);

CREATE TABLE mcp_calls (
    id        INTEGER PRIMARY KEY,
    token_id  INTEGER REFERENCES mcp_tokens (id) ON DELETE SET NULL,
    user_id   INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    tool      TEXT    NOT NULL,
    outcome   TEXT    NOT NULL,
    called_at TEXT    NOT NULL
) STRICT;

CREATE INDEX mcp_calls_user ON mcp_calls (user_id, called_at);
