/** The MCP tokens: an agent's way in, created once and revoked here. */

import { useEffect, useRef, useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { ConfirmButton } from '@/components/ConfirmButton'
import { ErrorText, NoticeText } from '@/components/Feedback'
import { Field } from '@/components/Field'
import { Button } from '@/components/ui/button'
import { useErrorMessage } from '@/lib/errors'
import { formatDateTime } from '@/lib/format'
import {
  createMcpToken,
  readMcpTokens,
  revokeMcpToken,
  type CreatedMcpToken,
  type McpToken,
} from '@/lib/mcp'

/** `/ai`: the tokens an MCP client presents, and their one-time secrets. */
export function ConnectedAgents() {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [tokens, setTokens] = useState<McpToken[] | null>(null)
  const [name, setName] = useState('')
  const [writable, setWritable] = useState(false)
  const [created, setCreated] = useState<CreatedMcpToken | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)

  // A read that started before a newer one finished must not overwrite it.
  const latest = useRef(0)
  useEffect(() => {
    let live = true
    const generation = ++latest.current
    readMcpTokens()
      .then((rows) => {
        if (live && latest.current === generation) setTokens(rows)
      })
      .catch((failure: unknown) => {
        if (live && latest.current === generation) setError(messageOf(failure))
      })
    return () => {
      live = false
    }
  }, [messageOf])

  async function create(event: FormEvent) {
    event.preventDefault()
    setBusy(true)
    setError(null)
    setNotice(null)
    try {
      const made = await createMcpToken(name.trim(), writable ? 'write' : 'read')
      // The new row wins over a list read that started earlier.
      latest.current += 1
      setCreated(made)
      setTokens((rows) => [made, ...(rows ?? [])])
      setName('')
      setWritable(false)
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  async function copy(secret: string) {
    try {
      await navigator.clipboard.writeText(secret)
      setNotice(t('aiDesk.agents.copied'))
    } catch {
      setError(t('aiDesk.agents.copyFailed'))
    }
  }

  async function revoke(token: McpToken) {
    setBusy(true)
    setError(null)
    setNotice(null)
    try {
      await revokeMcpToken(token.id)
      setTokens((rows) => (rows ?? []).filter((row) => row.id !== token.id))
      if (created?.id === token.id) setCreated(null)
      setNotice(t('aiDesk.agents.revoked', { name: token.name }))
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <section
      aria-labelledby="agents-title"
      className="rounded-2xl border border-border bg-sf-surface p-5 sm:p-6"
    >
      <h2 id="agents-title" className="font-heading text-lg font-semibold tracking-tight">
        {t('aiDesk.agents.title')}
      </h2>
      <p className="mt-1 text-sm text-sf-text-muted">{t('aiDesk.agents.hint')}</p>

      <form onSubmit={create} className="mt-3 flex flex-wrap items-end gap-2">
        <div className="min-w-0 flex-1">
          <Field
            label={t('aiDesk.agents.name')}
            name="mcp_token_name"
            placeholder={t('aiDesk.agents.namePlaceholder')}
            value={name}
            onChange={(event) => setName(event.target.value)}
          />
        </div>
        <label className="flex min-h-11 items-center gap-2 text-sm text-sf-text-secondary">
          <input
            type="checkbox"
            checked={writable}
            disabled={busy}
            className="size-4 accent-sf-accent"
            onChange={(event) => setWritable(event.target.checked)}
          />
          {t('aiDesk.agents.allowChanges')}
        </label>
        <Button type="submit" disabled={busy || name.trim() === ''}>
          {t('aiDesk.agents.create')}
        </Button>
      </form>

      {created === null ? null : (
        <div className="mt-3 rounded-xl bg-sf-ai-surface p-3">
          <p className="text-xs font-semibold text-sf-ai-text-muted">
            {t('aiDesk.agents.secretTitle')}
          </p>
          <p className="mt-1 text-sm break-all text-sf-ai-text">{created.token}</p>
          <p className="mt-1 text-xs text-sf-ai-text-muted">{t('aiDesk.agents.secretHint')}</p>
          <Button
            type="button"
            variant="ghost"
            className="mt-2"
            onClick={() => void copy(created.token)}
          >
            {t('aiDesk.agents.copy')}
          </Button>
        </div>
      )}

      {error === null ? null : (
        <div className="mt-3">
          <ErrorText>{error}</ErrorText>
        </div>
      )}
      {notice === null ? null : (
        <div className="mt-3">
          <NoticeText>{notice}</NoticeText>
        </div>
      )}

      {tokens === null ? (
        error === null ? (
          <p role="status" className="mt-3 text-sm text-sf-text-muted">
            {t('common.loading')}
          </p>
        ) : null
      ) : tokens.length === 0 ? (
        <p className="mt-3 text-sm text-sf-text-muted">{t('aiDesk.agents.none')}</p>
      ) : (
        <ul className="mt-3 divide-y divide-sf-divider">
          {tokens.map((token) => (
            <li key={token.id} className="flex flex-wrap items-center gap-2 py-2 text-sm">
              <div className="min-w-0 flex-1">
                <p className="font-medium break-words">{token.name}</p>
                <p className="text-xs text-sf-text-muted">
                  {token.scope === 'write'
                    ? t('aiDesk.agents.scopeWrite')
                    : t('aiDesk.agents.scopeRead')}
                  {' · '}
                  {token.last_used_at === null
                    ? t('aiDesk.agents.never')
                    : t('aiDesk.agents.used', { when: formatDateTime(token.last_used_at) })}
                </p>
              </div>
              <ConfirmButton
                label={t('aiDesk.agents.revoke')}
                confirmLabel={t('aiDesk.agents.confirmRevoke')}
                labelFor={t('aiDesk.agents.revokeFor', { name: token.name })}
                confirmLabelFor={t('aiDesk.agents.confirmRevokeFor', { name: token.name })}
                busy={busy}
                onConfirm={() => revoke(token)}
              />
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}
