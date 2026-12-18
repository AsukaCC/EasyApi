import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { formatDateValue } from '@/utils/datetime'
import type {
  OpsThroughputGroupBreakdownItem,
  OpsThroughputPlatformBreakdownItem,
  OpsThroughputTrendPoint,
} from '@/api/admin/ops'
import type { ChartState } from '../types'
import { formatHistoryLabel, sumNumbers } from '../utils/opsFormatters'
import HelpTooltip from '@/components/common/HelpTooltip'
import EmptyState from '@/components/common/EmptyState'
import D3LineChart from '@/components/charts/d3/D3LineChart'
import type { D3LineChartHandle } from '@/components/charts/d3/chartTypes'
import { formatNumber } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view(
  'OpsThroughputTrendChart',
  ['points', 'loading', 'timeRange', 'byPlatform', 'topGroups', 'fullscreen'],
  ['onSelectPlatform', 'onSelectGroup', 'onOpenDetails'],
  ['loading', 'fullscreen'],
  (ctx) => {
    interface Props {
      points: OpsThroughputTrendPoint[]
      loading: boolean
      timeRange: string
      byPlatform?: OpsThroughputPlatformBreakdownItem[]
      topGroups?: OpsThroughputGroupBreakdownItem[]
      fullscreen?: boolean
    }

    const props = ctx.inputs<Props>()
    const { t } = useI18n()
    const emit = ctx.events<{
      (e: 'selectPlatform', platform: string): void
      (e: 'selectGroup', groupId: string): void
      (e: 'openDetails'): void
    }>()

    const throughputChartRef = ref<D3LineChartHandle | null>(null)
    watch(
      () => props.timeRange,
      () => {
        setTimeout(() => {
          throughputChartRef.value?.resetZoom()
        }, 100)
      },
    )

    const isDarkMode = computed(() => document.documentElement.classList.contains('dark'))
    const colors = computed(() => ({
      blue: '#3b82f6',
      blueAlpha: '#3b82f620',
      green: '#10b981',
      greenAlpha: '#10b98120',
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
            label: 'QPS',
            data: props.points.map((p) => p.qps ?? 0),
            borderColor: colors.value.blue,
            backgroundColor: colors.value.blueAlpha,
            fill: true,
            tension: 0.4,
            pointRadius: 0,
            pointHitRadius: 10,
          },
          {
            label: t('admin.ops.tpsK'),
            data: props.points.map((p) => (p.tps ?? 0) / 1000),
            borderColor: colors.value.green,
            backgroundColor: colors.value.greenAlpha,
            fill: true,
            tension: 0.4,
            pointRadius: 0,
            pointHitRadius: 10,
            yAxisID: 'y1',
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
                let label = context.dataset.label || ''
                if (label) label += ': '
                if (context.raw !== null) label += context.parsed.y.toFixed(1)
                return label
              },
            },
          },
          zoom: {
            pan: { enabled: true, mode: 'x' as const, modifierKey: 'ctrl' as const },
            zoom: { wheel: { enabled: true }, pinch: { enabled: true }, mode: 'x' as const },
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
            ticks: { color: c.text, font: { size: 10 } },
          },
          y1: {
            type: 'linear' as const,
            display: true,
            position: 'right' as const,
            grid: { display: false },
            ticks: { color: c.green, font: { size: 10 } },
          },
        },
      }
    })

    function resetZoom() {
      throughputChartRef.value?.resetZoom()
    }

    function downloadChart() {
      const url = throughputChartRef.value?.toDataUrl()
      if (!url) return
      const a = document.createElement('a')
      a.href = url
      a.download = `ops-throughput-${formatDateValue(new Date(), 'YYYY-MM-DD-HH-mm-ss', undefined, 'UTC')}.svg`
      a.click()
    }

    const $ = ui.bindings({
      t,
      props,
      state,
      emit,
      resetZoom,
      downloadChart,
      formatNumber,
      chartData,
      options,
    })
    return () => (
      <div className="views-admin-ops-components-ops-throughput-trend-chart__panel card-body">
        {
          <div
            data-testid="throughput-chart-header"
            className="views-admin-ops-components-ops-throughput-trend-chart__panel-2"
          >
            {
              <h3 className="views-admin-ops-components-ops-throughput-trend-chart__heading">
                {
                  <svg
                    className="views-admin-ops-components-ops-throughput-trend-chart__icon"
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
                          d: 'M13 7h8m0 0v8m0-8l-8 8-4-4-6 6',
                        })}
                      />
                    }
                  </svg>
                }{' '}
                {ui.text($.t('admin.ops.throughputTrend'))}{' '}
                {!$.props.fullscreen ? (
                  <HelpTooltip {...ui.props({ content: $.t('admin.ops.tooltips.throughputTrend') })} />
                ) : null}
              </h3>
            }
            {
              <div
                data-testid="throughput-chart-toolbar"
                className="views-admin-ops-components-ops-throughput-trend-chart__panel-3"
              >
                {
                  <span className="views-admin-ops-components-ops-throughput-trend-chart__text">
                    {<span className="views-admin-ops-components-ops-throughput-trend-chart__text-2" />}
                    {'QPS'}
                  </span>
                }
                {
                  <span className="views-admin-ops-components-ops-throughput-trend-chart__text">
                    {<span className="views-admin-ops-components-ops-throughput-trend-chart__text-3" />}
                    {ui.text($.t('admin.ops.tpsK'))}
                  </span>
                }
                {!$.props.fullscreen ? (
                  <>
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          className: 'views-admin-ops-components-ops-throughput-trend-chart__action',
                          disabled: $.state !== 'ready',
                          title: $.t('admin.ops.requestDetails.title'),
                          onClick: () => {
                            $.emit('openDetails')
                          },
                        })}
                      >
                        {ui.text($.t('admin.ops.requestDetails.details'))}
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          className: 'views-admin-ops-components-ops-throughput-trend-chart__action',
                          disabled: $.state !== 'ready',
                          title: $.t('admin.ops.charts.resetZoomHint'),
                          onClick: $.resetZoom,
                        })}
                      >
                        {ui.text($.t('admin.ops.charts.resetZoom'))}
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          className: 'views-admin-ops-components-ops-throughput-trend-chart__action',
                          disabled: $.state !== 'ready',
                          title: $.t('admin.ops.charts.downloadChartHint'),
                          onClick: $.downloadChart,
                        })}
                      >
                        {ui.text($.t('admin.ops.charts.downloadChart'))}
                      </LiquidButton>
                    }
                  </>
                ) : null}
              </div>
            }
          </div>
        }
        {($.props.topGroups?.length ?? 0) > 0 ? (
          <div className="views-admin-ops-components-ops-throughput-trend-chart__panel-4">
            {ui.list($.props.topGroups, (g) => (
              <LiquidButton
                key={g.group_id}
                {...ui.props({
                  variant: 'ghost',
                  type: 'button',
                  className: 'views-admin-ops-components-ops-throughput-trend-chart__action-2',
                  onClick: () => {
                    $.emit('selectGroup', g.group_id)
                  },
                })}
              >
                {
                  <span className="views-admin-ops-components-ops-throughput-trend-chart__text-4">
                    {ui.text(g.group_name || `#${g.group_id}`)}
                  </span>
                }
                {
                  <span className="views-admin-ops-components-ops-throughput-trend-chart__text-5">
                    {ui.text($.formatNumber(g.request_count))}
                  </span>
                }
              </LiquidButton>
            ))}
          </div>
        ) : ($.props.byPlatform?.length ?? 0) > 0 ? (
          <div className="views-admin-ops-components-ops-throughput-trend-chart__panel-4">
            {ui.list($.props.byPlatform, (p) => (
              <LiquidButton
                key={p.platform}
                {...ui.props({
                  variant: 'ghost',
                  type: 'button',
                  className: 'views-admin-ops-components-ops-throughput-trend-chart__action-2',
                  onClick: () => {
                    $.emit('selectPlatform', p.platform)
                  },
                })}
              >
                {
                  <span className="views-admin-ops-components-ops-throughput-trend-chart__text-6">
                    {ui.text(p.platform)}
                  </span>
                }
                {
                  <span className="views-admin-ops-components-ops-throughput-trend-chart__text-5">
                    {ui.text($.formatNumber(p.request_count))}
                  </span>
                }
              </LiquidButton>
            ))}
          </div>
        ) : null}
        {
          <div className="views-admin-ops-components-ops-throughput-trend-chart__panel-5">
            {$.state === 'ready' && $.chartData ? (
              <D3LineChart
                {...ui.props({
                  ref: ctx.attach('throughputChartRef', throughputChartRef),
                  data: $.chartData,
                  options: $.options,
                })}
              />
            ) : (
              <div className="views-admin-ops-components-ops-throughput-trend-chart__panel-6">
                {$.state === 'loading' ? (
                  <div className="views-admin-ops-components-ops-throughput-trend-chart__panel-7">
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
