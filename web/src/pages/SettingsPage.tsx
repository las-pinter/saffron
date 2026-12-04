import { useTranslation } from 'react-i18next'
import { useAuth } from '@/auth/context'
import { AiPrivacySection } from './settings/AiPrivacySection'
import { AiSection } from './settings/AiSection'
import { AiStatusProvider } from './settings/AiStatus'
import { InstallationSection } from './settings/InstallationSection'
import { PasskeysSection } from './settings/PasskeysSection'
import { PasswordSection } from './settings/PasswordSection'
import { SettingsGroup } from './settings/SettingsGroup'
import { TotpSection } from './settings/TotpSection'
import { UsersSection } from './settings/UsersSection'

/** Account security for everyone, plus user and installation administration. */
export function SettingsPage() {
  const { t } = useTranslation()
  const { user } = useAuth()
  if (!user) return null

  return (
    <div className="space-y-10">
      <header>
        <h1 className="font-heading text-3xl font-semibold tracking-tight">
          {t('settings.title')}
        </h1>
        <p className="mt-1 text-sm text-sf-text-muted">
          {t('settings.subtitle', { name: user.display_name })}
        </p>
      </header>
      <SettingsGroup
        title={t('settings.groups.account.title')}
        description={t('settings.groups.account.description')}
      >
        <PasswordSection />
        <TotpSection />
        <PasskeysSection />
      </SettingsGroup>
      {user.is_admin ? (
        <SettingsGroup
          title={t('settings.groups.members.title')}
          description={t('settings.groups.members.description')}
        >
          <UsersSection currentUserId={user.id} />
        </SettingsGroup>
      ) : null}
      {user.is_admin ? (
        <SettingsGroup
          title={t('settings.groups.server.title')}
          description={t('settings.groups.server.description')}
        >
          <InstallationSection />
        </SettingsGroup>
      ) : null}
      <AiStatusProvider>
        <SettingsGroup
          title={t('settings.groups.ai.title')}
          description={t(
            user.is_admin
              ? 'settings.groups.ai.description'
              : 'settings.groups.ai.memberDescription',
          )}
        >
          <AiPrivacySection />
          {user.is_admin ? <AiSection /> : null}
        </SettingsGroup>
      </AiStatusProvider>
    </div>
  )
}
