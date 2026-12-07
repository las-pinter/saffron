import { useCallback, useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { ConfirmButton } from '@/components/ConfirmButton'
import { ErrorText } from '@/components/Feedback'
import { Button } from '@/components/ui/button'
import { api } from '@/lib/api'
import type { Account, Portfolio } from '@/lib/book'
import { useErrorMessage } from '@/lib/errors'
import { formulaValuesText, type Formula } from '@/lib/formulas'
import { FormulaEditor } from './FormulaEditor'

interface BaseProps {
  portfolio: Portfolio
  /** The portfolio's accounts, to name a holding value's account. */
  accounts?: Account[] | null
}

type FormulasSectionProps = BaseProps &
  ({ scope: 'portfolio'; instrumentId?: never } | { scope: 'holding'; instrumentId: number })

/** One surface's formulas: the metric values, the list, and the editor. */
export function FormulasSection({
  portfolio,
  scope,
  instrumentId,
  accounts,
}: FormulasSectionProps) {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const path = `/portfolios/${portfolio.id}/formulas`
  const query = instrumentId === undefined ? '' : `?instrument_id=${instrumentId.toString()}`
  const [formulas, setFormulas] = useState<Formula[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [editing, setEditing] = useState<Formula | 'new' | null>(null)
  const editable = portfolio.role !== 'viewer' && portfolio.archived_at === null
  const visible = formulas === null ? null : formulas.filter((formula) => formula.scope === scope)

  const read = useCallback(() => api.get<Formula[]>(`${path}${query}`), [path, query])

  useEffect(() => {
    let live = true
    read()
      .then((list) => {
        if (live) {
          setFormulas(list)
          setError(null)
        }
      })
      .catch((failure: unknown) => {
        if (live) setError(messageOf(failure))
      })
    return () => {
      live = false
    }
  }, [read, messageOf])

  async function load() {
    setFormulas(await read())
    setError(null)
  }

  async function remove(formula: Formula) {
    setBusy(true)
    setError(null)
    try {
      await api.delete(`${path}/${formula.id}`)
      await load()
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  async function saved() {
    await load()
    setEditing(null)
  }

  return (
    <Card
      title={scope === 'portfolio' ? t('formulas.title') : t('formulas.holdingTitle')}
      description={
        scope === 'portfolio' ? t('formulas.description') : t('formulas.holdingDescription')
      }
    >
      {error === null ? null : <ErrorText>{error}</ErrorText>}
      {editing === null ? null : (
        <div className="mb-4">
          <FormulaEditor
            key={editing === 'new' ? 'new' : editing.id}
            portfolio={portfolio}
            scope={scope}
            instrumentId={instrumentId}
            accounts={accounts}
            formula={editing === 'new' ? null : editing}
            onSaved={saved}
            onCancel={() => setEditing(null)}
          />
        </div>
      )}
      {editable && editing === null ? (
        <div className="mb-4">
          <Button type="button" onClick={() => setEditing('new')}>
            {t('formulas.add')}
          </Button>
        </div>
      ) : null}
      {visible === null && error === null ? (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('common.loading')}
        </p>
      ) : null}
      {visible !== null && visible.length === 0 ? (
        <p className="text-sm text-sf-text-muted">{t('formulas.empty')}</p>
      ) : null}
      {visible !== null && visible.length > 0 ? (
        <ul className="space-y-3">
          {visible.map((formula) => {
            const valueText = formulaValuesText(
              formula.format,
              formula.values,
              portfolio.base_currency,
              accounts ?? null,
            )
            return (
              <li
                key={formula.id}
                className="rounded-xl border border-sf-border bg-sf-surface-sunken p-3"
              >
                <div className="flex flex-wrap items-center gap-3">
                  <div className="min-w-40 flex-1">
                    <p className="text-sm font-medium">{formula.name}</p>
                    <p className="font-mono text-xs break-all text-sf-text-muted">
                      {formula.expression}
                    </p>
                    {formula.description === '' ? null : (
                      <p className="mt-0.5 text-xs text-sf-text-muted">{formula.description}</p>
                    )}
                  </div>
                  {formula.show_as_metric ? (
                    <p className="text-lg font-semibold">{valueText}</p>
                  ) : null}
                  {formula.show_as_metric ? (
                    <span className="rounded-full bg-sf-accent-soft px-2 py-0.5 text-xs text-sf-accent-on-soft">
                      {t('formulas.badgeMetric')}
                    </span>
                  ) : null}
                  {formula.alert === null ? null : (
                    <span className="rounded-full bg-sf-divider px-2 py-0.5 text-xs text-sf-text-secondary">
                      {formula.alert.enabled
                        ? t('formulas.badgeAlert')
                        : t('formulas.badgeAlertOff')}
                    </span>
                  )}
                  {editable ? (
                    <>
                      <Button
                        type="button"
                        variant="ghost"
                        aria-label={t('formulas.editLabel', { name: formula.name })}
                        onClick={() => setEditing(formula)}
                      >
                        {t('formulas.edit')}
                      </Button>
                      <ConfirmButton
                        label={t('common.remove')}
                        confirmLabel={t('formulas.deleteConfirm')}
                        labelFor={t('formulas.deleteLabel', { name: formula.name })}
                        confirmLabelFor={t('formulas.deleteConfirmLabel', { name: formula.name })}
                        busy={busy}
                        onConfirm={() => remove(formula)}
                      />
                    </>
                  ) : null}
                </div>
              </li>
            )
          })}
        </ul>
      ) : null}
    </Card>
  )
}
