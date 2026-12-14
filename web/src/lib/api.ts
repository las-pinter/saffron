/** The JSON API client: one fetch wrapper, one error type, no hidden state. */

export class ApiError extends Error {
  readonly status: number
  readonly code: string

  constructor(status: number, code: string, message: string) {
    super(message)
    this.name = 'ApiError'
    this.status = status
    this.code = code
  }
}

export interface UserView {
  id: number
  username: string
  display_name: string
  is_admin: boolean
  disabled: boolean
  totp_enabled: boolean
}

export interface AuthState {
  setup_required: boolean
  user: UserView | null
}

export interface PasskeyView {
  id: number
  name: string
  created_at: string
  last_used_at: string | null
}

export interface TotpOffer {
  secret: string
  otpauth_url: string
}

export interface SettingsView {
  ft_fallback: boolean
  op_funds: boolean
  digest_on: boolean
  discovery_on: boolean
  review_on: boolean
  ntfy: {
    url: string
    topic: string
    token_set: boolean
    ready: boolean
  }
  news: {
    nasdaq: boolean
    google: boolean
  }
  ai: {
    provider: string
    anthropic_base: string
    anthropic_model: string
    anthropic_key_set: boolean
    openai_base: string
    openai_model: string
    openai_key_set: boolean
    opencode_base: string
    opencode_model: string
    opencode_key_set: boolean
    exa_key_set: boolean
    exa_base: string
    scheduled_search: boolean
    search_price_eur: string
    search_price_default: string
    search_price_max: string
    cap_eur: string
    prices: string
    reply_budget_digest: string
    reply_budget_call: string
    reply_budget_news: string
    reply_budget_ask: string
    reply_budget_discovery: string
    reply_budget_formula: string
    reply_budget_outlook: string
    reply_budget_scan: string
    reply_budget_review: string
    reply_budget_defaults: {
      digest: number
      call: number
      news: number
      ask: number
      discovery: number
      formula: number
      outlook: number
      scan: number
      review: number
    }
    reply_budget_max: number
  }
}

/** This month's AI spend and the caller's privacy mode. */
export interface AiStatus {
  configured: boolean
  provider: string
  model: string
  cap_eur: string
  spent_eur: string
  privacy: boolean
  /** Whether this user allows the provider's web search in the ask box. */
  web_search: boolean
  /** Whether any search route exists: the provider's own tool or an Exa key. */
  web_search_available: boolean
  /** Why the stored endpoint cannot be used (`insecure_url`, `invalid_url`), or null. */
  endpoint_error: string | null
}

export interface Challenge<T> {
  ceremony_id: string
  options: T
}

type Method = 'GET' | 'POST' | 'PATCH' | 'PUT' | 'DELETE'

interface ErrorBody {
  error?: string
  message?: string
}

type UnauthorizedHandler = () => void
let onUnauthorized: UnauthorizedHandler | null = null

/**
 * Registers what happens when the server says the session is gone, so one place can
 * return the user to the sign-in screen. Passing null removes the handler.
 */
export function setUnauthorizedHandler(handler: UnauthorizedHandler | null) {
  onUnauthorized = handler
}

async function request<T>(method: Method, path: string, body?: unknown): Promise<T> {
  let response: Response
  try {
    response = await fetch(`/api${path}`, {
      method,
      credentials: 'same-origin',
      headers: body === undefined ? undefined : { 'content-type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
    })
  } catch {
    throw new ApiError(0, 'network_error', 'The server cannot be reached.')
  }
  if (response.status === 204) {
    return undefined as T
  }
  const data = (await response.json().catch(() => null)) as ErrorBody | T | null
  if (!response.ok) {
    const error = data as ErrorBody | null
    const failure = new ApiError(
      response.status,
      error?.error ?? 'error',
      error?.message ?? response.statusText,
    )
    if (failure.status === 401 && failure.code === 'unauthenticated') onUnauthorized?.()
    throw failure
  }
  return data as T
}

export const api = {
  get: <T>(path: string) => request<T>('GET', path),
  post: <T>(path: string, body?: unknown) => request<T>('POST', path, body),
  patch: <T>(path: string, body: unknown) => request<T>('PATCH', path, body),
  put: <T>(path: string, body: unknown) => request<T>('PUT', path, body),
  delete: <T = void>(path: string) => request<T>('DELETE', path),
}
