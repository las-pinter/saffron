import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { McpToken } from '@/lib/mcp'
import { desk } from '@/test/aiFixtures'
import { fakeApi } from '@/test/fakeApi'
import { renderApp } from '@/test/renderApp'

beforeEach(() => {
  window.localStorage.clear()
})

afterEach(() => {
  vi.unstubAllGlobals()
})

const TOKEN: McpToken = {
  id: 4,
  name: 'Desk agent',
  scope: 'read',
  created_at: '2026-12-01T09:00:00Z',
  last_used_at: null,
}

function panel(): HTMLElement {
  return screen.getByRole('region', { name: 'Connected agents' })
}

describe('the connected agents panel', () => {
  it('lists the tokens and says a fresh one was never used', async () => {
    fakeApi({ ...desk(), 'GET /mcp/tokens': { body: [TOKEN] } })
    renderApp('/ai')

    const agents = within(await screen.findByRole('region', { name: 'Connected agents' }))
    expect(await agents.findByText('Desk agent')).toBeInTheDocument()
    expect(agents.getByText('Read-only · Never used')).toBeInTheDocument()
  })

  it('creates a token and shows its secret once', async () => {
    const calls = fakeApi({
      ...desk(),
      'POST /mcp/tokens': {
        status: 201,
        body: {
          ...TOKEN,
          id: 5,
          name: 'Laptop',
          token: 'abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG',
        },
      },
    })
    renderApp('/ai')

    const agents = within(await screen.findByRole('region', { name: 'Connected agents' }))
    await agents.findByText('No token yet. Create one and point your MCP client at /mcp.')
    await userEvent.type(agents.getByLabelText('Token name'), 'Laptop')
    await userEvent.click(agents.getByRole('button', { name: 'Create a token' }))

    const posted = calls.find((call) => call.method === 'POST' && call.path === '/mcp/tokens')
    expect(posted?.body).toEqual({ name: 'Laptop', scope: 'read' })
    expect(
      await agents.findByText('abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG'),
    ).toBeInTheDocument()
    expect(agents.getByText('It is shown once; Saffron keeps only its hash.')).toBeInTheDocument()
    expect(agents.getByText('Laptop')).toBeInTheDocument()
  })

  it('creates a write token only when changes are allowed', async () => {
    const calls = fakeApi({
      ...desk(),
      'POST /mcp/tokens': {
        status: 201,
        body: {
          ...TOKEN,
          id: 6,
          name: 'Laptop',
          scope: 'write',
          token: 'saffron-agent-secret',
        },
      },
    })
    renderApp('/ai')

    const agents = within(await screen.findByRole('region', { name: 'Connected agents' }))
    await userEvent.type(agents.getByLabelText('Token name'), 'Laptop')
    await userEvent.click(agents.getByLabelText('Allow changes'))
    await userEvent.click(agents.getByRole('button', { name: 'Create a token' }))

    const posted = calls.find((call) => call.method === 'POST' && call.path === '/mcp/tokens')
    expect(posted?.body).toEqual({ name: 'Laptop', scope: 'write' })
    expect(await agents.findByText('Can change the book', { exact: false })).toBeInTheDocument()
  })

  it('says so when the clipboard refuses the secret', async () => {
    fakeApi({
      ...desk(),
      'POST /mcp/tokens': {
        status: 201,
        body: { ...TOKEN, id: 5, name: 'Laptop', token: 'saffron-agent-secret' },
      },
    })
    renderApp('/ai')

    const agents = within(await screen.findByRole('region', { name: 'Connected agents' }))
    await userEvent.type(agents.getByLabelText('Token name'), 'Laptop')
    await userEvent.click(agents.getByRole('button', { name: 'Create a token' }))
    await agents.findByText('saffron-agent-secret')

    await userEvent.click(agents.getByRole('button', { name: 'Copy' }))

    expect(await agents.findByRole('alert')).toHaveTextContent(/refused the clipboard/)
  })

  it('revokes a token after one confirmation', async () => {
    const calls = fakeApi({
      ...desk(),
      'GET /mcp/tokens': { body: [TOKEN] },
      'DELETE /mcp/tokens/4': { status: 204 },
    })
    renderApp('/ai')

    const agents = within(await screen.findByRole('region', { name: 'Connected agents' }))
    await agents.findByText('Desk agent')
    await userEvent.click(agents.getByRole('button', { name: 'Revoke the token Desk agent' }))
    await userEvent.click(
      agents.getByRole('button', { name: 'Confirm revoking the token Desk agent' }),
    )

    expect(calls.some((call) => call.method === 'DELETE' && call.path === '/mcp/tokens/4')).toBe(
      true,
    )
    expect(
      await agents.findByText('Desk agent is revoked; its agent can no longer call Saffron.'),
    ).toBeInTheDocument()
    expect(agents.queryByText('Desk agent')).toBeNull()
    expect(panel()).toBeInTheDocument()
  })

  it('shows a refused create as the server wrote it', async () => {
    fakeApi({
      ...desk(),
      'POST /mcp/tokens': {
        status: 400,
        body: { error: 'invalid_name', message: 'a token needs a name of 1 to 80 characters' },
      },
    })
    renderApp('/ai')

    const agents = within(await screen.findByRole('region', { name: 'Connected agents' }))
    await userEvent.type(agents.getByLabelText('Token name'), 'x')
    await userEvent.click(agents.getByRole('button', { name: 'Create a token' }))

    expect(await agents.findByRole('alert')).toHaveTextContent(
      'a token needs a name of 1 to 80 characters',
    )
  })
})
