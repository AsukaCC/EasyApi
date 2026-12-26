import { useInitialLoading } from '@/composables/usePageLoading'
import Icon from '@/components/icons/Icon'
import LoadingState from '@/components/common/LoadingState'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import D3LineChart from '@/components/charts/d3/D3LineChart'
import { useThemeColors } from '@/composables/useThemeColors'
import { chartPalette } from './d3/chartPalette'
import type { TrendDataPoint } from '@/types'
import { formatDashboardCost, trendTimeTicks } from '@/components/dashboard/format'
import { formatUsagePoints } from '@/utils/format'
import { LiquidCard } from '@/components/liquid'
import type { D3LineTooltipItem } from './d3/chartTypes'

import * as ui from '@/ui/view'

export default ui.view('TokenUsageTrend', ['trendData', 'loading', 'embedded'], [], ['loading', 'embedded'], (ctx) => {
  const { t } = useI18n()

  const props = ctx.inputs<{
    trendData: TrendDataPoint[]
    loading?: boolean
    embedded?: boolean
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
          label: t('dashboard.input'),
          data: props.trendData.map((d) => d.input_tokens),
          borderColor: chartColors.value.input,
          backgroundColor: `${chartColors.value.input}20`,
          fill: false,
          tension: 0.3,
        },
        {
          label: t('dashboard.output'),
          data: props.trendData.map((d) => d.output_tokens),
          borderColor: chartColors.value.output,
          backgroundColor: `${chartColors.value.output}20`,
          fill: false,
          tension: 0.3,
        },
        {
          label: t('usage.cacheCreationTokensLabel'),
          data: props.trendData.map((d) => d.cache_creation_tokens),
          borderColor: chartColors.value.cacheCreation,
          backgroundColor: `${chartColors.value.cacheCreation}20`,
          fill: false,
          tension: 0.3,
        },
        {
          label: t('usage.cacheReadTokensLabel'),
          data: props.trendData.map((d) => d.cache_read_tokens),
          borderColor: chartColors.value.cacheRead,
          backgroundColor: `${chartColors.value.cacheRead}20`,
          fill: false,
          tension: 0.3,
        },
        {
          label: t('usage.cacheHitRate'),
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
          label: (context: D3LineTooltipItem) => {
            const value = Number(context.raw)
            return context.dataset.label + ' · ' + (context.dataset.yAxisID === 'yPercent'
              ? value.toFixed(1) + '%'
              : formatTokens(value))
          },
          footer: (tooltipItems: D3LineTooltipItem[]) => {
            const dataIndex = tooltipItems[0]?.dataIndex
            if (dataIndex !== undefined && props.trendData[dataIndex]) {
              const data = props.trendData[dataIndex]
              return t('usage.actualCost') + ' ' + formatUsagePoints(data.actual_cost) + ' · ' + t('usage.standardCost') + ' ' + formatDashboardCost(data.cost)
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
          ...(props.embedded && trendTimeTicks(chartData.value?.labels ?? [])),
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

  const initialLoading = useInitialLoading(() => props.loading)
  return () => {
    const content = initialLoading.value ? (
      <LoadingState variant="section" />
    ) : chartData.value ? (
      <div className={props.embedded ? 'admin-report__chart' : 'h-56 min-w-0'}>
        <D3LineChart data={chartData.value} options={lineOptions.value} ariaLabel={t('dashboard.tokenUsageTrend')} />
      </div>
    ) : (
      <div className={props.embedded ? 'dashboard-empty' : 'py-8 text-center text-sm text-muted-foreground'}>
        {props.embedded && <Icon name="chartBar" size="lg" />}
        {t('dashboard.noDataAvailable')}
      </div>
    )
    return props.embedded ? (
      <section className="flex min-w-0 flex-col gap-3">
        <h2 className="flex min-h-9 items-center text-base font-semibold">{t('dashboard.tokenUsageTrend')}</h2>
        {content}
      </section>
    ) : (
      <LiquidCard glass={false} className="min-w-0 gap-3 p-3 sm:p-4">
        <h3 className="text-sm font-semibold">{t('dashboard.tokenUsageTrend')}</h3>
        {content}
      </LiquidCard>
    )
  }
})
