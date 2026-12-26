import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import type { OpsThroughputTrendPoint } from '@/api/admin/ops'
import { formatHistoryLabel } from '../utils/opsFormatters'
import { LiquidCard } from '@/components/liquid'
import D3LineChart from '@/components/charts/d3/D3LineChart'
import type { D3LineTooltipItem } from '@/components/charts/d3/chartTypes'
import { RuntimeHint, TrendPlaceholder } from './RuntimeControls'

interface Props {
  points: OpsThroughputTrendPoint[]
  loading: boolean
  timeRange: string
  fullscreen: boolean
}

export default observer(function OpsSwitchRateTrendChart({ points, loading, timeRange, fullscreen }: Props) {
  const { t } = useI18n()
  const title = t('admin.ops.switchRateTrend')
  const rate = t('admin.ops.switchRate')
  const requests = points.reduce((total, point) => total + point.request_count, 0)
  const switches = points.reduce((total, point) => total + (point.switch_count ?? 0), 0)
  return (
    <LiquidCard glass={false} className="min-w-0 gap-3 p-4" data-testid="switch-chart">
      <div className="flex min-h-7 flex-wrap items-center justify-between gap-2">
        <h2 className="flex items-center gap-1 text-sm font-semibold">
          {title}
          {!fullscreen && <RuntimeHint text={t('admin.ops.tooltips.switchRateTrend')} />}
        </h2>
        <span className="text-xs text-muted-foreground">{t('admin.ops.runtimeView.hours')}</span>
      </div>
      {requests > 0 ? (
        <>
          <div className="flex flex-wrap items-end gap-2">
            <span className="text-xl font-semibold tabular-nums">{(switches / requests).toFixed(3)}</span>
            <span className="mb-0.5 text-xs text-muted-foreground">{rate}</span>
          </div>
          <div className="runtime-chart">
            <D3LineChart ariaLabel={title} data={{
              labels: points.map(p => formatHistoryLabel(p.bucket_start, timeRange)),
              datasets: [{
                label: rate, data: points.map(p => p.request_count > 0 ? (p.switch_count ?? 0) / p.request_count : 0),
                borderColor: '#0d9488', backgroundColor: '#0d948819', fill: true, tension: 0.3,
                borderWidth: 2, pointRadius: points.length === 1 ? 3 : 0,
              }],
            }} options={{
              plugins: {
                legend: { display: false },
                tooltip: { callbacks: { label: ({ raw }: D3LineTooltipItem) => rate + ' · ' + (raw?.toFixed(3) ?? '—') } },
              },
              scales: { x: { grid: { display: false }, ticks: { maxTicksLimit: 6 } }, y: { beginAtZero: true } },
            }} />
          </div>
        </>
      ) : <TrendPlaceholder loading={loading} text={t('admin.ops.runtimeView.noSwitches')} />}
    </LiquidCard>
  )
})
