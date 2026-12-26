import { useInitialLoading, usePageLoading } from '@/composables/usePageLoading'
import LoadingState from '@/components/common/LoadingState'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { OpsLatencyHistogramResponse } from '@/api/admin/ops'
import type { ChartState } from '../types'
import HelpTooltip from '@/components/common/HelpTooltip'
import EmptyState from '@/components/common/EmptyState'
import D3BarChart from '@/components/charts/d3/D3BarChart'

import * as ui from '@/ui/view'

export default ui.view('OpsLatencyChart', ['latencyData', 'loading'], [], ['loading'], (ctx) => {
  interface Props {
    latencyData: OpsLatencyHistogramResponse | null
    loading: boolean
  }

  const props = ctx.inputs<Props>()
  const { t } = useI18n()

  const isDarkMode = computed(() => document.documentElement.classList.contains('dark'))
  const colors = computed(() => ({
    blue: '#3b82f6',
    grid: isDarkMode.value ? '#2e2e33' : '#e4e4e7',
    text: isDarkMode.value ? '#9ca3af' : '#71717a',
  }))

  const hasData = computed(() => (props.latencyData?.total_requests ?? 0) > 0)

  const initial = useInitialLoading(() => props.loading)
  usePageLoading(() => props.loading)
  const state = computed<ChartState>(() => {
    if (hasData.value) return 'ready'
    if (initial.value) return 'loading'
    return 'empty'
  })

  const chartData = computed(() => {
    if (!props.latencyData || !hasData.value) return null
    const c = colors.value
    return {
      labels: props.latencyData.buckets.map((b) => b.range),
      datasets: [
        {
          label: t('admin.ops.requests'),
          data: props.latencyData.buckets.map((b) => b.count),
          backgroundColor: c.blue,
          borderRadius: 4,
          barPercentage: 0.6,
        },
      ],
    }
  })

  const options = computed(() => {
    const c = colors.value
    return {
      responsive: true,
      maintainAspectRatio: false,
      plugins: {
        legend: { display: false },
      },
      scales: {
        x: {
          grid: { display: false },
          ticks: { color: c.text, font: { size: 10 } },
        },
        y: {
          beginAtZero: true,
          grid: { color: c.grid, borderDash: [4, 4] },
          ticks: { color: c.text, font: { size: 10 } },
        },
      },
    }
  })

  const $ = ui.bindings({ t, chartData, options, state })
  return () => (
    <div className="views-admin-ops-components-ops-latency-chart__panel card-body">
      {
        <div className="views-admin-ops-components-ops-latency-chart__panel-2">
          {
            <h3 className="views-admin-ops-components-ops-latency-chart__heading">
              {
                <svg
                  className="views-admin-ops-components-ops-latency-chart__icon"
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
              }{' '}
              {ui.text($.t('admin.ops.latencyHistogram'))}{' '}
              {<HelpTooltip {...ui.props({ content: $.t('admin.ops.tooltips.latencyHistogram') })} />}
            </h3>
          }
        </div>
      }
      {
        <div className="views-admin-ops-components-ops-latency-chart__panel-3">
          {$.state === 'ready' && $.chartData ? (
            <D3BarChart {...ui.props({ data: $.chartData, options: $.options })} />
          ) : (
            <div className="views-admin-ops-components-ops-latency-chart__panel-4">
              {$.state === 'loading' ? (
                <LoadingState variant="section" />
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
})
