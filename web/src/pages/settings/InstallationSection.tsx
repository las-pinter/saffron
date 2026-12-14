import { useEffect, useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { ErrorText, NoticeText } from '@/components/Feedback'
import { CheckField, Field } from '@/components/Field'
import { Button } from '@/components/ui/button'
import { api, type SettingsView } from '@/lib/api'
import { useErrorMessage } from '@/lib/errors'

/** Installation-wide settings that administrators change. */
export function InstallationSection() {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [settings, setSettings] = useState<SettingsView | null>(null)
  const [url, setUrl] = useState('')
  const [topic, setTopic] = useState('')
  const [token, setToken] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState<'saved' | 'sent' | null>(null)
  const cleartext =
    url.toLowerCase().startsWith('http://') &&
    (token.length > 0 || (settings?.ntfy.token_set ?? false))
  // The test notification uses the saved destination, so unsaved edits disable it.
  const dirty =
    settings !== null &&
    (url !== settings.ntfy.url || topic !== settings.ntfy.topic || token !== '')

  useEffect(() => {
    let live = true
    api
      .get<SettingsView>('/settings')
      .then((value) => {
        if (!live) return
        setSettings(value)
        setUrl(value.ntfy.url)
        setTopic(value.ntfy.topic)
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
    setNotice(null)
  }

  type SourceField =
    'ft_fallback' | 'op_funds' | 'news_nasdaq' | 'news_google' | 'discovery_on' | 'review_on'

  async function toggleSource(field: SourceField, on: boolean) {
    reset()
    try {
      setSettings(await api.patch<SettingsView>('/settings', { [field]: on }))
      setNotice('saved')
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  /** Saves the ntfy destination; an empty token field keeps the stored one. */
  async function saveNtfy(event: FormEvent) {
    event.preventDefault()
    reset()
    try {
      const value = await api.patch<SettingsView>('/settings', {
        ntfy_url: url,
        ntfy_topic: topic,
        ...(token ? { ntfy_token: token } : {}),
      })
      setSettings(value)
      setUrl(value.ntfy.url)
      setTopic(value.ntfy.topic)
      setToken('')
      setNotice('saved')
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  async function clearToken() {
    reset()
    try {
      setSettings(await api.patch<SettingsView>('/settings', { ntfy_token: '' }))
      setToken('')
      setNotice('saved')
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  async function sendTest() {
    reset()
    try {
      await api.post('/settings/ntfy/test', {})
      setNotice('sent')
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Card
      title={t('settings.installation.title')}
      description={t('settings.installation.description')}
      headingLevel={3}
    >
      {settings === null && !error ? (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('common.loading')}
        </p>
      ) : null}
      {settings ? (
        <div className="space-y-2">
          <CheckField
            label={t('settings.installation.ftFallback')}
            name="ft_fallback"
            aria-describedby="ft-fallback-hint"
            checked={settings.ft_fallback}
            disabled={busy}
            onChange={(event) => toggleSource('ft_fallback', event.target.checked)}
          />
          <p id="ft-fallback-hint" className="text-xs text-sf-text-muted">
            {t('settings.installation.ftFallbackHint')}
          </p>
          <CheckField
            label={t('settings.installation.opFunds')}
            name="op_funds"
            aria-describedby="op-funds-hint"
            checked={settings.op_funds}
            disabled={busy}
            onChange={(event) => toggleSource('op_funds', event.target.checked)}
          />
          <p id="op-funds-hint" className="text-xs text-sf-text-muted">
            {t('settings.installation.opFundsHint')}
          </p>
          <CheckField
            label={t('settings.installation.newsNasdaq')}
            name="news_nasdaq"
            aria-describedby="news-hint"
            checked={settings.news.nasdaq}
            disabled={busy}
            onChange={(event) => toggleSource('news_nasdaq', event.target.checked)}
          />
          <CheckField
            label={t('settings.installation.newsGoogle')}
            name="news_google"
            aria-describedby="news-hint"
            checked={settings.news.google}
            disabled={busy}
            onChange={(event) => toggleSource('news_google', event.target.checked)}
          />
          <p id="news-hint" className="text-xs text-sf-text-muted">
            {t('settings.installation.newsHint')}
          </p>
          <CheckField
            label={t('settings.installation.discoveryReview')}
            name="discovery_on"
            aria-describedby="discovery-hint"
            checked={settings.discovery_on}
            disabled={busy}
            onChange={(event) => toggleSource('discovery_on', event.target.checked)}
          />
          <p id="discovery-hint" className="text-xs text-sf-text-muted">
            {t('settings.installation.discoveryHint')}
          </p>
          <CheckField
            label={t('settings.installation.weeklyReview')}
            name="review_on"
            aria-describedby="review-hint"
            checked={settings.review_on}
            disabled={busy}
            onChange={(event) => toggleSource('review_on', event.target.checked)}
          />
          <p id="review-hint" className="text-xs text-sf-text-muted">
            {t('settings.installation.weeklyReviewHint')}
          </p>
        </div>
      ) : null}
      {settings ? (
        <form
          onSubmit={saveNtfy}
          aria-label={t('settings.installation.ntfyTitle')}
          className="mt-6 space-y-4 border-t border-sf-border pt-6"
        >
          <div>
            <h3 className="text-sm font-semibold text-sf-text">
              {t('settings.installation.ntfyTitle')}
            </h3>
            <p className="mt-1 text-xs text-sf-text-muted">
              {t('settings.installation.ntfyDescription')}
            </p>
          </div>
          <div className="grid gap-4 sm:grid-cols-2">
            <Field
              label={t('settings.installation.ntfyUrl')}
              value={url}
              placeholder="https://ntfy.sh"
              hint={t('settings.installation.ntfyUrlHint')}
              autoComplete="off"
              disabled={busy}
              onChange={(event) => {
                setNotice(null)
                setUrl(event.target.value)
              }}
            />
            <Field
              label={t('settings.installation.ntfyTopic')}
              value={topic}
              placeholder="saffron-alerts"
              hint={t('settings.installation.ntfyTopicHint')}
              autoComplete="off"
              disabled={busy}
              onChange={(event) => {
                setNotice(null)
                setTopic(event.target.value)
              }}
            />
          </div>
          {cleartext ? (
            <p role="status" className="text-xs text-sf-text-muted">
              {t('settings.installation.ntfyTokenCleartext')}
            </p>
          ) : null}
          <Field
            type="password"
            label={t('settings.installation.ntfyToken')}
            value={token}
            hint={t(
              settings.ntfy.token_set
                ? 'settings.installation.ntfyTokenStored'
                : 'settings.installation.ntfyTokenHint',
            )}
            placeholder={settings.ntfy.token_set ? '••••••••' : ''}
            autoComplete="off"
            disabled={busy}
            onChange={(event) => {
              setNotice(null)
              setToken(event.target.value)
            }}
          />
          <p className="text-xs text-sf-text-muted">
            {t(
              settings.ntfy.ready
                ? 'settings.installation.ntfyReady'
                : 'settings.installation.ntfyNotReady',
            )}
          </p>
          <div className="flex flex-wrap items-center gap-3">
            <Button type="submit" disabled={busy}>
              {busy ? t('common.saving') : t('common.save')}
            </Button>
            <Button
              type="button"
              variant="outline"
              disabled={busy || dirty || !settings.ntfy.ready}
              onClick={sendTest}
            >
              {t('settings.installation.ntfyTest')}
            </Button>
            {settings.ntfy.token_set ? (
              <Button type="button" variant="link" disabled={busy} onClick={clearToken}>
                {t('settings.installation.ntfyClearToken')}
              </Button>
            ) : null}
          </div>
          {dirty ? (
            <p role="status" className="text-xs text-sf-text-muted">
              {t('settings.installation.ntfyTestHint')}
            </p>
          ) : null}
        </form>
      ) : null}
      {error ? <ErrorText>{error}</ErrorText> : null}
      {notice ? (
        <div className="mt-3">
          <NoticeText>
            {t(
              notice === 'sent' ? 'settings.installation.ntfySent' : 'settings.installation.saved',
            )}
          </NoticeText>
        </div>
      ) : null}
    </Card>
  )
}
