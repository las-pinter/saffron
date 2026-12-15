import { useCallback, useEffect, useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { ConfirmButton } from '@/components/ConfirmButton'
import { ErrorText } from '@/components/Feedback'
import { CheckField, Field, SelectField } from '@/components/Field'
import { Button } from '@/components/ui/button'
import { api } from '@/lib/api'
import {
  hasLowerGrade,
  kindHint,
  kindLabel,
  needsThreshold,
  thresholdText,
  type RuleKind,
  type RuleView,
} from '@/lib/alerts'
import type { Portfolio } from '@/lib/book'
import { useErrorMessage } from '@/lib/errors'
import { GradePicker } from './GradePicker'

interface RuleListProps {
  portfolio: Portfolio
  /** The instrument the card sits on; absent means the whole portfolio. */
  instrument?: { id: number; currency: string }
  /** The kinds this card may add. */
  kinds: readonly RuleKind[]
}

/**
 * The alert rules of one scope: the instrument a holding page shows, or the whole
 * portfolio from the alert panel. Any signed-in member with write access may add,
 * change, and remove rules; a viewer sees them only.
 */
export function RuleList({ portfolio, instrument, kinds }: RuleListProps) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [rules, setRules] = useState<RuleView[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [kind, setKind] = useState<RuleKind>(kinds[0] ?? 'drawdown')
  const editable = portfolio.role !== 'viewer'
  const instrumentId = instrument?.id ?? null
  const currency = instrument?.currency ?? null
  const available = kinds.filter((option) => !(rules ?? []).some((rule) => rule.kind === option))
  const chosen = available.includes(kind) ? kind : available[0]

  const read = useCallback(async () => {
    const all = await api.get<RuleView[]>(`/portfolios/${portfolio.id}/alerts/rules`)
    return all.filter((rule) => rule.instrument_id === instrumentId)
  }, [portfolio.id, instrumentId])

  const load = useCallback(async () => {
    setRules(await read())
  }, [read])

  useEffect(() => {
    let live = true
    read()
      .then((list) => {
        if (live) setRules(list)
      })
      .catch((failure: unknown) => {
        if (live) setError(messageOf(failure))
      })
    return () => {
      live = false
    }
  }, [read, messageOf])

  async function run(action: () => Promise<void>) {
    setBusy(true)
    setError(null)
    try {
      await action()
      await load()
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  async function create(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const form = event.currentTarget
    const data = new FormData(form)
    const picked = String(data.get('kind') ?? '')
    const submitted = (picked === '' ? (chosen ?? kind) : picked) as RuleKind
    const threshold = String(data.get('threshold') ?? '').trim()
    await run(async () => {
      await api.post(`/portfolios/${portfolio.id}/alerts/rules`, {
        kind: submitted,
        ...(instrumentId === null ? {} : { instrument_id: instrumentId }),
        ...(needsThreshold(submitted) ? { threshold } : {}),
      })
      form.reset()
    })
  }

  async function change(rule: RuleView, body: Record<string, unknown>) {
    await run(() => api.patch(`/portfolios/${portfolio.id}/alerts/rules/${rule.id}`, body))
  }

  async function remove(rule: RuleView) {
    await run(() => api.delete(`/portfolios/${portfolio.id}/alerts/rules/${rule.id}`))
  }

  return (
    <div className="space-y-4">
      {error ? <ErrorText>{error}</ErrorText> : null}
      {rules === null && error === null ? (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('common.loading')}
        </p>
      ) : null}
      {rules !== null && rules.length === 0 ? (
        <p className="text-sm text-sf-text-muted">{t('alerts.rules.empty')}</p>
      ) : null}
      {rules !== null && rules.length > 0 ? (
        <ul className="space-y-3">
          {rules.map((rule) => (
            <RuleRow
              key={rule.id}
              rule={rule}
              currency={currency}
              editable={editable}
              busy={busy}
              onChange={(body) => change(rule, body)}
              onRemove={() => remove(rule)}
            />
          ))}
        </ul>
      ) : null}
      {editable && chosen !== undefined ? (
        <form
          onSubmit={create}
          aria-label={t('alerts.rules.addLabel')}
          className="flex flex-wrap items-end gap-3 border-t border-sf-border pt-4"
        >
          <div className="min-w-44 flex-1">
            <SelectField
              label={t('alerts.rules.kind')}
              name="kind"
              value={chosen}
              onChange={(event) => setKind(event.target.value as RuleKind)}
            >
              {available.map((option) => (
                <option key={option} value={option}>
                  {t(kindLabel(option))}
                </option>
              ))}
            </SelectField>
          </div>
          {needsThreshold(chosen) ? (
            <div className="min-w-36 flex-1">
              <Field
                key={chosen}
                label={t('alerts.rules.threshold')}
                name="threshold"
                inputMode="decimal"
                autoComplete="off"
                defaultValue={chosen === 'news_impact' ? '4' : undefined}
                hint={
                  chosen === 'news_impact'
                    ? t('alerts.rules.impactHint')
                    : t('alerts.rules.thresholdHint')
                }
              />
            </div>
          ) : null}
          <Button type="submit" disabled={busy}>
            {t('alerts.rules.add')}
          </Button>
        </form>
      ) : null}
    </div>
  )
}

interface RuleRowProps {
  rule: RuleView
  currency: string | null
  editable: boolean
  busy: boolean
  onChange: (body: Record<string, unknown>) => void | Promise<void>
  onRemove: () => void | Promise<void>
}

/** One rule with its threshold, its switch, and its grades. */
function RuleRow({ rule, currency, editable, busy, onChange, onRemove }: RuleRowProps) {
  const { t } = useTranslation()
  const [threshold, setThreshold] = useState(rule.threshold ?? '')
  const limited = needsThreshold(rule.kind)

  /** The labels of a rule's grade pickers: one, or the strong and weak readings. */
  function gradeLabels(kind: RuleKind): { upper: string; lower: string } {
    if (kind === 'risk_level') {
      return { upper: t('alerts.rules.redGrade'), lower: t('alerts.rules.amberGrade') }
    }
    if (kind === 'news_impact') {
      return { upper: t('alerts.rules.topGrade'), lower: t('alerts.rules.lowerGrade') }
    }
    return { upper: t('alerts.rules.grade'), lower: t('alerts.rules.grade') }
  }

  function save() {
    if (!limited || threshold.trim() === '') return
    const text = threshold.trim()
    if (text === rule.threshold) return
    void onChange({ threshold: text })
  }

  return (
    <li className="rounded-xl border border-sf-border bg-sf-surface-sunken p-3">
      <div className="flex flex-wrap items-center gap-3">
        <div className="min-w-40 flex-1">
          <p className="text-sm font-medium">{t(kindLabel(rule.kind))}</p>
          <p className="text-xs text-sf-text-muted">
            {thresholdText(rule, currency, t)} · {t(kindHint(rule.kind))}
          </p>
        </div>
        {limited ? (
          <label className="flex items-center gap-2 text-xs text-sf-text-muted">
            <span>{t('alerts.rules.threshold')}</span>
            <input
              value={threshold}
              inputMode="decimal"
              autoComplete="off"
              disabled={!editable || busy}
              onChange={(event) => setThreshold(event.target.value)}
              onBlur={save}
              onKeyDown={(event) => {
                if (event.key === 'Enter') save()
              }}
              className="h-9 w-24 rounded-lg border border-sf-border bg-sf-surface px-2 text-sm text-foreground disabled:opacity-60 max-sm:min-h-11"
            />
          </label>
        ) : null}
        <CheckField
          label={t('alerts.rules.enabled')}
          checked={rule.enabled}
          disabled={!editable || busy}
          onChange={(event) => void onChange({ enabled: event.target.checked })}
        />
        <GradePicker
          label={gradeLabels(rule.kind).upper}
          value={rule.grade}
          disabled={!editable || busy}
          onChange={(grade) => void onChange({ grade })}
        />
        {hasLowerGrade(rule.kind) && rule.lower_grade !== null ? (
          <GradePicker
            label={gradeLabels(rule.kind).lower}
            value={rule.lower_grade}
            disabled={!editable || busy}
            onChange={(grade) => void onChange({ lower_grade: grade })}
          />
        ) : null}
        {editable ? (
          <ConfirmButton
            label={t('common.remove')}
            confirmLabel={t('alerts.rules.removeConfirm')}
            labelFor={t('alerts.rules.removeLabel', { kind: t(kindLabel(rule.kind)) })}
            busy={busy}
            onConfirm={onRemove}
          />
        ) : null}
      </div>
    </li>
  )
}
