import { useEffect, useId, useState } from 'react'
import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import { useAdminSettingsStore } from '@/stores'
import { opsAPI, type OpsDashboardOverview, type OpsMetricThresholds } from '@/api/admin/ops'
import { LiquidButton, LiquidCard } from '@/components/liquid'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
import { formatDateValue } from '@/utils/datetime'
import { useSample } from '../../gateway/useTraffic'
import type { OpsRequestDetailsPreset } from './OpsRequestDetailsModal'
import OpsSystemResources from './OpsSystemResources'
import OpsPerformance from './OpsPerformance'
import OpsConcurrencyCard from './OpsConcurrencyCard'
import { RuntimeHint } from './RuntimeControls'
import { diagnose, healthStatus, liveWindows, type LiveWindow } from './runtimeMetrics'
import './OpsRuntime.css'

interface Props {
  overview: OpsDashboardOverview | null
  platform: string
  groupId: string | null
  timeRange: string
  thresholds?: OpsMetricThresholds | null
  refreshToken: number
  fullscreen: boolean
  onOpenRequestDetails: (preset?: OpsRequestDetailsPreset) => void
  onOpenErrorDetails: (kind: 'request' | 'upstream') => void
}

const healthTone = {
  healthy: 'text-(--color-text-success)',
  warning: 'text-(--color-text-warning)',
  critical: 'text-destructive',
  unknown: 'text-muted-foreground',
  idle: 'text-muted-foreground',
}

const Health = observer(function Health({ overview, open, onToggle, id }: {
  overview: OpsDashboardOverview
  open: boolean
  onToggle: () => void
  id: string
}) {
  const { t } = useI18n()
  const status = healthStatus(overview)
  const empty = status === 'idle' || status === 'unknown'
  const value = Math.max(0, Math.min(100, overview.health_score ?? 0))
  return (
    <div className="runtime-health">
      <div className={'relative grid size-[4.5rem] shrink-0 place-items-center ' + healthTone[status]}>
        <svg viewBox="0 0 72 72" aria-hidden="true" className="absolute inset-0 size-full -rotate-90 fill-none" strokeWidth="5">
          <circle r="32" cx="36" cy="36" className="stroke-muted" />
          {!empty && value > 0 && <circle r="32" cx="36" cy="36" stroke="currentColor" pathLength="100"
            strokeDasharray={value + ' 100'} strokeLinecap="round" />}
        </svg>
        <span className={empty ? 'text-sm font-medium' : 'text-2xl font-semibold tabular-nums'}>
          {status === 'idle' ? t('admin.ops.idleStatus') : empty ? '—' : value}
        </span>
      </div>
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-1 text-sm font-semibold">
          {t('admin.ops.runtimeView.health')}<RuntimeHint text={t('admin.ops.tooltips.health')} />
        </div>
        <LiquidButton type="button" variant="ghost" size="sm" aria-expanded={open} aria-controls={id}
          onClick={onToggle} className="-ml-2 mt-1 gap-1 px-2 text-xs text-primary">
          {t('admin.ops.diagnosis.title')}<Icon name={open ? 'chevronUp' : 'chevronDown'} size="xs" />
        </LiquidButton>
      </div>
    </div>
  )
})

const Realtime = observer(function Realtime({ platform, groupId, timeRange, refreshToken }: Props) {
  const { t } = useI18n()
  const settings = useAdminSettingsStore()
  const [selected, setSelected] = useState<LiveWindow>('1min')
  const windows = liveWindows(timeRange)
  const current = windows.includes(selected) ? selected : '1min'
  const enabled = settings.opsRealtimeMonitoringEnabled
  const data = useSample(enabled ? JSON.stringify([platform, groupId, current]) : null, refreshToken,
    signal => opsAPI.getRealtimeTrafficSummary(current, platform, groupId, { signal }))
  useEffect(() => {
    if (data.value?.enabled === false) settings.setOpsRealtimeMonitoringEnabledLocal(false)
  }, [data.value, settings])
  const stats = data.value?.summary
  const format = (rate?: number) => rate != null && Number.isFinite(rate)
    ? rate.toLocaleString(undefined, { minimumFractionDigits: 1, maximumFractionDigits: 1 }) : '—'

  return (
    <div className="min-w-0 flex-1">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="flex items-center gap-1.5 text-sm font-semibold">
          <span className={'size-2 rounded-full ' + (data.failed ? 'bg-destructive' : stats ? 'bg-(--color-text-success)' : 'bg-muted-foreground')} />
          {t('admin.ops.runtimeView.current')}
          <RuntimeHint text={t('admin.ops.tooltips.qps')} />
        </h2>
        {enabled && <div role="group" aria-label={t('admin.ops.runtimeView.sampling')} className="flex rounded-lg bg-muted p-0.5">
          {windows.map(win => (
            <LiquidButton key={win} type="button" variant="ghost" size="sm" aria-pressed={current === win}
              className="h-6 px-2 text-xs text-muted-foreground tabular-nums pointer-coarse:h-8 pointer-coarse:px-2 aria-pressed:bg-card aria-pressed:text-primary aria-pressed:shadow-xs"
              onClick={() => setSelected(win)}>{win.replace('min', 'm')}</LiquidButton>
          ))}
        </div>}
      </div>
      {(!enabled || data.disabled) ? (
        <p className="mt-3 text-sm text-muted-foreground">{t('admin.ops.concurrency.disabledHint')}</p>
      ) : (
        <>
          <dl className="mt-2 grid grid-cols-2 gap-2 tabular-nums" aria-busy={data.pending}>
            {(['qps', 'tps'] as const).map(key => (
              <div key={key} className="flex min-w-0 flex-wrap items-baseline gap-x-1.5">
                <dt className="text-xs font-medium text-muted-foreground">{key.toUpperCase()}</dt>
                <dd className="-order-1 break-all text-xl font-semibold">{format(stats?.[key]?.current)}</dd>
                <dd className="mt-1 flex w-full flex-wrap gap-x-2 text-xs text-muted-foreground">
                  <span>{t('admin.ops.peak')} {format(stats?.[key]?.peak)}</span>
                  <span>{t('admin.ops.average')} {format(stats?.[key]?.avg)}</span>
                </dd>
              </div>
            ))}
          </dl>
          {data.failed && <p className="mt-1 text-xs text-destructive" role="alert">{t('admin.ops.runtimeView.unavailable')}</p>}
        </>
      )}
    </div>
  )
})

export default observer(function OpsDashboardHeader(props: Props) {
  const { t } = useI18n()
  const [diagnosis, setDiagnosis] = useState(false)
  const [tasks, setTasks] = useState(false)
  const diagnosticId = useId()
  const { overview, fullscreen } = props
  const jobs = overview?.job_heartbeats ?? []
  return (
    <>
      <div className="runtime-live">
        <LiquidCard glass={false} className="runtime-pulse min-w-0 gap-4 p-4">
          {overview && <Health overview={overview} id={diagnosticId} open={diagnosis} onToggle={() => setDiagnosis(d => !d)} />}
          <Realtime {...props} />
        </LiquidCard>
        <OpsConcurrencyCard platformFilter={props.platform} groupIdFilter={props.groupId} refreshToken={props.refreshToken} />
      </div>
      {overview && <>
        {diagnosis && <LiquidCard glass={false} className="gap-3 p-4" id={diagnosticId} aria-label={t('admin.ops.diagnosis.title')}>
          {diagnose(overview).map(item => {
            const key = 'admin.ops.diagnosis.' + item.key
            return (
              <div key={key} className="flex items-start gap-2 text-sm">
                <Icon name={item.severity === 'info' ? 'infoCircle' : 'exclamationTriangle'} size="sm"
                  className={'mt-0.5 shrink-0 ' + (item.severity === 'critical' ? 'text-destructive' : item.severity === 'warning' ? 'text-(--color-text-warning)' : 'text-primary')} />
                <div className="min-w-0 space-y-1">
                  <div className="font-semibold">{t(key, item.params)}</div>
                  <p className="text-xs text-muted-foreground">{t(key + 'Impact')}</p>
                  {item.severity !== 'info' && <p className="text-xs">{t(key + 'Action')}</p>}
                </div>
              </div>
            )
          })}
        </LiquidCard>}
        <OpsPerformance stats={overview} thresholds={props.thresholds ?? undefined} fullscreen={fullscreen}
          onRequests={props.onOpenRequestDetails} onErrors={props.onOpenErrorDetails} />
        <OpsSystemResources metrics={overview.system_metrics} jobs={jobs} fullscreen={fullscreen} onOpenJobs={() => setTasks(true)} />
      </>}
      {tasks && !fullscreen && (
        <BaseDialog show title={t('admin.ops.jobs')} width="wide" onClose={() => setTasks(false)}>
          {!jobs.length && <p className="py-8 text-center text-sm text-muted-foreground">{t('admin.ops.noData')}</p>}
          <div className="divide-y divide-border">
            {jobs.map(job => (
              <div key={job.job_name} className="space-y-2 py-3 first:pt-0 last:pb-0">
                <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
                  <strong className="break-all">{job.job_name}</strong>
                  <span className="text-xs text-muted-foreground tabular-nums">
                    {job.last_duration_ms != null && job.last_duration_ms + ' ms · '}
                    {formatDateValue(job.updated_at)}
                  </span>
                </div>
                <dl className="grid gap-2 text-xs sm:grid-cols-3">
                  {([['lastRun', job.last_run_at], ['lastSuccess', job.last_success_at], ['lastError', job.last_error_at]] as const)
                    .map(([key, time]) => (
                      <div key={key}>
                        <dt className="text-muted-foreground">{t('admin.ops.' + key)}</dt>
                        <dd className="mt-1 tabular-nums">{time ? formatDateValue(time) : '—'}</dd>
                      </div>
                    ))}
                </dl>
                {job.last_error && <p className="break-words text-xs text-destructive">{job.last_error}</p>}
              </div>
            ))}
          </div>
        </BaseDialog>
      )}
    </>
  )
})
