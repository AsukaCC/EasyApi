import { useId, useState } from 'react'
import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import { LiquidButton, LiquidCard } from '@/components/liquid'
import Icon from '@/components/icons/Icon'
import type { OpsDashboardOverview, OpsMetricThresholds, OpsPercentiles } from '@/api/admin/ops'
import { formatCompactNumber } from '@/utils/format'
import { RuntimeAction, RuntimeHint } from './RuntimeControls'
import { metricTone } from './runtimeMetrics'
import type { OpsRequestDetailsPreset } from './OpsRequestDetailsModal'

interface Props {
  stats: OpsDashboardOverview
  thresholds?: OpsMetricThresholds
  fullscreen: boolean
  onRequests: (preset?: OpsRequestDetailsPreset) => void
  onErrors: (kind: 'request' | 'upstream') => void
}

const fraction = (rate: number, samples: number) => samples > 0 && Number.isFinite(rate) ? 100 * rate : null
const percent = (value: number | null) => value == null ? '—' : value.toFixed(2) + '%'
const rateText = (value: number | null | undefined) => value == null ? '—' : value.toFixed(1)
const durationText = (value: number | null | undefined) => value == null ? '—' : value.toLocaleString()
const percentiles = ['p50', 'p90', 'p95', 'p99', 'avg', 'max'] as const
const outputMetrics = ['p5', 'p10', 'p50', 'avg'] as const

export default observer(function OpsPerformance({ stats, thresholds, fullscreen, onRequests, onErrors }: Props) {
  const { t } = useI18n()
  const [expanded, setExpanded] = useState(false)
  const id = useId()
  const sla = fraction(stats.sla, stats.request_count_sla)
  const errors = fraction(stats.error_rate, stats.request_count_sla)
  const upstream = fraction(stats.upstream_error_rate, stats.request_count_sla)
  const details = t('admin.ops.requestDetails.details')
  const all = t('admin.ops.requestDetails.title')
  const cards = [
    {
      key: 'requests', icon: 'chartBar', tint: 'bg-primary/10 text-primary',
      value: stats.request_count_total.toLocaleString(), color: 'text-foreground',
      hint: 'totalRequests', meta: 'Token ' + formatCompactNumber(stats.token_consumed),
      onClick: () => onRequests({ title: all }),
    },
    {
      key: 'sla', icon: 'shield', tint: 'bg-(--color-text-success)/10 text-(--color-text-success)',
      value: percent(sla), color: metricTone('sla_percent_min', sla, thresholds),
      hint: 'sla', meta: t('admin.ops.runtimeView.slaCount') + ' ' + stats.request_count_sla.toLocaleString(),
      onClick: () => onRequests({ title: all, kind: 'error' }),
    },
    {
      key: 'errors', icon: 'exclamationCircle', tint: 'bg-(--color-text-warning)/10 text-(--color-text-warning)',
      value: percent(errors), color: metricTone('request_error_rate_percent_max', errors, thresholds),
      hint: 'errors', meta: t('admin.ops.errors') + ' ' + stats.error_count_sla.toLocaleString() +
        ' · ' + t('admin.ops.runtimeView.excluded') + ' ' + stats.business_limited_count.toLocaleString(),
      onClick: () => onErrors('request'),
    },
    {
      key: 'upstream', icon: 'cloud', tint: 'bg-primary/10 text-primary',
      value: percent(upstream), color: metricTone('upstream_error_rate_percent_max', upstream, thresholds),
      hint: 'upstreamErrors', meta: t('admin.ops.errors') + ' ' + stats.upstream_error_count_excl_429_529.toLocaleString() +
        ' · 429/529 ' + (stats.upstream_429_count + stats.upstream_529_count).toLocaleString(),
      onClick: () => onErrors('upstream'),
    },
  ] as const
  const output = stats.output_tps
  const speed = output?.sample_count ? output.avg : null
  const response = stats.duration?.p99_ms
  const first = stats.ttft?.p99_ms
  const latency = [
    { key: 'response', data: stats.duration, title: t('admin.ops.latencyDuration'), hint: 'latency', p99: response },
    { key: 'ttft', data: stats.ttft, title: t('admin.ops.ttftLabel'), hint: 'ttft', p99: first },
  ] as const
  const name = (key: string) => t('admin.ops.runtimeView.' + key)
  const statLabel = (key: string) => key === 'avg' || key === 'max' ? name(key) : key.toUpperCase()
  const samples = t('admin.ops.outputTpsSamples', { count: output?.sample_count?.toLocaleString() ?? '—' })
  const valueAt = (data: OpsPercentiles | undefined, index: typeof percentiles[number]) => data?.[index + '_ms' as keyof OpsPercentiles]

  return (
    <LiquidCard glass={false} className="min-w-0 gap-0 p-0 tabular-nums">
      <dl className="runtime-metrics">
        {cards.map(card => (
          <div key={card.key} className="min-w-0 space-y-1.5">
            <dt className="flex min-h-7 items-center gap-1 text-sm font-medium">
              <span className={'runtime-symbol ' + card.tint}><Icon name={card.icon} size="sm" /></span>
              <span>{name(card.key)}</span>
              {!fullscreen && <>
                <RuntimeHint text={t('admin.ops.tooltips.' + card.hint)} />
                <RuntimeAction label={name(card.key) + ' · ' + details} icon="arrowRight" className="runtime-drill ml-auto text-muted-foreground hover:text-primary"
                  onClick={card.onClick} />
              </>}
            </dt>
            <dd className={'break-words text-2xl font-semibold ' + card.color}>{card.value}</dd>
            <dd className="flex flex-wrap gap-x-2 text-xs text-muted-foreground">
              <span>{card.meta}</span>
            </dd>
          </div>
        ))}
      </dl>
      <div className="runtime-latency">
        {latency.map(item => (
          <div key={item.key} className="flex min-w-0 flex-wrap items-center gap-1">
            <span className="text-xs text-muted-foreground">{name(item.key)} P99</span>
            {!fullscreen && <RuntimeHint text={t('admin.ops.tooltips.' + item.hint)} />}
            <strong className={'ml-1 whitespace-nowrap text-sm font-semibold ' + (item.key === 'ttft'
              ? metricTone('ttft_p99_ms_max', first ?? null, thresholds) : '')}>
              {durationText(item.p99)}{item.p99 != null && ' ms'}
            </strong>
            {!fullscreen && <RuntimeAction icon="arrowRight" label={name(item.key) + ' · ' + details}
              className="size-6 text-muted-foreground hover:text-primary"
              onClick={() => onRequests({ title: item.title, sort: 'duration_desc' })} />}
          </div>
        ))}
        <div className="flex min-w-0 flex-wrap items-center gap-1" data-testid="output-tps-card">
          <span className="text-xs text-muted-foreground">{name('outputAverage')}</span>
          {!fullscreen && <RuntimeHint text={t('admin.ops.tooltips.outputTps')} />}
          <strong className="ml-1 whitespace-nowrap text-sm font-semibold" data-testid="output-tps-avg">
            {rateText(speed)}{speed != null && ' tok/s'}
          </strong>
        </div>
        <LiquidButton variant="ghost" size="sm" type="button" className="gap-1 px-2 text-xs text-primary"
          aria-expanded={expanded} aria-controls={id} onClick={() => setExpanded(value => !value)}>
          {name('performance')}<Icon name={expanded ? 'chevronUp' : 'chevronDown'} size="xs" />
        </LiquidButton>
      </div>
      {expanded && <div className="runtime-percentiles" id={id}>
        {latency.map(item => (
          <section key={item.key} className="min-w-0">
            <h3 className="mb-3 text-sm font-semibold">{name(item.key)} <span className="text-xs font-normal text-muted-foreground">ms</span></h3>
            <dl className="grid grid-cols-3 gap-x-3 gap-y-2">
              {percentiles.map(key => (
                <div key={key}><dt className="text-xs text-muted-foreground">{statLabel(key)}</dt>
                  <dd className="break-all text-sm font-medium">{durationText(valueAt(item.data, key))}</dd>
                </div>
              ))}
            </dl>
          </section>
        ))}
        <section className="min-w-0">
          <h3 className="mb-3 text-sm font-semibold">{name('output')} <span className="text-xs font-normal text-muted-foreground">tok/s</span></h3>
          <dl className="grid grid-cols-4 gap-2">
            {outputMetrics.map(key => (
              <div key={key}><dt className="text-xs text-muted-foreground">{statLabel(key)}</dt>
                <dd className="break-all text-sm font-medium" data-testid={key === 'avg' ? undefined : 'output-tps-' + key}>
                  {rateText(output?.sample_count ? output[key] : null)}
                </dd>
              </div>
            ))}
          </dl>
          <div className="mt-2 text-xs text-muted-foreground" data-testid="output-tps-samples">{samples}</div>
        </section>
      </div>}
    </LiquidCard>
  )
})
