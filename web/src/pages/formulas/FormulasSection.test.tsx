import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { I18nextProvider } from 'react-i18next'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import type { Portfolio } from '@/lib/book'
import type { Formula } from '@/lib/formulas'
import { PORTFOLIO } from '@/test/bookFixtures'
import { fakeApi, type Routes } from '@/test/fakeApi'
import { FormulasSection } from './FormulasSection'

const PATH = '/portfolios/7/formulas'

const FORMULA: Formula = {
  id: 5,
  name: 'Cash share',
  scope: 'portfolio',
  expression: 'portfolio.cash_value / portfolio.total_value * 100',
  description: 'How much of the portfolio is cash.',
  format: 'percent',
  show_as_metric: true,
  alert: null,
  values: [{ account_id: null, kind: 'number', text: '25', unavailable: null }],
  created_at: '2026-12-01T10:00:00Z',
  updated_at: '2026-12-01T10:00:00Z',
}

const SCHEMA = {
  portfolio: {
    fields: ['portfolio.total_value', 'portfolio.cash_value'],
    functions: ['abs(number)', 'round(number, places)'],
  },
  holding: {
    fields: ['holding.quantity'],
    functions: ['abs(number)'],
  },
}

function draw(portfolio: Portfolio, routes: Routes) {
  const calls = fakeApi({
    [`GET ${PATH}`]: { body: [] },
    [`GET ${PATH}/schema`]: { body: SCHEMA },
    ...routes,
  })
  render(
    <I18nextProvider i18n={i18n}>
      <FormulasSection portfolio={portfolio} />
    </I18nextProvider>,
  )
  return calls
}

beforeEach(() => {
  window.localStorage.clear()
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('FormulasSection', () => {
  it('shows the formulas and no write controls to a viewer', async () => {
    draw({ ...PORTFOLIO, role: 'viewer' }, { [`GET ${PATH}`]: { body: [FORMULA] } })

    const section = within(await screen.findByRole('region', { name: 'Formulas' }))
    expect(await section.findByText('Cash share')).toBeInTheDocument()
    expect(section.getByText(FORMULA.expression)).toBeInTheDocument()
    expect(section.getByText('Metric')).toBeInTheDocument()
    expect(section.queryByRole('button', { name: 'Add formula' })).not.toBeInTheDocument()
    expect(section.queryByRole('button', { name: 'Edit Cash share' })).not.toBeInTheDocument()
    expect(section.queryByRole('button', { name: 'Delete Cash share' })).not.toBeInTheDocument()
  })

  it('creates a formula with its alert', async () => {
    let formulas: Formula[] = []
    const calls = draw(PORTFOLIO, {
      [`GET ${PATH}`]: () => ({ body: formulas }),
      [`POST ${PATH}`]: (call) => {
        const body = call.body as Record<string, unknown>
        formulas = [
          {
            ...FORMULA,
            name: body.name as string,
            expression: body.expression as string,
            description: body.description as string,
            format: body.format as Formula['format'],
            alert: { rule_id: 9, enabled: true, push: true },
          },
        ]
        return { status: 201, body: formulas[0] }
      },
    })

    await userEvent.click(await screen.findByRole('button', { name: 'Add formula' }))
    const form = screen.getByRole('form', { name: 'New formula' })
    await userEvent.type(within(form).getByLabelText('Name'), 'Cash share')
    await userEvent.type(within(form).getByLabelText('Expression'), FORMULA.expression)
    await userEvent.selectOptions(within(form).getByLabelText('Format'), 'percent')
    await userEvent.click(within(form).getByLabelText('Alert when true'))
    await userEvent.click(within(form).getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('Cash share')).toBeInTheDocument()
    const posted = calls.find((call) => call.method === 'POST')
    expect(posted?.body).toEqual({
      name: 'Cash share',
      expression: FORMULA.expression,
      description: '',
      format: 'percent',
      show_as_metric: true,
      scope: 'portfolio',
      alert: { enabled: true, push: true },
    })
    expect(screen.getByText('Alert')).toBeInTheDocument()
  })

  it('previews an expression and shows its error', async () => {
    let attempts = 0
    const calls = draw(PORTFOLIO, {
      [`POST ${PATH}/preview`]: () => {
        attempts += 1
        if (attempts === 1) {
          return {
            body: { values: [{ account_id: null, kind: 'number', text: '25', unavailable: null }] },
          }
        }
        return {
          status: 422,
          body: { error: 'unknown_field', message: 'unknown field `portfolio.nope`' },
        }
      },
    })

    await userEvent.click(await screen.findByRole('button', { name: 'Add formula' }))
    const form = screen.getByRole('form', { name: 'New formula' })
    await userEvent.type(within(form).getByLabelText('Expression'), 'portfolio.cash_value')
    await userEvent.click(within(form).getByRole('button', { name: 'Preview' }))

    expect(await within(form).findByRole('status')).toHaveTextContent('Preview: 25.00')

    await userEvent.clear(within(form).getByLabelText('Expression'))
    await userEvent.type(within(form).getByLabelText('Expression'), 'portfolio.nope')
    expect(within(form).queryByText(/Preview:/)).not.toBeInTheDocument()
    await userEvent.click(within(form).getByRole('button', { name: 'Preview' }))

    expect(await within(form).findByRole('alert')).toHaveTextContent(
      'unknown field `portfolio.nope`',
    )
    expect(within(form).queryByText(/Preview:/)).not.toBeInTheDocument()
    const previews = calls.filter((call) => call.path === `${PATH}/preview`)
    expect(previews[0]?.body).toEqual({
      scope: 'portfolio',
      expression: 'portfolio.cash_value',
    })
  })

  it('shows the field and function reference', async () => {
    draw(PORTFOLIO, {})

    await userEvent.click(await screen.findByRole('button', { name: 'Add formula' }))
    const form = screen.getByRole('form', { name: 'New formula' })
    const summary = within(form).getByText('Fields and functions')
    const help = summary.closest('details')
    expect(help).not.toHaveAttribute('open')

    await userEvent.click(summary)

    expect(help).toHaveAttribute('open')
    expect(within(form).getByText('portfolio.total_value')).toBeInTheDocument()
    expect(within(form).getByText('round(number, places)')).toBeInTheDocument()
    expect(within(form).queryByText('holding.quantity')).not.toBeInTheDocument()
  })

  it('shows the server message when a save is refused', async () => {
    draw(PORTFOLIO, {
      [`POST ${PATH}`]: {
        status: 409,
        body: {
          error: 'duplicate_name',
          message: 'another formula in this portfolio has that name',
        },
      },
    })

    await userEvent.click(await screen.findByRole('button', { name: 'Add formula' }))
    const form = screen.getByRole('form', { name: 'New formula' })
    await userEvent.type(within(form).getByLabelText('Name'), 'Cash share')
    await userEvent.type(within(form).getByLabelText('Expression'), 'portfolio.cash_value')
    await userEvent.click(within(form).getByRole('button', { name: 'Save' }))

    expect(await within(form).findByRole('alert')).toHaveTextContent(
      'another formula in this portfolio has that name',
    )
  })

  it('refuses to save with neither a metric nor an alert', async () => {
    draw(PORTFOLIO, {})

    await userEvent.click(await screen.findByRole('button', { name: 'Add formula' }))
    const form = screen.getByRole('form', { name: 'New formula' })
    await userEvent.click(within(form).getByLabelText('Show as a metric'))

    expect(within(form).getByRole('button', { name: 'Save' })).toBeDisabled()
    expect(
      within(form).getByText('Show the formula as a metric or switch its alert on.'),
    ).toBeInTheDocument()

    await userEvent.click(within(form).getByLabelText('Alert when true'))
    expect(within(form).getByRole('button', { name: 'Save' })).toBeEnabled()
  })

  it('fills the expression from an AI suggestion', async () => {
    const calls = draw(PORTFOLIO, {
      [`POST ${PATH}/suggest`]: {
        body: {
          expression: 'portfolio.cash_value / portfolio.total_value * 100',
          explanation: 'The share of the portfolio that is cash.',
          assumptions: 'Both values are in the portfolio currency.',
        },
      },
    })

    await userEvent.click(await screen.findByRole('button', { name: 'Add formula' }))
    const form = screen.getByRole('form', { name: 'New formula' })
    await userEvent.type(
      within(form).getByLabelText('What should the formula compute?'),
      'the cash share',
    )
    await userEvent.click(within(form).getByRole('button', { name: 'Ask AI' }))

    expect(
      await within(form).findByText('AI: The share of the portfolio that is cash.'),
    ).toBeInTheDocument()
    expect(
      within(form).getByText('Assumptions: Both values are in the portfolio currency.'),
    ).toBeInTheDocument()
    expect(within(form).getByLabelText('Expression')).toHaveValue(
      'portfolio.cash_value / portfolio.total_value * 100',
    )
    expect(within(form).getByText(/goes to the configured AI provider/)).toBeInTheDocument()
    const asked = calls.find((call) => call.path === `${PATH}/suggest`)
    expect(asked?.body).toEqual({
      request: 'the cash share',
      scope: 'portfolio',
      format: 'number',
    })
  })

  it('edits a formula and deletes it', async () => {
    let formulas: Formula[] = [FORMULA]
    const calls = draw(PORTFOLIO, {
      [`GET ${PATH}`]: () => ({ body: formulas }),
      [`PATCH ${PATH}/5`]: (call) => {
        const body = call.body as Record<string, unknown>
        formulas = [{ ...FORMULA, name: body.name as string }]
        return { body: formulas[0] }
      },
      [`DELETE ${PATH}/5`]: () => {
        formulas = []
        return { status: 204 }
      },
    })

    await userEvent.click(await screen.findByRole('button', { name: 'Edit Cash share' }))
    const form = screen.getByRole('form', { name: 'Edit Cash share' })
    const name = within(form).getByLabelText('Name')
    await userEvent.clear(name)
    await userEvent.type(name, 'Cash ratio')
    await userEvent.click(within(form).getByRole('button', { name: 'Save' }))

    expect(await screen.findByText('Cash ratio')).toBeInTheDocument()
    const patched = calls.find((call) => call.method === 'PATCH')
    expect(patched?.body).toEqual({
      name: 'Cash ratio',
      expression: FORMULA.expression,
      description: FORMULA.description,
      format: 'percent',
      show_as_metric: true,
      alert: { enabled: false, push: true },
    })

    await userEvent.click(screen.getByRole('button', { name: 'Delete Cash ratio' }))
    await userEvent.click(screen.getByRole('button', { name: 'Delete Cash ratio for good' }))

    expect(await screen.findByText('No formulas yet.')).toBeInTheDocument()
    expect(calls.some((call) => call.method === 'DELETE' && call.path === `${PATH}/5`)).toBe(true)
  })
})
