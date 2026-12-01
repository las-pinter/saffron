import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { CreatePortfolioForm } from './CreatePortfolioForm'

/** What a page shows while the user has no portfolio to look at. */
export function NoPortfolioCard() {
  const { t } = useTranslation()

  return (
    <Card
      title={t('holdings.noPortfolio.title')}
      description={t('holdings.noPortfolio.description')}
    >
      <CreatePortfolioForm />
    </Card>
  )
}
