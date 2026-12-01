import { useTranslation } from 'react-i18next'
import { confidenceWidth, type Confidence } from '@/lib/ai'

/** A confidence band as a labelled bar; the band, not a made-up percent, is the figure. */
export function ConfidenceBar({ confidence }: { confidence: Confidence }) {
  const { t } = useTranslation()
  return (
    <div>
      <div className="flex items-center justify-between text-xs text-sf-ai-text-muted">
        <span>{t('aiDesk.calls.confidence')}</span>
        <span>{t(`aiDesk.confidence.${confidence}`)}</span>
      </div>
      <div className="mt-1 h-1.5 rounded-full bg-sf-ai-track">
        <div
          className="h-1.5 rounded-full bg-sf-accent"
          style={{ width: `${confidenceWidth(confidence)}%` }}
        />
      </div>
    </div>
  )
}
