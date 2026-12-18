import { LiquidButton } from '@/components/liquid'
import { ref, computed, onMounted, onBeforeUnmount, onUnmounted, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI } from '@/api/admin'
import type { Account, AccountUsageInfo, WindowStats } from '@/types'
import { buildOpenAIUsageRefreshKey } from '@/utils/accountUsageRefresh'
import { enqueueUsageRequest } from '@/utils/usageLoadQueue'
import { formatCompactNumber, formatPoints } from '@/utils/format'
import UsageProgressBar from './UsageProgressBar'
import OpenAIQuotaResetCell from './OpenAIQuotaResetCell'

import * as ui from '@/ui/view'

export default ui.view(
  'AccountUsageCell',
  [
    'account',
    'todayStats',
    'todayStatsLoading',
    'manualRefreshToken',
    'batchedUsage',
    'batchedUsageError',
    'batchedUsageLoading',
    'requestBatchedUsage',
  ],
  ['onAccountUpdated', 'onUsageLoaded'],
  [],
  (ctx) => {
    // Module-level cache shared across all AccountUsageCell instances
    const _usageCache = new Map<string, { data: AccountUsageInfo; ts: number }>()
    const USAGE_CACHE_TTL = 5 * 60 * 1000 // 5 minutes
    // How long a quota-reset response may suppress the row-patch usage refetch.
    const SUPPRESS_USAGE_REFRESH_WINDOW_MS = 5 * 1000

    const props = ctx.defaults<{
      account: Account
      todayStats?: WindowStats | null
      todayStatsLoading?: boolean
      manualRefreshToken?: number
      batchedUsage?: AccountUsageInfo | null
      batchedUsageError?: string | null
      batchedUsageLoading?: boolean
      requestBatchedUsage?: ((account: Account, options?: { force?: boolean }) => void) | null
    }>({
      todayStats: null,
      todayStatsLoading: false,
      manualRefreshToken: 0,
      batchedUsage: null,
      batchedUsageError: null,
      batchedUsageLoading: false,
      requestBatchedUsage: null,
    })

    const emit = ctx.events<{
      'account-updated': [account: Account]
      'usage-loaded': [usage: AccountUsageInfo]
    }>()

    const { t } = useI18n()
    const desktopViewportQuery = '(min-width: 768px)'

    const unmounted = ref(false)
    onBeforeUnmount(() => {
      unmounted.value = true
    })

    const loading = ref(false)
    const activeQueryLoading = ref(false)
    const error = ref<string | null>(null)
    const usageInfo = ref<AccountUsageInfo | null>(null)
    watch(usageInfo, (usage) => {
      if (usage) emit('usage-loaded', usage)
    })
    const suppressOpenAIUsageRefreshUntil = ref(0)
    const rootRef = ref<HTMLElement | null>(null)
    const isDesktopViewport = ref(
      typeof window === 'undefined' ? true : window.matchMedia(desktopViewportQuery).matches,
    )
    const hasEnteredViewport = ref(false)
    const pendingAutoLoad = ref(false)
    const pendingAutoLoadSource = ref<'passive' | 'active' | undefined>(undefined)

    let desktopViewportMediaQuery: MediaQueryList | null = null
    let desktopViewportListener: ((event: MediaQueryListEvent) => void) | null = null
    let visibilityObserver: IntersectionObserver | null = null

    const shouldFetchUsage = computed(() => {
      if (props.account.platform === 'openai') {
        return props.account.type === 'oauth'
      }
      return false
    })

    const isBatchManaged = computed(() => typeof props.requestBatchedUsage === 'function')

    const hasOpenAIUsageFallback = computed(() => {
      if (props.account.platform !== 'openai' || props.account.type !== 'oauth') return false
      return !!usageInfo.value?.five_hour || !!usageInfo.value?.seven_day
    })

    const openAISevenDayEstimatedTotalCost = computed(() => {
      const sevenDay = usageInfo.value?.seven_day
      const utilization = sevenDay?.utilization
      const currentCost = sevenDay?.window_stats?.cost
      if (
        typeof utilization !== 'number' ||
        typeof currentCost !== 'number' ||
        !Number.isFinite(utilization) ||
        !Number.isFinite(currentCost) ||
        utilization <= 0 ||
        currentCost <= 0
      ) {
        return null
      }

      const estimate = (currentCost * 100) / utilization
      return Number.isFinite(estimate) && estimate > 0 ? estimate : null
    })

    const openAIUsageRefreshKey = computed(() => buildOpenAIUsageRefreshKey(props.account))

    const shouldAutoLoadUsageOnMount = computed(() => {
      return shouldFetchUsage.value
    })

    const shouldLazyLoadOnMobile = computed(() => {
      return shouldFetchUsage.value && !isDesktopViewport.value
    })

    const requestParentBatchUsage = (options?: { force?: boolean }) => {
      if (!isBatchManaged.value || !shouldFetchUsage.value) return
      props.requestBatchedUsage?.(props.account, options)
    }

    const syncManagedUsageState = () => {
      if (!isBatchManaged.value) return
      usageInfo.value = props.batchedUsage ?? null
      error.value = props.batchedUsageError ?? null
      loading.value = props.batchedUsageLoading === true
    }

    const loadUsage = async (options?: { source?: 'passive' | 'active'; bypassCache?: boolean }) => {
      if (!shouldFetchUsage.value) return
      if (isBatchManaged.value) {
        requestParentBatchUsage({ force: options?.bypassCache === true })
        return
      }

      // Check cache
      if (!options?.bypassCache) {
        const cached = _usageCache.get(props.account.id)
        if (cached && Date.now() - cached.ts < USAGE_CACHE_TTL) {
          usageInfo.value = cached.data
          loading.value = false
          return
        }
      }

      loading.value = true
      error.value = null

      try {
        const fetchFn = () =>
          options?.source
            ? adminAPI.accounts.getUsage(props.account.id, options.source, options.bypassCache === true)
            : adminAPI.accounts.getUsage(props.account.id)
        const result = await enqueueUsageRequest(props.account, fetchFn)
        if (!unmounted.value) {
          usageInfo.value = result
          _usageCache.set(props.account.id, { data: result, ts: Date.now() })
        }
      } catch (e: any) {
        if (!unmounted.value) {
          error.value = t('common.error')
          console.error('Failed to load usage:', e)
        }
      } finally {
        if (!unmounted.value) loading.value = false
      }
    }

    const flushPendingAutoLoad = () => {
      if (!pendingAutoLoad.value) return
      const source = pendingAutoLoadSource.value
      pendingAutoLoad.value = false
      pendingAutoLoadSource.value = undefined
      loadUsage({ source }).catch((e) => {
        console.error('Failed to load deferred usage:', e)
      })
    }

    const requestAutoLoad = (source?: 'passive' | 'active') => {
      if (!shouldFetchUsage.value) return
      if (shouldLazyLoadOnMobile.value && !hasEnteredViewport.value) {
        pendingAutoLoad.value = true
        pendingAutoLoadSource.value = source
        return
      }
      loadUsage({ source }).catch((e) => {
        console.error('Failed to auto load usage:', e)
      })
    }

    const detachVisibilityObserver = () => {
      visibilityObserver?.disconnect()
      visibilityObserver = null
    }

    const attachVisibilityObserver = () => {
      detachVisibilityObserver()
      if (!shouldLazyLoadOnMobile.value || hasEnteredViewport.value) return
      if (typeof window === 'undefined' || typeof IntersectionObserver === 'undefined') {
        hasEnteredViewport.value = true
        flushPendingAutoLoad()
        return
      }
      if (!rootRef.value) return

      visibilityObserver = new IntersectionObserver(
        (entries) => {
          if (!entries.some((entry) => entry.isIntersecting)) return
          hasEnteredViewport.value = true
          detachVisibilityObserver()
          flushPendingAutoLoad()
        },
        {
          root: null,
          rootMargin: '200px 0px',
          threshold: 0.01,
        },
      )
      visibilityObserver.observe(rootRef.value)
    }

    const loadActiveUsage = async () => {
      const accountID = props.account.id
      activeQueryLoading.value = true
      error.value = null
      try {
        const result = await adminAPI.accounts.getUsage(accountID, 'active', true)
        if (!unmounted.value && props.account.id === accountID) {
          usageInfo.value = result
          _usageCache.set(accountID, { data: result, ts: Date.now() })
        }
      } catch (e: any) {
        if (!unmounted.value && props.account.id === accountID) {
          error.value = t('common.error')
          console.error('Failed to load active usage:', e)
        }
      } finally {
        if (!unmounted.value && props.account.id === accountID) activeQueryLoading.value = false
      }
    }

    // ===== API Key quota progress bars =====

    interface QuotaBarInfo {
      utilization: number
      resetsAt: string | null
    }

    const makeQuotaBar = (used: number, limit: number, startKey?: string): QuotaBarInfo => {
      const utilization = limit > 0 ? (used / limit) * 100 : 0
      let resetsAt: string | null = null
      if (startKey) {
        const extra = props.account.extra as Record<string, unknown> | undefined
        const isDaily = startKey.includes('daily')
        const mode = isDaily
          ? (extra?.quota_daily_reset_mode as string) || 'rolling'
          : (extra?.quota_weekly_reset_mode as string) || 'rolling'

        if (mode === 'fixed') {
          // Use pre-computed next reset time for fixed mode
          const resetAtKey = isDaily ? 'quota_daily_reset_at' : 'quota_weekly_reset_at'
          resetsAt = (extra?.[resetAtKey] as string) || null
        } else {
          // Rolling mode: compute from start + period
          const startStr = extra?.[startKey] as string | undefined
          if (startStr) {
            const startDate = new Date(startStr)
            const periodMs = isDaily ? 24 * 60 * 60 * 1000 : 7 * 24 * 60 * 60 * 1000
            resetsAt = new Date(startDate.getTime() + periodMs).toISOString()
          }
        }
      }
      return { utilization, resetsAt }
    }

    const hasApiKeyQuota = computed(() => {
      if (props.account.type !== 'apikey' && props.account.type !== 'bedrock') return false
      return (
        (props.account.quota_daily_limit ?? 0) > 0 ||
        (props.account.quota_weekly_limit ?? 0) > 0 ||
        (props.account.quota_limit ?? 0) > 0
      )
    })

    const quotaDailyBar = computed((): QuotaBarInfo | null => {
      const limit = props.account.quota_daily_limit ?? 0
      if (limit <= 0) return null
      return makeQuotaBar(props.account.quota_daily_used ?? 0, limit, 'quota_daily_start')
    })

    const quotaWeeklyBar = computed((): QuotaBarInfo | null => {
      const limit = props.account.quota_weekly_limit ?? 0
      if (limit <= 0) return null
      return makeQuotaBar(props.account.quota_weekly_used ?? 0, limit, 'quota_weekly_start')
    })

    const quotaTotalBar = computed((): QuotaBarInfo | null => {
      const limit = props.account.quota_limit ?? 0
      if (limit <= 0) return null
      return makeQuotaBar(props.account.quota_used ?? 0, limit)
    })

    const handleQuotaResetAccountUpdated = (account: Account) => {
      // The reset response already carries authoritative quota and account data.
      // Avoid turning the parent patch into a second automatic /usage request.
      // The suppression is time-boxed so an unhandled emit (parent that ignores
      // account-updated) cannot latch it and swallow a later, unrelated refresh.
      suppressOpenAIUsageRefreshUntil.value = Date.now() + SUPPRESS_USAGE_REFRESH_WINDOW_MS
      emit('account-updated', account)
    }

    // ===== Key account today stats formatters =====

    const formatKeyRequests = computed(() => {
      if (!props.todayStats) return ''
      return formatCompactNumber(props.todayStats.requests, { allowBillions: false })
    })

    const formatKeyTokens = computed(() => {
      if (!props.todayStats) return ''
      return formatCompactNumber(props.todayStats.tokens)
    })

    const formatKeyCost = computed(() => {
      if (!props.todayStats) return '0.00'
      return props.todayStats.cost.toFixed(2)
    })

    const formatKeyUserCost = computed(() => {
      return formatPoints(props.todayStats?.user_cost)
    })

    onMounted(() => {
      if (typeof window !== 'undefined') {
        desktopViewportMediaQuery = window.matchMedia(desktopViewportQuery)
        isDesktopViewport.value = desktopViewportMediaQuery.matches
        desktopViewportListener = (event: MediaQueryListEvent) => {
          isDesktopViewport.value = event.matches
        }
        if (typeof desktopViewportMediaQuery.addEventListener === 'function') {
          desktopViewportMediaQuery.addEventListener('change', desktopViewportListener)
        } else {
          desktopViewportMediaQuery.addListener(desktopViewportListener)
        }
      }

      if (isBatchManaged.value) {
        syncManagedUsageState()
        requestParentBatchUsage()
        return
      }

      if (!shouldAutoLoadUsageOnMount.value) return
      requestAutoLoad()
    })

    watch(
      () =>
        [
          props.batchedUsage,
          props.batchedUsageError,
          props.batchedUsageLoading,
          isBatchManaged.value,
        ] as const,
      () => {
        syncManagedUsageState()
      },
      { immediate: true, deep: true },
    )

    watch(isBatchManaged, (managed, wasManaged) => {
      if (managed && !wasManaged) {
        syncManagedUsageState()
        requestParentBatchUsage()
      }
    })

    watch(
      () => [props.account.id, props.account.platform, props.account.type, isBatchManaged.value] as const,
      (
        [accountID, platform, accountType, managed],
        [previousAccountID, previousPlatform, previousAccountType],
      ) => {
        if (
          accountID === previousAccountID &&
          platform === previousPlatform &&
          accountType === previousAccountType
        ) {
          return
        }
        if (!managed || !shouldFetchUsage.value) return
        syncManagedUsageState()
        requestParentBatchUsage()
      },
      { flush: 'post' },
    )

    watch(openAIUsageRefreshKey, (nextKey, prevKey) => {
      if (!prevKey || nextKey === prevKey) return
      if (props.account.platform !== 'openai' || props.account.type !== 'oauth') return
      if (Date.now() < suppressOpenAIUsageRefreshUntil.value) {
        suppressOpenAIUsageRefreshUntil.value = 0
        return
      }

      if (isBatchManaged.value) {
        requestParentBatchUsage({ force: true })
        return
      }

      _usageCache.delete(props.account.id)
      requestAutoLoad()
    })

    watch(
      () => props.manualRefreshToken,
      (nextToken, prevToken) => {
        if (nextToken === prevToken) return
        if (!shouldFetchUsage.value) return

        if (isBatchManaged.value) {
          requestParentBatchUsage({ force: true })
          return
        }

        _usageCache.delete(props.account.id)
        loadUsage({ bypassCache: true }).catch((e) => {
          console.error('Failed to refresh usage after manual refresh:', e)
        })
      },
    )

    watch(
      [rootRef, shouldLazyLoadOnMobile],
      () => {
        if (shouldLazyLoadOnMobile.value) {
          attachVisibilityObserver()
          return
        }
        detachVisibilityObserver()
      },
      { immediate: true, flush: 'post' },
    )

    watch(isDesktopViewport, (isDesktop) => {
      if (isDesktop) {
        detachVisibilityObserver()
        hasEnteredViewport.value = true
        flushPendingAutoLoad()
        return
      }
      hasEnteredViewport.value = false
      attachVisibilityObserver()
    })

    onUnmounted(() => {
      detachVisibilityObserver()
      if (desktopViewportMediaQuery && desktopViewportListener) {
        if (typeof desktopViewportMediaQuery.removeEventListener === 'function') {
          desktopViewportMediaQuery.removeEventListener('change', desktopViewportListener)
        } else {
          desktopViewportMediaQuery.removeListener(desktopViewportListener)
        }
      }
      desktopViewportListener = null
      desktopViewportMediaQuery = null
    })

    const $ = ui.bindings({
      t,
      error,
      usageInfo,
      openAISevenDayEstimatedTotalCost,
      handleQuotaResetAccountUpdated,
      activeQueryLoading,
      loadActiveUsage,
      hasOpenAIUsageFallback,
      loading,
      shouldFetchUsage,
      formatKeyRequests,
      formatKeyTokens,
      formatKeyCost,
      formatKeyUserCost,
      quotaDailyBar,
      quotaWeeklyBar,
      quotaTotalBar,
      hasApiKeyQuota,
    })
    return () =>
      $.shouldFetchUsage ? (
        <div {...ui.dom({ ref: ctx.attach('rootRef', rootRef) })}>
          {$.error || $.usageInfo?.error_code === 'quota_refresh_failed' ? (
            <div role="alert" className="text-xs text-amber-700 dark:text-amber-300">
              {ui.text($.t('admin.accounts.usageWindow.quotaRefreshFailedCached'))}
            </div>
          ) : null}
          {$.hasOpenAIUsageFallback ? (
            <div className="components-account-account-usage-cell__panel-6">
              {$.usageInfo?.five_hour ? (
                <UsageProgressBar
                  {...ui.props({
                    label: '5h',
                    utilization: $.usageInfo.five_hour.utilization,
                    utilizationUnknown: $.usageInfo.five_hour.utilization_unknown,
                    resetsAt: $.usageInfo.five_hour.resets_at,
                    windowStats: $.usageInfo.five_hour.window_stats,
                    showNowWhenIdle: true,
                    color: 'indigo',
                  })}
                />
              ) : null}
              {$.usageInfo?.seven_day ? (
                <UsageProgressBar
                  {...ui.props({
                    label: '7d',
                    utilization: $.usageInfo.seven_day.utilization,
                    utilizationUnknown: $.usageInfo.seven_day.utilization_unknown,
                    resetsAt: $.usageInfo.seven_day.resets_at,
                    windowStats: $.usageInfo.seven_day.window_stats,
                    estimatedTotalCost: $.openAISevenDayEstimatedTotalCost,
                    showNowWhenIdle: true,
                    color: 'emerald',
                  })}
                />
              ) : null}
              {
                <OpenAIQuotaResetCell
                  {...ui.props({
                    account: ctx.props.account,
                    onAccountUpdated: $.handleQuotaResetAccountUpdated,
                    slots: {
                      'pre-actions': () => (
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            className: 'components-account-account-usage-cell__action-2',
                            disabled: $.activeQueryLoading,
                            onClick: $.loadActiveUsage,
                          })}
                        >
                          {
                            <svg
                              {...ui.dom({
                                className: [
                                  'components-account-account-usage-cell__icon',
                                  {
                                    'components-account-account-usage-cell__icon-4': $.activeQueryLoading,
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
                          {ui.text($.t('admin.accounts.usageWindow.activeQuery'))}
                        </LiquidButton>
                      ),
                    },
                  })}
                />
              }
            </div>
          ) : $.loading && !$.usageInfo ? (
            <div className="components-account-account-usage-cell__panel">
              {
                <div className="components-account-account-usage-cell__panel-2">
                  {<div className="components-account-account-usage-cell__panel-3 loading-shimmer" />}
                  {<div className="components-account-account-usage-cell__panel-4 loading-shimmer" />}
                  {<div className="components-account-account-usage-cell__panel-3 loading-shimmer" />}
                </div>
              }
              {
                <div className="components-account-account-usage-cell__panel-2">
                  {<div className="components-account-account-usage-cell__panel-3 loading-shimmer" />}
                  {<div className="components-account-account-usage-cell__panel-4 loading-shimmer" />}
                  {<div className="components-account-account-usage-cell__panel-3 loading-shimmer" />}
                </div>
              }
            </div>
          ) : (
            <div>
              {<div className="components-account-account-usage-cell__panel-9">{'-'}</div>}
              {
                <OpenAIQuotaResetCell
                  {...ui.props({
                    account: ctx.props.account,
                    className: 'components-account-account-usage-cell__open-aiquota-reset-cell',
                    onAccountUpdated: $.handleQuotaResetAccountUpdated,
                  })}
                />
              }
            </div>
          )}
        </div>
      ) : (
        <div {...ui.dom({ ref: ctx.attach('rootRef', rootRef) })}>
          {
            <div className="components-account-account-usage-cell__panel-6">
              {ctx.props.todayStats ? (
                <div className="components-account-account-usage-cell__panel-20">
                  {
                    <div className="components-account-account-usage-cell__panel-21">
                      {
                        <span className="components-account-account-usage-cell__text-8">
                          {ui.text($.formatKeyRequests)}
                          {' req '}
                        </span>
                      }
                      {
                        <span className="components-account-account-usage-cell__text-8">
                          {ui.text($.formatKeyTokens)}
                        </span>
                      }
                      {
                        <span
                          {...ui.dom({
                            className: 'components-account-account-usage-cell__text-8',
                            title: $.t('usage.accountBilled'),
                          })}
                        >
                          {' A $'}
                          {ui.text($.formatKeyCost)}
                        </span>
                      }
                      {ctx.props.todayStats.user_cost != null ? (
                        <span
                          {...ui.dom({
                            className: 'components-account-account-usage-cell__text-8',
                            title: $.t('usage.userBilled'),
                          })}
                        >
                          {' U '}
                          {ui.text($.formatKeyUserCost)}
                        </span>
                      ) : null}
                    </div>
                  }
                </div>
              ) : ctx.props.todayStatsLoading ? (
                <div className="components-account-account-usage-cell__panel-22">
                  {<div className="components-account-account-usage-cell__panel-23 loading-shimmer" />}
                  {<div className="components-account-account-usage-cell__panel-24 loading-shimmer" />}
                  {<div className="components-account-account-usage-cell__panel-25 loading-shimmer" />}
                </div>
              ) : null}
              {$.quotaDailyBar ? (
                <UsageProgressBar
                  {...ui.props({
                    label: '1d',
                    utilization: $.quotaDailyBar.utilization,
                    resetsAt: $.quotaDailyBar.resetsAt,
                    color: 'indigo',
                  })}
                />
              ) : null}
              {$.quotaWeeklyBar ? (
                <UsageProgressBar
                  {...ui.props({
                    label: '7d',
                    utilization: $.quotaWeeklyBar.utilization,
                    resetsAt: $.quotaWeeklyBar.resetsAt,
                    color: 'emerald',
                  })}
                />
              ) : null}
              {$.quotaTotalBar ? (
                <UsageProgressBar
                  {...ui.props({ label: 'total', utilization: $.quotaTotalBar.utilization, color: 'purple' })}
                />
              ) : null}
              {!ctx.props.todayStats && !ctx.props.todayStatsLoading && !$.hasApiKeyQuota ? (
                <div className="components-account-account-usage-cell__panel-9">{'-'}</div>
              ) : null}
            </div>
          }
        </div>
      )
  },
)
