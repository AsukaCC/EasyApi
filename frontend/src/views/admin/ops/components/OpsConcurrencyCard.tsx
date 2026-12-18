import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import {
  opsAPI,
  type OpsAccountAvailabilityStatsResponse,
  type OpsConcurrencyStatsResponse,
  type OpsUserConcurrencyStatsResponse,
} from '@/api/admin/ops'
import './OpsConcurrencyCard.css'

import * as ui from '@/ui/view'

export default ui.view(
  'OpsConcurrencyCard',
  ['platformFilter', 'groupIdFilter', 'refreshToken'],
  [],
  [],
  (ctx) => {
    interface Props {
      platformFilter?: string
      groupIdFilter?: string | null
      refreshToken: number
    }

    const props = ctx.defaults<Props>({
      platformFilter: '',
      groupIdFilter: null,
    })

    const { t } = useI18n()

    const loading = ref(false)
    const errorMessage = ref('')
    const concurrency = ref<OpsConcurrencyStatsResponse | null>(null)
    const availability = ref<OpsAccountAvailabilityStatsResponse | null>(null)
    const userConcurrency = ref<OpsUserConcurrencyStatsResponse | null>(null)

    // 用户视图开关
    const showByUser = ref(false)

    const realtimeEnabled = computed(() => {
      return (concurrency.value?.enabled ?? true) && (availability.value?.enabled ?? true)
    })

    function safeNumber(n: unknown): number {
      return typeof n === 'number' && Number.isFinite(n) ? n : 0
    }

    // 计算显示维度
    const displayDimension = computed<'platform' | 'group' | 'account' | 'user'>(() => {
      if (showByUser.value) {
        return 'user'
      }
      if (props.groupIdFilter) {
        return 'account'
      }
      if (props.platformFilter) {
        return 'group'
      }
      return 'platform'
    })

    // 平台/分组汇总行数据
    interface SummaryRow {
      key: string
      name: string
      platform?: string
      // 账号统计
      total_accounts: number
      available_accounts: number
      rate_limited_accounts: number
      error_accounts: number
      // 并发统计
      total_concurrency: number
      used_concurrency: number
      waiting_in_queue: number
      // 计算字段
      availability_percentage: number
      concurrency_percentage: number
    }

    // 账号详细行数据
    interface AccountRow {
      key: string
      name: string
      platform: string
      group_name: string
      // 并发
      current_in_use: number
      max_capacity: number
      waiting_in_queue: number
      load_percentage: number
      // 状态
      is_available: boolean
      is_rate_limited: boolean
      rate_limit_remaining_sec?: number
      is_overloaded: boolean
      overload_remaining_sec?: number
      has_error: boolean
      error_message?: string
    }

    // 用户行数据
    interface UserRow {
      key: string
      user_id: string
      user_email: string
      username: string
      current_in_use: number
      max_capacity: number
      waiting_in_queue: number
      load_percentage: number
    }

    // 平台维度汇总
    const platformRows = computed((): SummaryRow[] => {
      const concStats = concurrency.value?.platform || {}
      const availStats = availability.value?.platform || {}

      const platforms = new Set([...Object.keys(concStats), ...Object.keys(availStats)])

      return Array.from(platforms)
        .map((platform) => {
          const conc = concStats[platform] || {}
          const avail = availStats[platform] || {}

          const totalAccounts = safeNumber(avail.total_accounts)
          const availableAccounts = safeNumber(avail.available_count)
          const totalConcurrency = safeNumber(conc.max_capacity)
          const usedConcurrency = safeNumber(conc.current_in_use)

          return {
            key: platform,
            name: platform.toUpperCase(),
            total_accounts: totalAccounts,
            available_accounts: availableAccounts,
            rate_limited_accounts: safeNumber(avail.rate_limit_count),

            error_accounts: safeNumber(avail.error_count),
            total_concurrency: totalConcurrency,
            used_concurrency: usedConcurrency,
            waiting_in_queue: safeNumber(conc.waiting_in_queue),
            availability_percentage:
              totalAccounts > 0 ? Math.round((availableAccounts / totalAccounts) * 100) : 0,
            concurrency_percentage:
              totalConcurrency > 0 ? Math.round((usedConcurrency / totalConcurrency) * 100) : 0,
          }
        })
        .sort((a, b) => b.concurrency_percentage - a.concurrency_percentage)
    })

    // 分组维度汇总
    const groupRows = computed((): SummaryRow[] => {
      const concStats = concurrency.value?.group || {}
      const availStats = availability.value?.group || {}

      const groupIds = new Set([...Object.keys(concStats), ...Object.keys(availStats)])

      const rows = Array.from(groupIds)
        .map((gid) => {
          const conc = concStats[gid] || {}
          const avail = availStats[gid] || {}

          // 只显示匹配的平台
          if (
            props.platformFilter &&
            conc.platform !== props.platformFilter &&
            avail.platform !== props.platformFilter
          ) {
            return null
          }

          const totalAccounts = safeNumber(avail.total_accounts)
          const availableAccounts = safeNumber(avail.available_count)
          const totalConcurrency = safeNumber(conc.max_capacity)
          const usedConcurrency = safeNumber(conc.current_in_use)

          return {
            key: gid,
            name: String(conc.group_name || avail.group_name || `Group ${gid}`),
            platform: String(conc.platform || avail.platform || ''),
            total_accounts: totalAccounts,
            available_accounts: availableAccounts,
            rate_limited_accounts: safeNumber(avail.rate_limit_count),

            error_accounts: safeNumber(avail.error_count),
            total_concurrency: totalConcurrency,
            used_concurrency: usedConcurrency,
            waiting_in_queue: safeNumber(conc.waiting_in_queue),
            availability_percentage:
              totalAccounts > 0 ? Math.round((availableAccounts / totalAccounts) * 100) : 0,
            concurrency_percentage:
              totalConcurrency > 0 ? Math.round((usedConcurrency / totalConcurrency) * 100) : 0,
          }
        })
        .filter((row): row is NonNullable<typeof row> => row !== null)

      return rows.sort((a, b) => b.concurrency_percentage - a.concurrency_percentage)
    })

    // 账号维度详细
    const accountRows = computed((): AccountRow[] => {
      const concStats = concurrency.value?.account || {}
      const availStats = availability.value?.account || {}

      const accountIds = new Set([...Object.keys(concStats), ...Object.keys(availStats)])

      const rows = Array.from(accountIds)
        .map((aid) => {
          const conc = concStats[aid] || {}
          const avail = availStats[aid] || {}

          // 只显示匹配的分组
          if (props.groupIdFilter) {
            if (conc.group_id !== props.groupIdFilter && avail.group_id !== props.groupIdFilter) {
              return null
            }
          }

          return {
            key: aid,
            name: String(conc.account_name || avail.account_name || `Account ${aid}`),
            platform: String(conc.platform || avail.platform || ''),
            group_name: String(conc.group_name || avail.group_name || ''),
            current_in_use: safeNumber(conc.current_in_use),
            max_capacity: safeNumber(conc.max_capacity),
            waiting_in_queue: safeNumber(conc.waiting_in_queue),
            load_percentage: safeNumber(conc.load_percentage),
            is_available: avail.is_available || false,
            is_rate_limited: avail.is_rate_limited || false,
            rate_limit_remaining_sec: avail.rate_limit_remaining_sec,
            is_overloaded: avail.is_overloaded || false,
            overload_remaining_sec: avail.overload_remaining_sec,
            has_error: avail.has_error || false,
            error_message: avail.error_message || '',
          }
        })
        .filter((row): row is NonNullable<typeof row> => row !== null)

      return rows.sort((a, b) => {
        // 优先显示异常账号
        if (a.has_error !== b.has_error) return a.has_error ? -1 : 1
        if (a.is_rate_limited !== b.is_rate_limited) return a.is_rate_limited ? -1 : 1
        // 然后按负载排序
        return b.load_percentage - a.load_percentage
      })
    })

    // 用户维度详细
    const userRows = computed((): UserRow[] => {
      const userStats = userConcurrency.value?.user || {}

      return Object.keys(userStats)
        .map((uid) => {
          const u = userStats[uid] || {}
          return {
            key: uid,
            user_id: String(u.user_id),
            user_email: u.user_email || `User ${uid}`,
            username: u.username || '',
            current_in_use: safeNumber(u.current_in_use),
            max_capacity: safeNumber(u.max_capacity),
            waiting_in_queue: safeNumber(u.waiting_in_queue),
            load_percentage: safeNumber(u.load_percentage),
          }
        })
        .sort((a, b) => b.current_in_use - a.current_in_use || b.load_percentage - a.load_percentage)
    })

    // 根据维度选择数据
    const displayRows = computed(() => {
      if (displayDimension.value === 'user') return userRows.value
      if (displayDimension.value === 'account') return accountRows.value
      if (displayDimension.value === 'group') return groupRows.value
      return platformRows.value
    })

    const displayTitle = computed(() => {
      if (displayDimension.value === 'user') return t('admin.ops.concurrency.byUser')
      if (displayDimension.value === 'account') return t('admin.ops.concurrency.byAccount')
      if (displayDimension.value === 'group') return t('admin.ops.concurrency.byGroup')
      return t('admin.ops.concurrency.byPlatform')
    })

    async function loadData() {
      loading.value = true
      errorMessage.value = ''
      try {
        if (showByUser.value) {
          // 用户视图模式只加载用户并发数据
          const userData = await opsAPI.getUserConcurrencyStats()
          userConcurrency.value = userData
        } else {
          // 常规模式加载账号/平台/分组数据
          const [concData, availData] = await Promise.all([
            opsAPI.getConcurrencyStats(props.platformFilter, props.groupIdFilter),
            opsAPI.getAccountAvailabilityStats(props.platformFilter, props.groupIdFilter),
          ])
          concurrency.value = concData
          availability.value = availData
        }
      } catch (err: any) {
        console.error('[OpsConcurrencyCard] Failed to load data', err)
        errorMessage.value = err?.response?.data?.detail || t('admin.ops.concurrency.loadFailed')
      } finally {
        loading.value = false
      }
    }

    // 刷新节奏由父组件统一控制（OpsDashboard Header 的刷新状态/倒计时）
    watch(
      () => props.refreshToken,
      () => {
        if (!realtimeEnabled.value) return
        loadData()
      },
    )

    // 切换用户视图时重新加载数据
    watch(
      () => showByUser.value,
      () => {
        loadData()
      },
    )

    function getLoadBarClass(loadPct: number): string {
      if (loadPct >= 90) return 'views-admin-ops-components-ops-concurrency-card__state'
      if (loadPct >= 70) return 'views-admin-ops-components-ops-concurrency-card__state-2'
      if (loadPct >= 50) return 'views-admin-ops-components-ops-concurrency-card__state-3'
      return 'views-admin-ops-components-ops-concurrency-card__state-4'
    }

    function getLoadBarStyle(loadPct: number): string {
      return `width: ${Math.min(100, Math.max(0, loadPct))}%`
    }

    function getLoadTextClass(loadPct: number): string {
      if (loadPct >= 90) return 'views-admin-ops-components-ops-concurrency-card__state-5'
      if (loadPct >= 70) return 'views-admin-ops-components-ops-concurrency-card__state-6'
      if (loadPct >= 50) return 'views-admin-ops-components-ops-concurrency-card__state-7'
      return 'views-admin-ops-components-ops-concurrency-card__state-8'
    }

    function formatDuration(seconds: number): string {
      if (seconds <= 0) return '0s'
      if (seconds < 60) return `${Math.round(seconds)}s`
      const minutes = Math.floor(seconds / 60)
      if (minutes < 60) return `${minutes}m`
      const hours = Math.floor(minutes / 60)
      return `${hours}h`
    }

    watch(
      () => realtimeEnabled.value,
      async (enabled) => {
        if (enabled) {
          await loadData()
        }
      },
      { immediate: true },
    )

    const $ = ui.bindings({
      t,
      showByUser,
      loading,
      loadData,
      errorMessage,
      realtimeEnabled,
      displayTitle,
      displayRows,
      getLoadTextClass,
      getLoadBarClass,
      getLoadBarStyle,
      displayDimension,
      formatDuration,
    })
    return () => (
      <div data-s-9a4bde4e4="" className="views-admin-ops-components-ops-concurrency-card__panel card-body">
        {
          <div data-s-9a4bde4e4="" className="views-admin-ops-components-ops-concurrency-card__panel-2">
            {
              <h3 data-s-9a4bde4e4="" className="views-admin-ops-components-ops-concurrency-card__heading">
                {
                  <svg
                    data-s-9a4bde4e4=""
                    className="views-admin-ops-components-ops-concurrency-card__icon"
                    fill="none"
                    viewBox="0 0 24 24"
                    stroke="currentColor"
                  >
                    {
                      <path
                        {...ui.dom({
                          'data-s-9a4bde4e4': '',
                          strokeLinecap: 'round',
                          strokeLinejoin: 'round',
                          strokeWidth: '2',
                          d: 'M13 10V3L4 14h7v7l9-11h-7z',
                        })}
                      />
                    }
                  </svg>
                }{' '}
                {ui.text($.t('admin.ops.concurrency.title'))}
              </h3>
            }
            {
              <div data-s-9a4bde4e4="" className="views-admin-ops-components-ops-concurrency-card__panel-3">
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-9a4bde4e4': '',
                      variant: 'ghost',
                      className: [
                        'views-admin-ops-components-ops-concurrency-card__action',
                        $.showByUser
                          ? 'views-admin-ops-components-ops-concurrency-card__action-3'
                          : 'views-admin-ops-components-ops-concurrency-card__action-4',
                      ],
                      title: $.showByUser
                        ? $.t('admin.ops.concurrency.switchToPlatform')
                        : $.t('admin.ops.concurrency.switchToUser'),
                      onClick: () => {
                        $.showByUser = !$.showByUser
                      },
                    })}
                  >
                    {
                      <svg
                        data-s-9a4bde4e4=""
                        className="views-admin-ops-components-ops-concurrency-card__icon-2"
                        fill="none"
                        viewBox="0 0 24 24"
                        stroke="currentColor"
                      >
                        {
                          <path
                            {...ui.dom({
                              'data-s-9a4bde4e4': '',
                              strokeLinecap: 'round',
                              strokeLinejoin: 'round',
                              strokeWidth: '2',
                              d: 'M16 7a4 4 0 11-8 0 4 4 0 018 0zM12 14a7 7 0 00-7 7h14a7 7 0 00-7-7z',
                            })}
                          />
                        }
                      </svg>
                    }
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-9a4bde4e4': '',
                      variant: 'ghost',
                      className: 'views-admin-ops-components-ops-concurrency-card__action-2',
                      disabled: $.loading,
                      title: $.t('common.refresh'),
                      onClick: $.loadData,
                    })}
                  >
                    {
                      <svg
                        {...ui.dom({
                          'data-s-9a4bde4e4': '',
                          className: [
                            'views-admin-ops-components-ops-concurrency-card__icon-3',
                            {
                              'views-admin-ops-components-ops-concurrency-card__icon-5': $.loading,
                            },
                          ],
                          fill: 'none',
                          viewBox: '0 0 24 24',
                          stroke: 'currentColor',
                        })}
                      >
                        {
                          <path
                            {...ui.dom({
                              'data-s-9a4bde4e4': '',
                              strokeLinecap: 'round',
                              strokeLinejoin: 'round',
                              strokeWidth: '2',
                              d: 'M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15',
                            })}
                          />
                        }
                      </svg>
                    }
                  </LiquidButton>
                }
              </div>
            }
          </div>
        }
        {$.errorMessage ? (
          <div data-s-9a4bde4e4="" className="views-admin-ops-components-ops-concurrency-card__panel-4">
            {ui.text($.errorMessage)}
          </div>
        ) : null}
        {!$.realtimeEnabled ? (
          <div data-s-9a4bde4e4="" className="views-admin-ops-components-ops-concurrency-card__panel-5">
            {ui.text($.t('admin.ops.concurrency.disabledHint'))}
          </div>
        ) : (
          <div data-s-9a4bde4e4="" className="views-admin-ops-components-ops-concurrency-card__panel-6">
            {
              <div data-s-9a4bde4e4="" className="views-admin-ops-components-ops-concurrency-card__panel-7">
                {
                  <span data-s-9a4bde4e4="" className="views-admin-ops-components-ops-concurrency-card__text">
                    {ui.text($.displayTitle)}
                  </span>
                }
                {
                  <span
                    data-s-9a4bde4e4=""
                    className="views-admin-ops-components-ops-concurrency-card__text-2"
                  >
                    {ui.text(
                      $.t('admin.ops.concurrency.totalRows', {
                        count: $.displayRows.length,
                      }),
                    )}
                  </span>
                }
              </div>
            }
            {$.displayRows.length === 0 ? (
              <div data-s-9a4bde4e4="" className="views-admin-ops-components-ops-concurrency-card__panel-8">
                {ui.text($.t('admin.ops.concurrency.empty'))}
              </div>
            ) : $.displayDimension === 'user' ? (
              <div
                data-s-9a4bde4e4=""
                className="views-admin-ops-components-ops-concurrency-card__panel-9 custom-scrollbar"
              >
                {ui.list($.displayRows as UserRow[], (row) => (
                  <div
                    key={row.key}
                    data-s-9a4bde4e4=""
                    className="views-admin-ops-components-ops-concurrency-card__panel-10"
                  >
                    {
                      <div
                        data-s-9a4bde4e4=""
                        className="views-admin-ops-components-ops-concurrency-card__panel-11"
                      >
                        {
                          <div
                            data-s-9a4bde4e4=""
                            className="views-admin-ops-components-ops-concurrency-card__panel-12"
                          >
                            {
                              <span
                                {...ui.dom({
                                  'data-s-9a4bde4e4': '',
                                  className: 'views-admin-ops-components-ops-concurrency-card__text-3',
                                  title: row.username || row.user_email,
                                })}
                              >
                                {ui.text(row.username || row.user_email)}
                              </span>
                            }
                            {row.username ? (
                              <span
                                {...ui.dom({
                                  'data-s-9a4bde4e4': '',
                                  className: 'views-admin-ops-components-ops-concurrency-card__text-4',
                                  title: row.user_email,
                                })}
                              >
                                {ui.text(row.user_email)}
                              </span>
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            data-s-9a4bde4e4=""
                            className="views-admin-ops-components-ops-concurrency-card__panel-13"
                          >
                            {
                              <span
                                data-s-9a4bde4e4=""
                                className="views-admin-ops-components-ops-concurrency-card__text-5"
                              >
                                {ui.text(row.current_in_use)}
                                {'/'}
                                {ui.text(row.max_capacity)}
                              </span>
                            }
                            {
                              <span
                                {...ui.dom({
                                  'data-s-9a4bde4e4': '',
                                  className: [
                                    'views-admin-ops-components-ops-concurrency-card__text-19',
                                    $.getLoadTextClass(row.load_percentage),
                                  ],
                                })}
                              >
                                {ui.text(Math.round(row.load_percentage))}
                                {'% '}
                              </span>
                            }
                          </div>
                        }
                      </div>
                    }
                    {
                      <div
                        data-s-9a4bde4e4=""
                        className="views-admin-ops-components-ops-concurrency-card__panel-14"
                      >
                        {
                          <div
                            {...ui.dom({
                              'data-s-9a4bde4e4': '',
                              className: [
                                'views-admin-ops-components-ops-concurrency-card__panel-15',
                                $.getLoadBarClass(row.load_percentage),
                              ],
                              style: $.getLoadBarStyle(row.load_percentage),
                            })}
                          />
                        }
                      </div>
                    }
                    {row.waiting_in_queue > 0 ? (
                      <div
                        data-s-9a4bde4e4=""
                        className="views-admin-ops-components-ops-concurrency-card__panel-16"
                      >
                        {
                          <span
                            data-s-9a4bde4e4=""
                            className="views-admin-ops-components-ops-concurrency-card__text-6"
                          >
                            {ui.text(
                              $.t('admin.ops.concurrency.queued', {
                                count: row.waiting_in_queue,
                              }),
                            )}
                          </span>
                        }
                      </div>
                    ) : null}
                  </div>
                ))}
              </div>
            ) : $.displayDimension === 'platform' || $.displayDimension === 'group' ? (
              <div
                data-s-9a4bde4e4=""
                className="views-admin-ops-components-ops-concurrency-card__panel-9 custom-scrollbar"
              >
                {ui.list($.displayRows as SummaryRow[], (row) => (
                  <div
                    key={row.key}
                    data-s-9a4bde4e4=""
                    className="views-admin-ops-components-ops-concurrency-card__panel-17"
                  >
                    {
                      <div
                        data-s-9a4bde4e4=""
                        className="views-admin-ops-components-ops-concurrency-card__panel-18"
                      >
                        {
                          <div
                            data-s-9a4bde4e4=""
                            className="views-admin-ops-components-ops-concurrency-card__panel-3"
                          >
                            {
                              <div
                                {...ui.dom({
                                  'data-s-9a4bde4e4': '',
                                  className: 'views-admin-ops-components-ops-concurrency-card__text-3',
                                  title: row.name,
                                })}
                              >
                                {ui.text(row.name)}
                              </div>
                            }
                            {$.displayDimension === 'group' && row.platform ? (
                              <span
                                data-s-9a4bde4e4=""
                                className="views-admin-ops-components-ops-concurrency-card__text-7"
                              >
                                {ui.text(row.platform.toUpperCase())}
                              </span>
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            data-s-9a4bde4e4=""
                            className="views-admin-ops-components-ops-concurrency-card__panel-13"
                          >
                            {
                              <span
                                data-s-9a4bde4e4=""
                                className="views-admin-ops-components-ops-concurrency-card__text-5"
                              >
                                {ui.text(row.used_concurrency)}
                                {'/'}
                                {ui.text(row.total_concurrency)}
                              </span>
                            }
                            {
                              <span
                                {...ui.dom({
                                  'data-s-9a4bde4e4': '',
                                  className: [
                                    'views-admin-ops-components-ops-concurrency-card__text-19',
                                    $.getLoadTextClass(row.concurrency_percentage),
                                  ],
                                })}
                              >
                                {ui.text(row.concurrency_percentage)}
                                {'% '}
                              </span>
                            }
                          </div>
                        }
                      </div>
                    }
                    {
                      <div
                        data-s-9a4bde4e4=""
                        className="views-admin-ops-components-ops-concurrency-card__panel-19"
                      >
                        {
                          <div
                            {...ui.dom({
                              'data-s-9a4bde4e4': '',
                              className: [
                                'views-admin-ops-components-ops-concurrency-card__panel-15',
                                $.getLoadBarClass(row.concurrency_percentage),
                              ],
                              style: $.getLoadBarStyle(row.concurrency_percentage),
                            })}
                          />
                        }
                      </div>
                    }
                    {
                      <div
                        data-s-9a4bde4e4=""
                        className="views-admin-ops-components-ops-concurrency-card__panel-20"
                      >
                        {
                          <div
                            data-s-9a4bde4e4=""
                            className="views-admin-ops-components-ops-concurrency-card__panel-21"
                          >
                            {
                              <svg
                                data-s-9a4bde4e4=""
                                className="views-admin-ops-components-ops-concurrency-card__icon-4"
                                fill="none"
                                viewBox="0 0 24 24"
                                stroke="currentColor"
                              >
                                {
                                  <path
                                    {...ui.dom({
                                      'data-s-9a4bde4e4': '',
                                      strokeLinecap: 'round',
                                      strokeLinejoin: 'round',
                                      strokeWidth: '2',
                                      d: 'M17 20h5v-2a3 3 0 00-5.356-1.857M17 20H7m10 0v-2c0-.656-.126-1.283-.356-1.857M7 20H2v-2a3 3 0 015.356-1.857M7 20v-2c0-.656.126-1.283.356-1.857m0 0a5.002 5.002 0 019.288 0M15 7a3 3 0 11-6 0 3 3 0 016 0zm6 3a2 2 0 11-4 0 2 2 0 014 0zM7 10a2 2 0 11-4 0 2 2 0 014 0z',
                                    })}
                                  />
                                }
                              </svg>
                            }
                            {
                              <span
                                data-s-9a4bde4e4=""
                                className="views-admin-ops-components-ops-concurrency-card__text-8"
                              >
                                {
                                  <span
                                    data-s-9a4bde4e4=""
                                    className="views-admin-ops-components-ops-concurrency-card__text-9"
                                  >
                                    {ui.text(row.available_accounts)}
                                  </span>
                                }
                                {'/'}
                                {ui.text(row.total_accounts)}
                              </span>
                            }
                            {
                              <span
                                data-s-9a4bde4e4=""
                                className="views-admin-ops-components-ops-concurrency-card__text-10"
                              >
                                {ui.text(row.availability_percentage)}
                                {'%'}
                              </span>
                            }
                          </div>
                        }
                        {row.rate_limited_accounts > 0 ? (
                          <span
                            data-s-9a4bde4e4=""
                            className="views-admin-ops-components-ops-concurrency-card__text-11"
                          >
                            {ui.text(
                              $.t('admin.ops.concurrency.rateLimited', {
                                count: row.rate_limited_accounts,
                              }),
                            )}
                          </span>
                        ) : null}
                        {row.error_accounts > 0 ? (
                          <span
                            data-s-9a4bde4e4=""
                            className="views-admin-ops-components-ops-concurrency-card__text-12"
                          >
                            {ui.text(
                              $.t('admin.ops.concurrency.errorAccounts', {
                                count: row.error_accounts,
                              }),
                            )}
                          </span>
                        ) : null}
                        {row.waiting_in_queue > 0 ? (
                          <span
                            data-s-9a4bde4e4=""
                            className="views-admin-ops-components-ops-concurrency-card__text-13"
                          >
                            {ui.text(
                              $.t('admin.ops.concurrency.queued', {
                                count: row.waiting_in_queue,
                              }),
                            )}
                          </span>
                        ) : null}
                      </div>
                    }
                  </div>
                ))}
              </div>
            ) : (
              <div
                data-s-9a4bde4e4=""
                className="views-admin-ops-components-ops-concurrency-card__panel-9 custom-scrollbar"
              >
                {ui.list($.displayRows as AccountRow[], (row) => (
                  <div
                    key={row.key}
                    data-s-9a4bde4e4=""
                    className="views-admin-ops-components-ops-concurrency-card__panel-10"
                  >
                    {
                      <div
                        data-s-9a4bde4e4=""
                        className="views-admin-ops-components-ops-concurrency-card__panel-11"
                      >
                        {
                          <div
                            data-s-9a4bde4e4=""
                            className="views-admin-ops-components-ops-concurrency-card__panel-22"
                          >
                            {
                              <div
                                {...ui.dom({
                                  'data-s-9a4bde4e4': '',
                                  className: 'views-admin-ops-components-ops-concurrency-card__text-3',
                                  title: row.name,
                                })}
                              >
                                {ui.text(row.name)}
                              </div>
                            }
                            {
                              <div
                                data-s-9a4bde4e4=""
                                className="views-admin-ops-components-ops-concurrency-card__panel-23"
                              >
                                {ui.text(row.group_name)}
                              </div>
                            }
                          </div>
                        }
                        {
                          <div
                            data-s-9a4bde4e4=""
                            className="views-admin-ops-components-ops-concurrency-card__panel-24"
                          >
                            {
                              <span
                                data-s-9a4bde4e4=""
                                className="views-admin-ops-components-ops-concurrency-card__text-14"
                              >
                                {ui.text(row.current_in_use)}
                                {'/'}
                                {ui.text(row.max_capacity)}
                              </span>
                            }
                            {row.is_available ? (
                              <span
                                data-s-9a4bde4e4=""
                                className="views-admin-ops-components-ops-concurrency-card__text-15"
                              >
                                {
                                  <svg
                                    data-s-9a4bde4e4=""
                                    className="views-admin-ops-components-ops-concurrency-card__icon-3"
                                    fill="none"
                                    viewBox="0 0 24 24"
                                    stroke="currentColor"
                                  >
                                    {
                                      <path
                                        {...ui.dom({
                                          'data-s-9a4bde4e4': '',
                                          strokeLinecap: 'round',
                                          strokeLinejoin: 'round',
                                          strokeWidth: '2',
                                          d: 'M5 13l4 4L19 7',
                                        })}
                                      />
                                    }
                                  </svg>
                                }{' '}
                                {ui.text($.t('admin.ops.accountAvailability.available'))}
                              </span>
                            ) : row.is_rate_limited ? (
                              <span
                                data-s-9a4bde4e4=""
                                className="views-admin-ops-components-ops-concurrency-card__text-16"
                              >
                                {
                                  <svg
                                    data-s-9a4bde4e4=""
                                    className="views-admin-ops-components-ops-concurrency-card__icon-3"
                                    fill="none"
                                    viewBox="0 0 24 24"
                                    stroke="currentColor"
                                  >
                                    {
                                      <path
                                        {...ui.dom({
                                          'data-s-9a4bde4e4': '',
                                          strokeLinecap: 'round',
                                          strokeLinejoin: 'round',
                                          strokeWidth: '2',
                                          d: 'M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z',
                                        })}
                                      />
                                    }
                                  </svg>
                                }{' '}
                                {ui.text($.formatDuration(row.rate_limit_remaining_sec || 0))}
                              </span>
                            ) : row.is_overloaded ? (
                              <span
                                data-s-9a4bde4e4=""
                                className="views-admin-ops-components-ops-concurrency-card__text-17"
                              >
                                {
                                  <svg
                                    data-s-9a4bde4e4=""
                                    className="views-admin-ops-components-ops-concurrency-card__icon-3"
                                    fill="none"
                                    viewBox="0 0 24 24"
                                    stroke="currentColor"
                                  >
                                    {
                                      <path
                                        {...ui.dom({
                                          'data-s-9a4bde4e4': '',
                                          strokeLinecap: 'round',
                                          strokeLinejoin: 'round',
                                          strokeWidth: '2',
                                          d: 'M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z',
                                        })}
                                      />
                                    }
                                  </svg>
                                }{' '}
                                {ui.text($.formatDuration(row.overload_remaining_sec || 0))}
                              </span>
                            ) : row.has_error ? (
                              <span
                                data-s-9a4bde4e4=""
                                className="views-admin-ops-components-ops-concurrency-card__text-17"
                              >
                                {
                                  <svg
                                    data-s-9a4bde4e4=""
                                    className="views-admin-ops-components-ops-concurrency-card__icon-3"
                                    fill="none"
                                    viewBox="0 0 24 24"
                                    stroke="currentColor"
                                  >
                                    {
                                      <path
                                        {...ui.dom({
                                          'data-s-9a4bde4e4': '',
                                          strokeLinecap: 'round',
                                          strokeLinejoin: 'round',
                                          strokeWidth: '2',
                                          d: 'M6 18L18 6M6 6l12 12',
                                        })}
                                      />
                                    }
                                  </svg>
                                }{' '}
                                {ui.text($.t('admin.ops.accountAvailability.accountError'))}
                              </span>
                            ) : (
                              <span
                                data-s-9a4bde4e4=""
                                className="views-admin-ops-components-ops-concurrency-card__text-18"
                              >
                                {ui.text($.t('admin.ops.accountAvailability.unavailable'))}
                              </span>
                            )}
                          </div>
                        }
                      </div>
                    }
                    {
                      <div
                        data-s-9a4bde4e4=""
                        className="views-admin-ops-components-ops-concurrency-card__panel-14"
                      >
                        {
                          <div
                            {...ui.dom({
                              'data-s-9a4bde4e4': '',
                              className: [
                                'views-admin-ops-components-ops-concurrency-card__panel-15',
                                $.getLoadBarClass(row.load_percentage),
                              ],
                              style: $.getLoadBarStyle(row.load_percentage),
                            })}
                          />
                        }
                      </div>
                    }
                    {row.waiting_in_queue > 0 ? (
                      <div
                        data-s-9a4bde4e4=""
                        className="views-admin-ops-components-ops-concurrency-card__panel-16"
                      >
                        {
                          <span
                            data-s-9a4bde4e4=""
                            className="views-admin-ops-components-ops-concurrency-card__text-6"
                          >
                            {ui.text(
                              $.t('admin.ops.concurrency.queued', {
                                count: row.waiting_in_queue,
                              }),
                            )}
                          </span>
                        }
                      </div>
                    ) : null}
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </div>
    )
  },
)
