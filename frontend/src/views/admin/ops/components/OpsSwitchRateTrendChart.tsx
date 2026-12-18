import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { OpsThroughputTrendPoint } from '@/api/admin/ops'
import type { ChartState } from '../types'
import { formatHistoryLabel, sumNumbers } from '../utils/opsFormatters'
import HelpTooltip from '@/components/common/HelpTooltip'
import EmptyState from '@/components/common/EmptyState'
import D3LineChart from '@/components/charts/d3/D3LineChart'

import * as ui from '@/ui/view'

export default ui.view(
  'OpsSwitchRateTrendChart',
  ['points', 'loading', 'timeRange', 'fullscreen'],
  [],
  ['loading', 'fullscreen'],
  (ctx) => {
    interface Props {
      points: OpsThroughputTrendPoint[]
      loading: boolean
      timeRange: string
      fullscreen?: boolean
    }

    const props = ctx.inputs<Props>()
    const { t } = useI18n()

    const isDarkMode = computed(() => document.documentElement.classList.contains('dark'))
    const colors = computed(() => ({
      teal: '#0a84ff',
      tealAlpha: '#0a84ff20',
      grid: isDarkMode.value ? '#2e2e33' : '#e4e4e7',
      text: isDarkMode.value ? '#9ca3af' : '#71717a',
    }))

    const totalRequests = computed(() => sumNumbers(props.points.map((p) => p.request_count)))

    const chartData = computed(() => {
      if (!props.points.length || totalRequests.value <= 0) return null
      return {
        labels: props.points.map((p) => formatHistoryLabel(p.bucket_start, props.timeRange)),
        datasets: [
          {
            label: t('admin.ops.switchRate'),
            data: props.points.map((p) => {
              const requests = p.request_count ?? 0
              const switches = p.switch_count ?? 0
              if (requests <= 0) return 0
              return switches / requests
            }),
            borderColor: colors.value.teal,
            backgroundColor: colors.value.tealAlpha,
            fill: true,
            tension: 0.35,
            pointRadius: 0,
            pointHitRadius: 10,
          },
        ],
      }
    })

    const state = computed<ChartState>(() => {
      if (chartData.value) return 'ready'
      if (props.loading) return 'loading'
      return 'empty'
    })

    const options = computed(() => {
      const c = colors.value
      return {
        responsive: true,
        maintainAspectRatio: false,
        interaction: { intersect: false, mode: 'index' as const },
        plugins: {
          legend: {
            position: 'top' as const,
            align: 'end' as const,
            labels: { color: c.text, usePointStyle: true, boxWidth: 6, font: { size: 10 } },
          },
          tooltip: {
            backgroundColor: isDarkMode.value ? '#1b1b1f' : '#ffffff',
            titleColor: isDarkMode.value ? '#f3f4f6' : '#09090b',
            bodyColor: isDarkMode.value ? '#d1d5db' : '#3f3f46',
            borderColor: c.grid,
            borderWidth: 1,
            padding: 10,
            displayColors: true,
            callbacks: {
              label: (context: any) => {
                const value = typeof context?.parsed?.y === 'number' ? context.parsed.y : 0
                return `${t('admin.ops.switchRate')}: ${value.toFixed(3)}`
              },
            },
          },
        },
        scales: {
          x: {
            type: 'category' as const,
            grid: { display: false },
            ticks: {
              color: c.text,
              font: { size: 10 },
              maxTicksLimit: 8,
              autoSkip: true,
              autoSkipPadding: 10,
            },
          },
          y: {
            type: 'linear' as const,
            display: true,
            position: 'left' as const,
            grid: { color: c.grid, borderDash: [4, 4] },
            ticks: {
              color: c.text,
              font: { size: 10 },
              callback: (value: any) => Number(value).toFixed(3),
            },
          },
        },
      }
    })

    const $ = ui.bindings({ t, props, chartData, options, state })
    return () => (
      <div className="views-admin-ops-components-ops-switch-rate-trend-chart__panel card-body">
        {
          <div className="views-admin-ops-components-ops-switch-rate-trend-chart__panel-2">
            {
              <h3 className="views-admin-ops-components-ops-switch-rate-trend-chart__heading">
                {
                  <svg
                    className="views-admin-ops-components-ops-switch-rate-trend-chart__icon"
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
                          d: 'M7 7h10M7 12h6m-6 5h3',
                        })}
                      />
                    }
                  </svg>
                }{' '}
                {ui.text($.t('admin.ops.switchRateTrend'))}{' '}
                {!$.props.fullscreen ? (
                  <HelpTooltip {...ui.props({ content: $.t('admin.ops.tooltips.switchRateTrend') })} />
                ) : null}
              </h3>
            }
          </div>
        }
        {
          <div className="views-admin-ops-components-ops-switch-rate-trend-chart__panel-3">
            {$.state === 'ready' && $.chartData ? (
              <D3LineChart {...ui.props({ data: $.chartData, options: $.options })} />
            ) : (
              <div className="views-admin-ops-components-ops-switch-rate-trend-chart__panel-4">
                {$.state === 'loading' ? (
                  <div className="views-admin-ops-components-ops-switch-rate-trend-chart__panel-5">
                    {ui.text($.t('common.loading'))}
                  </div>
                ) : (
                  <EmptyState
                    {...ui.props({
                      title: $.t('common.noData'),
                      description: $.t('admin.ops.charts.emptyRequest'),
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
