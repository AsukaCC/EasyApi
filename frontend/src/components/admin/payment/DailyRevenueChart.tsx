import LoadingState from '@/components/common/LoadingState'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import D3LineChart from '@/components/charts/d3/D3LineChart'
import type { DailyPaymentStats } from '@/types/payment'

import * as ui from '@/ui/view'

export default ui.view('DailyRevenueChart', ['data', 'loading'], [], ['loading'], (ctx) => {
  const { t } = useI18n()

  const props = ctx.inputs<{
    data: DailyPaymentStats[]
    loading?: boolean
  }>()

  const colors = [
    ['rgb(59, 130, 246)', 'rgba(59, 130, 246, 0.1)'],
    ['rgb(168, 85, 247)', 'rgba(168, 85, 247, 0.1)'],
    ['rgb(245, 158, 11)', 'rgba(245, 158, 11, 0.1)'],
    ['rgb(239, 68, 68)', 'rgba(239, 68, 68, 0.1)'],
  ]

  const chartData = computed(() => {
    if (!props.data || props.data.length === 0) return null
    const currencies = [...new Set(props.data.flatMap((day) => Object.keys(day.amount)))].sort()
    return {
      labels: props.data.map((d) => d.date),
      datasets: [
        ...currencies.map((currency, index) => {
          const [borderColor, backgroundColor] = colors[index % colors.length]
          return {
            label: `${currency} ${t('payment.admin.revenue')}`,
            data: props.data.map((day) => day.amount[currency] || 0),
            borderColor,
            backgroundColor,
            fill: true,
            tension: 0.3,
            pointRadius: 3,
            pointHoverRadius: 5,
          }
        }),
        {
          label: t('payment.admin.orderCount'),
          data: props.data.map((d) => d.count),
          borderColor: 'rgb(16, 185, 129)',
          backgroundColor: 'rgba(16, 185, 129, 0.1)',
          fill: false,
          tension: 0.3,
          pointRadius: 3,
          pointHoverRadius: 5,
          yAxisID: 'y1',
        },
      ],
    }
  })

  const chartOptions = {
    responsive: true,
    maintainAspectRatio: false,
    interaction: { mode: 'index' as const, intersect: false },
    scales: {
      y: {
        type: 'linear' as const,
        display: true,
        position: 'left' as const,
        title: { display: true, text: t('payment.admin.revenue') },
      },
      y1: {
        type: 'linear' as const,
        display: true,
        position: 'right' as const,
        title: { display: true, text: t('payment.admin.orderCount') },
        grid: { drawOnChartArea: false },
      },
    },
    plugins: {
      legend: { position: 'top' as const },
    },
  }

  const $ = ui.bindings({ t, chartData, chartOptions })
  return () => (
    <div className="components-admin-payment-daily-revenue-chart__panel card">
      {
        <h3 className="components-admin-payment-daily-revenue-chart__heading">
          {ui.text($.t('payment.admin.dailyRevenue'))}
        </h3>
      }
      {
        <div className="components-admin-payment-daily-revenue-chart__panel-2">
          {ctx.props.loading ? (
            <LoadingState
              {...ui.props({
                variant: 'section',
                size: 'md',
                className: 'components-admin-payment-daily-revenue-chart__panel-3',
              })}
            />
          ) : $.chartData ? (
            <D3LineChart {...ui.props({ data: $.chartData, options: $.chartOptions })} />
          ) : (
            <div className="components-admin-payment-daily-revenue-chart__panel-4">
              {ui.text($.t('payment.admin.noData'))}
            </div>
          )}
        </div>
      }
    </div>
  )
})
