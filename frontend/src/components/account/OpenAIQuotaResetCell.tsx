import { LiquidButton } from '@/components/liquid'
import OpenAIReferralCell from './OpenAIReferralCell'
import { formatDateWithOptions } from '@/utils/datetime'
import { ref, computed, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { Account } from '@/types'
import {
  refreshOpenAIQuota,
  resetOpenAIQuota,
  type OpenAIQuotaUsage,
  type OpenAIQuotaResetResult,
} from '@/api/admin/accounts'
import ConfirmDialog from '@/components/common/ConfirmDialog'

import * as ui from '@/ui/view'

export default ui.view('OpenAIQuotaResetCell', ['account'], ['onAccountUpdated'], [], (ctx) => {
  const props = ctx.inputs<{
    account: Account
  }>()

  const emit = ctx.events<{
    'account-updated': [account: Account]
  }>()

  const { t } = useI18n()

  const handleCreditsUpdated = (
    snapshot: NonNullable<NonNullable<Account['extra']>['codex_credits_snapshot']>,
  ) => {
    emit('account-updated', {
      ...props.account,
      extra: { ...props.account.extra, codex_credits_snapshot: snapshot },
    })
  }

  // Visible only for OpenAI OAuth accounts.
  const visible = computed(() => props.account.platform === 'openai' && props.account.type === 'oauth')

  const loading = ref(false)
  const resetting = ref(false)
  const error = ref<string | null>(null)
  const data = ref<OpenAIQuotaUsage | null>(null)
  const cachedData = ref<OpenAIQuotaUsage | null>(null)
  const resetMessage = ref<string | null>(null)
  const resetWarning = ref<string | null>(null)
  const showResetConfirm = ref(false)
  const showResetCreditDetails = ref(false)

  // Rehydrate the card from the persisted snapshot. Credits that already expired
  // are dropped and the count is clamped to what remains: the snapshot has no
  // freshness signal, so an unfiltered read would offer to consume credits that no
  // longer exist. A snapshot claiming credits with no usable expiration left is
  // treated as absent, which keeps the reset button gated on a live query.
  const readCachedResetCredits = (account: Account): OpenAIQuotaUsage | null => {
    const cached = account.extra?.codex_reset_credit_snapshot
    if (!cached || typeof cached !== 'object' || Array.isArray(cached)) return null

    const { available_count: count, credits: rawCredits } = cached as {
      available_count?: unknown
      credits?: unknown
    }
    if (typeof count !== 'number' || !Number.isFinite(count)) return null

    const now = Date.now()
    const credits: { expires_at?: string }[] = []
    if (Array.isArray(rawCredits)) {
      for (const credit of rawCredits) {
        if (!credit || typeof credit !== 'object') continue
        const expiresAt = (credit as { expires_at?: unknown }).expires_at
        if (typeof expiresAt !== 'string' || expiresAt.trim() === '') continue
        const expiryTime = new Date(expiresAt).getTime()
        // Unparsable timestamps are kept: they are already rendered verbatim and
        // dropping them would silently understate the available count.
        if (!Number.isNaN(expiryTime) && expiryTime <= now) continue
        credits.push({ expires_at: expiresAt })
      }
    }
    const availableCount = Math.min(Math.max(count, 0), credits.length)
    // A snapshot that claimed credits but has none left is no longer informative;
    // report "unknown" so the operator re-queries instead of trusting it.
    if (count > 0 && availableCount <= 0) return null
    return {
      fetched_at: 0,
      rate_limit_reset_credits: {
        available_count: availableCount,
        credits,
      },
    }
  }

  cachedData.value = readCachedResetCredits(props.account)
  data.value = cachedData.value

  // 影子账号的额度查询会 resolve 到母账号,但影子本身不支持重置(后端返回 409);
  // 重置必须在母账号上进行。前端据此禁用影子的重置入口(外审 F6)。
  const isShadow = computed(() => props.account.parent_account_id != null)

  const availableResetCount = computed(() => data.value?.rate_limit_reset_credits?.available_count ?? 0)
  // Prefer the live payload and fall back to the persisted snapshot only when the
  // live state is unknown, so the count and the expirations never come from two
  // different generations of the same data.
  const resetCreditExpirations = computed(() =>
    ((data.value ?? cachedData.value)?.rate_limit_reset_credits?.credits ?? [])
      .map((credit) => credit.expires_at?.trim() ?? '')
      .filter((expiresAt) => expiresAt.length > 0)
      .sort(compareResetCreditExpiry),
  )
  const primaryResetCreditExpiry = computed(() => resetCreditExpirations.value[0] ?? '')
  const hiddenResetCreditCount = computed(() => Math.max(resetCreditExpirations.value.length - 1, 0))
  const canReset = computed(() => availableResetCount.value > 0 && !isShadow.value)

  const resetCreditDetailsTitle = computed(() =>
    resetCreditExpirations.value.map((expiresAt) => formatResetCreditExpiry(expiresAt, 'full')).join('\n'),
  )

  const resetCreditDetailsToggleLabel = computed(() => {
    if (showResetCreditDetails.value) {
      return t('admin.accounts.openaiQuotaReset.collapseExpirations')
    }
    return t('admin.accounts.openaiQuotaReset.expandExpirations', { count: hiddenResetCreditCount.value })
  })

  const resetButtonTitle = computed(() => {
    if (isShadow.value) return t('admin.accounts.openaiQuotaReset.resetTooltipShadow')
    if (!data.value) return t('admin.accounts.openaiQuotaReset.resetTooltipNeedQuery')
    if (!canReset.value) return t('admin.accounts.openaiQuotaReset.resetTooltipNoCredits')
    return t('admin.accounts.openaiQuotaReset.resetTooltipReady')
  })

  // "次数" button doubles as the upstream-query trigger and the count display.
  // Tooltip differs between "click to load" (no data yet) and "click to refresh".
  const countButtonTitle = computed(() => {
    if (!data.value) return t('admin.accounts.openaiQuotaReset.countTooltipLoad')
    return t('admin.accounts.openaiQuotaReset.countTooltipRefresh')
  })

  const truncatedError = computed(() => {
    if (!error.value) return ''
    return error.value.length > 80 ? `${error.value.slice(0, 80)}…` : error.value
  })

  const getResetCreditExpiryTime = (value: string): number => {
    const time = new Date(value).getTime()
    return Number.isNaN(time) ? Number.POSITIVE_INFINITY : time
  }

  const compareResetCreditExpiry = (a: string, b: string): number => {
    const diff = getResetCreditExpiryTime(a) - getResetCreditExpiryTime(b)
    if (diff !== 0) return diff
    return a.localeCompare(b)
  }

  const formatResetCreditExpiry = (value: string, style: 'short' | 'full'): string => {
    const date = new Date(value)
    if (Number.isNaN(date.getTime())) return value

    const options: Intl.DateTimeFormatOptions = {
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
    }
    if (style === 'full') {
      options.year = 'numeric'
    }

    return formatDateWithOptions(date, options, undefined)
  }

  const extractErrorMessage = (e: unknown): string => {
    // The project's axios response interceptor (api/client.ts) flattens server
    // errors into { status, code, message, reason, ... } and re-rejects them, so
    // the message lives at the top level rather than under .response.data. Fall
    // back to the raw axios shape for the cancellation/network branches that
    // bypass the flattening, and finally to the generic i18n string.
    const err = e as {
      message?: string
      reason?: string
      response?: { data?: { message?: string; error?: string } }
    }
    return (
      err?.message ||
      err?.reason ||
      err?.response?.data?.message ||
      err?.response?.data?.error ||
      t('common.error')
    )
  }

  const toggleResetCreditDetails = () => {
    if (hiddenResetCreditCount.value <= 0) return
    showResetCreditDetails.value = !showResetCreditDetails.value
  }

  const handleQuery = async () => {
    if (loading.value) return
    loading.value = true
    error.value = null
    resetMessage.value = null
    resetWarning.value = null
    showResetCreditDetails.value = false
    try {
      const result = await refreshOpenAIQuota(props.account.id)
      // The upstream read succeeded even when the snapshot write was rejected, so
      // the live count is always adopted. Only the persisted view is left alone,
      // which keeps the displayed expirations consistent with what is stored.
      data.value = result
      if (result.cache_persisted) {
        cachedData.value = result
      } else {
        resetWarning.value = t('admin.accounts.openaiQuotaReset.refreshCachePersistFailed')
      }
      if (result.credits !== undefined) {
        handleCreditsUpdated({ credits: result.credits, fetched_at: result.fetched_at })
        if (result.credits_cache_persisted === false)
          resetWarning.value = t('upstreamUpdate.creditsCacheFailed')
      }
    } catch (e) {
      error.value = extractErrorMessage(e)
    } finally {
      loading.value = false
    }
  }

  const openResetConfirm = () => {
    if (resetting.value || loading.value) return
    if (!canReset.value) {
      error.value = t('admin.accounts.openaiQuotaReset.noCreditsAvailable')
      return
    }
    showResetConfirm.value = true
  }

  const confirmReset = async () => {
    showResetConfirm.value = false
    if (resetting.value) return
    if (!canReset.value) {
      error.value = t('admin.accounts.openaiQuotaReset.noCreditsAvailable')
      return
    }
    resetting.value = true
    error.value = null
    resetMessage.value = null
    resetWarning.value = null
    try {
      const result: OpenAIQuotaResetResult = await resetOpenAIQuota(props.account.id)
      showResetCreditDetails.value = false
      if (result.cache_refreshed && result.quota) {
        data.value = result.quota
        cachedData.value = result.quota
      } else {
        // A credit was consumed but the post-reset count could not be read back.
        // Whatever we still hold is one generation stale, so report the count as
        // unknown instead of letting a second consumption start from stale data.
        data.value = null
      }
      if (result.account) emit('account-updated', result.account)

      if (result.warning_code === 'reset_credit_cache_refresh_failed') {
        resetWarning.value = t('admin.accounts.openaiQuotaReset.resetCacheRefreshFailed')
      } else if (result.warning_code === 'account_state_recovery_failed') {
        resetWarning.value = t('admin.accounts.openaiQuotaReset.resetAccountRecoveryFailed')
      } else if (result.warning_code === 'account_state_refresh_failed') {
        resetWarning.value = t('admin.accounts.openaiQuotaReset.resetAccountRefreshFailed')
      } else {
        resetMessage.value = t('admin.accounts.openaiQuotaReset.resetSuccess', {
          windows: result.windows_reset,
        })
      }
    } catch (e) {
      error.value = extractErrorMessage(e)
    } finally {
      resetting.value = false
    }
  }

  watch(
    () => props.account.id,
    () => {
      // Account row may be reused across paginated lists; reset local state.
      cachedData.value = readCachedResetCredits(props.account)
      data.value = cachedData.value
      error.value = null
      resetMessage.value = null
      resetWarning.value = null
      loading.value = false
      resetting.value = false
      showResetConfirm.value = false
      showResetCreditDetails.value = false
    },
  )

  watch(resetCreditExpirations, () => {
    if (hiddenResetCreditCount.value <= 0) {
      showResetCreditDetails.value = false
    }
  })

  const $ = ui.bindings({
    handleCreditsUpdated,
    loading,
    resetting,
    countButtonTitle,
    handleQuery,
    t,
    availableResetCount,
    data,
    canReset,
    resetButtonTitle,
    openResetConfirm,
    formatResetCreditExpiry,
    primaryResetCreditExpiry,
    showResetCreditDetails,
    resetCreditDetailsToggleLabel,
    resetCreditDetailsTitle,
    toggleResetCreditDetails,
    hiddenResetCreditCount,
    resetCreditExpirations,
    error,
    truncatedError,
    resetWarning,
    resetMessage,
    showResetConfirm,
    confirmReset,
    visible,
  })
  return () =>
    $.visible ? (
      <div className="components-account-open-aiquota-reset-cell__panel">
        {
          <OpenAIReferralCell
            {...ui.props({ account: ctx.props.account, onCreditsUpdated: $.handleCreditsUpdated })}
          />
        }
        {
          <div className="components-account-open-aiquota-reset-cell__panel-2">
            {ctx.slot('pre-actions', {})}
            {
              <LiquidButton
                {...ui.props({
                  variant: 'ghost',
                  type: 'button',
                  className: 'components-account-open-aiquota-reset-cell__action',
                  disabled: $.loading || $.resetting,
                  title: $.countButtonTitle,
                  onClick: () => {
                    $.handleQuery()
                  },
                })}
              >
                {
                  <svg
                    {...ui.dom({
                      className: [
                        'components-account-open-aiquota-reset-cell__icon',
                        {
                          'components-account-open-aiquota-reset-cell__icon-2': $.loading,
                        },
                      ],
                      fill: 'none',
                      stroke: 'currentColor',
                      viewBox: '0 0 24 24',
                    })}
                  >
                    {
                      <path
                        {...ui.dom({
                          strokeLinecap: 'round',
                          strokeLinejoin: 'round',
                          strokeWidth: '2',
                          d: 'M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15',
                        })}
                      />
                    }
                  </svg>
                }{' '}
                {ui.text($.t('admin.accounts.openaiQuotaReset.count'))}
                {$.data ? <span>{ui.text($.availableResetCount)}</span> : null}
              </LiquidButton>
            }
            {
              <LiquidButton
                {...ui.props({
                  variant: 'ghost',
                  type: 'button',
                  className: 'components-account-open-aiquota-reset-cell__action-2',
                  disabled: $.resetting || $.loading || !$.canReset,
                  title: $.resetButtonTitle,
                  onClick: $.openResetConfirm,
                })}
              >
                {
                  <svg
                    {...ui.dom({
                      className: [
                        'components-account-open-aiquota-reset-cell__icon',
                        {
                          'components-account-open-aiquota-reset-cell__icon-2': $.resetting,
                        },
                      ],
                      fill: 'none',
                      stroke: 'currentColor',
                      viewBox: '0 0 24 24',
                    })}
                  >
                    {
                      <path
                        {...ui.dom({
                          strokeLinecap: 'round',
                          strokeLinejoin: 'round',
                          strokeWidth: '2',
                          d: 'M20 12a8 8 0 11-2.343-5.657L20 8m0 0V4m0 4h-4',
                        })}
                      />
                    }
                  </svg>
                }{' '}
                {ui.text($.t('admin.accounts.openaiQuotaReset.reset'))}
              </LiquidButton>
            }
          </div>
        }
        {$.primaryResetCreditExpiry ? (
          <div className="components-account-open-aiquota-reset-cell__panel">
            {
              <div className="components-account-open-aiquota-reset-cell__panel-3">
                {
                  <span
                    {...ui.dom({
                      className: 'components-account-open-aiquota-reset-cell__text',
                      title: $.t('admin.accounts.openaiQuotaReset.expiresAtFull', {
                        time: $.formatResetCreditExpiry($.primaryResetCreditExpiry, 'full'),
                      }),
                    })}
                  >
                    {ui.text(
                      $.t('admin.accounts.openaiQuotaReset.expiresAt', {
                        time: $.formatResetCreditExpiry($.primaryResetCreditExpiry, 'short'),
                      }),
                    )}
                  </span>
                }
                {$.hiddenResetCreditCount > 0 ? (
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      type: 'button',
                      'data-testid': 'reset-credit-expiry-toggle',
                      className: 'components-account-open-aiquota-reset-cell__action-3',
                      'aria-expanded': $.showResetCreditDetails,
                      'aria-label': $.resetCreditDetailsToggleLabel,
                      title: $.resetCreditDetailsTitle,
                      onClick: $.toggleResetCreditDetails,
                    })}
                  >
                    {' +'}
                    {ui.text($.hiddenResetCreditCount)}
                  </LiquidButton>
                ) : null}
              </div>
            }
            {$.showResetCreditDetails && $.resetCreditExpirations.length > 1 ? (
              <div
                data-testid="reset-credit-expiry-details"
                className="components-account-open-aiquota-reset-cell__panel-4"
              >
                {
                  <span className="components-account-open-aiquota-reset-cell__text-2">
                    {ui.text($.t('admin.accounts.openaiQuotaReset.expirationDetails'))}
                  </span>
                }
                {ui.list($.resetCreditExpirations, (expiresAt, index) => (
                  <span
                    key={`${expiresAt}-${index}`}
                    {...ui.dom({
                      className: 'components-account-open-aiquota-reset-cell__text-3',
                      title: $.t('admin.accounts.openaiQuotaReset.expiresAtFull', {
                        time: $.formatResetCreditExpiry(expiresAt, 'full'),
                      }),
                    })}
                  >
                    {<span className="components-account-open-aiquota-reset-cell__text-4" />}
                    {
                      <span className="components-account-open-aiquota-reset-cell__text-5">
                        {ui.text($.formatResetCreditExpiry(expiresAt, 'short'))}
                      </span>
                    }
                  </span>
                ))}
              </div>
            ) : null}
          </div>
        ) : null}
        {$.error ? (
          <div
            {...ui.dom({ className: 'components-account-open-aiquota-reset-cell__panel-5', title: $.error })}
          >
            {ui.text($.truncatedError)}
          </div>
        ) : $.resetWarning ? (
          <div className="components-account-open-aiquota-reset-cell__panel-6">{ui.text($.resetWarning)}</div>
        ) : $.resetMessage ? (
          <div className="components-account-open-aiquota-reset-cell__panel-7">{ui.text($.resetMessage)}</div>
        ) : null}
        {
          <ConfirmDialog
            {...ui.props({
              show: $.showResetConfirm,
              title: $.t('admin.accounts.openaiQuotaReset.confirmTitle'),
              message: $.t('admin.accounts.openaiQuotaReset.confirmMessage', {
                count: $.availableResetCount,
              }),
              confirmText: $.t('admin.accounts.openaiQuotaReset.reset'),
              cancelText: $.t('common.cancel'),
              danger: true,
              onConfirm: $.confirmReset,
              onCancel: () => {
                $.showResetConfirm = false
              },
            })}
          />
        }
      </div>
    ) : null
})
