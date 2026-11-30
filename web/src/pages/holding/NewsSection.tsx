import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import type { NewsItem, Sentiment } from '@/lib/news'
import { readNews } from '@/lib/news'
import { ErrorText } from '@/components/Feedback'
import { formatDateTime } from '@/lib/format'

const SHOWN = 5

/** The news items that name one instrument, with the AI reading of each. */
export function NewsSection({
  portfolioId,
  instrumentId,
}: {
  portfolioId: number
  instrumentId: number
}) {
  const { t } = useTranslation()
  const [items, setItems] = useState<NewsItem[] | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    let live = true
    readNews(portfolioId, instrumentId, SHOWN)
      .then((loaded) => {
        if (!live) return
        setItems(loaded)
        setError(null)
      })
      .catch((failure: unknown) => {
        if (!live) return
        setError(failure instanceof Error ? failure.message : String(failure))
      })
    return () => {
      live = false
    }
  }, [portfolioId, instrumentId])

  return (
    <section
      aria-labelledby="news-title"
      className="rounded-2xl border border-border bg-sf-surface p-5 sm:p-6"
    >
      <h2 id="news-title" className="font-heading text-lg font-semibold tracking-tight">
        {t('holding.news.title')}
      </h2>
      {error === null ? null : <ErrorText>{error}</ErrorText>}
      {items !== null && items.length === 0 ? (
        <p className="mt-2 text-sm text-sf-text-muted">{t('holding.news.empty')}</p>
      ) : null}
      {items === null ? null : (
        <ul className="mt-3 space-y-4">
          {items.map((item) => (
            <li key={item.id} className="border-t border-sf-divider pt-3 first:border-0 first:pt-0">
              <a
                href={item.url}
                target="_blank"
                rel="noreferrer"
                className="font-semibold hover:text-sf-accent"
              >
                {item.title}
              </a>
              {item.summary === null ? null : (
                <p className="mt-1 text-sm text-sf-text-secondary">{item.summary}</p>
              )}
              {item.analysis === null ? null : (
                <div className="mt-2 rounded-lg bg-sf-surface-sunken px-3 py-2 text-sm">
                  <p className="text-xs text-sf-text-muted">{t('holding.news.reading')}</p>
                  <p className="mt-1">{item.analysis.summary}</p>
                  <p className="mt-1 flex flex-wrap gap-x-3 text-xs text-sf-text-muted">
                    <SentimentLabel sentiment={item.analysis.sentiment} />
                    <span>{t('holding.news.impact', { value: item.analysis.impact })}</span>
                    <span>
                      {t('holding.news.confidence', {
                        value: t(`aiDesk.confidence.${item.analysis.confidence}`),
                      })}
                    </span>
                  </p>
                </div>
              )}
              <p className="mt-1 text-xs text-sf-text-muted">
                {item.publisher === null
                  ? t('holding.news.stamp', {
                      source: t(`holding.news.source.${item.source}`, {
                        defaultValue: item.source,
                      }),
                      time: formatDateTime(item.published_at),
                    })
                  : t('holding.news.stampWithPublisher', {
                      publisher: item.publisher,
                      time: formatDateTime(item.published_at),
                    })}
              </p>
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

/** The sentiment with its own sign, so colour is never the only signal. */
function SentimentLabel({ sentiment }: { sentiment: Sentiment }) {
  const { t } = useTranslation()
  const mark = sentiment === 'positive' ? '▲' : sentiment === 'negative' ? '▼' : '●'
  const tone =
    sentiment === 'positive'
      ? 'text-sf-gain'
      : sentiment === 'negative'
        ? 'text-sf-loss'
        : 'text-sf-text-muted'
  return (
    <span className={tone}>
      {mark} {t(`holding.news.sentiment.${sentiment}`)}
    </span>
  )
}
