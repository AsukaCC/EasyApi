import { useListColumns } from '@/composables/useListColumns'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import TablePageLayout from '@/components/layout/TablePageLayout'
import { getPageSizePreferences } from '@/composables/usePersistedPageSize'
import { LiquidBadge, LiquidButton, LiquidCard, LiquidInput, LiquidLabel } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, onMounted, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Icon from '@/components/icons/Icon'
import userAPI from '@/api/user'
import type { UserAffiliateDetail } from '@/types'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import { useClipboard } from '@/composables/useClipboard'
import { formatDateTime, formatPoints } from '@/utils/format'
import { extractApiErrorCode, extractApiErrorMessage } from '@/utils/apiError'

import './AffiliateView.css'
import * as ui from '@/ui/view'

export default ui.view('AffiliateView', [], [], [], () => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const authStore = useAuthStore()
  const { copyToClipboard } = useClipboard()

  const loading = ref(true)
  const regenerating = ref(false)
  const binding = ref(false)
  const inviteCode = ref('')
  const showBindConfirm = ref(false)
  const showRegenerateConfirm = ref(false)
  const detail = ref<UserAffiliateDetail | null>(null)

  const preferences = getPageSizePreferences(100)
  const paging = ref(false)
  const page = computed(() => detail.value?.invitees_pagination?.page ?? 1)
  const pageSize = computed(() => detail.value?.invitees_pagination?.page_size ?? preferences.pageSize)
  let requestId = 0

  const busy = computed(() => regenerating.value || binding.value)
  const canSubmitInviteCode = computed(() => {
    const length = inviteCode.value.trim().length
    return length >= 4 && length <= 32
  })

  const inviteLink = computed(() => {
    if (!detail.value) return ''
    if (typeof window === 'undefined') return `/register?aff=${encodeURIComponent(detail.value.aff_code)}`
    return `${window.location.origin}/register?aff=${encodeURIComponent(detail.value.aff_code)}`
  })

  function formatCount(value: number): string {
    return value.toLocaleString()
  }

  function openBindConfirm(): void {
    if (!detail.value?.can_bind_inviter || !canSubmitInviteCode.value || busy.value) return
    showBindConfirm.value = true
  }

  async function bindInviteCode(): Promise<void> {
    if (!detail.value?.can_bind_inviter || !canSubmitInviteCode.value || busy.value) return
    showBindConfirm.value = false
    binding.value = true
    try {
      const response = await userAPI.bindAffiliateCode(inviteCode.value.trim())
      // Binding changes our inviter, not the page of people we invited.
      detail.value = {
        ...response.detail,
        invitees: detail.value.invitees,
        invitees_pagination: detail.value.invitees_pagination,
      }
      inviteCode.value = ''
      const reward = response.binding.invitee_reward
      appStore.showSuccess(
        reward.applied
          ? t('affiliate.binding.successWithReward', {
              points: formatPoints(reward.points),
            })
          : t('affiliate.binding.success'),
      )
      await authStore.refreshUser().catch(() => undefined)
    } catch (error) {
      appStore.showError(
        extractApiErrorMessage(error, t('affiliate.binding.failed'), {
          AFFILIATE_CODE_INVALID: t('affiliate.binding.errors.invalid'),
          AFFILIATE_ALREADY_BOUND: t('affiliate.binding.errors.alreadyBound'),
          AFFILIATE_INVITE_CYCLE: t('affiliate.binding.errors.cycle'),
          AFFILIATE_INVITER_UNAVAILABLE: t('affiliate.binding.errors.unavailable'),
          FEATURE_DISABLED: t('affiliate.binding.errors.disabled'),
        }),
      )
      if (extractApiErrorCode(error) === 'AFFILIATE_ALREADY_BOUND') {
        await loadAffiliateDetail(page.value, pageSize.value, true)
      }
    } finally {
      binding.value = false
    }
  }

  async function loadAffiliateDetail(nextPage = page.value, size = pageSize.value, silent = false): Promise<void> {
    const previous = detail.value
    const id = ++requestId
    if (!previous) loading.value = true
    paging.value = !silent
    try {
      const latest = await userAPI.getAffiliateDetail({ page: nextPage, page_size: size })
      if (id !== requestId) return
      // A rotation or binding can finish while the page request is in flight.
      if (detail.value && detail.value !== previous) {
        detail.value = { ...detail.value, invitees: latest.invitees, invitees_pagination: latest.invitees_pagination }
      } else {
        detail.value = latest
      }
      if (!previous && latest.aff_history_quota > 0) {
        void authStore.refreshUser().catch(() => undefined)
      }
    } catch (error) {
      if (id === requestId) appStore.showError(extractApiErrorMessage(error, t('affiliate.loadFailed')))
    } finally {
      if (id === requestId) {
        loading.value = false
        paging.value = false
      }
    }
  }

  // The session already refreshes the wallet every minute. Reuse that signal
  // while the page is open instead of adding another polling timer.
  watch(() => authStore.user?.bonus_balance, (balance, previous) => {
    const data = detail.value
    if (balance == null || previous == null || !data || busy.value || loading.value || paging.value) return
    if (data.aff_frozen_quota > 0 || data.aff_quota > 0) void loadAffiliateDetail(page.value, pageSize.value, true)
  })

  async function copyCode(): Promise<void> {
    if (!detail.value?.aff_code) return
    await copyToClipboard(detail.value.aff_code, t('affiliate.codeCopied'))
  }

  async function copyInviteLink(): Promise<void> {
    if (!inviteLink.value) return
    await copyToClipboard(inviteLink.value, t('affiliate.linkCopied'))
  }

  async function regenerateCode(): Promise<void> {
    if (!detail.value || busy.value || detail.value.code_regeneration_remaining <= 0) return
    showRegenerateConfirm.value = false
    regenerating.value = true
    try {
      const result = await userAPI.regenerateAffiliateCode()
      detail.value = {
        ...detail.value,
        aff_code: result.aff_code,
        code_regeneration_limit: result.limit,
        code_regeneration_used: result.used,
        code_regeneration_remaining: result.remaining,
        code_regeneration_reset_at: result.reset_at,
      }
      appStore.showSuccess(t('affiliate.regenerate.success'))
    } catch (error) {
      appStore.showError(extractApiErrorMessage(error, t('affiliate.regenerate.failed')))
      await loadAffiliateDetail(page.value, pageSize.value, true)
    } finally {
      regenerating.value = false
    }
  }

  onMounted(async () => {
    await loadAffiliateDetail()
  })

  const showRebates = computed(() => {
    const data = detail.value
    return data && (data.effective_rebate_rate_percent > 0 || data.aff_quota > 0 || data.aff_frozen_quota > 0 || data.aff_history_quota > 0)
  })
  const columnSettings = useListColumns('my-invitees', () => [
    { key: 'email', label: t('affiliate.invitees.columns.email') },
    { key: 'username', label: t('affiliate.invitees.columns.username') },
    ...(showRebates.value ? [{ key: 'total_rebate', label: t('affiliate.invitees.columns.rebate') }] : []),
    { key: 'created_at', label: t('affiliate.invitees.columns.joinedAt') },
  ])

  return () => {
    const data = detail.value
    const rate = data?.effective_rebate_rate_percent ?? 0
    const total = data?.invitees_pagination?.total ?? data?.aff_count ?? 0
    return (
      <AppLayout>
        <div className="invite-page flex min-w-0 flex-1 flex-col gap-3">
          {loading.value ? (
            <LoadingState variant="page" />
          ) : !data ? (
            <LiquidCard glass={false} className="items-center gap-3 p-6 text-sm">
              {t('affiliate.loadFailed')}
              <LiquidButton variant="outline" onClick={() => void loadAffiliateDetail()}>{t('common.retry')}</LiquidButton>
            </LiquidCard>
          ) : (
            <>
              <LiquidCard glass={false} className="page-panel grid shrink-0 gap-4 p-4 lg:grid-cols-[minmax(18rem,2fr)_minmax(0,3fr)] lg:items-center lg:gap-6">
                <div className="min-w-0 space-y-2">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <h2 className="flex items-center gap-2 text-sm font-semibold">
                      <Icon name="users" size="md" className="text-primary" />{t('affiliate.yourCode')}
                    </h2>
                    <LiquidButton variant="ghost" size="sm" aria-label={t('affiliate.regenerate.button')}
                      title={t('affiliate.regenerate.button')} disabled={busy.value || data.code_regeneration_remaining <= 0}
                      onClick={() => { showRegenerateConfirm.value = true }}>
                      <Icon name="refresh" size="sm" /><span className="hidden min-[360px]:inline">{t('affiliate.regenerate.button')}</span>
                    </LiquidButton>
                  </div>
                  <div className="flex flex-wrap items-center justify-between gap-3">
                    <code className="min-w-0 select-all break-all text-xl font-semibold text-primary">{data.aff_code}</code>
                    <LiquidButton size="sm" variant="outline" aria-label={t('affiliate.copyCode')} title={t('affiliate.copyCode')}
                      disabled={regenerating.value} onClick={copyCode}>
                      <Icon name="copy" size="sm" /><span className="hidden min-[360px]:inline">{t('affiliate.copyCode')}</span>
                    </LiquidButton>
                  </div>
                  <p className="text-xs tabular-nums text-muted-foreground">
                    {t('affiliate.regenerate.remaining', {
                      remaining: data.code_regeneration_remaining, limit: data.code_regeneration_limit,
                      resetAt: formatDateTime(data.code_regeneration_reset_at),
                    })}
                  </p>
                </div>
                <div className="min-w-0 space-y-2 border-t border-border pt-3 lg:border-l lg:border-t-0 lg:pt-0 lg:pl-6">
                  <LiquidLabel htmlFor="invite-link">{t('affiliate.inviteLink')}</LiquidLabel>
                  <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
                    <output id="invite-link" title={inviteLink.value} className="min-w-0 flex-1 select-all break-all sm:truncate rounded-lg bg-muted px-3 py-2 font-mono text-xs leading-5">
                      {inviteLink.value}
                    </output>
                    <LiquidButton className="shrink-0" disabled={regenerating.value} onClick={copyInviteLink}>
                      <Icon name="copy" size="sm" />{t('affiliate.copyLink')}
                    </LiquidButton>
                  </div>
                </div>
              </LiquidCard>

              <LiquidCard glass={false} className="page-panel shrink-0 gap-3 p-4">
                {data.can_bind_inviter ? (
                  <form className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between"
                    onSubmit={event => { event.preventDefault(); openBindConfirm() }}>
                    <div className="space-y-1">
                      <LiquidLabel htmlFor="inviter-code">{t('affiliate.binding.title')}</LiquidLabel>
                      {data.invitee_binding_reward_points > 0 && (
                        <p className="text-xs text-muted-foreground">
                          {t('affiliate.binding.reward', { points: formatPoints(data.invitee_binding_reward_points) })}
                        </p>
                      )}
                    </div>
                    <div className="flex min-w-0 flex-col gap-2 min-[430px]:flex-row">
                      <LiquidInput id="inviter-code" autoComplete="off" className="min-w-0 sm:w-60" maxLength={32}
                        value={inviteCode.value} placeholder={t('affiliate.binding.placeholder')} disabled={binding.value}
                        onChange={event => { inviteCode.value = event.currentTarget.value.toUpperCase() }} />
                      <LiquidButton type="submit" variant="outline" className="shrink-0"
                        disabled={busy.value || !canSubmitInviteCode.value}>
                        {t(binding.value ? 'affiliate.binding.binding' : 'affiliate.binding.action')}
                      </LiquidButton>
                    </div>
                  </form>
                ) : (
                  <p className="flex items-center gap-2 text-sm">
                    <Icon name="checkCircle" size="sm" className="text-primary" />{t('affiliate.binding.bound')}
                  </p>
                )}
              </LiquidCard>

              {showRebates.value && (
                <LiquidCard glass={false} className="page-panel shrink-0 gap-3 p-4">
                  <dl className="grid grid-cols-3 gap-2 sm:gap-4">
                    {[
                      ['rebateRate', rate.toLocaleString(undefined, { maximumFractionDigits: 8 }) + '%'],
                      ['frozenQuota', formatPoints(data.aff_frozen_quota)],
                      ['totalQuota', formatPoints(data.aff_history_quota)],
                    ].map(([key, value]) => (
                      <div className="min-w-0" key={key}>
                        <dt className="text-xs text-muted-foreground">{t('affiliate.stats.' + key)}</dt>
                        <dd className="mt-1 break-all text-sm sm:text-base font-semibold tabular-nums">{value}</dd>
                      </div>
                    ))}
                  </dl>
                  <div className="space-y-1 border-t border-border pt-3 text-xs leading-5 text-muted-foreground">
                    <p className="text-balance">{t('affiliate.autoCredit')}</p>
                    {data.aff_quota > 0 && (
                      <p className="tabular-nums">{t('affiliate.pendingCredit', { amount: formatPoints(data.aff_quota) })}</p>
                    )}
                  </div>
                </LiquidCard>
              )}

              <TablePageLayout slots={{
                filters: () => (
                  <h2 className="flex items-center gap-2 text-sm font-semibold">
                    {t('affiliate.invitees.title')}
                    <LiquidBadge size="sm" variant="secondary" className="tabular-nums">{formatCount(total)}</LiquidBadge>
                  </h2>
                ),
                actions: columnSettings.picker,
                table: () => (
                  <div className="invite-page__rows" key={page.value + '-' + pageSize.value}>
                    <DataTable
                      rowKey="user_id"
                      columns={columnSettings.columns.value}
                      data={data.invitees}
                      loading={paging.value}
                      slots={{
                        'cell-email': ({ value }: { value: string }) => (
                          <span className="block max-w-full truncate sm:max-w-56 font-medium" title={value}>{value || '—'}</span>
                        ),
                        'cell-username': ({ value }: { value: string }) => (
                          <span className="block max-w-full truncate sm:max-w-56" title={value}>{value || '—'}</span>
                        ),
                        'cell-total_rebate': ({ value }: { value: number }) => (
                          <span className="tabular-nums">{formatPoints(value)}</span>
                        ),
                        'cell-created_at': ({ value }: { value: string }) => (
                          <span className="whitespace-nowrap tabular-nums">{value ? formatDateTime(value) : '—'}</span>
                        ),
                        empty: () => <p className="py-6 text-center text-sm text-muted-foreground">{t('affiliate.invitees.empty')}</p>,
                      }}
                    />
                  </div>
                ),
                pagination: () => total > 0 && (
                  <Pagination page={page.value} pageSize={pageSize.value} total={total}
                    pageSizeOptions={preferences.pageSizes}
                    onUpdatePage={(next: number) => void loadAffiliateDetail(next)}
                    onUpdatePageSize={(size: number) => void loadAffiliateDetail(1, size)} />
                ),
              }} />
              <ConfirmDialog show={showBindConfirm.value} title={t('affiliate.binding.confirmTitle')}
                message={t('affiliate.binding.confirmMessage', { code: inviteCode.value.trim() })}
                confirmText={t('affiliate.binding.confirmButton')} onConfirm={bindInviteCode}
                onCancel={() => { showBindConfirm.value = false }} />
              <ConfirmDialog show={showRegenerateConfirm.value} danger title={t('affiliate.regenerate.confirmTitle')}
                message={t('affiliate.regenerate.confirmMessage', { remaining: data.code_regeneration_remaining })}
                confirmText={t('affiliate.regenerate.confirmButton')} onConfirm={regenerateCode}
                onCancel={() => { showRegenerateConfirm.value = false }} />
            </>
          )}
        </div>
      </AppLayout>
    )
  }
})
