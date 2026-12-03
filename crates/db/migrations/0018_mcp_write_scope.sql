-- MCP tokens gain a scope: a read token sees the read-only tools, a write token
-- also the tools that change the book. Existing tokens stay read-only.

ALTER TABLE mcp_tokens
    ADD COLUMN scope TEXT NOT NULL DEFAULT 'read' CHECK (scope IN ('read', 'write'));
