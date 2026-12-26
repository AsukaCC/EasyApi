import { useRef } from 'react'
import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import { formatDateValue } from '@/utils/datetime'
import { formatNumber } from '@/utils/format'
import type { OpsThroughputTrendResponse } from '@/api/admin/ops'
import { formatHistoryLabel } from '../utils/opsFormatters'
import D3LineChart from '@/components/charts/d3/D3LineChart'
import type { D3LineChartHandle, D3LineTooltipItem } from '@/components/charts/d3/chartTypes'
import { LiquidButton, LiquidCard } from '@/components/liquid'
import { RuntimeAction, RuntimeHint, TrendPlaceholder } from './RuntimeControls'

interface Props {
  points: OpsThroughputTrendResponse['points']
  byPlatform: NonNullable<OpsThroughputTrendResponse['by_platform']>
  topGroups: NonNullable<OpsThroughputTrendResponse['top_groups']>
  loading: boolean
  timeRange: string
  fullscreen: boolean
  onSelectPlatform: (platform: string) => void
  onSelectGroup: (id: string) => void
  onOpenDetails: () => void
}

export default observer(function OpsThroughputTrendChart(props: Props) {
  const { timeRange, points, loading, fullscreen, byPlatform, topGroups } = props
  const { t } = useI18n()
  const chart = useRef<D3LineChartHandle>(null)
  const ready = points.some(item => item.request_count > 0)
  const title = t('admin.ops.throughputTrend')
  const tps = t('admin.ops.tpsK')
  const groups = topGroups.length ? topGroups.map(group => ({
    id: group.group_id, name: group.group_name || '#' + group.group_id, count: group.request_count,
    select: () => props.onSelectGroup(group.group_id),
  })) : byPlatform.map(item => ({
    id: item.platform, name: item.platform, count: item.request_count, select: () => props.onSelectPlatform(item.platform),
  }))
  const download = () => {
    const url = chart.current?.toDataUrl()
    if (!url) return
    const link = document.createElement('a')
    link.href = url
    link.download = 'ops-throughput-' + formatDateValue(new Date(), 'YYYY-MM-DD-HH-mm-ss', undefined, 'UTC') + '.svg'
    link.click()
  }

  return (
    <LiquidCard glass={false} className="min-w-0 gap-3 p-4" data-testid="throughput-chart">
      <div className="flex flex-wrap items-center justify-between gap-2" data-testid="throughput-chart-header">
        <h2 className="flex items-center gap-1 text-sm font-semibold">
          {title}
          {!fullscreen && <RuntimeHint text={t('admin.ops.tooltips.throughputTrend')} />}
        </h2>
        {!fullscreen && <div className="flex gap-1" data-testid="throughput-chart-toolbar">
          <RuntimeAction icon="document" label={t('admin.ops.requestDetails.title')} disabled={!ready} onClick={props.onOpenDetails} />
          <RuntimeAction icon="refresh" label={t('admin.ops.charts.resetZoomHint')} disabled={!ready} onClick={() => chart.current?.resetZoom()} />
          <RuntimeAction icon="download" label={t('admin.ops.charts.downloadChartHint')} disabled={!ready} onClick={download} />
        </div>}
      </div>
      {groups.length > 0 && (
        <div className="flex min-w-0 flex-wrap gap-1.5">
          {groups.map(group => (
            <LiquidButton key={group.id} type="button" size="sm" variant="secondary" title={group.name}
              className="h-7 min-w-0 max-w-full gap-2 px-2 text-xs font-medium" onClick={group.select}>
              <span className="truncate">{group.name}</span>
              <span className="tabular-nums text-muted-foreground">{formatNumber(group.count)}</span>
            </LiquidButton>
          ))}
        </div>
      )}
      {ready ? (
        <div className="runtime-chart">
          <D3LineChart ref={chart} key={timeRange} ariaLabel={title} data={{
            labels: points.map(p => formatHistoryLabel(p.bucket_start, timeRange)),
            datasets: [
              { label: 'QPS', data: points.map(p => p.qps), borderColor: '#3b82f6', backgroundColor: '#3b82f617',
                tension: 0.3, borderWidth: 2, pointRadius: points.length === 1 ? 3 : 0, fill: true },
              { label: tps, data: points.map(p => p.tps / 1000), borderColor: '#10b981', backgroundColor: '#10b98114',
                tension: 0.3, borderWidth: 2, pointRadius: points.length === 1 ? 3 : 0, fill: true, yAxisID: 'y1' },
            ],
          }} options={{
            plugins: {
              legend: { position: 'top', align: 'end' },
              tooltip: { callbacks: { label: ({ dataset, raw }: D3LineTooltipItem) => dataset.label + ' · ' + (raw?.toFixed(1) ?? '—') } },
              zoom: {
                pan: { enabled: true, mode: 'x', modifierKey: 'ctrl' },
                zoom: { wheel: { enabled: true }, pinch: { enabled: true }, mode: 'x' },
              },
            },
            scales: {
              x: { grid: { display: false }, ticks: { maxTicksLimit: 8 } },
              y: { position: 'left', beginAtZero: true },
              y1: { display: true, position: 'right', beginAtZero: true, grid: { display: false } },
            },
          }} />
        </div>
      ) : <TrendPlaceholder loading={loading} text={t('admin.ops.runtimeView.noRequests')} />}
    </LiquidCard>
  )
})
