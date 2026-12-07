import { useId, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { fieldInputClass, fieldLabelClass } from '@/components/Field'
import { formatDate, parseDate } from '@/lib/format'

interface DateFieldProps {
  label: string
  name: string
  /**
   * The chosen day as YYYY-MM-DD, or '' while the field holds no complete day.
   * A day changed from outside replaces the text, also while the field has focus.
   */
  value: string
  onChange: (day: string) => void
  /** Shows the invalid-day message before the field has been blurred. */
  revealInvalid?: boolean
  required?: boolean
}

/** A calendar day typed as DD/MM/YYYY; a native date input keeps the browser's own order. */
export function DateField({
  label,
  name,
  value,
  onChange,
  revealInvalid = false,
  required = false,
}: DateFieldProps) {
  const { t } = useTranslation()
  const inputId = useId()
  const errorId = `${inputId}-error`
  const [text, setText] = useState(() => formatDate(value))
  const [shownDay, setShownDay] = useState(value)
  const [touched, setTouched] = useState(false)

  // A day the parent changes from outside replaces the text, but never mid-typing.
  if (value !== shownDay) {
    setShownDay(value)
    const typed = parseDate(text)
    if (typed !== value && (value !== '' || typed !== null)) setText(formatDate(value))
  }

  const invalid = text.trim() !== '' && parseDate(text) === null
  const showError = (touched || revealInvalid) && invalid

  function change(raw: string) {
    setText(raw)
    onChange(parseDate(raw) ?? '')
  }

  function blur() {
    setTouched(true)
    const day = parseDate(text)
    if (day !== null) setText(formatDate(day))
  }

  return (
    <div>
      <label htmlFor={inputId} className={fieldLabelClass}>
        {label}
      </label>
      <input
        id={inputId}
        name={name}
        type="text"
        autoComplete="off"
        placeholder={t('common.datePlaceholder')}
        required={required}
        aria-invalid={showError || undefined}
        aria-describedby={showError ? errorId : undefined}
        className={fieldInputClass}
        value={text}
        onChange={(event) => change(event.target.value)}
        onBlur={blur}
      />
      {showError ? (
        <p id={errorId} role="alert" className="mt-1 text-xs text-sf-loss">
          {t('common.dateInvalid')}
        </p>
      ) : null}
    </div>
  )
}
