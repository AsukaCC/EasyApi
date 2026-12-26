import { useState, type ReactNode } from 'react'
import { observer } from 'mobx-react-lite'
import { LiquidButton, LiquidCard } from '@/components/liquid'
import { useI18n } from '@/i18n'
import Select from '@/components/common/Select'
import LoadingState from '@/components/common/LoadingState'
import Icon from '@/components/icons/Icon'
import D3LineChart from '@/components/charts/d3/D3LineChart'
import type { D3LineTooltipItem } from '@/components/charts/d3/chartTypes'
import type { ApiKey, ModelStat, TrendDataPoint } from '@/types'
import { formatCompactNumber, formatDateLocalInput, formatPointAmount, formatUsagePoints } from '@/utils/format'

type Metric = 'requests' | 'total_tokens' | 'actual_cost'
type Props = {
  refreshAction: ReactNode
  range: { start_date: string; end_date: string }
  trend: TrendDataPoint[]
  models: ModelStat[]
  apiKeys: Pick<ApiKey, 'id' | 'name'>[]
  noKeys: boolean
  selectedKey: string | null
  selectedModel: string | null
  loading: boolean
  failed: boolean
  onSelectKey: (key: string | null) => void
  onSelectModel: (model: string | null) => void
  onRetry: () => void
}

function sevenDays(endDate: string, trend: TrendDataPoint[]) {
  const lastDay = new Date(endDate + 'T12:00:00')
  const byDay = new Map(trend.map(point => [point.date.slice(0, 10), point]))
  return Array.from({ length: 7 }, (_, index) => {
    const date = new Date(lastDay)
    date.setDate(lastDay.getDate() - 6 + index)
    return { label: (date.getMonth() + 1) + '/' + date.getDate(), point: byDay.get(formatDateLocalInput(date)) }
  })
}

// Usage history reports costs at ten decimal places. Sum integer units before formatting.
function sumMetric(rows: (TrendDataPoint | ModelStat | undefined)[], metric: Metric) {
  if (metric === 'actual_cost') {
    const units = rows.reduce((sum, row) => {
      const amount = row?.actual_cost ?? 0
      return sum + BigInt(amount.toFixed(10).replace('.', ''))
    }, 0n)
    return Number(units) / 10_000_000_000
  }
  return rows.reduce((sum, row) => sum + (row?.[metric] ?? 0), 0)
}

function formatMetric(metric: Metric, value: number) {
  if (metric === 'actual_cost') return formatUsagePoints(value)
  return metric === 'requests' ? value.toLocaleString() : formatCompactNumber(value)
}

// The selector already names the unit. Keep small charges visible on narrow screens.
function metricTotal(metric: Metric, value: number) {
  if (metric !== 'actual_cost') return formatMetric(metric, value)
  return value !== 0 && Math.abs(value) < 0.01 ? value.toFixed(8) : formatPointAmount(value)
}

const selectString = (value: unknown) => typeof value === 'string' && value ? value : null

export default observer(function UserDashboardApiKeyUsage({
  refreshAction, range, trend, models, apiKeys, noKeys, selectedKey, selectedModel, loading, failed, onSelectKey, onSelectModel, onRetry,
}: Props) {
  const { t } = useI18n()
  const [metric, setMetric] = useState<Metric>('requests')
  const labels = {
    requests: t('dashboard.requests'),
    total_tokens: t('dashboard.tokens'),
    actual_cost: t('dashboard.apiKeyUsage.chartCost'),
  }
  const days = sevenDays(range.end_date, trend)
  const ranked = [...models].sort((a, b) => b[metric] - a[metric] || a.model.localeCompare(b.model))
  const total = sumMetric(ranked, metric)
  const keyOptions = [
    { value: null, label: t('usage.allApiKeys') },
    ...apiKeys.map(key => ({ value: key.id, label: key.name?.trim() || '#' + key.id })),
  ]
  const modelOptions = [
    { value: null, label: t('dashboard.apiKeyUsage.allModels') },
    ...models.filter(item => item.model).map(item => ({ value: item.model, label: item.model })),
  ]

  return (
    <LiquidCard glass={false} className="min-w-0 gap-4 p-3.5 sm:p-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
          <h2 className="text-base font-semibold">{t('dashboard.apiKeyUsage.title')}</h2>
          <span className="text-xs text-muted-foreground tabular-nums">{range.start_date} – {range.end_date}</span>
        </div>
        <div className="home-filters">
          <Select ariaLabel={t('usage.apiKeyFilter')} options={keyOptions} modelValue={selectedKey} disabled={!apiKeys.length}
            onUpdateModelValue={(value: unknown) => onSelectKey(selectString(value))} />
          <Select ariaLabel={t('dashboard.model')} options={modelOptions} modelValue={selectedModel}
            disabled={!models.length} onUpdateModelValue={(value: unknown) => onSelectModel(selectString(value))} />
          {refreshAction}
        </div>
      </div>
      {failed ? (
        <div className="flex min-h-40 flex-col items-center justify-center gap-3 text-sm" role="alert">
          {t('usage.failedToLoad')}
          <LiquidButton size="sm" variant="outline" onClick={onRetry}>{t('common.retry')}</LiquidButton>
        </div>
      ) : (
        <div className="home-report">
          <div className="min-w-0 space-y-4" aria-busy={loading}>
            <div className="grid grid-cols-3 gap-1.5 sm:gap-2" role="group" aria-label={t('dashboard.apiKeyUsage.metric')}>
              {(['requests', 'total_tokens', 'actual_cost'] as const).map(key => {
                const value = sumMetric(days.map(day => day.point), key)
                return (
                  <LiquidButton key={key} type="button" variant="ghost" aria-pressed={metric === key}
                    onClick={() => setMetric(key)}
                    className="h-auto min-w-0 flex-col pointer-coarse:h-auto pointer-coarse:px-2 items-stretch justify-start gap-1 whitespace-normal rounded-xl border border-transparent bg-muted/50 px-2 py-2.5 text-left hover:bg-muted aria-pressed:border-primary/20 aria-pressed:bg-primary/10 aria-pressed:text-primary sm:px-3.5">
                    <span className={metric === key ? 'text-xs' : 'text-xs text-muted-foreground'}>{labels[key]}</span>
                    <span className="text-sm font-semibold tabular-nums [overflow-wrap:anywhere] max-[360px]:text-xs sm:text-lg" title={loading ? undefined : key === 'actual_cost' ? formatUsagePoints(value) : value.toLocaleString()}>
                      {loading ? '—' : metricTotal(key, value)}
                    </span>
                  </LiquidButton>
                )
              })}
            </div>
            <div className="home-report__chart">
              {loading ? <LoadingState variant="section" /> : trend.length ? (
                <D3LineChart ariaLabel={t('dashboard.apiKeyUsage.title') + ' · ' + labels[metric]}
                  data={{
                    labels: days.map(item => item.label),
                    datasets: [{
                      label: labels[metric], data: days.map(item => item.point?.[metric] ?? 0),
                      borderColor: 'var(--primary)', backgroundColor: 'color-mix(in srgb, var(--primary) 11%, transparent)',
                      borderWidth: 2, fill: true, pointRadius: 3, tension: 0.32,
                    }],
                  }}
                  options={{
                    plugins: {
                      legend: { display: false },
                      tooltip: { callbacks: { label: (item: D3LineTooltipItem) => labels[metric] + ' · ' + formatMetric(metric, Number(item.raw)) } },
                    },
                    scales: {
                      x: { grid: { display: false } },
                      y: { beginAtZero: true, ticks: {
                        precision: metric === 'actual_cost' ? undefined : 0,
                        callback: (v: number) => metric === 'actual_cost' ? Number(v.toPrecision(4)).toString() : formatCompactNumber(v),
                      } },
                    },
                  }} />
              ) : (
                <div className="flex h-full flex-col items-center justify-center gap-2 text-sm text-muted-foreground">
                  <Icon name={noKeys ? 'key' : 'chartBar'} size="lg" />
                  {t(noKeys ? 'dashboard.apiKeyUsage.emptyTitle' : 'dashboard.apiKeyUsage.noUsageTitle')}
                </div>
              )}
            </div>
          </div>
          <section className="home-report__models">
            <div className="flex items-center justify-between gap-2 px-2.5">
              <h3 className="text-sm font-semibold">{t('dashboard.modelDistribution')}</h3>
              <span className="text-xs text-muted-foreground">{labels[metric]}</span>
            </div>
            <div className="home-report__list">
              {ranked.map(item => (
                <LiquidButton key={item.model} type="button" variant="ghost" disabled={!item.model}
                  aria-pressed={selectedModel === item.model} title={item.model}
                  onClick={() => onSelectModel(selectedModel === item.model ? null : item.model)}
                  className="h-auto w-full min-w-0 flex-col pointer-coarse:h-auto pointer-coarse:px-2.5 items-stretch gap-2 rounded-lg p-2.5 text-left aria-pressed:bg-primary/10 aria-pressed:text-primary">
                  <span className="flex w-full min-w-0 items-center justify-between gap-3 text-xs">
                    <span className="truncate font-medium">{item.model || '—'}</span>
                    <span className="shrink-0 tabular-nums">{formatMetric(metric, item[metric])}</span>
                  </span>
                  <span className="h-1.5 overflow-hidden rounded-full bg-muted">
                    <span className="block h-full rounded-full bg-primary" style={{ width: (total ? 100 * item[metric] / total : 0) + '%' }} />
                  </span>
                </LiquidButton>
              ))}
              {!ranked.length && !loading && <p className="py-8 text-center text-sm text-muted-foreground">{t('dashboard.noDataAvailable')}</p>}
            </div>
          </section>
        </div>
      )}
    </LiquidCard>
  )
})
