import { useCallback, useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { Bell } from 'lucide-react'
import { ErrorText } from '@/components/Feedback'
import { Button } from '@/components/ui/button'
import { api } from '@/lib/api'
import { alertLine, firedAt, PORTFOLIO_KINDS, type AlertView } from '@/lib/alerts'
import type { Portfolio } from '@/lib/book'
import { useErrorMessage } from '@/lib/errors'
import { useLatestRead } from '@/lib/latestRead'
import { usePortfolio } from '@/portfolio/context'
import { GradeBadge } from './GradePicker'
import { publishChange, publishUnread, useUnreadCount } from './unread'
import { RuleList } from './RuleList'

/** The newest alerts the panel lists. */
const PANEL_LIMIT = 20

interface BellData {
  count: number
  alerts: AlertView[]
}

async function readBell(base: string): Promise<BellData> {
  const [unread, list] = await Promise.all([
    api.get<{ count: number }>(`${base}/alerts/unread`),
    api.get<AlertView[]>(`${base}/alerts?limit=${PANEL_LIMIT}`),
  ])
  return { count: unread.count, alerts: list }
}

/**
 * The header bell: the unread count, a panel of the newest alerts, and the
 * portfolio's own rules. Instrument rules live on the holding page.
 */
export function AlertBell() {
  const { selected } = usePortfolio()
  if (selected === null) return null
  // Keyed by portfolio, so a switch starts from a clean count and list.
  return <BellPanel key={selected.id} portfolio={selected} />
}

function BellPanel({ portfolio }: { portfolio: Portfolio }) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [alerts, setAlerts] = useState<AlertView[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const base = `/portfolios/${portfolio.id}`
  const count = useUnreadCount(portfolio.id)
  // The newest read owns the panel, so a slow older answer cannot undo a
  // mark-read that started after it.
  const read = useLatestRead()

  const show = useCallback(
    (data: BellData) => {
      publishUnread(portfolio.id, data.count)
      setAlerts(data.alerts)
    },
    [portfolio.id],
  )

  const refresh = useCallback(async () => {
    const mine = read.start()
    const data = await readBell(base)
    if (read.isLatest(mine)) show(data)
  }, [base, read, show])

  useEffect(() => {
    let live = true
    const mine = read.start()
    readBell(base)
      .then((data) => {
        if (live && read.isLatest(mine)) show(data)
      })
      .catch((failure: unknown) => {
        if (live && read.isLatest(mine)) setError(messageOf(failure))
      })
    return () => {
      live = false
      read.start()
    }
  }, [base, messageOf, read, show])

  async function run(action: () => Promise<void>) {
    setBusy(true)
    setError(null)
    try {
      await action()
      await refresh()
      publishChange(portfolio.id)
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  async function markAllRead() {
    await run(() => api.post(`${base}/alerts/read`))
  }

  async function markRead(alert: AlertView) {
    if (alert.read_at !== null) return
    await run(() => api.post(`${base}/alerts/${alert.id}/read`))
  }

  async function checkNow() {
    await run(() => api.post(`${base}/alerts/run`))
  }

  const label = t('alerts.bell', { count })

  return (
    <details className="relative">
      <summary
        aria-label={label}
        className="flex min-h-11 cursor-pointer list-none items-center gap-1.5 rounded-lg px-3 py-2 text-sf-text-secondary hover:text-foreground [&::-webkit-details-marker]:hidden"
      >
        <Bell size={19} aria-hidden="true" />
        {count > 0 ? (
          <span className="rounded-full bg-sf-crimson px-1.5 text-xs font-semibold text-sf-on-crimson">
            {count}
          </span>
        ) : null}
      </summary>
      <div className="absolute right-0 z-20 mt-2 w-[min(24rem,calc(100vw-2rem))] rounded-xl border border-border bg-sf-surface p-4 shadow-lg">
        <div className="flex flex-wrap items-center gap-2">
          <h2 className="mr-auto font-heading text-base font-semibold">{t('alerts.title')}</h2>
          {count > 0 && portfolio.role !== 'viewer' ? (
            <Button type="button" variant="ghost" disabled={busy} onClick={markAllRead}>
              {t('alerts.markAllRead')}
            </Button>
          ) : null}
          {portfolio.role !== 'viewer' ? (
            <Button type="button" variant="outline" disabled={busy} onClick={checkNow}>
              {t('alerts.checkNow')}
            </Button>
          ) : null}
        </div>
        {error ? <ErrorText>{error}</ErrorText> : null}
        {alerts === null && error === null ? (
          <p role="status" className="mt-3 text-sm text-sf-text-muted">
            {t('alerts.loading')}
          </p>
        ) : alerts === null ? null : alerts.length === 0 ? (
          <p className="mt-3 text-sm text-sf-text-muted">{t('alerts.empty')}</p>
        ) : (
          <ul className="mt-3 max-h-80 space-y-2 overflow-y-auto">
            {alerts.map((alert) => (
              <AlertItem
                key={alert.id}
                alert={alert}
                onOpen={portfolio.role === 'viewer' ? undefined : () => void markRead(alert)}
              />
            ))}
          </ul>
        )}
        <div className="mt-4 border-t border-sf-border pt-4">
          <h3 className="text-sm font-semibold">{t('alerts.rules.portfolioTitle')}</h3>
          <p className="mt-1 text-xs text-sf-text-muted">{t('alerts.rules.portfolioHint')}</p>
          <RuleList portfolio={portfolio} kinds={PORTFOLIO_KINDS} />
        </div>
      </div>
    </details>
  )
}

function AlertItem({ alert, onOpen }: { alert: AlertView; onOpen?: () => void }) {
  const { t } = useTranslation()
  const unread = alert.read_at === null
  const body = alertLine(alert, t)

  return (
    <li className="flex items-start gap-2 text-sm">
      <span
        aria-hidden="true"
        className={`mt-1.5 size-2 shrink-0 rounded-full ${unread ? 'bg-sf-crimson' : 'border border-sf-text-muted'}`}
      />
      <div className="min-w-0">
        {alert.instrument_id === null ? (
          <div className="flex flex-wrap items-center gap-2">
            <p className="text-foreground">{body}</p>
            {unread && onOpen ? (
              <Button type="button" variant="ghost" onClick={onOpen}>
                {t('alerts.markRead')}
              </Button>
            ) : null}
          </div>
        ) : (
          <Link to={`/holdings/${alert.instrument_id}`} className="no-underline" onClick={onOpen}>
            {body}
          </Link>
        )}
        <p className="text-xs text-sf-text-muted">
          {firedAt(alert)}
          <GradeBadge grade={alert.grade} />
          {unread ? <span className="sr-only"> — {t('alerts.unread')}</span> : null}
        </p>
      </div>
    </li>
  )
}
