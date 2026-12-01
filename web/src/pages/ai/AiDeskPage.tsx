import { useTranslation } from 'react-i18next'
import { ErrorText } from '@/components/Feedback'
import { NoPortfolioCard } from '@/portfolio/NoPortfolioCard'
import { usePortfolio } from '@/portfolio/context'
import type { Portfolio } from '@/lib/book'
import { AskBox } from './AskBox'
import { CallsTable } from './CallsTable'
import { ConnectedAgents } from './ConnectedAgents'
import { DigestCard } from './DigestCard'
import { SpendCard } from './SpendCard'
import { TrackRecordCard } from './TrackRecordCard'
import { useDesk } from './useDesk'

/** The AI desk of one portfolio. */
function Desk({ portfolio }: { portfolio: Portfolio }) {
  const { t } = useTranslation()
  const desk = useDesk(portfolio.id)
  const canWrite = portfolio.role !== 'viewer'
  const denyAsk = desk.status?.privacy ? t('aiDesk.spend.privacy') : null

  return (
    <div className="space-y-6">
      <header>
        <h1 className="font-heading text-3xl font-semibold tracking-tight">{t('nav.aiDesk')}</h1>
        <p className="mt-1 text-sm text-sf-text-muted">{t('aiDesk.subtitle')}</p>
      </header>
      {desk.error === null ? null : <ErrorText>{desk.error}</ErrorText>}
      {!desk.loaded ? null : (
        <div className="flex flex-col gap-6 xl:flex-row">
          <div className="flex min-w-0 flex-1 flex-col gap-6">
            <DigestCard
              portfolioId={portfolio.id}
              digest={desk.digest}
              history={desk.history}
              canRun={canWrite}
              onRan={desk.reload}
            />
            <CallsTable calls={desk.track?.calls ?? []} held={desk.held} />
            <AskBox
              key={portfolio.id}
              portfolioId={portfolio.id}
              enabled={canWrite && denyAsk === null}
              denial={canWrite ? denyAsk : null}
              searchAllowed={desk.status?.web_search ?? false}
              searchAvailable={desk.status?.web_search_available ?? false}
            />
          </div>
          <aside className="flex w-full flex-col gap-6 xl:w-96">
            <SpendCard status={desk.status} />
            <TrackRecordCard track={desk.track} />
            <ConnectedAgents />
          </aside>
        </div>
      )}
    </div>
  )
}

/** `/ai`: the digest, the calls and their record, the spend, and the ask box. */
export function AiDeskPage() {
  const { selected, loading } = usePortfolio()
  if (selected === null) {
    return <div className="space-y-6">{loading ? null : <NoPortfolioCard />}</div>
  }
  return <Desk key={selected.id} portfolio={selected} />
}
