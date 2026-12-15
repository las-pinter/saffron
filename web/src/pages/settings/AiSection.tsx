import { useEffect, useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { Card } from '@/components/Card'
import { ErrorText, NoticeText } from '@/components/Feedback'
import { Field, SelectField } from '@/components/Field'
import { Button } from '@/components/ui/button'
import { api, type SettingsView } from '@/lib/api'
import { formatMoney } from '@/lib/book'
import { useErrorMessage } from '@/lib/errors'
import { ReplyBudgetField } from './ReplyBudgetField'
import { invalidBudget } from './aiBudgets'
import { invalidSearchPrice } from './aiSearch'
import { SearchFields } from './SearchFields'
import { useAiStatus } from './useAiStatus'

/** The model provider and the monthly budget. */
export function AiSection() {
  const { t } = useTranslation()
  const messageOf = useErrorMessage()
  const [settings, setSettings] = useState<SettingsView | null>(null)
  const { status, refresh } = useAiStatus()
  const [provider, setProvider] = useState('anthropic')
  const [anthropicModel, setAnthropicModel] = useState('')
  const [anthropicBase, setAnthropicBase] = useState('')
  const [anthropicKey, setAnthropicKey] = useState('')
  const [openaiBase, setOpenaiBase] = useState('')
  const [openaiModel, setOpenaiModel] = useState('')
  const [openaiKey, setOpenaiKey] = useState('')
  const [opencodeBase, setOpencodeBase] = useState('')
  const [opencodeModel, setOpencodeModel] = useState('')
  const [opencodeKey, setOpencodeKey] = useState('')
  const [exaKey, setExaKey] = useState('')
  const [exaBase, setExaBase] = useState('')
  const [scheduledSearch, setScheduledSearch] = useState(false)
  const [searchPrice, setSearchPrice] = useState('')
  const [searchPriceInvalid, setSearchPriceInvalid] = useState(false)
  const [cap, setCap] = useState('')
  const [prices, setPrices] = useState('')
  const [budgetDigest, setBudgetDigest] = useState('')
  const [budgetCall, setBudgetCall] = useState('')
  const [budgetNews, setBudgetNews] = useState('')
  const [budgetAsk, setBudgetAsk] = useState('')
  const [budgetDiscovery, setBudgetDiscovery] = useState('')
  const [budgetFormula, setBudgetFormula] = useState('')
  const [budgetOutlook, setBudgetOutlook] = useState('')
  const [budgetScan, setBudgetScan] = useState('')
  const [budgetReview, setBudgetReview] = useState('')
  const [budgetErrors, setBudgetErrors] = useState<Record<string, boolean>>({})
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState(false)

  useEffect(() => {
    let live = true
    // The form loads the settings alone: a status the server cannot build (an
    // endpoint it refuses) must never hide the field that repairs it.
    api
      .get<SettingsView>('/settings')
      .then((loadedSettings) => {
        if (!live) return
        setSettings(loadedSettings)
        setProvider(loadedSettings.ai.provider)
        setAnthropicModel(loadedSettings.ai.anthropic_model)
        setAnthropicBase(loadedSettings.ai.anthropic_base)
        setOpenaiBase(loadedSettings.ai.openai_base)
        setOpenaiModel(loadedSettings.ai.openai_model)
        setOpencodeBase(loadedSettings.ai.opencode_base)
        setOpencodeModel(loadedSettings.ai.opencode_model)
        setExaBase(loadedSettings.ai.exa_base)
        setScheduledSearch(loadedSettings.ai.scheduled_search)
        setSearchPrice(loadedSettings.ai.search_price_eur)
        setCap(loadedSettings.ai.cap_eur)
        setPrices(loadedSettings.ai.prices)
        setBudgetDigest(loadedSettings.ai.reply_budget_digest)
        setBudgetCall(loadedSettings.ai.reply_budget_call)
        setBudgetNews(loadedSettings.ai.reply_budget_news)
        setBudgetAsk(loadedSettings.ai.reply_budget_ask)
        setBudgetDiscovery(loadedSettings.ai.reply_budget_discovery)
        setBudgetFormula(loadedSettings.ai.reply_budget_formula)
        setBudgetOutlook(loadedSettings.ai.reply_budget_outlook)
        setBudgetScan(loadedSettings.ai.reply_budget_scan)
        setBudgetReview(loadedSettings.ai.reply_budget_review)
      })
      .catch((failure: unknown) => {
        if (live) setError(messageOf(failure))
      })
    return () => {
      live = false
    }
  }, [messageOf])

  function reset() {
    setBusy(true)
    setError(null)
    setNotice(false)
  }

  async function removeKey(which: 'anthropic' | 'openai' | 'opencode' | 'exa') {
    reset()
    try {
      const body = {
        anthropic: { ai_anthropic_key: '' },
        openai: { ai_openai_key: '' },
        opencode: { ai_opencode_key: '' },
        exa: { ai_exa_key: '' },
      }[which]
      const updated = await api.patch<SettingsView>('/settings', body)
      setSettings(updated)
      // A removed key changes what the shared status says, as a save does.
      await refresh()
      // A key typed but not saved must not ride along with the next save.
      setAnthropicKey('')
      setOpenaiKey('')
      setOpencodeKey('')
      setExaKey('')
      setNotice(true)
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  async function save(event: FormEvent) {
    event.preventDefault()
    if (settings === null) return
    const budgets: Array<[string, string]> = [
      ['digest', budgetDigest],
      ['call', budgetCall],
      ['news', budgetNews],
      ['ask', budgetAsk],
      ['discovery', budgetDiscovery],
      ['formula', budgetFormula],
      ['outlook', budgetOutlook],
      ['scan', budgetScan],
      ['review', budgetReview],
    ]
    const errors: Record<string, boolean> = {}
    for (const [name, value] of budgets) {
      if (invalidBudget(value, settings.ai.reply_budget_max)) errors[name] = true
    }
    setBudgetErrors(errors)
    const badPrice = invalidSearchPrice(searchPrice, settings.ai.search_price_max)
    setSearchPriceInvalid(badPrice)
    if (Object.keys(errors).length > 0 || badPrice) {
      setNotice(false)
      return
    }
    reset()
    try {
      const body: Record<string, string | boolean> = {
        ai_provider: provider,
        ai_anthropic_model: anthropicModel,
        ai_anthropic_base: anthropicBase,
        ai_openai_base: openaiBase,
        ai_openai_model: openaiModel,
        ai_opencode_base: opencodeBase,
        ai_opencode_model: opencodeModel,
        ai_exa_base: exaBase,
        ai_scheduled_search: scheduledSearch,
        ai_search_price_eur: searchPrice,
        ai_cap_eur: cap,
        ai_prices: prices,
        ai_reply_budget_digest: budgetDigest,
        ai_reply_budget_call: budgetCall,
        ai_reply_budget_news: budgetNews,
        ai_reply_budget_ask: budgetAsk,
        ai_reply_budget_discovery: budgetDiscovery,
        ai_reply_budget_formula: budgetFormula,
        ai_reply_budget_outlook: budgetOutlook,
        ai_reply_budget_scan: budgetScan,
        ai_reply_budget_review: budgetReview,
      }
      if (anthropicKey !== '') body.ai_anthropic_key = anthropicKey
      if (openaiKey !== '') body.ai_openai_key = openaiKey
      if (opencodeKey !== '') body.ai_opencode_key = opencodeKey
      if (exaKey !== '') body.ai_exa_key = exaKey
      const updated = await api.patch<SettingsView>('/settings', body)
      setSettings(updated)
      setProvider(updated.ai.provider)
      setAnthropicModel(updated.ai.anthropic_model)
      setAnthropicBase(updated.ai.anthropic_base)
      setOpenaiBase(updated.ai.openai_base)
      setOpenaiModel(updated.ai.openai_model)
      setOpencodeBase(updated.ai.opencode_base)
      setOpencodeModel(updated.ai.opencode_model)
      setExaBase(updated.ai.exa_base)
      setScheduledSearch(updated.ai.scheduled_search)
      setSearchPrice(updated.ai.search_price_eur)
      setCap(updated.ai.cap_eur)
      setPrices(updated.ai.prices)
      setBudgetDigest(updated.ai.reply_budget_digest)
      setBudgetCall(updated.ai.reply_budget_call)
      setBudgetNews(updated.ai.reply_budget_news)
      setBudgetAsk(updated.ai.reply_budget_ask)
      setBudgetDiscovery(updated.ai.reply_budget_discovery)
      setBudgetFormula(updated.ai.reply_budget_formula)
      setBudgetOutlook(updated.ai.reply_budget_outlook)
      setBudgetScan(updated.ai.reply_budget_scan)
      setBudgetReview(updated.ai.reply_budget_review)
      // The stored endpoint may now be usable (or not), so the shared status is
      // read again rather than patched from the settings reply.
      await refresh()
      setAnthropicKey('')
      setOpenaiKey('')
      setOpencodeKey('')
      setExaKey('')
      setNotice(true)
    } catch (failure) {
      setError(messageOf(failure))
    } finally {
      setBusy(false)
    }
  }

  /** Sets one budget and clears the error the last save put on it. */
  function changeBudget(name: string, set: (value: string) => void) {
    return (value: string) => {
      set(value)
      setBudgetErrors((errors) => ({ ...errors, [name]: false }))
    }
  }

  return (
    <Card
      title={t('settings.ai.title')}
      description={t('settings.ai.description')}
      headingLevel={3}
    >
      {settings === null && !error ? (
        <p role="status" className="text-sm text-sf-text-muted">
          {t('common.loading')}
        </p>
      ) : null}
      {settings ? (
        <div className="space-y-4">
          {status ? (
            <p className="text-sm text-sf-text-secondary">
              {t('settings.ai.spent', {
                spent: formatMoney(status.spent_eur, 'EUR'),
                cap: formatMoney(status.cap_eur, 'EUR'),
              })}
            </p>
          ) : null}
          {status?.endpoint_error ? (
            <ErrorText>{t('settings.ai.endpointRefused')}</ErrorText>
          ) : null}

          <form onSubmit={save} aria-label={t('settings.ai.title')} className="space-y-4">
            <SelectField
              label={t('settings.ai.provider')}
              name="ai_provider"
              value={provider}
              disabled={busy}
              onChange={(event) => setProvider(event.target.value)}
            >
              <option value="anthropic">{t('settings.ai.providerAnthropic')}</option>
              <option value="openai">{t('settings.ai.providerOpenai')}</option>
              <option value="opencode-go">{t('settings.ai.providerOpenCodeGo')}</option>
            </SelectField>
            <div className="grid gap-4 sm:grid-cols-2">
              <Field
                label={t('settings.ai.anthropicModel')}
                value={anthropicModel}
                disabled={busy}
                autoComplete="off"
                onChange={(event) => setAnthropicModel(event.target.value)}
              />
              <Field
                label={t('settings.ai.anthropicBase')}
                value={anthropicBase}
                placeholder="https://api.anthropic.com"
                hint={t('settings.ai.anthropicBaseHint')}
                disabled={busy}
                autoComplete="off"
                onChange={(event) => setAnthropicBase(event.target.value)}
              />
              <Field
                label={t('settings.ai.anthropicKey')}
                type="password"
                value={anthropicKey}
                placeholder={settings.ai.anthropic_key_set ? '••••••••' : ''}
                hint={
                  settings.ai.anthropic_key_set
                    ? t('settings.ai.keySet')
                    : t('settings.ai.keyUnset')
                }
                disabled={busy}
                autoComplete="new-password"
                onChange={(event) => setAnthropicKey(event.target.value)}
              />
              {settings.ai.anthropic_key_set ? (
                <Button
                  type="button"
                  variant="outline"
                  disabled={busy}
                  onClick={() => removeKey('anthropic')}
                >
                  {t('settings.ai.removeKeyAnthropic')}
                </Button>
              ) : null}
              <Field
                label={t('settings.ai.openaiBase')}
                value={openaiBase}
                placeholder="https://api.openai.com/v1"
                hint={t('settings.ai.openaiBaseHint')}
                disabled={busy}
                autoComplete="off"
                onChange={(event) => setOpenaiBase(event.target.value)}
              />
              <Field
                label={t('settings.ai.openaiModel')}
                value={openaiModel}
                disabled={busy}
                autoComplete="off"
                onChange={(event) => setOpenaiModel(event.target.value)}
              />
              <Field
                label={t('settings.ai.openaiKey')}
                type="password"
                value={openaiKey}
                placeholder={settings.ai.openai_key_set ? '••••••••' : ''}
                hint={
                  settings.ai.openai_key_set ? t('settings.ai.keySet') : t('settings.ai.keyUnset')
                }
                disabled={busy}
                autoComplete="new-password"
                onChange={(event) => setOpenaiKey(event.target.value)}
              />
              {settings.ai.openai_key_set ? (
                <Button
                  type="button"
                  variant="outline"
                  disabled={busy}
                  onClick={() => removeKey('openai')}
                >
                  {t('settings.ai.removeKeyOpenai')}
                </Button>
              ) : null}
              <Field
                label={t('settings.ai.opencodeBase')}
                value={opencodeBase}
                placeholder="https://opencode.ai/inference/go/openai/v1"
                hint={t('settings.ai.opencodeBaseHint')}
                disabled={busy}
                autoComplete="off"
                onChange={(event) => setOpencodeBase(event.target.value)}
              />
              <Field
                label={t('settings.ai.opencodeModel')}
                value={opencodeModel}
                disabled={busy}
                autoComplete="off"
                onChange={(event) => setOpencodeModel(event.target.value)}
              />
              <Field
                label={t('settings.ai.opencodeKey')}
                type="password"
                value={opencodeKey}
                placeholder={settings.ai.opencode_key_set ? '••••••••' : ''}
                hint={
                  settings.ai.opencode_key_set ? t('settings.ai.keySet') : t('settings.ai.keyUnset')
                }
                disabled={busy}
                autoComplete="new-password"
                onChange={(event) => setOpencodeKey(event.target.value)}
              />
              {settings.ai.opencode_key_set ? (
                <Button
                  type="button"
                  variant="outline"
                  disabled={busy}
                  onClick={() => removeKey('opencode')}
                >
                  {t('settings.ai.removeKeyOpenCode')}
                </Button>
              ) : null}
              <p className="text-xs text-sf-text-muted sm:col-span-2">
                {t('settings.ai.opencodeHint')}
              </p>
              <Field
                label={t('settings.ai.cap')}
                value={cap}
                inputMode="decimal"
                disabled={busy}
                autoComplete="off"
                onChange={(event) => setCap(event.target.value)}
              />
              <fieldset className="sm:col-span-2">
                <legend className="text-sm font-medium text-sf-text-secondary">
                  {t('settings.ai.budgets')}
                </legend>
                <div className="mt-4 grid gap-4 sm:grid-cols-2">
                  <ReplyBudgetField
                    label={t('settings.ai.budgetDigest')}
                    value={budgetDigest}
                    fallback={settings.ai.reply_budget_defaults.digest}
                    max={settings.ai.reply_budget_max}
                    invalid={budgetErrors.digest === true}
                    disabled={busy}
                    onChange={changeBudget('digest', setBudgetDigest)}
                  />
                  <ReplyBudgetField
                    label={t('settings.ai.budgetCall')}
                    value={budgetCall}
                    fallback={settings.ai.reply_budget_defaults.call}
                    max={settings.ai.reply_budget_max}
                    invalid={budgetErrors.call === true}
                    disabled={busy}
                    onChange={changeBudget('call', setBudgetCall)}
                  />
                  <ReplyBudgetField
                    label={t('settings.ai.budgetNews')}
                    value={budgetNews}
                    fallback={settings.ai.reply_budget_defaults.news}
                    max={settings.ai.reply_budget_max}
                    invalid={budgetErrors.news === true}
                    disabled={busy}
                    onChange={changeBudget('news', setBudgetNews)}
                  />
                  <ReplyBudgetField
                    label={t('settings.ai.budgetAsk')}
                    value={budgetAsk}
                    fallback={settings.ai.reply_budget_defaults.ask}
                    max={settings.ai.reply_budget_max}
                    invalid={budgetErrors.ask === true}
                    disabled={busy}
                    onChange={changeBudget('ask', setBudgetAsk)}
                  />
                  <ReplyBudgetField
                    label={t('settings.ai.budgetDiscovery')}
                    value={budgetDiscovery}
                    fallback={settings.ai.reply_budget_defaults.discovery}
                    max={settings.ai.reply_budget_max}
                    invalid={budgetErrors.discovery === true}
                    disabled={busy}
                    onChange={changeBudget('discovery', setBudgetDiscovery)}
                  />
                  <ReplyBudgetField
                    label={t('settings.ai.budgetFormula')}
                    value={budgetFormula}
                    fallback={settings.ai.reply_budget_defaults.formula}
                    max={settings.ai.reply_budget_max}
                    invalid={budgetErrors.formula === true}
                    disabled={busy}
                    onChange={changeBudget('formula', setBudgetFormula)}
                  />
                  <ReplyBudgetField
                    label={t('settings.ai.budgetOutlook')}
                    value={budgetOutlook}
                    fallback={settings.ai.reply_budget_defaults.outlook}
                    max={settings.ai.reply_budget_max}
                    invalid={budgetErrors.outlook === true}
                    disabled={busy}
                    onChange={changeBudget('outlook', setBudgetOutlook)}
                  />
                  <ReplyBudgetField
                    label={t('settings.ai.budgetScan')}
                    value={budgetScan}
                    fallback={settings.ai.reply_budget_defaults.scan}
                    max={settings.ai.reply_budget_max}
                    invalid={budgetErrors.scan === true}
                    disabled={busy}
                    onChange={changeBudget('scan', setBudgetScan)}
                  />
                  <ReplyBudgetField
                    label={t('settings.ai.budgetReview')}
                    value={budgetReview}
                    fallback={settings.ai.reply_budget_defaults.review}
                    max={settings.ai.reply_budget_max}
                    invalid={budgetErrors.review === true}
                    disabled={busy}
                    onChange={changeBudget('review', setBudgetReview)}
                  />
                </div>
              </fieldset>
              <SearchFields
                busy={busy}
                keySet={settings.ai.exa_key_set}
                typedKey={exaKey}
                base={exaBase}
                price={searchPrice}
                priceDefault={settings.ai.search_price_default}
                priceMax={settings.ai.search_price_max}
                priceInvalid={searchPriceInvalid}
                scheduled={scheduledSearch}
                onKey={setExaKey}
                onBase={setExaBase}
                onPrice={(value) => {
                  setSearchPrice(value)
                  setSearchPriceInvalid(false)
                }}
                onScheduled={setScheduledSearch}
                onRemoveKey={() => removeKey('exa')}
              />
            </div>
            <div>
              <label
                htmlFor="ai-prices"
                className="block text-sm font-medium text-sf-text-secondary"
              >
                {t('settings.ai.prices')}
              </label>
              <textarea
                id="ai-prices"
                aria-describedby="ai-prices-hint"
                value={prices}
                rows={2}
                spellCheck={false}
                disabled={busy}
                className="mt-1.5 w-full rounded-lg border border-sf-border bg-sf-surface-sunken px-3 py-2 font-mono text-xs text-foreground"
                onChange={(event) => setPrices(event.target.value)}
              />
              <p id="ai-prices-hint" className="mt-1 text-xs text-sf-text-muted">
                {t('settings.ai.pricesHint')}
              </p>
            </div>
            <Button type="submit" disabled={busy}>
              {t('settings.ai.save')}
            </Button>
          </form>
        </div>
      ) : null}
      {error ? <ErrorText>{error}</ErrorText> : null}
      {notice ? (
        <div className="mt-3">
          <NoticeText>{t('settings.ai.saved')}</NoticeText>
        </div>
      ) : null}
    </Card>
  )
}
