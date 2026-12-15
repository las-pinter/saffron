import { useTranslation } from 'react-i18next'
import { GRADES, type Grade } from '@/lib/alerts'

interface GradePickerProps {
  label: string
  value: Grade
  disabled?: boolean
  onChange: (grade: Grade) => void
}

/** The grade an alert was raised with, shown when it is more than `info`. */
export function GradeBadge({ grade }: { grade: Grade }) {
  const { t } = useTranslation()
  if (grade === 'info') return null
  const tone = grade === 'act' ? 'text-sf-loss' : 'text-sf-text-secondary'
  return <span className={`font-semibold ${tone}`}> · {t(`alerts.gradeBadge.${grade}`)}</span>
}

/** A compact choice of how far an alert travels: inbox, digest, or phone. */
export function GradePicker({ label, value, disabled = false, onChange }: GradePickerProps) {
  const { t } = useTranslation()
  return (
    <label className="flex items-center gap-2 text-xs text-sf-text-muted">
      <span>{label}</span>
      <select
        value={value}
        disabled={disabled}
        onChange={(event) => onChange(event.target.value as Grade)}
        className="h-9 rounded-lg border border-sf-border bg-sf-surface px-2 text-sm text-foreground disabled:opacity-60 max-sm:min-h-11"
      >
        {GRADES.map((grade) => (
          <option key={grade} value={grade}>
            {t(`alerts.grade.${grade}`)}
          </option>
        ))}
      </select>
    </label>
  )
}
