import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { ErrorText, NoticeText } from '@/components/Feedback'
import { CheckField } from '@/components/Field'
import { api, type AiStatus } from '@/lib/api'
import { useErrorMessage } from '@/lib/errors'

/** The signed-in user's own AI privacy mode. */
export function AiPrivacySection() {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [status, setStatus] = useState<AiStatus | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [saved, setSaved] = useState(false)

  useEffect(() => {
    let live = true
    api
      .get<AiStatus>('/ai/status')
      .then((value) => {
        if (live) setStatus(value)
      })
      .catch((failure: unknown) => {
        if (live) setError(messageOf(failure))
      })
    return () => {
      live = false
    }
  }, [messageOf])

  async function toggle(on: boolean) {
    setBusy(true)
    setError(null)
    setSaved(false)
    try {
      const answer = await api.patch<{ enabled: boolean }>('/ai/privacy', { enabled: on })
      setStatus((current) => (current ? { ...current, privacy: answer.enabled } : current))
      setSaved(true)
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Card title={t('settings.ai.privacyTitle')} description={t('settings.ai.privacyDescription')}>
      {status === null && !error ? (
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
      {error ? <ErrorText>{error}</ErrorText> : null}
      {saved ? (
        <div className="mt-3">
          <NoticeText>{t('settings.ai.privacyNotice')}</NoticeText>
        </div>
      ) : null}
    </Card>
  )
}
