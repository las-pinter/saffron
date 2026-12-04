import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { ErrorText, NoticeText } from '@/components/Feedback'
import { CheckField } from '@/components/Field'
import { api } from '@/lib/api'
import { setWebSearch } from '@/lib/ai'
import { useErrorMessage } from '@/lib/errors'
import { useAiStatus } from './useAiStatus'

/** The signed-in user's own AI privacy mode. */
export function AiPrivacySection() {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const { status, setStatus, failed } = useAiStatus()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  // One notice at a time: the last switch that was saved owns it.
  const [saved, setSaved] = useState<'privacy' | 'web_search' | null>(null)

  async function toggle(on: boolean) {
    setBusy(true)
    setError(null)
    setSaved(null)
    try {
      const answer = await api.patch<{ enabled: boolean }>('/ai/privacy', { enabled: on })
      if (status) setStatus({ ...status, privacy: answer.enabled })
      setSaved('privacy')
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  async function toggleSearch(on: boolean) {
    setBusy(true)
    setError(null)
    setSaved(null)
    try {
      const answer = await setWebSearch(on)
      if (status) setStatus({ ...status, web_search: answer.enabled })
      setSaved('web_search')
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Card
      title={t('settings.ai.privacyTitle')}
      description={t('settings.ai.privacyDescription')}
      headingLevel={3}
    >
      {status === null && failed ? <ErrorText>{t('settings.ai.statusFailed')}</ErrorText> : null}
      {status === null && !failed && !error ? (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('common.loading')}
        </p>
      ) : null}
      {status ? (
        <CheckField
          label={t('settings.ai.privacy')}
          name="ai_privacy"
          checked={status.privacy}
          disabled={busy}
          onChange={(event) => toggle(event.target.checked)}
        />
      ) : null}
      {status ? (
        <div className="mt-4">
          <CheckField
            label={t('settings.ai.webSearch')}
            name="ai_web_search"
            checked={status.web_search}
            disabled={busy || !status.web_search_available}
            onChange={(event) => toggleSearch(event.target.checked)}
          />
          <p className="mt-1 text-xs text-sf-text-muted">
            {status.web_search_available
              ? t('settings.ai.webSearchHint')
              : t('settings.ai.webSearchUnavailable')}
          </p>
        </div>
      ) : null}
      {error ? <ErrorText>{error}</ErrorText> : null}
      {saved === 'privacy' ? (
        <div className="mt-3">
          <NoticeText>{t('settings.ai.privacyNotice')}</NoticeText>
        </div>
      ) : null}
      {saved === 'web_search' ? (
        <div className="mt-3">
          <NoticeText>{t('settings.ai.webSearchNotice')}</NoticeText>
        </div>
      ) : null}
    </Card>
  )
}
