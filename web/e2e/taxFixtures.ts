/** The portfolio and tax payload the tax specs stub, shared by the tax and accessibility runs. */

export const PORTFOLIO = {
  id: 9,
  name: 'Household',
  base_currency: 'EUR',
  benchmark_instrument_id: null,
  role: 'owner',
  owner: { id: 1, username: 'las', display_name: 'Laszlo' },
  created_at: '2026-11-20T09:00:00Z',
  archived_at: null,
}

export const YEAR = new Date().getFullYear()

export const TAX = {
  year: YEAR,
  currency: 'EUR',
  other_capital_income: '0',
  sales: [
    {
      transaction_id: 5,
      instrument_id: 3,
      instrument: 'NOKIA.HE',
      date: `${YEAR}-05-10`,
      gross: '2400.00',
      actual_cost: '1287.00',
      deemed_cost: '480.00',
      gain: '1101.00',
      rule: 'actual',
      applied: '1101.00',
    },
    {
      transaction_id: 6,
      instrument_id: 4,
      instrument: 'FORTUM.HE',
      date: `${YEAR}-07-10`,
      gross: '900.00',
      actual_cost: '180.00',
      deemed_cost: '180.00',
      gain: '720.00',
      rule: 'deemed',
      applied: '0.00',
    },
  ],
  dividends: [
    {
      date: `${YEAR}-06-01`,
      gross: '1000.00',
      taxable: '850.00',
      withheld: '255.00',
      source: 'finnish_listed',
    },
  ],
  ost: [],
  loss_carry_in: '0.00',
  gains: '1101.00',
  losses: '0.00',
  offset: '0.00',
  loss_carry_out: '0.00',
  taxable_income: '1951.00',
  tax: '585.30',
  withheld: '255.00',
  due: '330.30',
  notices: ['The figures cover this portfolio only.'],
}
