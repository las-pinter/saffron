import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { api } from '@/lib/api'
import type { FormulaSchema, FormulaScope, FormulaScopeSchema } from '@/lib/formulas'

/** The field and function reference for one scope, opened on demand. */
export function FormulaHelp({ portfolioId, scope }: { portfolioId: number; scope: FormulaScope }) {
  const { t } = useTranslation()
  const [reference, setReference] = useState<FormulaScopeSchema | null>(null)

  useEffect(() => {
    let live = true
    api
      .get<FormulaSchema>(`/portfolios/${portfolioId}/formulas/schema`)
      .then((schema) => {
        if (live) setReference(schema[scope])
      })
      .catch(() => {
        // The reference is a convenience; the editor works without it.
        if (live) setReference(null)
      })
    return () => {
      live = false
    }
  }, [portfolioId, scope])

  if (reference === null) return null

  return (
    <details className="rounded-lg border border-sf-border bg-sf-surface p-3 text-sm">
      <summary className="cursor-pointer font-medium text-sf-text-secondary">
        {t('formulas.helpTitle')}
      </summary>
      <div className="mt-3 grid gap-4 sm:grid-cols-2">
        <div>
          <p className="text-xs font-medium text-sf-text-muted">{t('formulas.helpFields')}</p>
          <ul className="mt-1 space-y-0.5 font-mono text-xs text-sf-text-secondary">
            {reference.fields.map((name) => (
              <li key={name}>{name}</li>
            ))}
          </ul>
        </div>
        <div>
          <p className="text-xs font-medium text-sf-text-muted">{t('formulas.helpFunctions')}</p>
          <ul className="mt-1 space-y-0.5 font-mono text-xs text-sf-text-secondary">
            {reference.functions.map((signature) => (
              <li key={signature}>{signature}</li>
            ))}
          </ul>
        </div>
      </div>
    </details>
  )
}
