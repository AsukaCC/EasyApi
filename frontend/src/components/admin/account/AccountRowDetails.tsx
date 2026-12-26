import { adminAPI } from '@/api/admin'
import type { AccountLoginCredentials } from '@/api/admin/accountLogin'
import AccountLoginFields from '@/components/account/AccountLoginFields'
import LoadingState from '@/components/common/LoadingState'
import Icon from '@/components/icons/Icon'
import { LiquidButton } from '@/components/liquid'
import { formatPointAmount } from '@/utils/format'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import type { Account, AccountUsageInfo, AccountUsageSummary, WindowStats } from '@/types'
import { ref, watch } from '@/ui/state'
import * as ui from '@/ui/view'
import { parseAccountTotp } from '@/utils/accountTotp'
import './AccountRowDetails.css'

export const AccountApiFields = ui.view('AccountApiFields', ['baseUrl', 'hasKey'], [], [], ctx => {
  const { t } = useI18n()
  const props = ctx.inputs<{ baseUrl?: string; hasKey: boolean }>()
  return () => (
    <dl className="account-access">
      <div>
        <dt>{t('admin.accounts.loginInfo.upstreamUrl')}</dt>
        <dd>{props.baseUrl || 'https://api.openai.com'}</dd>
      </div>
      <div>
        <dt>{t('admin.accounts.loginInfo.apiPassword')}</dt>
        <dd>{props.hasKey ? '••••••••••••' : '—'}</dd>
      </div>
    </dl>
  )
})

const upstreamAmount = new Intl.NumberFormat('en-US', {
  style: 'currency', currency: 'USD', minimumFractionDigits: 2, maximumFractionDigits: 6,
})

export default ui.view('AccountRowDetails', ['account', 'usage', 'refreshToken'], ['onUpdated', 'onEdit'], [], (ctx) => {
  const props = ctx.inputs<{ account: Account; usage?: AccountUsageInfo | null; refreshToken: number }>()
  const { t } = useI18n()
  const app = useAppStore()
  const changes = ref<AccountLoginCredentials>({})
  const saving = ref(false)
  const loginRevision = ref(0)
  const summary = ref<AccountUsageSummary | null>(null)
  const failed = ref(false)
  const retry = ref(0)

  watch(
    [() => props.account.id, () => props.refreshToken, retry],
    async ([id], previous, onCleanup) => {
      if (id !== previous?.[0]) summary.value = null
      const request = new AbortController()
      onCleanup(() => request.abort())
      failed.value = false
      try {
        const result = await adminAPI.accounts.getStats(id, 30, request.signal)
        if (!request.signal.aborted) summary.value = result.summary
      } catch {
        if (!request.signal.aborted) failed.value = true
      }
    },
    { immediate: true },
  )

  async function saveLogin() {
    if (saving.value || props.account.parent_account_id || !Object.keys(changes.value).length) return
    const secret = changes.value.login_totp_secret?.trim()
    if (secret) {
      try {
        parseAccountTotp(secret)
      } catch {
        app.showError(t('admin.accounts.loginInfo.invalidSecret'))
        return
      }
    }
    saving.value = true
    try {
      const updated = await adminAPI.accounts.update(props.account.id, { credentials: { ...changes.value } })
      changes.value = {}
      loginRevision.value++
      ctx.emit('updated', updated)
      app.showSuccess(t('admin.accounts.accountUpdated'))
    } catch {
      app.showError(t('admin.accounts.failedToUpdate'))
    } finally {
      saving.value = false
    }
  }

  function renderUsage(stats: AccountUsageSummary) {
    const periods: [string, WindowStats | undefined][] = [
      [t('admin.accounts.stats.fiveHours'), props.usage?.five_hour?.window_stats ?? stats.five_hour],
      [t('admin.accounts.stats.sevenDays'), props.usage?.seven_day?.window_stats ?? stats.seven_day],
      [t('admin.accounts.stats.todayPeriod'), stats.today ?? { requests: 0, tokens: 0, user_cost: 0, cost: 0 }],
      [t('admin.accounts.stats.monthPeriod'), {
        requests: stats.total_requests, tokens: stats.total_tokens,
        user_cost: stats.total_user_cost, cost: stats.total_cost,
      }],
    ]

    return (
      <div className="account-periods" role="group" aria-label={t('admin.accounts.usageStatistics')}>
        {periods.map(([label, value], index) => (
          <section className="account-period" key={label} aria-label={label}>
            <h4 className="account-period__title">
              <Icon name={index < 2 ? 'clock' : 'calendar'} size="xs" />
              {label}
            </h4>
            <dl className="account-period__numbers tabular-nums">
              <div className="account-period__tokens">
                <dt>{t('admin.accounts.stats.tokens')}</dt>
                <dd data-long={(value?.tokens ?? 0) >= 1_000_000_000 || undefined}>
                  {value?.tokens?.toLocaleString() ?? '—'}
                </dd>
              </div>
              <div>
                <dt>{t('admin.accounts.stats.requests')}</dt>
                <dd>{value?.requests?.toLocaleString() ?? '—'}</dd>
              </div>
              <div>
                <dt>{t('admin.accounts.stats.points')}</dt>
                <dd className={value?.user_cost ? 'text-success' : undefined}>
                  {value?.user_cost == null ? '—' : formatPointAmount(value.user_cost)}
                </dd>
              </div>
              <div>
                <dt>{t('admin.accounts.stats.upstreamCost')}</dt>
                <dd>{value?.cost == null ? '—' : upstreamAmount.format(value.cost)}</dd>
              </div>
            </dl>
          </section>
        ))}
      </div>
    )
  }

  return () => (
    <section id={`account-details-${props.account.id}`} aria-label={props.account.name}
      className="account-list__details account-breakdown text-xs text-foreground">
      <div className="account-breakdown__content">
        <div className="account-breakdown__access">
          <div className="flex items-center justify-between gap-2">
            <h4 className="flex items-center gap-2 font-semibold text-sm">
              <Icon name="key" size="sm" className="text-primary" />
              {t(props.account.type === 'apikey' ? 'admin.accounts.loginInfo.connection' : 'admin.accounts.loginInfo.title')}
            </h4>
            {props.account.type === 'apikey' && (
              <LiquidButton type="button" variant="outline" size="sm" onClick={() => ctx.emit('edit', props.account)}>
                <Icon name="edit" size="xs" />{t('common.edit')}
              </LiquidButton>
            )}
          </div>
          {props.account.type === 'apikey' ? (
            <AccountApiFields baseUrl={String(props.account.credentials?.base_url || '')}
              hasKey={props.account.credentials_status?.has_api_key ?? Boolean(props.account.credentials?.api_key)} />
          ) : props.account.parent_account_id ? (
            <div className="break-all">
              {t('admin.accounts.loginInfo.inherited')} {props.account.parent_email}
            </div>
          ) : (
            <div className="grid min-w-0 content-start gap-3">
              <AccountLoginFields key={loginRevision.value} account={props.account} compact
                readonly={saving.value} modelValue={changes.value}
                onUpdateModelValue={(value: AccountLoginCredentials) => { changes.value = value }} />
              {Object.keys(changes.value).length > 0 && (
                <div className="flex justify-end gap-2">
                  <LiquidButton type="button" size="sm" variant="outline" disabled={saving.value}
                    onClick={() => { changes.value = {} }}>
                    {t('common.cancel')}
                  </LiquidButton>
                  <LiquidButton type="button" size="sm" disabled={saving.value} onClick={saveLogin}>
                    {t('common.save')}
                  </LiquidButton>
                </div>
              )}
            </div>
          )}
        </div>
        <div className="account-breakdown__usage">
          {failed.value ? (
            <div role="alert" className="flex items-center gap-2">
              {t('admin.accounts.usageError')}
              <LiquidButton type="button" size="sm" variant="outline" onClick={() => { retry.value++ }}>
                {t('common.retry')}
              </LiquidButton>
            </div>
          ) : summary.value ? (
            renderUsage(summary.value)
          ) : <LoadingState variant="inline" size="sm" />}
        </div>
      </div>
    </section>
  )
})
