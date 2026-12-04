import { useEffect, useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { ErrorText, NoticeText } from '@/components/Feedback'
import { Field, SelectField } from '@/components/Field'
import { Button } from '@/components/ui/button'
import { api, type SettingsView } from '@/lib/api'
import { formatMoney } from '@/lib/book'
import { useErrorMessage } from '@/lib/errors'
import { useAiStatus } from './useAiStatus'

/** The model provider and the monthly budget. */
export function AiSection() {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [settings, setSettings] = useState<SettingsView | null>(null)
  const { status, refresh } = useAiStatus()
  const [provider, setProvider] = useState('anthropic')
  const [anthropicModel, setAnthropicModel] = useState('')
  const [anthropicBase, setAnthropicBase] = useState('')
  const [anthropicKey, setAnthropicKey] = useState('')
  const [openaiBase, setOpenaiBase] = useState('')
  const [openaiModel, setOpenaiModel] = useState('')
  const [openaiKey, setOpenaiKey] = useState('')
  const [opencodeBase, setOpencodeBase] = useState('')
  const [opencodeModel, setOpencodeModel] = useState('')
  const [opencodeKey, setOpencodeKey] = useState('')
  const [cap, setCap] = useState('')
  const [prices, setPrices] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState(false)

  useEffect(() => {
    let live = true
    // The form loads the settings alone: a status the server cannot build (an
    // endpoint it refuses) must never hide the field that repairs it.
    api
      .get<SettingsView>('/settings')
      .then((loadedSettings) => {
        if (!live) return
        setSettings(loadedSettings)
        setProvider(loadedSettings.ai.provider)
        setAnthropicModel(loadedSettings.ai.anthropic_model)
        setAnthropicBase(loadedSettings.ai.anthropic_base)
        setOpenaiBase(loadedSettings.ai.openai_base)
        setOpenaiModel(loadedSettings.ai.openai_model)
        setOpencodeBase(loadedSettings.ai.opencode_base)
        setOpencodeModel(loadedSettings.ai.opencode_model)
        setCap(loadedSettings.ai.cap_eur)
        setPrices(loadedSettings.ai.prices)
      })
      .catch((failure: unknown) => {
        if (live) setError(messageOf(failure))
      })
    return () => {
      live = false
    }
  }, [messageOf])

  function reset() {
    setBusy(true)
    setError(null)
    setNotice(false)
  }

  async function removeKey(which: 'anthropic' | 'openai' | 'opencode') {
    reset()
    try {
      const body = {
        anthropic: { ai_anthropic_key: '' },
        openai: { ai_openai_key: '' },
        opencode: { ai_opencode_key: '' },
      }[which]
      const updated = await api.patch<SettingsView>('/settings', body)
      setSettings(updated)
      // A removed key changes what the shared status says, as a save does.
      await refresh()
      // A key typed but not saved must not ride along with the next save.
      setAnthropicKey('')
      setOpenaiKey('')
      setOpencodeKey('')
      setNotice(true)
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  async function save(event: FormEvent) {
    event.preventDefault()
    reset()
    try {
      const body: Record<string, string> = {
        ai_provider: provider,
        ai_anthropic_model: anthropicModel,
        ai_anthropic_base: anthropicBase,
        ai_openai_base: openaiBase,
        ai_openai_model: openaiModel,
        ai_opencode_base: opencodeBase,
        ai_opencode_model: opencodeModel,
        ai_cap_eur: cap,
        ai_prices: prices,
      }
      if (anthropicKey !== '') body.ai_anthropic_key = anthropicKey
      if (openaiKey !== '') body.ai_openai_key = openaiKey
      if (opencodeKey !== '') body.ai_opencode_key = opencodeKey
      const updated = await api.patch<SettingsView>('/settings', body)
      setSettings(updated)
      setProvider(updated.ai.provider)
      setAnthropicModel(updated.ai.anthropic_model)
      setAnthropicBase(updated.ai.anthropic_base)
      setOpenaiBase(updated.ai.openai_base)
      setOpenaiModel(updated.ai.openai_model)
      setOpencodeBase(updated.ai.opencode_base)
      setOpencodeModel(updated.ai.opencode_model)
      setCap(updated.ai.cap_eur)
      setPrices(updated.ai.prices)
      // The stored endpoint may now be usable (or not), so the shared status is
      // read again rather than patched from the settings reply.
      await refresh()
      setAnthropicKey('')
      setOpenaiKey('')
      setOpencodeKey('')
      setNotice(true)
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Card
      title={t('settings.ai.title')}
      description={t('settings.ai.description')}
      headingLevel={3}
    >
      {settings === null && !error ? (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('common.loading')}
        </p>
      ) : null}
      {settings ? (
        <div className="space-y-4">
          {status ? (
            <p className="text-sm text-sf-text-secondary">
              {t('settings.ai.spent', {
                spent: formatMoney(status.spent_eur, 'EUR'),
                cap: formatMoney(status.cap_eur, 'EUR'),
              })}
            </p>
          ) : null}
          {status?.endpoint_error ? (
            <ErrorText>{t('settings.ai.endpointRefused')}</ErrorText>
          ) : null}

          <form onSubmit={save} aria-label={t('settings.ai.title')} className="space-y-4">
            <SelectField
              label={t('settings.ai.provider')}
              name="ai_provider"
              value={provider}
              disabled={busy}
              onChange={(event) => setProvider(event.target.value)}
            >
              <option value="anthropic">{t('settings.ai.providerAnthropic')}</option>
              <option value="openai">{t('settings.ai.providerOpenai')}</option>
              <option value="opencode-go">{t('settings.ai.providerOpenCodeGo')}</option>
            </SelectField>
            <div className="grid gap-4 sm:grid-cols-2">
              <Field
                label={t('settings.ai.anthropicModel')}
                value={anthropicModel}
                disabled={busy}
                autoComplete="off"
                onChange={(event) => setAnthropicModel(event.target.value)}
              />
              <Field
                label={t('settings.ai.anthropicBase')}
                value={anthropicBase}
                placeholder="https://api.anthropic.com"
                hint={t('settings.ai.anthropicBaseHint')}
                disabled={busy}
                autoComplete="off"
                onChange={(event) => setAnthropicBase(event.target.value)}
              />
              <Field
                label={t('settings.ai.anthropicKey')}
                type="password"
                value={anthropicKey}
                placeholder={settings.ai.anthropic_key_set ? '••••••••' : ''}
                hint={
                  settings.ai.anthropic_key_set
                    ? t('settings.ai.keySet')
                    : t('settings.ai.keyUnset')
                }
                disabled={busy}
                autoComplete="new-password"
                onChange={(event) => setAnthropicKey(event.target.value)}
              />
              {settings.ai.anthropic_key_set ? (
                <Button
                  type="button"
                  variant="outline"
                  disabled={busy}
                  onClick={() => removeKey('anthropic')}
                >
                  {t('settings.ai.removeKeyAnthropic')}
                </Button>
              ) : null}
              <Field
                label={t('settings.ai.openaiBase')}
                value={openaiBase}
                placeholder="https://api.openai.com/v1"
                hint={t('settings.ai.openaiBaseHint')}
                disabled={busy}
                autoComplete="off"
                onChange={(event) => setOpenaiBase(event.target.value)}
              />
              <Field
                label={t('settings.ai.openaiModel')}
                value={openaiModel}
                disabled={busy}
                autoComplete="off"
                onChange={(event) => setOpenaiModel(event.target.value)}
              />
              <Field
                label={t('settings.ai.openaiKey')}
                type="password"
                value={openaiKey}
                placeholder={settings.ai.openai_key_set ? '••••••••' : ''}
                hint={
                  settings.ai.openai_key_set ? t('settings.ai.keySet') : t('settings.ai.keyUnset')
                }
                disabled={busy}
                autoComplete="new-password"
                onChange={(event) => setOpenaiKey(event.target.value)}
              />
              {settings.ai.openai_key_set ? (
                <Button
                  type="button"
                  variant="outline"
                  disabled={busy}
                  onClick={() => removeKey('openai')}
                >
                  {t('settings.ai.removeKeyOpenai')}
                </Button>
              ) : null}
              <Field
                label={t('settings.ai.opencodeBase')}
                value={opencodeBase}
                placeholder="https://opencode.ai/inference/go/openai/v1"
                hint={t('settings.ai.opencodeBaseHint')}
                disabled={busy}
                autoComplete="off"
                onChange={(event) => setOpencodeBase(event.target.value)}
              />
              <Field
                label={t('settings.ai.opencodeModel')}
                value={opencodeModel}
                disabled={busy}
                autoComplete="off"
                onChange={(event) => setOpencodeModel(event.target.value)}
              />
              <Field
                label={t('settings.ai.opencodeKey')}
                type="password"
                value={opencodeKey}
                placeholder={settings.ai.opencode_key_set ? '••••••••' : ''}
                hint={
                  settings.ai.opencode_key_set ? t('settings.ai.keySet') : t('settings.ai.keyUnset')
                }
                disabled={busy}
                autoComplete="new-password"
                onChange={(event) => setOpencodeKey(event.target.value)}
              />
              {settings.ai.opencode_key_set ? (
                <Button
                  type="button"
                  variant="outline"
                  disabled={busy}
                  onClick={() => removeKey('opencode')}
                >
                  {t('settings.ai.removeKeyOpenCode')}
                </Button>
              ) : null}
              <p className="text-xs text-sf-text-muted sm:col-span-2">
                {t('settings.ai.opencodeHint')}
              </p>
              <Field
                label={t('settings.ai.cap')}
                value={cap}
                inputMode="decimal"
                disabled={busy}
                autoComplete="off"
                onChange={(event) => setCap(event.target.value)}
              />
            </div>
            <div>
              <label
                htmlFor="ai-prices"
                className="block text-sm font-medium text-sf-text-secondary"
              >
                {t('settings.ai.prices')}
              </label>
              <textarea
                id="ai-prices"
                aria-describedby="ai-prices-hint"
                value={prices}
                rows={2}
                spellCheck={false}
                disabled={busy}
                className="mt-1.5 w-full rounded-lg border border-sf-border bg-sf-surface-sunken px-3 py-2 font-mono text-xs text-foreground"
                onChange={(event) => setPrices(event.target.value)}
              />
              <p id="ai-prices-hint" className="mt-1 text-xs text-sf-text-muted">
                {t('settings.ai.pricesHint')}
              </p>
            </div>
            <Button type="submit" disabled={busy}>
              {t('settings.ai.save')}
            </Button>
          </form>
        </div>
      ) : null}
      {error ? <ErrorText>{error}</ErrorText> : null}
      {notice ? (
        <div className="mt-3">
          <NoticeText>{t('settings.ai.saved')}</NoticeText>
        </div>
      ) : null}
    </Card>
  )
}
