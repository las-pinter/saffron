/** The candidate table: filter chips over the ranked universe and the watchlist. */

import { useTranslation } from 'react-i18next'
import type { DiscoverCandidate } from '@/lib/discover'
import { formatDrawdown, formatPercent, formatScore, formatShare } from '@/lib/format'
import { FILTERS, shownBy, type Filter } from './filters'
import { label } from './labels'

interface Props {
  candidates: DiscoverCandidate[]
  shown: DiscoverCandidate[]
  filter: Filter
  onFilter: (filter: Filter) => void
  selectedId: number | null
  onSelect: (instrumentId: number) => void
}

/** A six-month return with its arrow; a missing or flat return stays muted. */
function change(
  text: string | null,
  gain: string,
  loss: string,
): { text: string; className: string } {
  if (text === null) return { text: '—', className: 'text-sf-text-muted' }
  const value = Number(text)
  if (!Number.isFinite(value) || value === 0) {
    return { text: formatPercent(text), className: 'text-sf-text-muted' }
  }
  return value < 0
    ? { text: `▼ ${formatPercent(text)}`, className: loss }
    : { text: `▲ ${formatPercent(text)}`, className: gain }
}

/** `/discover`: the ranked candidates with their chips. */
export function CandidateTable({
  candidates,
  shown,
  filter,
  onFilter,
  selectedId,
  onSelect,
}: Props) {
  const { t } = useTranslation()
  const count = (option: Filter) => shownBy(candidates, option).length
  // The rank is the candidate's place in the whole universe, so a chip keeps it.
  const rankOf = new Map(
    candidates.map((candidate, index) => [candidate.instrument_id, index + 1] as const),
  )

  return (
    <section
      aria-labelledby="candidates-title"
      className="min-w-0 rounded-2xl border border-border bg-sf-surface p-5 sm:p-6"
    >
      <h2 id="candidates-title" className="font-heading text-lg font-semibold tracking-tight">
        {t('discover.candidates.title')}
      </h2>
      <div
        role="group"
        aria-label={t('discover.candidates.filter')}
        className="mt-3 flex flex-wrap gap-1.5"
      >
        {FILTERS.map((option) => (
          <button
            key={option}
            type="button"
            aria-pressed={filter === option}
            onClick={() => onFilter(option)}
            className={
              filter === option
                ? 'min-h-11 rounded-full bg-sf-accent px-3 py-1 text-xs font-semibold text-sf-on-accent'
                : 'min-h-11 rounded-full border border-border px-3 py-1 text-xs'
            }
          >
            {t(`discover.candidates.${option}`, { count: count(option) })}
          </button>
        ))}
      </div>
      {shown.length === 0 ? (
        <p className="mt-4 text-sm text-sf-text-muted">
          {candidates.length === 0
            ? t('discover.candidates.emptyUniverse')
            : t('discover.candidates.empty')}
        </p>
      ) : (
        <div className="mt-3 overflow-x-auto">
          <table className="w-full min-w-[620px] text-sm">
            <thead>
              <tr className="text-right text-xs text-sf-text-muted">
                <th scope="col" className="border-b border-border px-2 py-2 text-left font-medium">
                  #
                </th>
                <th scope="col" className="border-b border-border px-2 py-2 text-left font-medium">
                  {t('discover.candidates.instrument')}
                </th>
                <th scope="col" className="border-b border-border px-2 py-2 font-medium">
                  {t('discover.candidates.return')}
                </th>
                <th scope="col" className="border-b border-border px-2 py-2 font-medium">
                  {t('discover.candidates.drawdown')}
                </th>
                <th scope="col" className="border-b border-border px-2 py-2 font-medium">
                  {t('discover.candidates.fee')}
                </th>
                <th scope="col" className="border-b border-border px-2 py-2 font-medium">
                  {t('discover.candidates.fit')}
                </th>
              </tr>
            </thead>
            <tbody>
              {shown.map((candidate) => {
                const rank = rankOf.get(candidate.instrument_id) ?? 0
                const selected = candidate.instrument_id === selectedId
                const move = change(candidate.return_6m, 'text-sf-gain', 'text-sf-loss')
                return (
                  <tr key={candidate.instrument_id} className={selected ? 'bg-sf-warn-soft' : ''}>
                    <td className="border-b border-border px-2 py-3 text-sf-text-muted">
                      {candidate.fit_percent === null ? '—' : rank}
                    </td>
                    <th
                      scope="row"
                      className="max-w-56 border-b border-border px-2 py-3 text-left font-normal break-words"
                    >
                      <button
                        type="button"
                        aria-current={selected ? 'true' : undefined}
                        onClick={() => onSelect(candidate.instrument_id)}
                        className="min-h-11 text-left font-semibold hover:text-sf-accent"
                      >
                        {candidate.name}
                      </button>
                      <span className="block text-xs text-sf-text-muted">
                        {[
                          label(t, 'instrumentKind', candidate.kind),
                          candidate.symbol,
                          label(t, 'assetClass', candidate.asset_class),
                        ]
                          .filter(Boolean)
                          .join(' · ')}
                      </span>
                    </th>
                    <td className={`px-2 py-3 text-right ${move.className}`}>{move.text}</td>
                    <td className="px-2 py-3 text-right">{formatDrawdown(candidate.drawdown)}</td>
                    <td className="px-2 py-3 text-right">{formatShare(candidate.fee_percent)}</td>
                    <td className="px-2 py-3 text-right font-semibold">
                      {formatScore(candidate.fit_percent)}
                    </td>
                  </tr>
                )
              })}
            </tbody>
          </table>
        </div>
      )}
      <p className="mt-3 text-xs text-sf-text-muted">{t('discover.candidates.formula')}</p>
    </section>
  )
}
