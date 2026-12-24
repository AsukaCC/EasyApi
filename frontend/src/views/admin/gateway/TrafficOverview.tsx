import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import type { DashboardRealtimeMetrics } from '@/api/admin/dashboard'
import type { OpsDashboardSnapshotV2Response } from '@/api/admin/ops'
import { LiquidButton, LiquidCard } from '@/components/liquid'
import Icon from '@/components/icons/Icon'
import D3LineChart from '@/components/charts/d3/D3LineChart'
import { formatDateValue } from '@/utils/datetime'

export const LiveTraffic = observer(function LiveTraffic({ stats, updated, failed }: {
  stats: DashboardRealtimeMetrics
  updated?: number
  failed?: boolean
}) {
  const { t, locale } = useI18n()
  const number = new Intl.NumberFormat(locale.value, { maximumFractionDigits: 2 })
  const metrics = [
    ['active', 'bolt', number.format(stats.active_requests)],
    ['rpm', 'trendingUp', number.format(stats.requests_per_minute)],
    ['latency', 'clock', stats.requests_per_minute ? number.format(stats.average_response_time) + ' ms' : '—'],
    ['failure', 'exclamationCircle', stats.requests_per_minute ? number.format(stats.error_rate) + '%' : '—'],
    ['connections', 'link', number.format(stats.ws_pool_connections)],
  ] as const

  return (
    <LiquidCard glass={false} className="min-w-0 gap-4 p-4 sm:p-5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="flex items-center gap-2 text-sm font-semibold">
          <span aria-hidden className={`size-2 rounded-full ${failed ? 'bg-destructive' : 'bg-emerald-500'}`} />
          {t('gatewayTraffic.live')}
        </h2>
        {updated && <time className="text-xs tabular-nums text-muted-foreground" dateTime={new Date(updated).toISOString()}>
          {t('gatewayTraffic.updated', { time: formatDateValue(new Date(updated).toISOString(), 'HH:mm:ss') })}
        </time>}
      </div>
      <dl className="grid min-w-0 grid-cols-2 gap-y-4 sm:grid-cols-5">
        {metrics.map(([key, icon, value]) => (
          <div key={key} className="min-w-0 pr-2 last:col-span-2 border-border sm:not-first:border-l sm:not-first:pl-3 sm:last:col-span-1 xl:not-first:pl-5">
            <dt className="flex items-center gap-1.5 text-xs text-muted-foreground">
              <Icon name={icon} size="sm" className="shrink-0" />{t('gatewayTraffic.' + key)}
            </dt>
            <dd className="mt-1 break-words text-xl font-semibold tabular-nums">{value}</dd>
          </div>
        ))}
      </dl>
    </LiquidCard>
  )
})

export function trafficChart(snapshot: OpsDashboardSnapshotV2Response, requestLabel: string, errorLabel: string) {
  const points = snapshot.throughput_trend.points
  const errors = new Map(snapshot.error_trend.points.map(p => [Date.parse(p.bucket_start), p.error_count_total]))
  const multipleDays = points.length > 1 && Date.parse(points[points.length - 1].bucket_start)
    - Date.parse(points[0].bucket_start) >= 86_400_000
  return {
    labels: points.map(p => formatDateValue(p.bucket_start, multipleDays ? 'MM-DD HH:mm' : 'HH:mm')),
    datasets: [
      { label: requestLabel, data: points.map(p => p.request_count), fill: false },
      { label: errorLabel, data: points.map(p => errors.get(Date.parse(p.bucket_start)) ?? 0), fill: false },
    ],
  }
}

export const TrafficHistory = observer(function TrafficHistory({ snapshot, onRequests, onErrors }: {
  snapshot: OpsDashboardSnapshotV2Response
  onRequests?: () => void
  onErrors?: () => void
}) {
  const { t, locale } = useI18n()
  const { overview } = snapshot
  const number = new Intl.NumberFormat(locale.value)
  const total = overview.request_count_total
  const metrics = [
    ['requests', number.format(total), onRequests],
    ['successRate', total ? (overview.success_count / total * 100).toFixed(2) + '%' : '—', null],
    ['errors', number.format(overview.error_count_total), onErrors],
    ['tokens', number.format(overview.token_consumed), null],
  ] as const
  const data = trafficChart(snapshot, t('gatewayTraffic.requests'), t('gatewayTraffic.errors'))
  const empty = data.datasets.every(series => series.data.every(n => n === 0))
  return (
    <>
      <dl className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        {metrics.map(([key, value, open]) => (
          <LiquidCard key={key} glass={false}
            className={`relative min-w-0 gap-1 p-4 ${open ? 'transition-colors hover:border-primary/50 focus-within:ring-2 focus-within:ring-ring' : ''}`}>
            <dt className="flex min-h-6 items-center gap-1 text-sm text-muted-foreground">
              <span className={open ? 'pr-5' : ''}>
                {t('gatewayTraffic.' + key)}
              </span>
              {open && (
                <LiquidButton variant="ghost" size="icon-sm" type="button" onClick={open}
                  className="absolute inset-0 size-full pointer-coarse:size-full items-start justify-end rounded-[inherit] px-3 pt-5 hover:bg-primary/5"
                  aria-label={t(key === 'errors' ? 'gatewayTraffic.inspectErrors' : 'admin.ops.requestDetails.title')}>
                  <Icon name="arrowRight" size="sm" />
                </LiquidButton>
              )}
            </dt>
            <dd className={`break-all text-2xl font-semibold tabular-nums ${key === 'errors' && overview.error_count_total ? 'text-destructive' : ''}`}>
              {value}
            </dd>
          </LiquidCard>
        ))}
      </dl>
      <LiquidCard glass={false} className="min-w-0 gap-3 p-4 sm:p-5">
        <h2 className="text-sm font-semibold">{t('gatewayTraffic.trend')}</h2>
        {!empty ? (
          <div className="h-56 min-w-0 sm:h-72">
            <D3LineChart data={data} ariaLabel={t('gatewayTraffic.trend')} options={{
              plugins: { legend: { display: true } },
              scales: { x: { ticks: { maxTicksLimit: 7 } }, y: { min: 0 } },
            }} />
          </div>
        ) : <div className="flex flex-col items-center gap-2 py-12 text-sm text-muted-foreground">
          <Icon name="chart" size="lg" />
          {t('admin.ops.charts.emptyRequest')}
        </div>}
      </LiquidCard>
    </>
  )
})
