import { useCallback, useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { FigureInfo } from '@/components/FigureInfo'
import { ErrorText } from '@/components/Feedback'
import { useErrorMessage } from '@/lib/errors'
import type { Bucket, Exposure } from '@/lib/exposure'
import { readExposure } from '@/lib/exposure'
import { formatShare } from '@/lib/format'

/** One dimension of the map: its slices, largest first. */
function Slices({
  title,
  buckets,
  namespace,
}: {
  title: string
  buckets: Bucket[]
  /** The translation group the keys belong to, such as `assetClass`. */
  namespace?: string
}) {
  const { t } = useTranslation()
  if (buckets.length === 0) return null
  return (
    <div>
      <h3 className="text-sm font-semibold">{title}</h3>
      <ul className="mt-2 space-y-2">
        {buckets.map((bucket) => (
          <li key={bucket.key}>
            <div className="flex flex-wrap justify-between gap-2 text-sm">
              <span>
                {t(`exposure.key.${bucket.key}`, {
                  defaultValue:
                    namespace === undefined
                      ? bucket.key
                      : t(`${namespace}.${bucket.key}`, { defaultValue: bucket.key }),
                })}
              </span>
              <strong>{formatShare(bucket.percent)}</strong>
            </div>
            <div className="mt-1 h-1.5 rounded bg-sf-divider" aria-hidden="true">
              <div
                className="h-1.5 rounded bg-sf-accent"
                style={{
                  width: `${Math.min(100, Math.max(0, Number(bucket.percent))).toString()}%`,
                }}
              />
            </div>
          </li>
        ))}
      </ul>
    </div>
  )
}

/** The exposure map of one portfolio. */
export function ExposureSection({ portfolioId }: { portfolioId: number }) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [exposure, setExposure] = useState<Exposure | null>(null)
  const [error, setError] = useState<string | null>(null)

  const apply = useCallback((next: Exposure) => {
    setExposure(next)
    setError(null)
  }, [])

  useEffect(() => {
    let live = true
    readExposure(portfolioId)
      .then((next) => {
        if (live) apply(next)
      })
      .catch((failure: unknown) => {
        if (live) setError(messageOf(failure))
      })
    return () => {
      live = false
    }
  }, [portfolioId, apply, messageOf])

  return (
    <Card
      title={t('exposure.title')}
      description={t('exposure.description')}
      info={<FigureInfo label={t('exposure.title')}>{t('exposure.info')}</FigureInfo>}
    >
      {error === null ? null : <ErrorText>{error}</ErrorText>}
      {exposure === null ? (
        error === null ? (
          <p role="status" className="text-sm text-sf-text-muted">
            {t('common.loading')}
          </p>
        ) : null
      ) : exposure.asset_classes.length === 0 ? (
        <p className="text-sm text-sf-text-muted">{t('exposure.empty')}</p>
      ) : (
        <div className="grid gap-6 sm:grid-cols-2">
          <Slices
            title={t('exposure.assetClasses')}
            buckets={exposure.asset_classes}
            namespace="assetClass"
          />
          <Slices title={t('exposure.regions')} buckets={exposure.regions} namespace="region" />
          <Slices title={t('exposure.sectors')} buckets={exposure.sectors} />
          <Slices title={t('exposure.currencies')} buckets={exposure.currencies} />
          {exposure.companies.length === 0 ? null : (
            <div className="sm:col-span-2">
              <h3 className="text-sm font-semibold">{t('exposure.companies')}</h3>
              <ul className="mt-2 divide-y divide-sf-divider text-sm">
                {exposure.companies.map((company) => (
                  <li key={company.name} className="flex justify-between gap-2 py-1">
                    <span>{company.name}</span>
                    <strong>{formatShare(company.percent)}</strong>
                  </li>
                ))}
              </ul>
            </div>
          )}
        </div>
      )}
      {exposure === null || exposure.unpriced_currencies.length === 0 ? null : (
        <p className="mt-2 text-sm text-sf-text-muted">
          {t('exposure.unpricedCash', { currencies: exposure.unpriced_currencies.join(', ') })}
        </p>
      )}
      {exposure === null || exposure.not_broken_down.length === 0 ? null : (
        <p className="mt-4 text-sm text-sf-text-muted">
          {t('exposure.notBrokenDown', {
            funds: exposure.not_broken_down
              .map((fund) => `${fund.name} ${formatShare(fund.percent)}`)
              .join(', '),
          })}
        </p>
      )}
    </Card>
  )
}
