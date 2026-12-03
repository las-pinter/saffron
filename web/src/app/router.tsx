import { createBrowserRouter, type RouteObject } from 'react-router'
import { RequireAuth, RequireGuest, RequireSetup } from '@/auth/RequireAuth'
import { HoldingsPage } from '@/pages/HoldingsPage'
import { HoldingPage } from '@/pages/HoldingPage'
import { LoginPage } from '@/pages/LoginPage'
import { AiDeskPage } from '@/pages/ai/AiDeskPage'
import { DiscoverPage } from '@/pages/discover/DiscoverPage'
import { OverviewPage } from '@/pages/overview/OverviewPage'
import { SettingsPage } from '@/pages/SettingsPage'
import { SetupPage } from '@/pages/SetupPage'
import { TaxPage } from '@/pages/tax/TaxPage'
import { Layout } from './Layout'
import { Placeholder } from './Placeholder'

export const routes: RouteObject[] = [
  {
    element: <RequireGuest />,
    children: [{ path: 'login', element: <LoginPage /> }],
  },
  {
    element: <RequireSetup />,
    children: [{ path: 'setup', element: <SetupPage /> }],
  },
  {
    element: <RequireAuth />,
    children: [
      {
        element: <Layout />,
        children: [
          { index: true, element: <OverviewPage /> },
          { path: 'holdings', element: <HoldingsPage /> },
          { path: 'holdings/:instrumentId', element: <HoldingPage /> },
          { path: 'tax', element: <TaxPage /> },
          { path: 'discover', element: <DiscoverPage /> },
          { path: 'ai', element: <AiDeskPage /> },
          { path: 'settings', element: <SettingsPage /> },
          { path: '*', element: <Placeholder /> },
        ],
      },
    ],
  },
]

export const router = createBrowserRouter(routes)
