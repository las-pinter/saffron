/** MCP bearer tokens: the caller's own, and the one readable copy of a new one. */

import { api } from './api'

export interface McpToken {
  id: number
  name: string
  created_at: string
  last_used_at: string | null
}

export interface CreatedMcpToken extends McpToken {
  /** The secret; it is shown once and never listed again. */
  token: string
}

export function readMcpTokens(): Promise<McpToken[]> {
  return api.get<McpToken[]>('/mcp/tokens')
}

export function createMcpToken(name: string): Promise<CreatedMcpToken> {
  return api.post<CreatedMcpToken>('/mcp/tokens', { name })
}

export function revokeMcpToken(id: number): Promise<void> {
  return api.delete(`/mcp/tokens/${id}`)
}
