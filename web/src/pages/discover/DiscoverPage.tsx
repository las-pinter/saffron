import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useAuth } from '@/auth/context'
import { ErrorText, NoticeText } from '@/components/Feedback'
import { Button } from '@/components/ui/button'
import { useErrorMessage } from '@/lib/errors'
import { scanNow, unwatchInstrument, watchInstrument, type DiscoverCandidate } from '@/lib/discover'
import type { Portfolio } from '@/lib/book'
import { formatDate } from '@/lib/format'
import { NoPortfolioCard } from '@/portfolio/NoPortfolioCard'
import { usePortfolio } from '@/portfolio/context'
import { CandidatePanel } from './CandidatePanel'
import { CandidateTable } from './CandidateTable'
import { shownBy, type Filter } from './filters'
import { UniverseEditor } from './UniverseEditor'
import { useDiscover } from './useDiscover'

/** The discover page of one portfolio. */
function Discover({ portfolio }: { portfolio: Portfolio }) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const { user } = useAuth()
  const data = useDiscover(portfolio.id)
  const [editing, setEditing] = useState(false)
  const [filter, setFilter] = useState<Filter>('all')
  const [selectedId, setSelectedId] = useState<number | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [scanning, setScanning] = useState(false)
  const [scanError, setScanError] = useState<string | null>(null)
  const [scanNotice, setScanNotice] = useState<string | null>(null)
  const canWrite = portfolio.role !== 'viewer'
  const candidates = data.discover?.candidates ?? []
  const shown = shownBy(candidates, filter)
  const selected =
    shown.find((candidate) => candidate.instrument_id === selectedId) ?? shown[0] ?? null
  const scanned = data.discover?.scanned_day ?? null
  const reviewed = data.discover?.reviewed_day ?? null

  async function scan() {
    setScanning(true)
    setScanError(null)
    setScanNotice(null)
    try {
      const done = await scanNow()
      const reloaded = await data.reload()
      if (reloaded) setScanNotice(t('discover.scannedNow', { count: done.scanned }))
    } catch (failure) {
      setScanError(messageOf(failure))
    } finally {
      setScanning(false)
    }
  }

  async function toggleWatch(candidate: DiscoverCandidate) {
    setBusy(true)
    setError(null)
    setNotice(null)
    try {
      if (candidate.watched) {
        await unwatchInstrument(portfolio.id, candidate.instrument_id)
        await data.reload()
        setNotice(t('discover.panel.unwatched'))
      } else {
        await watchInstrument(portfolio.id, candidate.instrument_id)
        await data.reload()
        setNotice(t('discover.panel.watched'))
      }
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="space-y-6">
      <header className="flex flex-wrap items-end justify-between gap-4">
        <div className="min-w-0">
          <h1 className="font-heading text-3xl font-semibold tracking-tight">
            {t('nav.discover')}
          </h1>
          {data.loaded ? (
            <p className="mt-1 text-sm text-sf-text-muted">
              {scanned === null
                ? t('discover.notScanned')
                : t('discover.subtitle', { day: formatDate(scanned), count: candidates.length })}
            </p>
          ) : data.error === null ? (
            <p role="status" className="mt-1 text-sm text-sf-text-muted">
              {t('common.loading')}
            </p>
          ) : null}
          {!data.loaded ? null : (
            <p className="text-xs text-sf-text-muted">
              {reviewed === null
                ? t('discover.noReview')
                : t('discover.reviewed', { day: formatDate(reviewed) })}
            </p>
          )}
        </div>
        {user?.is_admin ? (
          <div className="flex flex-wrap gap-2">
            <Button type="button" variant="outline" disabled={scanning} onClick={() => void scan()}>
              {scanning ? t('discover.scanning') : t('discover.scanNow')}
            </Button>
            <Button
              type="button"
              variant="outline"
              aria-expanded={editing}
              aria-controls={editing ? 'universe-editor' : undefined}
              onClick={() => setEditing((open) => !open)}
            >
              {t('discover.universe.edit')}
            </Button>
          </div>
        ) : null}
      </header>
      {scanError === null ? null : <ErrorText>{scanError}</ErrorText>}
      {scanNotice === null ? null : <NoticeText>{scanNotice}</NoticeText>}
      {editing ? (
        <UniverseEditor
          onChanged={() => {
            void data.reload()
          }}
        />
      ) : null}
      {data.error === null ? null : <ErrorText>{data.error}</ErrorText>}
      {!data.loaded ? null : (
        <div className="flex flex-col gap-6 xl:flex-row xl:items-start">
          <div className="flex min-w-0 flex-1 flex-col">
            <CandidateTable
              candidates={candidates}
              shown={shown}
              filter={filter}
              onFilter={(next) => {
                setFilter(next)
                setError(null)
                setNotice(null)
              }}
              selectedId={selected?.instrument_id ?? null}
              onSelect={(instrumentId) => {
                setSelectedId(instrumentId)
                setError(null)
                setNotice(null)
              }}
            />
          </div>
          <div className="w-full xl:w-96">
            <CandidatePanel
              candidate={selected}
              reviewDay={reviewed}
              canWrite={canWrite}
              busy={busy}
              error={error}
              notice={notice}
              onToggle={toggleWatch}
            />
          </div>
        </div>
      )}
    </div>
  )
}

/** `/discover`: the universe and the watchlist, ranked by fit, with the day's note. */
export function DiscoverPage() {
  const { selected, loading } = usePortfolio()
  if (selected === null) {
    return <div className="space-y-6">{loading ? null : <NoPortfolioCard />}</div>
  }
  return <Discover key={selected.id} portfolio={selected} />
}
