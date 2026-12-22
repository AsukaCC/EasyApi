import { adminAPI } from '@/api/admin'
import type { AccountLoginCredentials } from '@/api/admin/accountLogin'
import AccountLoginFields from '@/components/account/AccountLoginFields'
import { LiquidButton, LiquidInput } from '@/components/liquid'
import { formatPointAmount } from '@/utils/format'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import type { Account, AccountUsageInfo, AccountUsageSummary, WindowStats } from '@/types'
import { ref, watch } from '@/ui/state'
import * as ui from '@/ui/view'
import { parseAccountTotp } from '@/utils/accountTotp'

export const AccountApiFields = ui.view('AccountApiFields', ['baseUrl', 'hasKey'], [], [], ctx => {
  const { t } = useI18n()
  const props = ctx.inputs<{ baseUrl?: string; hasKey: boolean }>()
  return () => {
    const baseUrl = props.baseUrl || 'https://api.openai.com'
    return (
      <div className="grid min-w-0 content-start gap-2">
        <label className="grid grid-cols-[5rem_minmax(0,1fr)] items-center gap-2 text-muted-foreground">
          {t('admin.accounts.loginInfo.upstreamUrl')}
          <LiquidInput className="h-8 min-w-0 text-xs" readOnly value={baseUrl} title={baseUrl} />
        </label>
        <label className="grid grid-cols-[5rem_minmax(0,1fr)] items-center gap-2 text-muted-foreground">
          {t('admin.accounts.loginInfo.apiPassword')}
          <LiquidInput className="h-8 min-w-0 text-xs" readOnly value={props.hasKey ? '••••••••••••' : '—'} />
        </label>
      </div>
    )
  }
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
    async ([id], _, onCleanup) => {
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

  function renderApiFields(account: Account) {
    return (
      <div className="grid min-w-0 content-start gap-2">
        <AccountApiFields baseUrl={String(account.credentials?.base_url || '')}
          hasKey={account.credentials_status?.has_api_key ?? Boolean(account.credentials?.api_key)} />
        <LiquidButton type="button" variant="outline" size="sm" className="justify-self-end"
          onClick={() => ctx.emit('edit', account)}>{t('common.edit')}</LiquidButton>
      </div>
    )
  }

  function renderUsage(stats: AccountUsageSummary) {
    const periods: [string, WindowStats | undefined][] = [
      ['5h', props.usage?.five_hour?.window_stats ?? stats.five_hour],
      ['7d', props.usage?.seven_day?.window_stats ?? stats.seven_day],
      [t('admin.accounts.stats.todayPeriod'), stats.today ?? { requests: 0, tokens: 0, user_cost: 0, cost: 0 }],
      [t('admin.accounts.stats.monthPeriod'), {
        requests: stats.total_requests, tokens: stats.total_tokens,
        user_cost: stats.total_user_cost, cost: stats.total_cost,
      }],
    ]
    return (
      <div className="min-w-0 overflow-x-auto">
        <dl className="grid min-w-max grid-cols-[auto_repeat(4,minmax(max-content,1fr))] items-center gap-x-4 gap-y-2 text-right tabular-nums">
          <dt className="text-left text-muted-foreground">{t('admin.accounts.stats.period')}</dt>
          {['tokens', 'requests', 'points', 'upstreamCost'].map(key => (
            <dd key={key} className="text-muted-foreground">{t('admin.accounts.stats.' + key)}</dd>
          ))}
          {periods.map(([label, value]) => (
            <ui.Fragment key={label}>
              <dt className="text-left font-medium">{label}</dt>
              <dd>{value?.tokens.toLocaleString() ?? '—'}</dd>
              <dd>{value?.requests.toLocaleString() ?? '—'}</dd>
              <dd>{value?.user_cost == null ? '—' : formatPointAmount(value.user_cost)}</dd>
              <dd>{value == null ? '—' : '$' + value.cost.toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 6 })}</dd>
            </ui.Fragment>
          ))}
        </dl>
      </div>
    )
  }

  return () => (
    <section id={`account-details-${props.account.id}`} aria-label={props.account.name}
      className="account-list__details rounded-md bg-card px-4 py-3 text-xs text-foreground">
      <div className="account-list__detail-columns">
        {props.account.type === 'apikey' ? renderApiFields(props.account) : props.account.parent_account_id ? (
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
        <div className="grid min-w-0 content-start gap-3 border-border md:border-l md:pl-5">
          {failed.value ? (
            <div role="alert" className="flex items-center gap-2">
              {t('admin.accounts.usageError')}
              <LiquidButton type="button" size="sm" variant="outline" onClick={() => { retry.value++ }}>
                {t('common.retry')}
              </LiquidButton>
            </div>
          ) : summary.value ? (
            renderUsage(summary.value)
          ) : <span role="status">{t('common.loading')}</span>}
        </div>
      </div>
    </section>
  )
})
