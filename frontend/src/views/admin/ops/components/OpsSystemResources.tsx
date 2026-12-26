import { observer } from 'mobx-react-lite'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'
import type { OpsJobHeartbeat, OpsSystemMetricsSnapshot } from '@/api/admin/ops'
import Icon from '@/components/icons/Icon'
import { LiquidButton, LiquidCard } from '@/components/liquid'
import { useI18n } from '@/i18n'
import { formatDateWithOptions } from '@/utils/datetime'
import { formatMemorySizeMB } from '../utils/opsFormatters'

interface Props {
  metrics?: OpsSystemMetricsSnapshot | null
  jobs: OpsJobHeartbeat[]
  fullscreen?: boolean
  onOpenJobs: () => void
}

const muted = 'text-muted-foreground'
const normal = 'text-(--color-text-success)'
const warning = 'text-(--color-text-warning)'

function loadColor(value: number | null, warnAt: number, criticalAt: number) {
  if (value == null) return muted
  if (value >= criticalAt) return 'text-destructive'
  return value >= warnAt ? warning : normal
}

function percent(value?: number | null) {
  return typeof value === 'number' && Number.isFinite(value) ? value : null
}

export default observer(function OpsSystemResources({ metrics, jobs, fullscreen, onOpenJobs }: Props) {
  const { t } = useI18n()
  const cpu = percent(metrics?.cpu_usage_percent)
  const memory = percent(metrics?.memory_usage_percent)
  const active = metrics?.db_conn_active
  const idle = metrics?.db_conn_idle
  const waiting = metrics?.db_conn_waiting
  const max = metrics?.db_max_open_conns
  // Idle SQLite connections are available for reuse, even when the pool has opened every slot.
  const usage = active != null && max != null && max > 0 ? Math.min(100, active / max * 100) : null
  const dbOk = metrics?.db_ok
  const queue = metrics?.concurrency_queue_depth
  const failedJobs = jobs.filter(job =>
    job.last_error_at && (!job.last_success_at || job.last_error_at > job.last_success_at),
  ).length
  const cards = [
    {
      key: 'cpu', label: 'CPU', value: cpu == null ? '—' : cpu.toFixed(1) + '%',
      color: loadColor(cpu, 80, 95),
      detail: cpu == null ? null : t('common.warning') + ' 80% · ' + t('common.critical') + ' 95%',
    },
    {
      key: 'memory', label: t('admin.ops.memory'), value: memory == null ? '—' : memory.toFixed(1) + '%',
      color: loadColor(memory, 85, 95),
      detail: metrics?.memory_used_mb != null && metrics.memory_total_mb != null
        ? formatMemorySizeMB(metrics.memory_used_mb) + ' / ' + formatMemorySizeMB(metrics.memory_total_mb) : null,
    },
    {
      key: 'db', label: t('admin.ops.db'),
      value: dbOk === false ? t('admin.ops.diagnosis.dbDown')
        : usage != null ? usage.toFixed(0) + '%' : dbOk ? t('admin.ops.ok') : '—',
      color: dbOk === false ? 'text-destructive' : dbOk && usage == null ? normal : loadColor(usage, 70, 90),
      detail: [
        active != null ? t('admin.ops.active') + ' ' + active + ' / ' + (max != null && max > 0 ? max : '—') : null,
        idle != null ? t('admin.ops.idle') + ' ' + idle : null,
        waiting != null ? t('admin.ops.waiting') + ' ' + waiting : null,
      ].filter(Boolean).join(' · '),
    },
    {
      key: 'queue', label: t('admin.ops.queue'), value: queue ?? '—',
      color: queue == null ? muted : 'text-foreground',
      detail: queue != null && metrics?.created_at
        ? t('admin.ops.collectedAt') + ' ' + formatDateWithOptions(metrics.created_at, { hour: '2-digit', minute: '2-digit', second: '2-digit' }) : null,
    },
    {
      key: 'jobs', label: t('admin.ops.jobs'),
      value: !jobs.length ? t('admin.ops.noData') : failedJobs ? t('common.warning') : t('admin.ops.ok'),
      color: !jobs.length ? muted : failedJobs ? warning : normal,
      detail: t('common.total') + ' ' + jobs.length + ' · ' + t('common.warning') + ' ' + failedJobs,
    },
  ]

  return (
    <LiquidCard glass={false} className="gap-0 p-0" data-testid="system-resources">
      <dl aria-label={t('admin.ops.systemHealth')}
        className="runtime-resources">
        {cards.map(card => (
          <div key={card.key} className="min-w-0">
            <dt className="flex min-h-6 items-center gap-1 text-xs font-medium text-muted-foreground">
              {card.label}
              {!fullscreen && (
                <Tooltip>
                  <TooltipTrigger render={<LiquidButton type="button" variant="ghost" size="icon-sm" aria-label={card.label} className="size-6" />}>
                    <Icon name="infoCircle" size="sm" />
                  </TooltipTrigger>
                  <TooltipContent glass={false}>{t('admin.ops.tooltips.' + card.key)}</TooltipContent>
                </Tooltip>
              )}
              {!fullscreen && card.key === 'jobs' && (
                <LiquidButton variant="ghost" size="sm" type="button" className="ml-auto h-6 px-1 text-xs text-primary"
                  onClick={onOpenJobs}>
                  {t('admin.ops.requestDetails.details')}
                </LiquidButton>
              )}
            </dt>
            <dd className={'mt-1 text-lg font-semibold tabular-nums ' + card.color}>{card.value}</dd>
            {!fullscreen && card.detail && (
              <dd className="mt-1 text-xs text-muted-foreground tabular-nums">{card.detail}</dd>
            )}
          </div>
        ))}
      </dl>
    </LiquidCard>
  )
})
