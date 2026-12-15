import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { Card } from '@/components/Card'
import { ErrorText } from '@/components/Feedback'
import { api } from '@/lib/api'
import { alertLine, firedAt, type AlertView } from '@/lib/alerts'
import { useErrorMessage } from '@/lib/errors'
import { useLatestRead } from '@/lib/latestRead'
import { GradeBadge } from './GradePicker'
import { publishUnread, subscribeChange, useUnreadCount } from './unread'

/** How many alerts the attention band lists. */
const SHOWN = 4

/**
 * The overview's attention band: the unread alerts, newest first. News items join it
 * when the news feature is added.
 */
export function AttentionList({ portfolioId }: { portfolioId: number }) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [alerts, setAlerts] = useState<AlertView[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const count = useUnreadCount(portfolioId)
  // The newest read owns the panel: a slow older answer is dropped, so a
  // mark-read cannot be undone by the read that started before it.
  const read = useLatestRead()

  useEffect(() => {
    let live = true
    const load = () => {
      const mine = read.start()
      setError(null)
      Promise.all([
        api.get<{ count: number }>(`/portfolios/${portfolioId}/alerts/unread`),
        api.get<AlertView[]>(`/portfolios/${portfolioId}/alerts?unread=true&limit=${SHOWN}`),
      ])
        .then(([unread, list]) => {
          if (!live || !read.isLatest(mine)) return
          publishUnread(portfolioId, unread.count)
          setAlerts(list)
        })
        .catch((failure: unknown) => {
          if (live && read.isLatest(mine)) setError(messageOf(failure))
        })
    }
    // A mark-read in the bell announces a change; the band reloads its list.
    const off = subscribeChange(portfolioId, load)
    load()
    return () => {
      live = false
      read.start()
      off()
    }
  }, [portfolioId, messageOf, read])

  if (error !== null) {
    return (
      <Card title={t('alerts.title')}>
        <ErrorText>{error}</ErrorText>
      </Card>
    )
  }
  if (alerts === null) {
    return (
      <Card title={t('alerts.title')}>
        <p role="status" className="text-sm text-sf-text-muted">
          {t('alerts.loading')}
        </p>
      </Card>
    )
  }
  if (count === 0) {
    return (
      <Card title={t('alerts.attention.none')}>
        <p className="text-sm text-sf-text-muted">{t('alerts.attention.quiet')}</p>
      </Card>
    )
  }

  return (
    <Card title={t('alerts.attention.some', { count })}>
      <ul className="space-y-3">
        {alerts.map((alert) => (
          <li
            key={alert.id}
            className="rounded-xl border border-sf-border bg-sf-warn-soft px-3 py-2 text-sm"
          >
            {alert.instrument_id === null ? (
              <p>{alertLine(alert, t)}</p>
            ) : (
              <Link to={`/holdings/${alert.instrument_id}`} className="no-underline">
                {alertLine(alert, t)}
              </Link>
            )}
            <p className="mt-0.5 text-xs text-sf-text-muted">
              {firedAt(alert)}
              <GradeBadge grade={alert.grade} />
            </p>
          </li>
        ))}
      </ul>
      <p className="mt-3 text-xs text-sf-text-muted">{t('alerts.attention.hint')}</p>
    </Card>
  )
}
