import { observer } from 'mobx-react-lite'
import { opsAPI, type OpsDashboardSnapshotV2Response } from '@/api/admin/ops'
import { useI18n } from '@/i18n'
import { snapshotParams, type Filters } from '../gateway/traffic'
import { useSample } from '../gateway/useTraffic'
import type { OpsRequestDetailsPreset } from './components/OpsRequestDetailsModal'
import OpsDashboardHeader from './components/OpsDashboardHeader'
import OpsConcurrencyCard from './components/OpsConcurrencyCard'
import OpsSwitchRateTrendChart from './components/OpsSwitchRateTrendChart'
import OpsThroughputTrendChart from './components/OpsThroughputTrendChart'
import OpsErrorTrendChart from './components/OpsErrorTrendChart'
import OpsErrorDistributionChart from './components/OpsErrorDistributionChart'
import OpsLatencyChart from './components/OpsLatencyChart'
import OpsOpenAITokenStatsCard from './components/OpsOpenAITokenStatsCard'
import OpsAlertEventsCard from './components/OpsAlertEventsCard'
import OpsAlertRulesCard from './components/OpsAlertRulesCard'
import OpsSystemLogTable from './components/OpsSystemLogTable'

interface Props {
  tab: 'analysis' | 'runtime' | 'alerts' | 'logs'
  filters: Filters
  revision: number
  fullscreen: boolean
  ruleId: string
  showAlertEvents: boolean
  showTokenStats: boolean
  snapshot?: OpsDashboardSnapshotV2Response
  loading: boolean
  onRequests: (preset?: OpsRequestDetailsPreset) => void
  onErrors: (kind: 'request' | 'upstream') => void
  onFilter: (next: Filters) => void
}

const Analysis = observer(function Analysis({ filters, snapshot, loading, onErrors, revision, showTokenStats }: Props) {
  const { t } = useI18n()
  const params = snapshotParams(filters)
  const key = JSON.stringify(params)
  const latency = useSample(key, revision, signal => opsAPI.getLatencyHistogram(params, { signal }))
  const distribution = useSample(key, revision, signal => opsAPI.getErrorDistribution(params, { signal }))
  return (
    <>
      {(latency.failed || distribution.failed) &&
        <p role="alert" className="text-sm text-destructive">{t('admin.ops.failedToLoadData')}</p>}
      <div className="grid min-w-0 gap-4 xl:grid-cols-2">
        <OpsLatencyChart latencyData={latency.value ?? null} loading={latency.pending} />
        <OpsErrorDistributionChart data={distribution.value ?? null} loading={distribution.pending}
          onOpenDetails={() => onErrors('request')} />
      </div>
      <OpsErrorTrendChart points={snapshot?.error_trend.points ?? []} loading={loading}
        timeRange={filters.timeRange} onOpenRequestErrors={() => onErrors('request')}
        onOpenUpstreamErrors={() => onErrors('upstream')} />
      {showTokenStats && <OpsOpenAITokenStatsCard platformFilter={filters.platform}
        groupIdFilter={filters.groupId || null} refreshToken={revision} />}
    </>
  )
})

const Runtime = observer(function Runtime({ filters, snapshot, onFilter, revision, loading, fullscreen, onRequests, onErrors }: Props) {
  const { t } = useI18n()
  const { platform, groupId, mode, timeRange } = filters
  const thresholds = useSample('thresholds', 0, () => opsAPI.getMetricThresholds())
  // Account switch rate uses a fixed five-hour window independent of the history selector.
  const switches = useSample(JSON.stringify([platform, groupId, mode]), revision, signal => {
    const end = Date.now()
    return opsAPI.getThroughputTrend({
      platform: platform || undefined, group_id: groupId || undefined, mode,
      start_time: new Date(end - 5 * 3600000).toISOString(), end_time: new Date(end).toISOString(),
    }, { signal })
  })
  const trend = snapshot?.throughput_trend
  return (
    <>
      {(switches.failed || thresholds.failed) &&
        <p role="alert" className="text-sm text-destructive">{t('admin.ops.failedToLoadData')}</p>}
      <OpsDashboardHeader overview={snapshot?.overview ?? null} platform={platform}
        groupId={groupId || null} timeRange={timeRange} thresholds={thresholds.value ?? null}
        refreshToken={revision} fullscreen={fullscreen} onOpenRequestDetails={onRequests} onOpenErrorDetails={onErrors} />
      <div className="grid min-w-0 gap-4 xl:grid-cols-2">
        <OpsConcurrencyCard platformFilter={platform} groupIdFilter={groupId || null} refreshToken={revision} />
        <OpsSwitchRateTrendChart points={switches.value?.points ?? []} loading={switches.pending}
          timeRange="5h" fullscreen={fullscreen} />
      </div>
      <OpsThroughputTrendChart points={trend?.points ?? []} byPlatform={trend?.by_platform ?? []}
        topGroups={trend?.top_groups ?? []} loading={loading} timeRange={timeRange} fullscreen={fullscreen}
        onSelectPlatform={(next: string) => onFilter({ ...filters, platform: next, groupId: '' })}
        onSelectGroup={(next: string) => onFilter({ ...filters, groupId: next })}
        onOpenDetails={onRequests} />
    </>
  )
})

export default function OpsDashboard(props: Props) {
  switch (props.tab) {
    case 'analysis': return <Analysis {...props} />
    case 'runtime': return <Runtime {...props} />
    case 'alerts': return (
      <>
        {props.showAlertEvents && <OpsAlertEventsCard />}
        <OpsAlertRulesCard key={props.ruleId} ruleId={props.ruleId} />
      </>
    )
    case 'logs': return <OpsSystemLogTable platformFilter={props.filters.platform} refreshToken={props.revision} />
  }
}
