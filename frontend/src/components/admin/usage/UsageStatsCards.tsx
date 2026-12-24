import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { AdminUsageStatsResponse } from '@/api/admin/usage'
import type { UsageStatsResponse } from '@/types'
import Icon from '@/components/icons/Icon'
import HelpTooltip from '@/components/common/HelpTooltip'
import { formatUsagePoints } from '@/utils/format'
import './UsageStatsCards.css'

import * as ui from '@/ui/view'

export default ui.view('UsageStatsCards', ['stats', 'showAverageDuration', 'adminStats'], [], [], (ctx) => {
  const props = ctx.defaults<{
    stats: (AdminUsageStatsResponse | UsageStatsResponse) | null
    showAccountCost?: boolean
    strikeStandardCost?: boolean
    showAverageDuration?: boolean
    adminStats?: AdminUsageStatsResponse | null
  }>({
    showAccountCost: true,
    strikeStandardCost: false,
    showAverageDuration: true,
  })

  const { t } = useI18n()

  const totalAccountCost = computed(() => {
    const stats = props.stats as (AdminUsageStatsResponse & { total_account_cost?: number }) | null
    return stats?.total_account_cost ?? null
  })
  const showAccountCost = computed(() => props.showAccountCost)
  const strikeStandardCost = computed(() => props.strikeStandardCost)

  // 缓存读取占全部输入侧 Token 的比例；口径与 Token 趋势图保持一致。
  const cacheReadRatio = computed(() => {
    const input = Math.max(0, props.stats?.total_input_tokens || 0)
    const creation = Math.max(0, props.stats?.total_cache_creation_tokens || 0)
    const read = Math.max(0, props.stats?.total_cache_read_tokens || 0)
    const promptTotal = input + creation + read
    return promptTotal > 0 ? `${((read / promptTotal) * 100).toFixed(2)}%` : '0.00%'
  })

  const formatDuration = (ms: number) => (ms < 1000 ? `${ms.toFixed(0)}ms` : `${(ms / 1000).toFixed(2)}s`)

  const formatTokens = (value: number) => {
    if (value >= 1e9) return (value / 1e9).toFixed(2) + 'B'
    if (value >= 1e6) return (value / 1e6).toFixed(2) + 'M'
    if (value >= 1e3) return (value / 1e3).toFixed(2) + 'K'
    return value.toLocaleString()
  }

  const cacheLabel = () => t('usage.cacheTotal')
  const cacheDetailLabel = () => t('usage.cacheBreakdown')

  const $ = ui.bindings({
    t,
    formatTokens,
    cacheLabel,
    cacheDetailLabel,
    cacheReadRatio,
    formatPoints: formatUsagePoints,
    totalAccountCost,
    showAccountCost,
    strikeStandardCost,
    formatDuration,
  })
  return () => (
    <div data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__panel">
      {
        <div data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__panel-2 card">
          {
            <div data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__panel-3">
              {<Icon {...ui.props({ 'data-s-95ac0940c': '', name: 'document', size: 'md' })} />}
            </div>
          }
          {
            <div data-s-95ac0940c="">
              {
                <p data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__description">
                  {ui.text($.t('usage.totalRequests'))}
                </p>
              }
              {
                <p data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__description-2">
                  {ui.text(ctx.props.stats?.total_requests?.toLocaleString() || '0')}
                </p>
              }
              {
                <p data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__description-3">
                  {ui.text($.t('usage.inSelectedRange'))}
                </p>
              }
              {ctx.props.adminStats ? (
                <p data-s-95ac0940c="" className="admin-usage-hint">
                  {ui.text($.t('usage.adminUsage'))}
                  {': '}
                  {ui.text(ctx.props.adminStats.total_requests?.toLocaleString() || '0')}
                </p>
              ) : null}
            </div>
          }
        </div>
      }
      {
        <div data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__panel-2 card">
          {
            <div data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__panel-4">
              {
                <svg
                  data-s-95ac0940c=""
                  className="components-admin-usage-usage-stats-cards__icon"
                  fill="none"
                  stroke="currentColor"
                  viewBox="0 0 24 24"
                >
                  {
                    <path
                      {...ui.dom({
                        'data-s-95ac0940c': '',
                        strokeLinecap: 'round',
                        strokeLinejoin: 'round',
                        strokeWidth: '2',
                        d: 'm21 7.5-9-5.25L3 7.5m18 0-9 5.25m9-5.25v9l-9 5.25M3 7.5l9 5.25M3 7.5v9l9 5.25m0-9v9',
                      })}
                    />
                  }
                </svg>
              }
            </div>
          }
          {
            <div data-s-95ac0940c="">
              {
                <p data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__description">
                  {ui.text($.t('usage.totalTokens'))}
                </p>
              }
              {
                <p data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__description-2">
                  {ui.text($.formatTokens(ctx.props.stats?.total_tokens || 0))}
                </p>
              }
              {ctx.props.adminStats ? (
                <p data-s-95ac0940c="" className="admin-usage-hint">
                  {ui.text($.t('usage.adminUsage'))}
                  {': '}
                  {ui.text($.formatTokens(ctx.props.adminStats.total_tokens || 0))}
                </p>
              ) : null}
              {
                <p data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__description-4">
                  {
                    <span data-s-95ac0940c="">
                      {ui.text($.t('usage.in'))}
                      {': '}
                      {ui.text($.formatTokens(ctx.props.stats?.total_input_tokens || 0))}
                    </span>
                  }
                  {<span data-s-95ac0940c="">{'/'}</span>}
                  {
                    <span data-s-95ac0940c="">
                      {ui.text($.t('usage.out'))}
                      {': '}
                      {ui.text($.formatTokens(ctx.props.stats?.total_output_tokens || 0))}
                    </span>
                  }
                  {<span data-s-95ac0940c="">{'/'}</span>}
                  {
                    <span data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__text">
                      {
                        <span data-s-95ac0940c="">
                          {ui.text($.cacheLabel())}
                          {': '}
                          {ui.text($.formatTokens(ctx.props.stats?.total_cache_tokens || 0))}
                        </span>
                      }
                      {
                        <HelpTooltip
                          {...ui.props({
                            'data-s-95ac0940c': '',
                            widthClass: 'w-64',
                            slots: {
                              trigger: () => (
                                <svg
                                  data-s-95ac0940c=""
                                  className="components-admin-usage-usage-stats-cards__icon-2"
                                  fill="none"
                                  stroke="currentColor"
                                  viewBox="0 0 24 24"
                                >
                                  {
                                    <path
                                      {...ui.dom({
                                        'data-s-95ac0940c': '',
                                        strokeLinecap: 'round',
                                        strokeLinejoin: 'round',
                                        strokeWidth: '2',
                                        d: 'M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z',
                                      })}
                                    />
                                  }
                                </svg>
                              ),
                            },
                          })}
                        >
                          {
                            <span data-s-95ac0940c="" className="usage-cache-popover">
                              {
                                <span
                                  data-s-95ac0940c=""
                                  className="components-admin-usage-usage-stats-cards__text-3"
                                >
                                  {ui.text($.cacheDetailLabel())}
                                </span>
                              }
                              {
                                <span
                                  data-s-95ac0940c=""
                                  className="components-admin-usage-usage-stats-cards__text-4"
                                >
                                  {
                                    <span data-s-95ac0940c="">
                                      {ui.text($.t('usage.cacheCreationTokensLabel'))}
                                    </span>
                                  }
                                  {
                                    <span
                                      data-s-95ac0940c=""
                                      className="components-admin-usage-usage-stats-cards__text-5"
                                    >
                                      {ui.text(
                                        $.formatTokens(ctx.props.stats?.total_cache_creation_tokens || 0),
                                      )}
                                    </span>
                                  }
                                </span>
                              }
                              {
                                <span
                                  data-s-95ac0940c=""
                                  className="components-admin-usage-usage-stats-cards__text-6"
                                >
                                  {
                                    <span data-s-95ac0940c="">
                                      {ui.text($.t('usage.cacheReadTokensLabel'))}
                                    </span>
                                  }
                                  {
                                    <span
                                      data-s-95ac0940c=""
                                      className="components-admin-usage-usage-stats-cards__text-5"
                                    >
                                      {ui.text($.formatTokens(ctx.props.stats?.total_cache_read_tokens || 0))}
                                    </span>
                                  }
                                </span>
                              }
                              {
                                <span
                                  data-s-95ac0940c=""
                                  className="components-admin-usage-usage-stats-cards__text-6"
                                >
                                  {<span data-s-95ac0940c="">{ui.text($.t('usage.cacheReadRatio'))}</span>}
                                  {
                                    <span
                                      data-s-95ac0940c=""
                                      className="components-admin-usage-usage-stats-cards__text-5"
                                    >
                                      {ui.text($.cacheReadRatio)}
                                    </span>
                                  }
                                </span>
                              }
                            </span>
                          }
                        </HelpTooltip>
                      }
                    </span>
                  }
                </p>
              }
            </div>
          }
        </div>
      }
      {
        <div data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__panel-2 card">
          {
            <div data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__panel-5">
              {<Icon {...ui.props({ 'data-s-95ac0940c': '', name: 'dollar', size: 'md' })} />}
            </div>
          }
          {
            <div data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__panel-6">
              {
                <p data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__description">
                  {ui.text($.t('usage.totalCost'))}
                </p>
              }
              {
                <p data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__description-5">
                  {ui.text($.formatPoints(ctx.props.stats?.total_actual_cost || 0))}
                </p>
              }
              {ctx.props.adminStats ? (
                <p data-s-95ac0940c="" className="admin-usage-hint">
                  {ui.text($.t('usage.adminUsage'))}
                  {': '}
                  {ui.text($.formatPoints(ctx.props.adminStats.total_actual_cost || 0))}
                </p>
              ) : null}
              {
                <p data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__description-3">
                  {$.showAccountCost && $.totalAccountCost != null ? (
                    <>
                      {
                        <span
                          data-s-95ac0940c=""
                          className="components-admin-usage-usage-stats-cards__text-7"
                        >
                          {ui.text($.t('usage.accountCost'))}
                          {' $'}
                          {ui.text($.totalAccountCost.toFixed(4))}
                        </span>
                      }
                      {<span data-s-95ac0940c="">{' · '}</span>}
                    </>
                  ) : null}
                  {
                    <span data-s-95ac0940c="">
                      {ui.text($.t('usage.standardCost'))}{' '}
                      {
                        <span
                          {...ui.dom({
                            'data-s-95ac0940c': '',
                            className: {
                              'components-admin-usage-usage-stats-cards__text-8': $.strikeStandardCost,
                            },
                          })}
                        >
                          {'$'}
                          {ui.text((ctx.props.stats?.total_cost || 0).toFixed(4))}
                        </span>
                      }
                    </span>
                  }
                </p>
              }
            </div>
          }
        </div>
      }
      {ctx.props.showAverageDuration ? (
        <div data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__panel-2 card">
          {
            <div data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__panel-7">
              {<Icon {...ui.props({ 'data-s-95ac0940c': '', name: 'clock', size: 'md' })} />}
            </div>
          }
          {
            <div data-s-95ac0940c="">
              {
                <p data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__description">
                  {ui.text($.t('usage.avgDuration'))}
                </p>
              }
              {
                <p data-s-95ac0940c="" className="components-admin-usage-usage-stats-cards__description-2">
                  {ui.text($.formatDuration(ctx.props.stats?.average_duration_ms || 0))}
                </p>
              }
            </div>
          }
        </div>
      ) : null}
    </div>
  )
})
