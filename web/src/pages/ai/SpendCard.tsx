import { useTranslation } from 'react-i18next'
import { formatMoney } from '@/lib/book'
import { formatShare } from '@/lib/format'
import type { AiStatus } from '@/lib/api'

/** The installation's monthly AI spend against the cap. */
export function SpendCard({ status }: { status: AiStatus | null }) {
  const { t } = useTranslation()
  const spent = Number(status?.spent_eur ?? '0')
  const cap = Number(status?.cap_eur ?? '0')
  const width = cap > 0 ? Math.min(100, (spent / cap) * 100) : 0

  return (
    <section
      aria-labelledby="spend-title"
      className="rounded-2xl border border-border bg-sf-surface p-5 sm:p-6"
    >
      <h2 id="spend-title" className="font-heading text-lg font-semibold tracking-tight">
        {t('aiDesk.spend.title')}
      </h2>
      {status === null ? null : !status.configured ? (
        <p className="mt-2 text-sm text-sf-text-muted">{t('aiDesk.spend.notConfigured')}</p>
      ) : (
        <>
          <div className="mt-2 flex justify-between text-xs text-sf-text-muted">
            <span>{t('aiDesk.spend.month')}</span>
            <span>
              {t('aiDesk.spend.of', {
                spent: formatMoney(status.spent_eur, 'EUR'),
                cap: formatMoney(status.cap_eur, 'EUR'),
              })}
            </span>
          </div>
          <div
            className="mt-1.5 h-2 rounded-full bg-sf-divider"
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(width)}
            aria-label={t('aiDesk.spend.title')}
          >
            <div className="h-2 rounded-full bg-sf-accent" style={{ width: `${width}%` }} />
          </div>
          <p className="mt-2 text-xs text-sf-text-muted">{formatShare(String(width), 0)}</p>
        </>
      )}
    </section>
  )
}
