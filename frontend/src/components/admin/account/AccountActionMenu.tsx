import { LiquidButton } from '@/components/liquid'
import OpenAIQuotaResetCell from '@/components/account/OpenAIQuotaResetCell'
import { Popover, PopoverContent, PopoverTrigger } from '@asukacc/liquid-sc/popover'
import { useI18n } from '@/i18n'
import { Icon } from '@/components/icons'
import type { Account } from '@/types'

function isOAuthAccount(account: Account) {
  return account.platform === 'openai' && account.type === 'oauth'
}

function canRecover(account: Account) {
  if (account.status === 'error') return true

  const now = Date.now()
  const isActive = (until?: string | null) => Boolean(until && Date.parse(until) > now)
  if (isActive(account.rate_limit_reset_at) || isActive(account.overload_until) || isActive(account.temp_unschedulable_until)) {
    return true
  }

  const modelLimits = account.extra?.model_rate_limits as Record<string, { rate_limit_reset_at?: string }> | undefined
  return Object.values(modelLimits ?? {}).some(limit => isActive(limit?.rate_limit_reset_at))
}

function canResetQuota(account: Account) {
  return (
    (account.type === 'apikey' || account.type === 'bedrock') &&
    ((account.quota_limit ?? 0) > 0 ||
      (account.quota_daily_limit ?? 0) > 0 ||
      (account.quota_weekly_limit ?? 0) > 0)
  )
}

export function hasAccountActions(account: Account) {
  return isOAuthAccount(account) || canRecover(account) || canResetQuota(account)
}

type AccountAction = (account: Account) => void

interface AccountActionMenuProps {
  account: Account
  open: boolean
  onOpenChange: (open: boolean) => void
  queryingUsage: boolean
  onQueryUsage: AccountAction
  onAccountUpdated: AccountAction
  onReauth: AccountAction
  onRefreshToken: AccountAction
  onRecoverState: AccountAction
  onResetQuota: AccountAction
  onSetPrivacy: AccountAction
}

export default function AccountActionMenu({
  account, open, onOpenChange, queryingUsage, onQueryUsage, onAccountUpdated,
  onReauth, onRefreshToken, onRecoverState, onResetQuota, onSetPrivacy,
}: AccountActionMenuProps) {
  const { t } = useI18n()
  if (!hasAccountActions(account)) return null

  const oauth = isOAuthAccount(account)
  const canManageCredentials = oauth && account.parent_account_id == null
  const run = (action: AccountAction) => {
    onOpenChange(false)
    action(account)
  }

  // Usage, reset and referral controls stay open while showing inline results.
  return (
    <Popover open={open} onOpenChange={onOpenChange}>
      <PopoverTrigger render={
        <LiquidButton type="button" variant="ghost" size="icon-sm" className="shrink-0"
          title={t('common.more')} aria-label={t('common.more')} />
      }>
        <Icon name="more" size="sm" />
      </PopoverTrigger>
      <PopoverContent align="end" glass={false} aria-label={t('admin.accounts.moreActions')}
        className="w-max min-w-40 max-w-[min(20rem,calc(100vw-1.5rem))] gap-0.5 bg-card p-1 text-left">
        {oauth && (
          <OpenAIQuotaResetCell account={account} onAccountUpdated={onAccountUpdated}
            slots={{
              'pre-actions': () => (
                <LiquidButton type="button" variant="ghost" disabled={queryingUsage}
                  className="w-full justify-start" onClick={() => onQueryUsage(account)}>
                  <Icon name="refresh" size="sm" className={queryingUsage ? 'animate-spin' : ''} />
                  {t('admin.accounts.usageWindow.activeQuery')}
                </LiquidButton>
              ),
            }}
          />
        )}
        {canManageCredentials && (
          <>
            <LiquidButton type="button" variant="ghost" className="w-full justify-start" onClick={() => run(onReauth)}>
              <Icon name="link" size="sm" />
              {t('admin.accounts.reAuthorize')}
            </LiquidButton>
            <LiquidButton type="button" variant="ghost" className="w-full justify-start" onClick={() => run(onRefreshToken)}>
              <Icon name="refresh" size="sm" />
              {t('admin.accounts.refreshToken')}
            </LiquidButton>
            <LiquidButton type="button" variant="ghost" className="w-full justify-start" onClick={() => run(onSetPrivacy)}>
              <Icon name="shield" size="sm" />
              {t('admin.accounts.setPrivacy')}
            </LiquidButton>
          </>
        )}
        {canRecover(account) && (
          <LiquidButton type="button" variant="ghost" className="w-full justify-start" onClick={() => run(onRecoverState)}>
            <Icon name="sync" size="sm" />
            {t('admin.accounts.recoverState')}
          </LiquidButton>
        )}
        {canResetQuota(account) && (
          <LiquidButton type="button" variant="ghost" className="w-full justify-start" onClick={() => run(onResetQuota)}>
            <Icon name="refresh" size="sm" />
            {t('admin.accounts.resetQuota')}
          </LiquidButton>
        )}
      </PopoverContent>
    </Popover>
  )
}
