import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { fakeApi } from '@/test/fakeApi'
import { BOB, LAS, signedIn } from '@/test/fixtures'
import { fakeAttestation, restoreBrowser, stubBrowser } from '@/test/browser'
import { aiView } from '@/test/aiFixtures'
import { renderApp } from '@/test/renderApp'
import { aiStatus } from '@/test/aiFixtures'

afterEach(() => {
  restoreBrowser()
})

function settings(user = LAS) {
  return {
    'GET /auth/state': signedIn(user),
    'GET /auth/passkeys': { body: [] },
    'GET /users': { body: [LAS, BOB] },
    'GET /ai/status': { body: aiStatus() },
    'GET /settings': {
      body: {
        ft_fallback: false,
        digest_on: false,
        discovery_on: false,
        ntfy: { url: '', topic: '', token_set: false, ready: false },
        news: { nasdaq: true, google: true },
        ai: aiView(),
      },
    },
  }
}

describe('SettingsPage', () => {
  it('groups every section for an administrator', async () => {
    fakeApi(settings())
    renderApp('/settings')

    const account = within(
      await screen.findByRole('region', {
        name: 'Your account',
        description: 'Sign in and keep this account secure.',
      }),
    )
    expect(account.getByRole('heading', { name: 'Your account', level: 2 })).toBeInTheDocument()
    expect(account.getByRole('heading', { name: 'Password', level: 3 })).toBeInTheDocument()
    for (const name of ['Password', 'Two-factor sign-in', 'Passkeys']) {
      expect(account.getByRole('region', { name })).toBeInTheDocument()
    }
    const members = within(await screen.findByRole('region', { name: 'Members' }))
    expect(members.getByRole('region', { name: 'Users' })).toBeInTheDocument()
    const server = within(await screen.findByRole('region', { name: 'This server' }))
    expect(server.getByRole('region', { name: 'Installation' })).toBeInTheDocument()
    const ai = within(await screen.findByRole('region', { name: 'Artificial intelligence' }))
    expect(ai.getByRole('region', { name: 'AI privacy' })).toBeInTheDocument()
    expect(ai.getByRole('region', { name: 'AI assistant' })).toBeInTheDocument()
    expect(screen.getByText('Signed in as Laszlo.')).toBeInTheDocument()
  })

  it('hides the administration groups from a member', async () => {
    fakeApi(settings(BOB))
    renderApp('/settings')

    const account = within(await screen.findByRole('region', { name: 'Your account' }))
    expect(account.getByRole('region', { name: 'Passkeys' })).toBeInTheDocument()
    const ai = within(await screen.findByRole('region', { name: 'Artificial intelligence' }))
    expect(ai.getByText('What the assistant may read from your data.')).toBeInTheDocument()
    expect(ai.getByRole('region', { name: 'AI privacy' })).toBeInTheDocument()
    expect(ai.queryByRole('region', { name: 'AI assistant' })).toBeNull()
    expect(screen.queryByRole('region', { name: 'Members' })).not.toBeInTheDocument()
    expect(screen.queryByRole('region', { name: 'This server' })).not.toBeInTheDocument()
  })

  it('changes the password and reports it', async () => {
    const calls = fakeApi({ ...settings(), 'POST /auth/password': { status: 204 } })
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'Password' }))

    await userEvent.type(section.getByLabelText('Current password'), 'old horse battery')
    await userEvent.type(section.getByLabelText('New password'), 'new horse battery')
    await userEvent.type(section.getByLabelText('Repeat the new password'), 'new horse battery')
    await userEvent.click(section.getByRole('button', { name: 'Change password' }))

    expect(await screen.findByText(/Password changed/)).toBeInTheDocument()
    expect(calls.filter((call) => call.path === '/auth/password')[0]?.body).toEqual({
      current_password: 'old horse battery',
      new_password: 'new horse battery',
    })
  })

  it('adds a passkey through the form', async () => {
    const create = vi.fn<(options?: unknown) => Promise<PublicKeyCredential | null>>(async () =>
      fakeAttestation(),
    )
    stubBrowser({ create })
    let passkeys: unknown[] = []
    const calls = fakeApi({
      ...settings(),
      'GET /auth/passkeys': () => ({ body: passkeys }),
      'POST /auth/passkeys/register/start': {
        body: {
          ceremony_id: 'ceremony-1',
          options: {
            publicKey: {
              challenge: 'Y2hhbGxlbmdl',
              rp: { name: 'Saffron', id: 'localhost' },
              user: { id: 'dXNlci0x', name: 'las', displayName: 'Laszlo' },
              pubKeyCredParams: [{ type: 'public-key', alg: -7 }],
            },
          },
        },
      },
      'POST /auth/passkeys/register/finish': () => {
        passkeys = [
          { id: 7, name: 'Laptop', created_at: '2026-11-01T10:00:00Z', last_used_at: null },
          { id: 8, name: 'Phone', created_at: '2026-11-02T10:00:00Z', last_used_at: null },
        ]
        return { body: passkeys[0] }
      },
    })
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'Passkeys' }))

    await userEvent.type(await section.findByLabelText('Name'), 'Laptop')
    await userEvent.type(section.getByLabelText('Password'), 'correct horse battery')
    await userEvent.click(section.getByRole('button', { name: 'Add a passkey' }))

    expect(await section.findByText('Passkey added.')).toBeInTheDocument()
    expect(await section.findByText('Laptop')).toBeInTheDocument()
    // The list is read back, so a passkey registered elsewhere shows too.
    expect(await section.findByText('Phone')).toBeInTheDocument()
    expect(calls.filter((call) => call.path === '/auth/passkeys/register/finish')[0]?.body).toEqual(
      expect.objectContaining({ ceremony_id: 'ceremony-1', name: 'Laptop' }),
    )
  })

  it('clears a failed passkey read once a later read succeeds', async () => {
    const create = vi.fn<(options?: unknown) => Promise<PublicKeyCredential | null>>(async () =>
      fakeAttestation(),
    )
    stubBrowser({ create })
    let offline = true
    let passkeys: unknown[] = []
    fakeApi({
      ...settings(),
      'GET /auth/passkeys': () =>
        offline
          ? { status: 500, body: { error: 'internal', message: 'the server is not answering' } }
          : { body: passkeys },
      'POST /auth/passkeys/register/start': {
        body: {
          ceremony_id: 'ceremony-1',
          options: {
            publicKey: {
              challenge: 'Y2hhbGxlbmdl',
              rp: { name: 'Saffron', id: 'localhost' },
              user: { id: 'dXNlci0x', name: 'las', displayName: 'Laszlo' },
              pubKeyCredParams: [{ type: 'public-key', alg: -7 }],
            },
          },
        },
      },
      'POST /auth/passkeys/register/finish': () => {
        offline = false
        passkeys = [
          { id: 7, name: 'Laptop', created_at: '2026-11-01T10:00:00Z', last_used_at: null },
        ]
        return { body: passkeys[0] }
      },
    })
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'Passkeys' }))

    expect(await section.findByText('the server is not answering')).toBeInTheDocument()
    await userEvent.type(await section.findByLabelText('Name'), 'Laptop')
    await userEvent.type(section.getByLabelText('Password'), 'correct horse battery')
    await userEvent.click(section.getByRole('button', { name: 'Add a passkey' }))

    expect(await section.findByText('Passkey added.')).toBeInTheDocument()
    expect(section.queryByText('the server is not answering')).not.toBeInTheDocument()
    expect(await section.findByText('Laptop')).toBeInTheDocument()
  })

  it('lists passkeys and removes one after confirming', async () => {
    let passkeys = [
      { id: 7, name: 'Laptop', created_at: '2026-11-01T10:00:00Z', last_used_at: null },
    ]
    const calls = fakeApi({
      ...settings(),
      'GET /auth/passkeys': () => ({ body: passkeys }),
      'DELETE /auth/passkeys/7': () => {
        passkeys = []
        return { status: 204 }
      },
    })
    renderApp('/settings')
    const section = within(await screen.findByRole('region', { name: 'Passkeys' }))

    expect(await section.findByText('Laptop')).toBeInTheDocument()
    expect(section.getByText(/never used/)).toBeInTheDocument()
    await userEvent.click(section.getByRole('button', { name: 'Remove passkey Laptop' }))
    expect(section.getByRole('button', { name: 'Remove passkey Laptop' })).toHaveFocus()
    await userEvent.click(section.getByRole('button', { name: 'Remove passkey Laptop' }))

    expect(await section.findByText('Passkey removed.')).toBeInTheDocument()
    expect(section.getByRole('group', { name: 'Your passkeys' })).toHaveFocus()
    expect(calls.some((call) => call.method === 'DELETE' && call.path === '/auth/passkeys/7')).toBe(
      true,
    )
  })
})
