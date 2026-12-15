import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { I18nextProvider } from 'react-i18next'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import { INSTRUMENT_KINDS, PORTFOLIO_KINDS, type RuleKind, type RuleView } from '@/lib/alerts'
import type { Portfolio } from '@/lib/book'
import { PORTFOLIO, amount } from '@/test/bookFixtures'
import { fakeApi, type Routes } from '@/test/fakeApi'
import { RuleList } from './RuleList'

const RULES = '/portfolios/7/alerts/rules'

const PRICE_RULE: RuleView = {
  id: 1,
  kind: 'price_above',
  instrument_id: 3,
  threshold: '55',
  enabled: true,
  grade: 'info',
  lower_grade: null,
  created_at: '2026-11-29T09:00:00Z',
  updated_at: '2026-11-29T09:00:00Z',
}

interface DrawProps {
  portfolio?: Portfolio
  kinds?: readonly RuleKind[]
  /** Draw the portfolio card, with no instrument, instead of the holding card. */
  scope?: 'instrument' | 'portfolio'
}

/** Renders the rule card alone with the rules read answered by `routes`. */
function draw(routes: Routes = {}, props: DrawProps = {}) {
  const calls = fakeApi({ [`GET ${RULES}`]: { body: [] }, ...routes })
  const instrument =
    (props.scope ?? 'instrument') === 'instrument' ? { id: 3, currency: 'EUR' } : undefined
  render(
    <I18nextProvider i18n={i18n}>
      <RuleList
        portfolio={props.portfolio ?? PORTFOLIO}
        instrument={instrument}
        kinds={props.kinds ?? INSTRUMENT_KINDS}
      />
    </I18nextProvider>,
  )
  return calls
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('RuleList', () => {
  it('lists the instrument rules with their thresholds', async () => {
    draw({ [`GET ${RULES}`]: { body: [PRICE_RULE] } })

    await screen.findByRole('listitem')
    expect(await screen.findByText('Price above')).toBeInTheDocument()
    expect(screen.getByText(/55 EUR/)).toBeInTheDocument()
  })

  it('adds a price rule on the instrument', async () => {
    const calls = draw({ [`POST ${RULES}`]: { status: 204 } })

    const form = await screen.findByRole('form', { name: 'Add an alert rule' })
    await userEvent.type(within(form).getByLabelText('Threshold'), '58')
    await userEvent.click(within(form).getByRole('button', { name: 'Add rule' }))

    expect(amount(calls, RULES, 'POST')[0]?.body).toEqual({
      kind: 'price_above',
      instrument_id: 3,
      threshold: '58',
    })
  })

  it('chooses a kind that is still free', async () => {
    const calls = draw({
      [`GET ${RULES}`]: { body: [PRICE_RULE] },
      [`POST ${RULES}`]: { status: 204 },
    })

    const form = await screen.findByRole('form', { name: 'Add an alert rule' })
    const select = within(form).getByLabelText('Watch for') as HTMLSelectElement
    // A browser leaves the control blank when its value names no option.
    select.value = ''
    await userEvent.type(within(form).getByLabelText('Threshold'), '40')
    await userEvent.click(within(form).getByRole('button', { name: 'Add rule' }))

    expect(amount(calls, RULES, 'POST')[0]?.body).toEqual({
      kind: 'price_below',
      instrument_id: 3,
      threshold: '40',
    })
  })

  it('adds a portfolio rule without an instrument', async () => {
    const calls = draw(
      { [`POST ${RULES}`]: { status: 204 } },
      { scope: 'portfolio', kinds: PORTFOLIO_KINDS },
    )

    const form = await screen.findByRole('form', { name: 'Add an alert rule' })
    await userEvent.type(within(form).getByLabelText('Threshold'), '12')
    await userEvent.click(within(form).getByRole('button', { name: 'Add rule' }))

    expect(amount(calls, RULES, 'POST')[0]?.body).toEqual({
      kind: 'drawdown',
      threshold: '12',
    })
  })

  it('shows a market rule with its threshold and saves a change', async () => {
    const market: RuleView = {
      ...PRICE_RULE,
      id: 9,
      kind: 'market_fall',
      instrument_id: null,
      threshold: '7',
    }
    const calls = draw(
      {
        [`GET ${RULES}`]: { body: [market] },
        [`PATCH ${RULES}/9`]: { body: { ...market, threshold: '9' } },
      },
      { scope: 'portfolio', kinds: PORTFOLIO_KINDS },
    )

    await screen.findByRole('listitem')
    expect(await screen.findByText('Market fall')).toBeInTheDocument()
    expect(screen.getByText(/7%/)).toBeInTheDocument()

    const field = within(screen.getByRole('listitem')).getByLabelText('Threshold')
    await userEvent.clear(field)
    await userEvent.type(field, '9')
    await userEvent.tab()

    await waitFor(() =>
      expect(amount(calls, `${RULES}/9`, 'PATCH')[0]?.body).toEqual({ threshold: '9' }),
    )
  })

  it('asks no threshold for a stale-price rule', async () => {
    const calls = draw(
      { [`POST ${RULES}`]: { status: 204 } },
      { scope: 'portfolio', kinds: ['stale_price'] },
    )

    const form = await screen.findByRole('form', { name: 'Add an alert rule' })
    expect(within(form).queryByLabelText('Threshold')).toBeNull()
    await userEvent.click(within(form).getByRole('button', { name: 'Add rule' }))

    expect(amount(calls, RULES, 'POST')[0]?.body).toEqual({ kind: 'stale_price' })
  })

  it('offers an impact of 4 for a news rule', async () => {
    const calls = draw(
      { [`POST ${RULES}`]: { status: 204 } },
      { scope: 'portfolio', kinds: ['news_impact'] },
    )

    const form = await screen.findByRole('form', { name: 'Add an alert rule' })
    expect(within(form).getByLabelText('Threshold')).toHaveValue('4')
    await userEvent.click(within(form).getByRole('button', { name: 'Add rule' }))

    expect(amount(calls, RULES, 'POST')[0]?.body).toEqual({
      kind: 'news_impact',
      threshold: '4',
    })
  })

  it('gives a viewer the rules without the editor', async () => {
    draw(
      { [`GET ${RULES}`]: { body: [PRICE_RULE] } },
      { portfolio: { ...PORTFOLIO, role: 'viewer' } },
    )

    expect(await screen.findByText('Price above')).toBeInTheDocument()
    expect(screen.queryByRole('form', { name: 'Add an alert rule' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Remove the Price above rule' })).toBeNull()
    expect(screen.getByLabelText('Reaches')).toBeDisabled()
  })

  it('changes how far a rule reaches', async () => {
    const calls = draw({
      [`GET ${RULES}`]: { body: [PRICE_RULE] },
      [`PATCH ${RULES}/1`]: { status: 204 },
    })

    const picker = await screen.findByLabelText('Reaches')
    expect(picker).toHaveValue('info')
    await userEvent.selectOptions(picker, 'Inbox, digest, and phone')

    expect(amount(calls, `${RULES}/1`, 'PATCH')[0]?.body).toEqual({ grade: 'act' })
  })

  it('grades a risk-level rule by red and amber, with no threshold', async () => {
    const risk: RuleView = {
      ...PRICE_RULE,
      id: 3,
      kind: 'risk_level',
      instrument_id: null,
      threshold: null,
      grade: 'watch',
      lower_grade: 'info',
    }
    draw({ [`GET ${RULES}`]: { body: [risk] } }, { scope: 'portfolio', kinds: ['risk_level'] })

    expect(await screen.findByLabelText('Red reaches')).toHaveValue('watch')
    expect(screen.getByLabelText('Amber reaches')).toHaveValue('info')
    expect(screen.queryByLabelText('Threshold')).toBeNull()
  })

  it('grades a news rule twice, by impact', async () => {
    const news: RuleView = {
      ...PRICE_RULE,
      id: 2,
      kind: 'news_impact',
      instrument_id: null,
      threshold: '4',
      grade: 'act',
      lower_grade: 'watch',
    }
    const calls = draw(
      { [`GET ${RULES}`]: { body: [news] }, [`PATCH ${RULES}/2`]: { status: 204 } },
      { scope: 'portfolio', kinds: ['news_impact'] },
    )

    expect(await screen.findByLabelText('Impact 5 reaches')).toHaveValue('act')
    const lower = screen.getByLabelText('Lower impact reaches')
    expect(lower).toHaveValue('watch')
    await userEvent.selectOptions(lower, 'Inbox')

    expect(amount(calls, `${RULES}/2`, 'PATCH')[0]?.body).toEqual({ lower_grade: 'info' })
  })

  it('saves a changed threshold when the field loses focus', async () => {
    const calls = draw({
      [`GET ${RULES}`]: { body: [PRICE_RULE] },
      [`PATCH ${RULES}/1`]: { status: 204 },
    })

    const row = await screen.findByRole('listitem')
    const field = within(row).getByLabelText('Threshold')
    await userEvent.clear(field)
    await userEvent.type(field, '58')
    await userEvent.tab()

    expect(amount(calls, `${RULES}/1`, 'PATCH')[0]?.body).toEqual({ threshold: '58' })
  })

  it('switches a rule off without removing it', async () => {
    const calls = draw({
      [`GET ${RULES}`]: { body: [PRICE_RULE] },
      [`PATCH ${RULES}/1`]: { status: 204 },
    })

    await screen.findByText('Price above')
    await userEvent.click(screen.getByLabelText('Active'))

    expect(amount(calls, `${RULES}/1`, 'PATCH')[0]?.body).toEqual({ enabled: false })
  })

  it('removes a rule after a confirmation', async () => {
    const calls = draw({
      [`GET ${RULES}`]: { body: [PRICE_RULE] },
      [`DELETE ${RULES}/1`]: { status: 204 },
    })

    await userEvent.click(
      await screen.findByRole('button', { name: 'Remove the Price above rule' }),
    )
    await userEvent.click(screen.getByRole('button', { name: 'Remove it' }))

    expect(amount(calls, `${RULES}/1`, 'DELETE')).toHaveLength(1)
  })
})
