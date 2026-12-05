import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { ErrorText } from '@/components/Feedback'
import { ask, type AskAnswer } from '@/lib/ai'

interface Entry {
  question: string
  answer: AskAnswer | null
  /** The failure that stopped this question, when one did. */
  failure: string | null
}

/** The mockup's example questions; a chip fills the input rather than spending. */
const SUGGESTIONS = ['suggestionAllocation', 'suggestionMover', 'suggestionNews'] as const

interface Props {
  portfolioId: number
  /** False for a viewer, or while privacy mode keeps amounts out of prompts. */
  enabled: boolean
  /** Why the box is off, when it is. */
  denial: string | null
  /** Whether the user allows the provider's web search. */
  searchAllowed: boolean
  /** Whether any search route exists: the provider's own tool or an Exa key. */
  searchAvailable: boolean
}

/** One question at a time, each sent alone; the page keeps the conversation. */
export function AskBox({ portfolioId, enabled, denial, searchAllowed, searchAvailable }: Props) {
  const { t } = useTranslation()
  const [entries, setEntries] = useState<Entry[]>([])
  const [question, setQuestion] = useState('')
  const [search, setSearch] = useState(false)
  const [pending, setPending] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function submit(event: React.FormEvent) {
    event.preventDefault()
    const text = question.trim()
    if (text === '' || pending) return
    setPending(true)
    setError(null)
    setEntries((all) => [...all, { question: text, answer: null, failure: null }])
    setQuestion('')
    try {
      const answer = await ask(portfolioId, text, search && searchAvailable && searchAllowed)
      // The opt-in covers this question only; the next one asks again.
      setSearch(false)
      setEntries((all) =>
        all.map((entry, index) => (index === all.length - 1 ? { ...entry, answer } : entry)),
      )
    } catch (failure) {
      const message = failure instanceof Error ? failure.message : String(failure)
      setError(message)
      // The entry failed; it must not look like an answer still on its way.
      setEntries((all) =>
        all.map((entry, index) =>
          index === all.length - 1 ? { ...entry, failure: message } : entry,
        ),
      )
    } finally {
      setPending(false)
    }
  }

  return (
    <section
      aria-labelledby="ask-title"
      className="rounded-2xl border border-border bg-sf-surface p-5 sm:p-6"
    >
      <h2 id="ask-title" className="font-heading text-lg font-semibold tracking-tight">
        {t('aiDesk.ask.title')}
      </h2>
      {!enabled ? (
        <p className="mt-2 text-sm text-sf-text-muted">{denial ?? t('aiDesk.ask.viewer')}</p>
      ) : (
        <>
          <div className="mt-3 flex flex-wrap gap-2">
            {SUGGESTIONS.map((key) => (
              <button
                key={key}
                type="button"
                onClick={() => setQuestion(t(`aiDesk.ask.${key}`))}
                className="min-h-11 rounded-full border border-border bg-sf-surface-sunken px-3 py-1.5 text-sm"
              >
                {t(`aiDesk.ask.${key}`)}
              </button>
            ))}
          </div>
          <form onSubmit={(event) => void submit(event)} className="mt-3 flex flex-wrap gap-2">
            <label htmlFor="ask-question" className="sr-only">
              {t('aiDesk.ask.title')}
            </label>
            <input
              id="ask-question"
              value={question}
              onChange={(event) => setQuestion(event.target.value)}
              placeholder={t('aiDesk.ask.placeholder')}
              maxLength={500}
              className="h-11 min-w-0 flex-1 rounded-xl border border-border bg-sf-surface-sunken px-3"
            />
            <button
              type="submit"
              disabled={pending}
              className="h-11 rounded-xl bg-sf-accent px-5 font-semibold text-sf-on-accent disabled:opacity-60"
            >
              {t('aiDesk.ask.submit')}
            </button>
          </form>
          <div className="mt-3">
            <label className="flex min-h-11 items-center gap-2 text-sm text-sf-text-secondary">
              <input
                type="checkbox"
                checked={search && searchAvailable && searchAllowed}
                disabled={!searchAvailable || !searchAllowed}
                onChange={(event) => setSearch(event.target.checked)}
              />
              {t('aiDesk.ask.search')}
            </label>
            {searchAvailable ? null : (
              <p className="mt-1 text-xs text-sf-text-muted">{t('aiDesk.ask.searchUnavailable')}</p>
            )}
            {searchAvailable && !searchAllowed ? (
              <p className="mt-1 text-xs text-sf-text-muted">{t('aiDesk.ask.searchOff')}</p>
            ) : null}
          </div>
          <p className="mt-2 text-xs text-sf-text-muted">{t('aiDesk.ask.hint')}</p>
          {error === null ? null : (
            <div className="mt-3">
              <ErrorText>{error}</ErrorText>
            </div>
          )}
          {entries.length === 0 ? null : (
            <ol aria-live="polite" className="mt-4 space-y-4">
              {entries.map((entry, index) => (
                <li key={index}>
                  <p className="text-xs text-sf-text-muted">{t('aiDesk.ask.you')}</p>
                  <p className="font-semibold">{entry.question}</p>
                  <p className="mt-2 text-xs text-sf-text-muted">{t('aiDesk.ask.assistant')}</p>
                  {entry.failure !== null ? (
                    <p className="mt-1 text-sm text-sf-loss">{entry.failure}</p>
                  ) : entry.answer === null ? (
                    <p className="mt-1 text-sf-text-muted">…</p>
                  ) : (
                    <>
                      <p className="mt-1 whitespace-pre-line leading-relaxed">
                        {entry.answer.answer}
                      </p>
                      {entry.answer.sources.length === 0 ? null : (
                        <div className="mt-2">
                          <p className="text-xs text-sf-text-muted">{t('aiDesk.ask.sources')}</p>
                          <ul className="text-xs">
                            {entry.answer.sources.map((url) => (
                              <li key={url}>
                                <a
                                  href={url}
                                  className="break-all text-sf-accent hover:text-sf-accent-on-soft"
                                  rel="noreferrer"
                                  target="_blank"
                                >
                                  {url}
                                </a>
                              </li>
                            ))}
                          </ul>
                        </div>
                      )}
                      <p className="mt-1 text-xs text-sf-text-muted">
                        {entry.answer.tools.length === 0
                          ? t('aiDesk.ask.toolsNone')
                          : t('aiDesk.ask.tools', { tools: entry.answer.tools.join(', ') })}
                      </p>
                      <p className="mt-1 text-xs text-sf-text-muted">{t('aiDesk.opinion')}</p>
                    </>
                  )}
                </li>
              ))}
            </ol>
          )}
        </>
      )}
    </section>
  )
}
