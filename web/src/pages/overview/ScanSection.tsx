import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { ErrorText } from '@/components/Feedback'
import { Button } from '@/components/ui/button'
import type { Portfolio } from '@/lib/book'
import { ApiError } from '@/lib/api'
import { useErrorMessage } from '@/lib/errors'
import { formatDate, formatShare } from '@/lib/format'
import { confirmFinding, readScan, requestScan, type Scan, type ScanFinding } from '@/lib/scan'

interface Props {
  portfolio: Portfolio
  /** A viewer reads the stored scan but can neither ask nor confirm. */
  canWrite: boolean
}

const TONE: Record<ScanFinding['severity'], string> = {
  low: 'bg-sf-divider text-sf-text-secondary',
  medium: 'bg-sf-warn-soft text-sf-accent',
  high: 'bg-sf-loss-soft text-sf-loss',
}

/** The newest world-event scan, with the holdings each event touches. */
export function ScanSection({ portfolio, canWrite }: Props) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  // `undefined` until the read answers, `null` when none was asked for.
  const [scan, setScan] = useState<Scan | null | undefined>(undefined)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    let live = true
    readScan(portfolio.id)
      .then((stored) => {
        if (!live) return
        setScan(stored)
        setError(null)
      })
      .catch((failure: unknown) => {
        if (live) setError(messageOf(failure))
      })
    return () => {
      live = false
    }
  }, [portfolio.id, messageOf])

  async function ask() {
    setBusy(true)
    setError(null)
    try {
      setScan(await requestScan(portfolio.id))
    } catch (failure) {
      // Another tab may have spent the day's scan already; show it instead.
      if (failure instanceof ApiError && failure.code === 'scan_exists') {
        try {
          setScan(await readScan(portfolio.id))
          return
        } catch (readFailure) {
          setError(messageOf(readFailure))
          return
        }
      }
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  async function confirm(finding: ScanFinding, instrumentId: number) {
    if (scan === null || scan === undefined) return
    setBusy(true)
    setError(null)
    try {
      setScan(await confirmFinding(portfolio.id, scan, finding, instrumentId))
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  // The server's own installation-day answer, so a browser in another zone
  // cannot disagree with it.
  const askedToday = scan !== null && scan !== undefined && scan.scanned_today
  // A key reads as the exposure map shows it: a region by its name.
  const label = (key: string) =>
    t(`exposure.key.${key}`, { defaultValue: t(`region.${key}`, { defaultValue: key }) })

  return (
    <Card title={t('scan.title')} description={t('scan.description')}>
      {error === null ? null : <ErrorText>{error}</ErrorText>}
      {canWrite ? (
        <div className="mb-4 flex flex-wrap items-center gap-3">
          <Button type="button" disabled={busy || askedToday} onClick={() => void ask()}>
            {busy ? t('scan.asking') : t('scan.ask')}
          </Button>
          {askedToday ? <p className="text-xs text-sf-text-muted">{t('scan.onceADay')}</p> : null}
        </div>
      ) : null}
      {scan === undefined ? (
        error === null ? (
          <p role="status" className="text-sm text-sf-text-muted">
            {t('common.loading')}
          </p>
        ) : null
      ) : scan === null ? (
        <p className="text-sm text-sf-text-muted">
          {canWrite ? t('scan.empty') : t('scan.noneYet')}
        </p>
      ) : (
        <div className="space-y-4">
          <p className="text-sm">{scan.summary}</p>
          <p className="text-xs text-sf-text-muted">
            {t('scan.asked', { date: formatDate(scan.asked_on), model: scan.model })}
          </p>
          {scan.findings.length === 0 ? (
            <p className="text-sm text-sf-text-muted">{t('scan.noFindings')}</p>
          ) : (
            <ul className="space-y-3">
              {scan.findings.map((finding) => (
                <li
                  key={finding.id}
                  className="rounded-xl border border-sf-border bg-sf-surface-sunken p-3"
                >
                  <div className="flex flex-wrap items-center gap-2">
                    <span className={`rounded-full px-2 py-0.5 text-xs ${TONE[finding.severity]}`}>
                      {t(`scan.severity.${finding.severity}`)}
                    </span>
                    <p className="break-words text-sm font-medium">{finding.headline}</p>
                  </div>
                  <p className="mt-1 break-words text-sm text-sf-text-secondary">
                    {finding.detail}
                  </p>
                  <p className="mt-1 break-words font-mono text-xs text-sf-text-muted">
                    {[...finding.regions, ...finding.sectors, ...finding.currencies]
                      .map(label)
                      .join(' · ')}
                  </p>
                  {finding.matched.length === 0 ? (
                    <p className="mt-2 text-xs text-sf-text-muted">{t('scan.noMatch')}</p>
                  ) : (
                    <ul className="mt-2 space-y-1">
                      {finding.matched.map((hit) => (
                        <li
                          key={hit.instrument_id}
                          className="flex flex-wrap items-center gap-2 text-sm"
                        >
                          <span>
                            {t('scan.match', {
                              name: hit.name,
                              percent: formatShare(hit.percent),
                            })}
                          </span>
                          {hit.broken ? (
                            <span className="text-xs text-sf-loss">{t('scan.confirmed')}</span>
                          ) : !hit.has_reason ? (
                            <span className="text-xs text-sf-text-muted">{t('scan.noReason')}</span>
                          ) : canWrite ? (
                            <Button
                              type="button"
                              variant="ghost"
                              disabled={busy}
                              onClick={() => void confirm(finding, hit.instrument_id)}
                            >
                              {t('scan.confirm', { name: hit.name })}
                            </Button>
                          ) : null}
                        </li>
                      ))}
                    </ul>
                  )}
                </li>
              ))}
            </ul>
          )}
          <p className="text-xs text-sf-text-muted">{t('scan.warning')}</p>
        </div>
      )}
    </Card>
  )
}
