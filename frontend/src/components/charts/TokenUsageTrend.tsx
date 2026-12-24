import LoadingState from '@/components/common/LoadingState'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import D3LineChart from '@/components/charts/d3/D3LineChart'
import { useThemeColors } from '@/composables/useThemeColors'
import { chartPalette } from './d3/chartPalette'
import type { TrendDataPoint } from '@/types'
import { formatUsagePoints } from '@/utils/format'
import './TokenUsageTrend.css'

import * as ui from '@/ui/view'

export default ui.view('TokenUsageTrend', ['trendData', 'loading'], [], ['loading'], (ctx) => {
  const { t } = useI18n()

  const props = ctx.inputs<{
    trendData: TrendDataPoint[]
    loading?: boolean
  }>()

  const themeColors = useThemeColors()

  const chartColors = computed(() => {
    const { dark, textTertiary: text, grid } = themeColors.value
    const [input, output, cacheCreation, cacheRead, cacheHitRate] = chartPalette(dark)
    return { text, grid, input, output, cacheCreation, cacheRead, cacheHitRate }
  })

  const chartData = computed(() => {
    if (!props.trendData?.length) return null

    return {
      labels: props.trendData.map((d) => d.date),
      datasets: [
        {
          label: 'Input',
          data: props.trendData.map((d) => d.input_tokens),
          borderColor: chartColors.value.input,
          backgroundColor: `${chartColors.value.input}20`,
          fill: false,
          tension: 0.3,
        },
        {
          label: 'Output',
          data: props.trendData.map((d) => d.output_tokens),
          borderColor: chartColors.value.output,
          backgroundColor: `${chartColors.value.output}20`,
          fill: false,
          tension: 0.3,
        },
        {
          label: 'Cache Creation',
          data: props.trendData.map((d) => d.cache_creation_tokens),
          borderColor: chartColors.value.cacheCreation,
          backgroundColor: `${chartColors.value.cacheCreation}20`,
          fill: false,
          tension: 0.3,
        },
        {
          label: 'Cache Read',
          data: props.trendData.map((d) => d.cache_read_tokens),
          borderColor: chartColors.value.cacheRead,
          backgroundColor: `${chartColors.value.cacheRead}20`,
          fill: false,
          tension: 0.3,
        },
        {
          label: 'Cache Hit Rate',
          data: props.trendData.map((d) => {
            const totalPromptTokens = d.input_tokens + d.cache_read_tokens + d.cache_creation_tokens
            return totalPromptTokens > 0 ? (d.cache_read_tokens / totalPromptTokens) * 100 : 0
          }),
          borderColor: chartColors.value.cacheHitRate,
          backgroundColor: `${chartColors.value.cacheHitRate}20`,
          borderDash: [5, 5],
          fill: false,
          tension: 0.3,
          yAxisID: 'yPercent',
        },
      ],
    }
  })

  const lineOptions = computed(() => ({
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
            if (context.dataset.yAxisID === 'yPercent') {
              return `${context.dataset.label}: ${context.raw.toFixed(1)}%`
            }
            return `${context.dataset.label}: ${formatTokens(context.raw)}`
          },
          footer: (tooltipItems: any) => {
            const dataIndex = tooltipItems[0]?.dataIndex
            if (dataIndex !== undefined && props.trendData[dataIndex]) {
              const data = props.trendData[dataIndex]
              return `Actual: ${formatUsagePoints(data.actual_cost)} | Standard: $${formatCost(data.cost)}`
            }
            return ''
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
        },
      },
      y: {
        grid: {
          color: chartColors.value.grid,
        },
        ticks: {
          color: chartColors.value.text,
          font: {
            size: 10,
          },
          callback: (value: string | number) => formatTokens(Number(value)),
        },
      },
      yPercent: {
        position: 'right' as const,
        min: 0,
        max: 100,
        grid: {
          drawOnChartArea: false,
        },
        ticks: {
          color: chartColors.value.cacheHitRate,
          font: {
            size: 10,
          },
          callback: (value: string | number) => `${value}%`,
        },
      },
    },
  }))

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

  const $ = ui.bindings({ t, chartData, lineOptions })
  return () => (
    <div data-s-0d4dbe89c="" className="components-charts-token-usage-trend__panel card">
      {
        <h3 data-s-0d4dbe89c="" className="components-charts-token-usage-trend__heading">
          {ui.text($.t('admin.dashboard.tokenUsageTrend'))}
        </h3>
      }
      {ctx.props.loading ? (
        <LoadingState
          {...ui.props({
            'data-s-0d4dbe89c': '',
            variant: 'section',
            className: 'components-charts-token-usage-trend__panel-2',
          })}
        />
      ) : ctx.props.trendData.length > 0 && $.chartData ? (
        <div data-s-0d4dbe89c="" className="components-charts-token-usage-trend__panel-3">
          {
            <D3LineChart
              data={$.chartData} options={$.lineOptions} ariaLabel={t('admin.dashboard.tokenUsageTrend')}
            />
          }
        </div>
      ) : (
        <div data-s-0d4dbe89c="" className="components-charts-token-usage-trend__panel-4">
          {ui.text($.t('admin.dashboard.noDataAvailable'))}
        </div>
      )}
    </div>
  )
})
