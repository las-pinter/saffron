import { useId, useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { CheckField, Field, SelectField } from '@/components/Field'
import { ErrorText } from '@/components/Feedback'
import { Button } from '@/components/ui/button'
import { GradePicker } from '@/alerts/GradePicker'
import { api } from '@/lib/api'
import type { Grade } from '@/lib/alerts'
import type { Account, Portfolio } from '@/lib/book'
import { useErrorMessage } from '@/lib/errors'
import {
  formulaValuesText,
  type Formula,
  type FormulaFormat,
  type FormulaScope,
  type FormulaSuggestion,
  type FormulaValue,
} from '@/lib/formulas'
import { FormulaHelp } from './FormulaHelp'
import { SELL_RULE_TEMPLATES, type SellRuleTemplate } from './templates'

interface FormulaEditorProps {
  portfolio: Portfolio
  /** What the formula reads; fixed by the surface it is edited on. */
  scope: FormulaScope
  /** The formula being changed; null creates one. */
  formula: Formula | null
  /** The instrument a holding formula previews against. */
  instrumentId?: number
  /** The portfolio's accounts, to name a holding preview's values. */
  accounts?: Account[] | null
  onSaved: () => void | Promise<void>
  onCancel: () => void
}

/** The formula form: the definition, its alert, a preview, and the AI request. */
export function FormulaEditor({
  portfolio,
  scope,
  formula,
  instrumentId,
  accounts,
  onSaved,
  onCancel,
}: FormulaEditorProps) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const expressionId = useId()
  const path = `/portfolios/${portfolio.id}/formulas`
  const [name, setName] = useState(formula?.name ?? '')
  const [expression, setExpression] = useState(formula?.expression ?? '')
  const [description, setDescription] = useState(formula?.description ?? '')
  const [format, setFormat] = useState<FormulaFormat>(formula?.format ?? 'number')
  const [metric, setMetric] = useState(formula?.show_as_metric ?? true)
  const [alertOn, setAlertOn] = useState(formula?.alert?.enabled ?? false)
  const [grade, setGrade] = useState<Grade>(formula?.alert?.grade ?? 'info')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [preview, setPreview] = useState<FormulaValue[] | null>(null)
  const [previewing, setPreviewing] = useState(false)
  const [previewError, setPreviewError] = useState<string | null>(null)
  const [ask, setAsk] = useState('')
  const [asking, setAsking] = useState(false)
  const [suggestion, setSuggestion] = useState<FormulaSuggestion | null>(null)

  function changeExpression(next: string) {
    setExpression(next)
    setPreview(null)
    setPreviewError(null)
  }

  function changeAsk(next: string) {
    setAsk(next)
    setSuggestion(null)
  }

  /** Fills the form from a ready-made sell rule; the save is an ordinary one. */
  function applyTemplate(template: SellRuleTemplate) {
    setName(t(`formulas.templates.${template.key}.name`))
    setDescription(t(`formulas.templates.${template.key}.description`))
    setFormat('number')
    setMetric(false)
    setAlertOn(true)
    // A fired sell rule is one to act on, so it reaches the phone.
    setGrade('act')
    changeExpression(template.expression)
  }

  async function check() {
    setPreviewing(true)
    setPreview(null)
    setPreviewError(null)
    try {
      const reply = await api.post<{ values: FormulaValue[] }>(`${path}/preview`, {
        scope,
        expression: expression.trim(),
        ...(instrumentId === undefined ? {} : { instrument_id: instrumentId }),
      })
      setPreview(reply.values)
    } catch (failure) {
      setPreviewError(messageOf(failure))
    } finally {
      setPreviewing(false)
    }
  }

  async function askAi() {
    setAsking(true)
    setError(null)
    try {
      const reply = await api.post<FormulaSuggestion>(`${path}/suggest`, {
        request: ask.trim(),
        scope,
        format,
      })
      changeExpression(reply.expression)
      setSuggestion(reply)
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setAsking(false)
    }
  }

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setBusy(true)
    setError(null)
    const definition = {
      name: name.trim(),
      expression: expression.trim(),
      description: description.trim(),
      format,
      show_as_metric: metric,
    }
    // A new formula only gets a rule when the alert is switched on; an existing
    // one always sends its setting, so switching it off disables the rule.
    const alert =
      formula === null
        ? alertOn
          ? { alert: { enabled: true, grade } }
          : {}
        : { alert: { enabled: alertOn, grade } }
    try {
      if (formula === null) {
        await api.post(path, { ...definition, scope, ...alert })
      } else {
        await api.patch(`${path}/${formula.id}`, { ...definition, ...alert })
      }
      await onSaved()
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  const nothingEnabled = !metric && !alertOn
  const previewText =
    preview === null
      ? null
      : formulaValuesText(format, preview, portfolio.base_currency, accounts ?? null)

  return (
    <form
      onSubmit={(event) => void save(event)}
      aria-label={
        formula === null ? t('formulas.newLabel') : t('formulas.editLabel', { name: formula.name })
      }
      className="space-y-4 rounded-xl border border-sf-border bg-sf-surface-sunken p-4"
    >
      {error === null ? null : <ErrorText>{error}</ErrorText>}
      {formula === null && scope === 'holding' ? (
        <div
          role="group"
          aria-label={t('formulas.templateTitle')}
          className="flex flex-wrap items-center gap-2"
        >
          <p className="text-sm font-medium text-sf-text-secondary">
            {t('formulas.templateTitle')}
          </p>
          {SELL_RULE_TEMPLATES.map((template) => (
            <Button
              key={template.key}
              type="button"
              variant="outline"
              onClick={() => applyTemplate(template)}
            >
              {t(`formulas.templates.${template.key}.name`)}
            </Button>
          ))}
        </div>
      ) : null}
      <div className="grid gap-4 sm:grid-cols-2">
        <Field
          label={t('formulas.name')}
          value={name}
          onChange={(event) => setName(event.target.value)}
          maxLength={80}
          autoComplete="off"
          required
        />
        <SelectField
          label={t('formulas.format')}
          value={format}
          onChange={(event) => setFormat(event.target.value as FormulaFormat)}
        >
          <option value="number">{t('formulas.formatNumber')}</option>
          <option value="percent">{t('formulas.formatPercent')}</option>
          <option value="currency">{t('formulas.formatCurrency')}</option>
        </SelectField>
      </div>
      <div>
        <label htmlFor={expressionId} className="block text-sm font-medium text-sf-text-secondary">
          {t('formulas.expression')}
        </label>
        <textarea
          id={expressionId}
          value={expression}
          onChange={(event) => changeExpression(event.target.value)}
          rows={3}
          spellCheck={false}
          required
          className="mt-1.5 w-full rounded-lg border border-sf-border bg-sf-surface px-3 py-2 font-mono text-sm text-foreground"
        />
        <p className="mt-1 text-xs text-sf-text-muted">{t('formulas.expressionHint')}</p>
        <div className="mt-2">
          <FormulaHelp portfolioId={portfolio.id} scope={scope} />
        </div>
      </div>
      <Field
        label={t('formulas.descriptionField')}
        value={description}
        onChange={(event) => setDescription(event.target.value)}
        maxLength={500}
      />
      <div className="flex flex-wrap gap-x-6 gap-y-2">
        <CheckField
          label={t('formulas.showAsMetric')}
          checked={metric}
          onChange={(event) => setMetric(event.target.checked)}
        />
        <CheckField
          label={t('formulas.alertWhenTrue')}
          checked={alertOn}
          onChange={(event) => setAlertOn(event.target.checked)}
        />
        {alertOn ? (
          <GradePicker label={t('alerts.rules.grade')} value={grade} onChange={setGrade} />
        ) : null}
      </div>
      {nothingEnabled ? (
        <p className="text-sm text-sf-loss">{t('formulas.nothingEnabled')}</p>
      ) : null}
      <div className="flex flex-wrap items-center gap-3 border-t border-sf-border pt-4">
        <Button
          type="button"
          variant="outline"
          disabled={previewing || expression.trim() === ''}
          onClick={() => void check()}
        >
          {previewing ? t('formulas.previewing') : t('formulas.preview')}
        </Button>
        {previewText === null ? null : (
          <p role="status" className="text-sm text-sf-text-secondary">
            {t('formulas.previewResult', { value: previewText })}
          </p>
        )}
      </div>
      {previewError === null ? null : <ErrorText>{previewError}</ErrorText>}
      <div className="space-y-2 border-t border-sf-border pt-4">
        <p className="text-sm font-medium text-sf-text-secondary">{t('formulas.aiTitle')}</p>
        <div className="flex flex-wrap items-end gap-3">
          <div className="min-w-56 flex-1">
            <Field
              label={t('formulas.aiPrompt')}
              value={ask}
              onChange={(event) => changeAsk(event.target.value)}
              autoComplete="off"
            />
          </div>
          <Button
            type="button"
            variant="outline"
            disabled={asking || ask.trim() === ''}
            onClick={() => void askAi()}
          >
            {asking ? t('formulas.aiAsking') : t('formulas.aiAsk')}
          </Button>
        </div>
        <p className="text-xs text-sf-text-muted">{t('formulas.aiWarning')}</p>
        {suggestion === null ? null : (
          <div className="space-y-1 text-sm">
            {suggestion.explanation === '' ? null : (
              <p>{t('formulas.aiExplanation', { text: suggestion.explanation })}</p>
            )}
            {suggestion.assumptions === '' ? null : (
              <p className="text-sf-text-muted">
                {t('formulas.aiAssumptions', { text: suggestion.assumptions })}
              </p>
            )}
          </div>
        )}
      </div>
      <div className="flex flex-wrap gap-2">
        <Button type="submit" disabled={busy || nothingEnabled}>
          {busy ? t('common.saving') : t('common.save')}
        </Button>
        <Button type="button" variant="ghost" onClick={onCancel}>
          {t('common.cancel')}
        </Button>
      </div>
    </form>
  )
}
