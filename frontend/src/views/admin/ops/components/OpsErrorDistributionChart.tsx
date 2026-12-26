import { useInitialLoading, usePageLoading } from '@/composables/usePageLoading'
import LoadingState from '@/components/common/LoadingState'
import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { OpsErrorDistributionResponse } from '@/api/admin/ops'
import type { ChartState } from '../types'
import HelpTooltip from '@/components/common/HelpTooltip'
import EmptyState from '@/components/common/EmptyState'
import D3DonutChart from '@/components/charts/d3/D3DonutChart'

import * as ui from '@/ui/view'

export default ui.view(
  'OpsErrorDistributionChart',
  ['data', 'loading'],
  ['onOpenDetails'],
  ['loading'],
  (ctx) => {
    interface Props {
      data: OpsErrorDistributionResponse | null
      loading: boolean
    }

    const props = ctx.inputs<Props>()
    const emit = ctx.events<{
      (e: 'openDetails'): void
    }>()
    const { t } = useI18n()

    const isDarkMode = computed(() => document.documentElement.classList.contains('dark'))
    const colors = computed(() => ({
      blue: '#3b82f6',
      red: '#ef4444',
      orange: '#f59e0b',
      gray: '#9ca3af',
      text: isDarkMode.value ? '#9ca3af' : '#71717a',
    }))

    const totalSlaErrors = computed(() =>
      (props.data?.items ?? []).reduce((total, item) => total + Number(item.sla || 0), 0),
    )

    const hasData = computed(() => totalSlaErrors.value > 0)

    const initial = useInitialLoading(() => props.loading)
    usePageLoading(() => props.loading)
    const state = computed<ChartState>(() => {
      if (hasData.value) return 'ready'
      if (initial.value) return 'loading'
      return 'empty'
    })

    interface ErrorCategory {
      label: string
      count: number
      color: string
    }

    const categories = computed<ErrorCategory[]>(() => {
      if (!props.data) return []

      let upstream = 0 // 502, 503, 504
      let client = 0 // 4xx
      let system = 0 // 500
      let other = 0

      for (const item of props.data.items || []) {
        const code = Number(item.status_code || 0)
        const count = Number(item.sla || 0)
        if (!Number.isFinite(code) || !Number.isFinite(count)) continue

        if ([502, 503, 504].includes(code)) upstream += count
        else if (code >= 400 && code < 500) client += count
        else if (code === 500) system += count
        else other += count
      }

      const out: ErrorCategory[] = []
      if (upstream > 0)
        out.push({ label: t('admin.ops.upstream'), count: upstream, color: colors.value.orange })
      if (client > 0) out.push({ label: t('admin.ops.client'), count: client, color: colors.value.blue })
      if (system > 0) out.push({ label: t('admin.ops.system'), count: system, color: colors.value.red })
      if (other > 0) out.push({ label: t('admin.ops.other'), count: other, color: colors.value.gray })
      return out
    })

    const topReason = computed(() => {
      if (categories.value.length === 0) return null
      return categories.value.reduce((prev, cur) => (cur.count > prev.count ? cur : prev))
    })

    const chartData = computed(() => {
      if (!hasData.value || categories.value.length === 0) return null
      return {
        labels: categories.value.map((c) => c.label),
        datasets: [
          {
            data: categories.value.map((c) => c.count),
            backgroundColor: categories.value.map((c) => c.color),
            borderWidth: 0,
          },
        ],
      }
    })

    const options = computed(() => ({
      responsive: true,
      maintainAspectRatio: false,
      plugins: {
        legend: { display: false },
        tooltip: {
          backgroundColor: isDarkMode.value ? '#1b1b1f' : '#ffffff',
          titleColor: isDarkMode.value ? '#f3f4f6' : '#09090b',
          bodyColor: isDarkMode.value ? '#d1d5db' : '#3f3f46',
        },
      },
    }))

    const $ = ui.bindings({ t, state, emit, chartData, options, topReason, categories })
    return () => (
      <div className="views-admin-ops-components-ops-error-distribution-chart__panel card-body">
        {
          <div className="views-admin-ops-components-ops-error-distribution-chart__panel-2">
            {
              <h3 className="views-admin-ops-components-ops-error-distribution-chart__heading">
                {
                  <svg
                    className="views-admin-ops-components-ops-error-distribution-chart__icon"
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
                          d: 'M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z',
                        })}
                      />
                    }
                  </svg>
                }{' '}
                {ui.text($.t('admin.ops.errorDistribution'))}{' '}
                {<HelpTooltip {...ui.props({ content: $.t('admin.ops.tooltips.errorDistribution') })} />}
              </h3>
            }
            {
              <LiquidButton
                {...ui.props({
                  variant: 'ghost',
                  type: 'button',
                  className: 'views-admin-ops-components-ops-error-distribution-chart__action',
                  disabled: $.state !== 'ready',
                  title: $.t('admin.ops.errorTrend'),
                  onClick: () => {
                    $.emit('openDetails')
                  },
                })}
              >
                {ui.text($.t('admin.ops.requestDetails.details'))}
              </LiquidButton>
            }
          </div>
        }
        {
          <div className="views-admin-ops-components-ops-error-distribution-chart__panel-3">
            {$.state === 'ready' && $.chartData ? (
              <div className="views-admin-ops-components-ops-error-distribution-chart__panel-4">
                {
                  <div className="views-admin-ops-components-ops-error-distribution-chart__panel-5">
                    {
                      <D3DonutChart
                        {...ui.props({
                          data: $.chartData,
                          options: {
                            ...$.options,
                            cutout: '65%',
                          },
                        })}
                      />
                    }
                  </div>
                }
                {
                  <div className="views-admin-ops-components-ops-error-distribution-chart__panel-6">
                    {$.topReason ? (
                      <div className="views-admin-ops-components-ops-error-distribution-chart__panel-7">
                        {ui.text($.t('admin.ops.top'))}
                        {': '}
                        {
                          <span
                            {...ui.dom({
                              style: {
                                color: $.topReason.color,
                              },
                            })}
                          >
                            {ui.text($.topReason.label)}
                          </span>
                        }
                      </div>
                    ) : null}
                    {
                      <div className="views-admin-ops-components-ops-error-distribution-chart__panel-8">
                        {ui.list($.categories, (item) => (
                          <div
                            key={item.label}
                            className="views-admin-ops-components-ops-error-distribution-chart__panel-9"
                          >
                            {
                              <span
                                {...ui.dom({
                                  className: 'views-admin-ops-components-ops-error-distribution-chart__text',
                                  style: {
                                    backgroundColor: item.color,
                                  },
                                })}
                              />
                            }
                            {
                              <span className="views-admin-ops-components-ops-error-distribution-chart__text-2">
                                {ui.text(item.label)} {ui.text(item.count)}
                              </span>
                            }
                          </div>
                        ))}
                      </div>
                    }
                  </div>
                }
              </div>
            ) : (
              <div className="views-admin-ops-components-ops-error-distribution-chart__panel-10">
                {$.state === 'loading' ? (
                  <LoadingState variant="section" />
                ) : (
                  <EmptyState
                    {...ui.props({
                      title: $.t('common.noData'),
                      description: $.t('admin.ops.charts.emptyError'),
                    })}
                  />
                )}
              </div>
            )}
          </div>
        }
      </div>
    )
  },
)
