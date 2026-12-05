import { useTranslation } from 'react-i18next'
import { CheckField, Field } from '@/components/Field'
import { Button } from '@/components/ui/button'

interface SearchFieldsProps {
  busy: boolean
  /** Whether a key is stored; the typed key replaces it on save. */
  keySet: boolean
  typedKey: string
  base: string
  price: string
  priceDefault: string
  priceMax: string
  priceInvalid: boolean
  scheduled: boolean
  onKey: (value: string) => void
  onBase: (value: string) => void
  onPrice: (value: string) => void
  onScheduled: (value: boolean) => void
  onRemoveKey: () => void
}

/** The Exa key, the price of one search, and the scheduled-jobs switch. */
export function SearchFields({
  busy,
  keySet,
  typedKey,
  base,
  price,
  priceDefault,
  priceMax,
  priceInvalid,
  scheduled,
  onKey,
  onBase,
  onPrice,
  onScheduled,
  onRemoveKey,
}: SearchFieldsProps) {
  const { t } = useTranslation()

  return (
    <fieldset className="sm:col-span-2">
      <legend className="text-sm font-medium text-sf-text-secondary">
        {t('settings.ai.searchTitle')}
      </legend>
      <div className="mt-4 grid gap-4 sm:grid-cols-2">
        <Field
          label={t('settings.ai.exaKey')}
          type="password"
          value={typedKey}
          placeholder={keySet ? '••••••••' : ''}
          hint={keySet ? t('settings.ai.keySet') : t('settings.ai.keyUnset')}
          disabled={busy}
          autoComplete="new-password"
          onChange={(event) => onKey(event.target.value)}
        />
        {keySet ? (
          <Button type="button" variant="outline" disabled={busy} onClick={onRemoveKey}>
            {t('settings.ai.removeKeyExa')}
          </Button>
        ) : null}
        <div className="sm:col-span-2">
          <Field
            label={t('settings.ai.exaBase')}
            value={base}
            hint={t('settings.ai.exaBaseHint')}
            disabled={busy}
            autoComplete="off"
            onChange={(event) => onBase(event.target.value)}
          />
        </div>
        <div>
          <Field
            label={t('settings.ai.searchPrice')}
            value={price}
            inputMode="decimal"
            hint={t('settings.ai.searchPriceHint', { default: priceDefault, max: priceMax })}
            disabled={busy}
            autoComplete="off"
            onChange={(event) => onPrice(event.target.value)}
          />
          {priceInvalid ? (
            <p role="alert" className="mt-1 text-xs text-sf-loss">
              {t('settings.ai.searchPriceInvalid', { max: priceMax })}
            </p>
          ) : null}
        </div>
      </div>
      <div className="mt-4">
        <CheckField
          label={t('settings.ai.scheduledSearch')}
          name="ai_scheduled_search"
          checked={scheduled}
          disabled={busy}
          onChange={(event) => onScheduled(event.target.checked)}
        />
        <p className="mt-1 text-xs text-sf-text-muted">{t('settings.ai.scheduledSearchHint')}</p>
      </div>
    </fieldset>
  )
}
