import { observer } from 'mobx-react-lite'
import { LiquidBadge, LiquidCard } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import { useI18n } from '@/i18n'
import ProfileEditForm from './ProfileEditForm'
import ProfileIdentityBindingsSection from './ProfileIdentityBindingsSection'
import type { User } from '@/types'
import { formatPoints } from '@/utils/format'

export default observer(function ProfileInfoCard({ user }: { user: User }) {
  const { t } = useI18n()
  const active = user.status === 'active'
  return (
    <>
      <LiquidCard glass={false} className="gap-4 p-5" data-testid="profile-overview-hero">
        <div className="flex flex-col justify-between gap-4 sm:flex-row sm:items-center">
          <div className="min-w-0">
            <h2 className="break-words text-lg font-semibold">{user.username || user.email}</h2>
            <div className="mt-1.5 flex flex-wrap items-center gap-2">
              <LiquidBadge size="sm" variant={user.role === 'admin' ? 'info' : 'secondary'}>
                {t(user.role === 'admin' ? 'profile.administrator' : 'profile.user')}
              </LiquidBadge>
              <LiquidBadge size="sm" variant={active ? 'success' : 'destructive'}>
                {t(active ? 'common.active' : 'common.disabled')}
              </LiquidBadge>
            </div>
          </div>
          <dl className="flex shrink-0 flex-wrap gap-x-8 gap-y-2 text-sm tabular-nums">
            <div data-testid="profile-overview-metric-balance">
              <dt className="text-xs text-muted-foreground">{t('profile.accountBalance')}</dt>
              <dd className="mt-1 font-semibold">{formatPoints((user.available_balance ?? 0) - (user.overdraft_amount ?? 0))}</dd>
            </div>
            <div data-testid="profile-overview-metric-member-since">
              <dt className="text-xs text-muted-foreground">{t('profile.memberSince')}</dt>
              <dd className="mt-1 font-semibold">{formatDateWithOptions(new Date(user.created_at), { year: 'numeric', month: 'short' }, undefined)}</dd>
            </div>
          </dl>
        </div>
        <ProfileEditForm initialUsername={user.username} />
      </LiquidCard>
      <ProfileIdentityBindingsSection user={user} />
    </>
  )
})
