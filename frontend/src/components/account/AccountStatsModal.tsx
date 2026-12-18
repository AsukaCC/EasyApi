import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { ref, watch, computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import D3LineChart from '@/components/charts/d3/D3LineChart'
import ModelDistributionChart from '@/components/charts/ModelDistributionChart'
import EndpointDistributionChart from '@/components/charts/EndpointDistributionChart'
import Icon from '@/components/icons/Icon'
import { useThemeColors } from '@/composables/useThemeColors'
import { adminAPI } from '@/api/admin'
import type { Account, AccountUsageStatsResponse } from '@/types'
import { formatPoints, formatUSD } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view('AccountStatsModal', ['show', 'account'], ['onClose'], ['show'], (ctx) => {
  const { t } = useI18n()

  const props = ctx.inputs<{
    show: boolean
    account: Account | null
  }>()

  const emit = ctx.events<{
    (e: 'close'): void
  }>()

  const loading = ref(false)
  const stats = ref<AccountUsageStatsResponse | null>(null)

  const themeColors = useThemeColors()

  const chartColors = computed(() => ({
    text: themeColors.value.textTertiary,
    grid: themeColors.value.grid,
  }))

  // Line chart data
  const trendChartData = computed(() => {
    if (!stats.value?.history?.length) return null

    return {
      labels: stats.value.history.map((h) => h.label),
      datasets: [
        {
          label: t('usage.accountBilled'),
          data: stats.value.history.map((h) => h.account_cost),
          unit: 'usd',
          borderColor: '#3b82f6',
          backgroundColor: 'rgba(59, 130, 246, 0.1)',
          fill: true,
          tension: 0.3,
          yAxisID: 'y',
        },
        {
          label: t('usage.userBilled'),
          data: stats.value.history.map((h) => h.actual_cost),
          unit: 'points',
          borderColor: '#10b981',
          backgroundColor: 'rgba(16, 185, 129, 0.08)',
          fill: false,
          tension: 0.3,
          borderDash: [5, 5],
          yAxisID: 'y',
        },
        {
          label: t('admin.accounts.stats.requests'),
          data: stats.value.history.map((h) => h.requests),
          unit: 'count',
          borderColor: '#f97316',
          backgroundColor: 'rgba(249, 115, 22, 0.1)',
          fill: false,
          tension: 0.3,
          yAxisID: 'y1',
        },
      ],
    }
  })

  // Line chart options with dual Y-axis
  const lineChartOptions = computed(() => ({
    responsive: true,
    maintainAspectRatio: false,
    interaction: {
      intersect: false,
      mode: 'index' as const,
    },
    plugins: {
      legend: {
        position: 'top' as const,
        labels: {
          color: chartColors.value.text,
          usePointStyle: true,
          pointStyle: 'circle',
          padding: 15,
          font: {
            size: 11,
          },
        },
      },
      tooltip: {
        callbacks: {
          label: (context: any) => {
            const label = context.dataset.label || ''
            const value = context.raw
            if (context.dataset.unit === 'usd') {
              return `${label}: ${formatUSD(value)}`
            }
            if (context.dataset.unit === 'points') {
              return `${label}: ${formatPoints(value)}`
            }
            return `${label}: ${formatNumber(value)}`
          },
        },
      },
    },
    scales: {
      x: {
        grid: {
          color: chartColors.value.grid,
        },
        ticks: {
          color: chartColors.value.text,
          font: {
            size: 10,
          },
          maxRotation: 45,
          minRotation: 0,
        },
      },
      y: {
        type: 'linear' as const,
        display: true,
        position: 'left' as const,
        grid: {
          color: chartColors.value.grid,
        },
        ticks: {
          color: '#3b82f6',
          font: {
            size: 10,
          },
          callback: (value: string | number) => formatNumber(Number(value)),
        },
        title: {
          display: true,
          text: t('admin.accounts.stats.costAndPoints'),
          color: '#3b82f6',
          font: {
            size: 11,
          },
        },
      },
      y1: {
        type: 'linear' as const,
        display: true,
        position: 'right' as const,
        grid: {
          drawOnChartArea: false,
        },
        ticks: {
          color: '#f97316',
          font: {
            size: 10,
          },
          callback: (value: string | number) => formatNumber(Number(value)),
        },
        title: {
          display: true,
          text: t('admin.accounts.stats.requests'),
          color: '#f97316',
          font: {
            size: 11,
          },
        },
      },
    },
  }))

  // Load stats when modal opens
  watch(
    () => props.show,
    async (newVal) => {
      if (newVal && props.account) {
        await loadStats()
      } else {
        stats.value = null
      }
    },
  )

  const loadStats = async () => {
    if (!props.account) return

    loading.value = true
    try {
      stats.value = await adminAPI.accounts.getStats(props.account.id, 30)
    } catch (error) {
      console.error('Failed to load account stats:', error)
      stats.value = null
    } finally {
      loading.value = false
    }
  }

  const handleClose = () => {
    emit('close')
  }

  // Format helpers
  const formatCost = (value: number): string => {
    if (value >= 1000) {
      return (value / 1000).toFixed(2) + 'K'
    } else if (value >= 1) {
      return value.toFixed(2)
    } else if (value >= 0.01) {
      return value.toFixed(3)
    }
    return value.toFixed(4)
  }

  const formatNumber = (value: number): string => {
    if (value >= 1_000_000) {
      return (value / 1_000_000).toFixed(2) + 'M'
    } else if (value >= 1_000) {
      return (value / 1_000).toFixed(2) + 'K'
    }
    return value.toLocaleString()
  }

  const formatTokens = (value: number): string => {
    if (value >= 1_000_000_000) {
      return `${(value / 1_000_000_000).toFixed(2)}B`
    } else if (value >= 1_000_000) {
      return `${(value / 1_000_000).toFixed(2)}M`
    } else if (value >= 1_000) {
      return `${(value / 1_000).toFixed(2)}K`
    }
    return value.toLocaleString()
  }

  const formatDuration = (ms: number): string => {
    if (ms >= 1000) {
      return `${(ms / 1000).toFixed(2)}s`
    }
    return `${Math.round(ms)}ms`
  }

  const $ = ui.bindings({
    t,
    handleClose,
    loading,
    formatCost,
    stats,
    formatPoints,
    formatNumber,
    formatTokens,
    formatDuration,
    trendChartData,
    lineChartOptions,
  })
  return () => (
    <BaseDialog
      {...ui.props({
        show: ctx.props.show,
        title: $.t('admin.accounts.usageStatistics'),
        width: 'extra-wide',
        onClose: $.handleClose,
        slots: {
          footer: () => (
            <div className="components-account-account-stats-modal__panel-32">
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'ghost',
                    onClick: $.handleClose,
                    className: 'components-account-account-stats-modal__action',
                  })}
                >
                  {ui.text($.t('common.close'))}
                </LiquidButton>
              }
            </div>
          ),
        },
      })}
    >
      {
        <div className="components-account-account-stats-modal__panel">
          {ctx.props.account ? (
            <div className="components-account-account-stats-modal__panel-2">
              {
                <div className="components-account-account-stats-modal__panel-3">
                  {
                    <div className="components-account-account-stats-modal__panel-4">
                      {
                        <Icon
                          {...ui.props({
                            name: 'chartBar',
                            size: 'md',
                            className: 'components-account-account-stats-modal__icon',
                            strokeWidth: 2,
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <div className="components-account-account-stats-modal__panel-5">
                          {ui.text(ctx.props.account.name)}
                        </div>
                      }
                      {
                        <div className="components-account-account-stats-modal__panel-6">
                          {ui.text($.t('admin.accounts.last30DaysUsage'))}
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <span
                  {...ui.dom({
                    className: [
                      'components-account-account-stats-modal__text-6',
                      ctx.props.account.status === 'active'
                        ? 'components-account-account-stats-modal__text-8'
                        : 'components-account-account-stats-modal__text-9',
                    ],
                  })}
                >
                  {ui.text(ctx.props.account.status)}
                </span>
              }
            </div>
          ) : null}
          {$.loading ? (
            <LoadingState
              {...ui.props({
                variant: 'section',
                className: 'components-account-account-stats-modal__panel-7',
              })}
            />
          ) : $.stats ? (
            <>
              {
                <div className="components-account-account-stats-modal__panel-8">
                  {
                    <div className="components-account-account-stats-modal__panel-9 card">
                      {
                        <div className="components-account-account-stats-modal__panel-10">
                          {
                            <span className="components-account-account-stats-modal__text">
                              {ui.text($.t('admin.accounts.stats.totalCost'))}
                            </span>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-11">
                              {
                                <svg
                                  className="components-account-account-stats-modal__icon-2"
                                  fill="none"
                                  viewBox="0 0 24 24"
                                  stroke="currentColor"
                                >
                                  {
                                    <path
                                      {...ui.dom({
                                        strokeLinecap: 'round',
                                        strokeLinejoin: 'round',
                                        strokeWidth: '2',
                                        d: 'M12 8c-1.657 0-3 .895-3 2s1.343 2 3 2 3 .895 3 2-1.343 2-3 2m0-8c1.11 0 2.08.402 2.599 1M12 8V7m0 1v8m0 0v1m0-1c-1.11 0-2.08-.402-2.599-1M21 12a9 9 0 11-18 0 9 9 0 0118 0z',
                                      })}
                                    />
                                  }
                                </svg>
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <p className="components-account-account-stats-modal__description">
                          {' $'}
                          {ui.text($.formatCost($.stats.summary.total_cost))}
                        </p>
                      }
                      {
                        <p className="components-account-account-stats-modal__description-2">
                          {ui.text($.t('admin.accounts.stats.accumulatedCost'))}{' '}
                          {
                            <span className="components-account-account-stats-modal__text-2">
                              {' ('}
                              {ui.text($.t('usage.userBilled'))}
                              {': '}
                              {ui.text($.formatPoints($.stats.summary.total_user_cost))}
                              {' · '}
                              {ui.text($.t('admin.accounts.stats.standardCost'))}
                              {': $'}
                              {ui.text($.formatCost($.stats.summary.total_standard_cost))}
                              {') '}
                            </span>
                          }
                        </p>
                      }
                    </div>
                  }
                  {
                    <div className="components-account-account-stats-modal__panel-12 card">
                      {
                        <div className="components-account-account-stats-modal__panel-10">
                          {
                            <span className="components-account-account-stats-modal__text">
                              {ui.text($.t('admin.accounts.stats.totalRequests'))}
                            </span>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-13">
                              {
                                <Icon
                                  {...ui.props({
                                    name: 'bolt',
                                    size: 'sm',
                                    className: 'components-account-account-stats-modal__icon-3',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <p className="components-account-account-stats-modal__description">
                          {ui.text($.formatNumber($.stats.summary.total_requests))}
                        </p>
                      }
                      {
                        <p className="components-account-account-stats-modal__description-2">
                          {ui.text($.t('admin.accounts.stats.totalCalls'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div className="components-account-account-stats-modal__panel-14 card">
                      {
                        <div className="components-account-account-stats-modal__panel-10">
                          {
                            <span className="components-account-account-stats-modal__text">
                              {ui.text($.t('admin.accounts.stats.avgDailyCost'))}
                            </span>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-15">
                              {
                                <Icon
                                  {...ui.props({
                                    name: 'calculator',
                                    size: 'sm',
                                    className: 'components-account-account-stats-modal__icon-4',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <p className="components-account-account-stats-modal__description">
                          {' $'}
                          {ui.text($.formatCost($.stats.summary.avg_daily_cost))}
                        </p>
                      }
                      {
                        <p className="components-account-account-stats-modal__description-2">
                          {ui.text(
                            $.t('admin.accounts.stats.basedOnActualDays', {
                              days: $.stats.summary.actual_days_used,
                            }),
                          )}{' '}
                          {
                            <span className="components-account-account-stats-modal__text-2">
                              {' ('}
                              {ui.text($.t('usage.userBilled'))}
                              {': '}
                              {ui.text($.formatPoints($.stats.summary.avg_daily_user_cost))}
                              {') '}
                            </span>
                          }
                        </p>
                      }
                    </div>
                  }
                  {
                    <div className="components-account-account-stats-modal__panel-16 card">
                      {
                        <div className="components-account-account-stats-modal__panel-10">
                          {
                            <span className="components-account-account-stats-modal__text">
                              {ui.text($.t('admin.accounts.stats.avgDailyRequests'))}
                            </span>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-17">
                              {
                                <svg
                                  className="components-account-account-stats-modal__icon-5"
                                  fill="none"
                                  viewBox="0 0 24 24"
                                  stroke="currentColor"
                                >
                                  {
                                    <path
                                      {...ui.dom({
                                        strokeLinecap: 'round',
                                        strokeLinejoin: 'round',
                                        strokeWidth: '2',
                                        d: 'M7 12l3-3 3 3 4-4M8 21l4-4 4 4M3 4h18M4 4h16v12a1 1 0 01-1 1H5a1 1 0 01-1-1V4z',
                                      })}
                                    />
                                  }
                                </svg>
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <p className="components-account-account-stats-modal__description">
                          {ui.text($.formatNumber(Math.round($.stats.summary.avg_daily_requests)))}
                        </p>
                      }
                      {
                        <p className="components-account-account-stats-modal__description-2">
                          {ui.text($.t('admin.accounts.stats.avgDailyUsage'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="components-account-account-stats-modal__panel-18">
                  {
                    <div className="components-account-account-stats-modal__panel-19 card">
                      {
                        <div className="components-account-account-stats-modal__panel-20">
                          {
                            <div className="components-account-account-stats-modal__panel-21">
                              {
                                <svg
                                  className="components-account-account-stats-modal__icon-6"
                                  fill="none"
                                  viewBox="0 0 24 24"
                                  stroke="currentColor"
                                >
                                  {
                                    <path
                                      {...ui.dom({
                                        strokeLinecap: 'round',
                                        strokeLinejoin: 'round',
                                        strokeWidth: '2',
                                        d: 'M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z',
                                      })}
                                    />
                                  }
                                </svg>
                              }
                            </div>
                          }
                          {
                            <span className="components-account-account-stats-modal__text-3">
                              {ui.text($.t('admin.accounts.stats.todayOverview'))}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div className="components-account-account-stats-modal__panel-22">
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('usage.accountBilled'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {'$'}
                                  {ui.text($.formatCost($.stats.summary.today?.cost || 0))}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('usage.userBilled'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {ui.text($.formatPoints($.stats.summary.today?.user_cost || 0))}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('admin.accounts.stats.requests'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {ui.text($.formatNumber($.stats.summary.today?.requests || 0))}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('admin.accounts.stats.tokens'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {ui.text($.formatTokens($.stats.summary.today?.tokens || 0))}
                                </span>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="components-account-account-stats-modal__panel-19 card">
                      {
                        <div className="components-account-account-stats-modal__panel-20">
                          {
                            <div className="components-account-account-stats-modal__panel-24">
                              {
                                <Icon
                                  {...ui.props({
                                    name: 'fire',
                                    size: 'sm',
                                    className: 'components-account-account-stats-modal__icon-7',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <span className="components-account-account-stats-modal__text-3">
                              {ui.text($.t('admin.accounts.stats.highestCostDay'))}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div className="components-account-account-stats-modal__panel-22">
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('admin.accounts.stats.date'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {ui.text($.stats.summary.highest_cost_day?.label || '-')}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('usage.accountBilled'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-4">
                                  {'$'}
                                  {ui.text($.formatCost($.stats.summary.highest_cost_day?.cost || 0))}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('usage.userBilled'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {ui.text($.formatPoints($.stats.summary.highest_cost_day?.user_cost || 0))}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('admin.accounts.stats.requests'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {ui.text($.formatNumber($.stats.summary.highest_cost_day?.requests || 0))}
                                </span>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="components-account-account-stats-modal__panel-19 card">
                      {
                        <div className="components-account-account-stats-modal__panel-20">
                          {
                            <div className="components-account-account-stats-modal__panel-25">
                              {
                                <Icon
                                  {...ui.props({
                                    name: 'trendingUp',
                                    size: 'sm',
                                    className: 'components-account-account-stats-modal__icon-8',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <span className="components-account-account-stats-modal__text-3">
                              {ui.text($.t('admin.accounts.stats.highestRequestDay'))}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div className="components-account-account-stats-modal__panel-22">
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('admin.accounts.stats.date'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {ui.text($.stats.summary.highest_request_day?.label || '-')}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('admin.accounts.stats.requests'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-5">
                                  {ui.text(
                                    $.formatNumber($.stats.summary.highest_request_day?.requests || 0),
                                  )}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('usage.accountBilled'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {'$'}
                                  {ui.text($.formatCost($.stats.summary.highest_request_day?.cost || 0))}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('usage.userBilled'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {ui.text(
                                    $.formatPoints($.stats.summary.highest_request_day?.user_cost || 0),
                                  )}
                                </span>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="components-account-account-stats-modal__panel-18">
                  {
                    <div className="components-account-account-stats-modal__panel-19 card">
                      {
                        <div className="components-account-account-stats-modal__panel-20">
                          {
                            <div className="components-account-account-stats-modal__panel-26">
                              {
                                <Icon
                                  {...ui.props({
                                    name: 'cube',
                                    size: 'sm',
                                    className: 'components-account-account-stats-modal__icon-9',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <span className="components-account-account-stats-modal__text-3">
                              {ui.text($.t('admin.accounts.stats.accumulatedTokens'))}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div className="components-account-account-stats-modal__panel-22">
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('admin.accounts.stats.totalTokens'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {ui.text($.formatTokens($.stats.summary.total_tokens))}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('admin.accounts.stats.dailyAvgTokens'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {ui.text($.formatTokens(Math.round($.stats.summary.avg_daily_tokens)))}
                                </span>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="components-account-account-stats-modal__panel-19 card">
                      {
                        <div className="components-account-account-stats-modal__panel-20">
                          {
                            <div className="components-account-account-stats-modal__panel-27">
                              {
                                <Icon
                                  {...ui.props({
                                    name: 'bolt',
                                    size: 'sm',
                                    className: 'components-account-account-stats-modal__icon-10',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <span className="components-account-account-stats-modal__text-3">
                              {ui.text($.t('admin.accounts.stats.performance'))}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div className="components-account-account-stats-modal__panel-22">
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('admin.accounts.stats.avgResponseTime'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {ui.text($.formatDuration($.stats.summary.avg_duration_ms))}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('admin.accounts.stats.daysActive'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {ui.text($.stats.summary.actual_days_used)}
                                  {' / '}
                                  {ui.text($.stats.summary.days)}
                                </span>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="components-account-account-stats-modal__panel-19 card">
                      {
                        <div className="components-account-account-stats-modal__panel-20">
                          {
                            <div className="components-account-account-stats-modal__panel-28">
                              {
                                <Icon
                                  {...ui.props({
                                    name: 'clipboard',
                                    size: 'sm',
                                    className: 'components-account-account-stats-modal__icon-11',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <span className="components-account-account-stats-modal__text-3">
                              {ui.text($.t('admin.accounts.stats.recentActivity'))}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div className="components-account-account-stats-modal__panel-22">
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('admin.accounts.stats.todayRequests'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {ui.text($.formatNumber($.stats.summary.today?.requests || 0))}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('admin.accounts.stats.todayTokens'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {ui.text($.formatTokens($.stats.summary.today?.tokens || 0))}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('usage.accountBilled'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {'$'}
                                  {ui.text($.formatCost($.stats.summary.today?.cost || 0))}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="components-account-account-stats-modal__panel-23">
                              {
                                <span className="components-account-account-stats-modal__panel-6">
                                  {ui.text($.t('usage.userBilled'))}
                                </span>
                              }
                              {
                                <span className="components-account-account-stats-modal__text-3">
                                  {ui.text($.formatPoints($.stats.summary.today?.user_cost || 0))}
                                </span>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="components-account-account-stats-modal__panel-19 card">
                  {
                    <h3 className="components-account-account-stats-modal__heading">
                      {ui.text($.t('admin.accounts.stats.usageTrend'))}
                    </h3>
                  }
                  {
                    <div className="components-account-account-stats-modal__panel-29">
                      {$.trendChartData ? (
                        <D3LineChart {...ui.props({ data: $.trendChartData, options: $.lineChartOptions })} />
                      ) : (
                        <div className="components-account-account-stats-modal__panel-30">
                          {ui.text($.t('admin.dashboard.noDataAvailable'))}
                        </div>
                      )}
                    </div>
                  }
                </div>
              }
              {<ModelDistributionChart {...ui.props({ modelStats: $.stats.models, loading: false })} />}
              {
                <EndpointDistributionChart
                  {...ui.props({
                    endpointStats: $.stats.endpoints || [],
                    loading: false,
                    title: $.t('usage.inboundEndpoint'),
                  })}
                />
              }
              {
                <EndpointDistributionChart
                  {...ui.props({
                    endpointStats: $.stats.upstream_endpoints || [],
                    loading: false,
                    title: $.t('usage.upstreamEndpoint'),
                  })}
                />
              }
            </>
          ) : !$.loading ? (
            <div className="components-account-account-stats-modal__panel-31">
              {
                <Icon
                  {...ui.props({
                    name: 'chartBar',
                    size: 'xl',
                    className: 'components-account-account-stats-modal__icon-12',
                    strokeWidth: 1.5,
                  })}
                />
              }
              {
                <p className="components-account-account-stats-modal__description-3">
                  {ui.text($.t('admin.accounts.stats.noData'))}
                </p>
              }
            </div>
          ) : null}
        </div>
      }
    </BaseDialog>
  )
})
