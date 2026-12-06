import { useTranslation } from 'react-i18next'
import { Field } from '@/components/Field'

interface ReplyBudgetFieldProps {
  label: string
  value: string
  fallback: number
  max: number
  invalid: boolean
  disabled: boolean
  onChange: (value: string) => void
}

/** One job's reply-budget field, with its default and any error in the hint. */
export function ReplyBudgetField({
  label,
  value,
  fallback,
  max,
  invalid,
  disabled,
  onChange,
}: ReplyBudgetFieldProps) {
  const { t } = useTranslation()
  return (
    <Field
      label={label}
      value={value}
      placeholder={String(fallback)}
      inputMode="numeric"
      autoComplete="off"
      aria-invalid={invalid || undefined}
      hint={
        invalid
          ? t('settings.ai.budgetInvalid', { max })
          : t('settings.ai.budgetHint', { tokens: fallback })
      }
      disabled={disabled}
      onChange={(event) => onChange(event.target.value)}
    />
  )
}
