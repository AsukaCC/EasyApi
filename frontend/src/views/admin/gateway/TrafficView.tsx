import { lazy, Suspense, useEffect, useState, type ReactNode } from 'react'
import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import { RouterLink, useRoute, useRouter } from '@/router/navigation'
import { gatewayPaths } from '@/router/gateway'
import { useAdminSettingsStore, useAuthStore } from '@/stores'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import LoadingState from '@/components/common/LoadingState'
import { LiquidButton, LiquidCard, buttonVariants } from '@/components/liquid'
import Icon from '@/components/icons/Icon'
import { filterQuery, forTrafficSettings, forTrafficTab, forTrafficSection, readTrafficQuery, trafficAccess, type Filters } from './traffic'
import { useTraffic } from './useTraffic'
import { LiveTraffic, TrafficHistory } from './TrafficOverview'
import TrafficFilters from './TrafficFilters'
import type { OpsRequestDetailsPreset } from '../ops/components/OpsRequestDetailsModal'
import './TrafficView.css'

const OpsDashboard = lazy(() => import('../ops/OpsDashboard'))
const Settings = lazy(() => import('../ops/components/OpsSettingsDialog'))
const RequestDetails = lazy(() => import('../ops/components/OpsRequestDetailsModal'))
const ErrorDetails = lazy(() => import('../ops/components/OpsErrorDetailsModal'))
const ErrorDetail = lazy(() => import('../ops/components/OpsErrorDetailModal'))

const TrafficRecords = lazy(() => import('./TrafficRecords'))

const icons = {
  overview: 'chartBar', analysis: 'chart', billing: 'creditCard', runtime: 'server', alerts: 'bell', logs: 'terminal',
} as const

type ErrorKind = 'request' | 'upstream'
type Details = { type: 'requests', preset: OpsRequestDetailsPreset }
  | { type: 'errors', kind: ErrorKind }
  | { type: 'error', kind: ErrorKind, id: string }

function Frame({ fullscreen, children }: { fullscreen: boolean; children: ReactNode }) {
  return fullscreen ? <main className="traffic-fullscreen">{children}</main> : <AppLayout>{children}</AppLayout>
}

export default observer(function TrafficView() {
  const { t } = useI18n()
  const router = useRouter()
  const route = useRoute()
  const admin = useAdminSettingsStore()
  const simple = useAuthStore().isSimpleMode
  const [ready, setReady] = useState(admin.loaded)
  const [thresholdRevision, setThresholdRevision] = useState(0)
  const [dialog, setDialog] = useState<Details | null>(null)
  useEffect(() => {
    let cancelled = false
    void admin.fetch().then(() => { if (!cancelled) setReady(true) })
    return () => { cancelled = true }
  }, [admin])

  const query = route.query
  const { selected, filters, rule, errorType, fullscreen, configure } = readTrafficQuery(query, admin.opsQueryModeDefault)
  const ops = admin.opsMonitoringEnabled
  const { tab, tabs, section, sections, records, inspect } = trafficAccess(query, selected, simple, ops)
  const data = useTraffic(tab, filters, ops && !records, ready)
  const { live, snapshot, revision } = data
  const showHistory = !records && (tab === 'overview' || tab === 'runtime' || tab === 'analysis')
  const canInspect = inspect && ready
  const inFullscreen = fullscreen
  // Canonicalize bookmarks for the former settings tab without discarding the selected range.
  useEffect(() => {
    if (query.tab === 'settings') {
      void router.replace({ query: { ...query, tab: undefined, fullscreen: undefined, settings: configure ? '1' : undefined } })
    }
  }, [query, router, configure])
  const toggleSettings = (open: boolean) => void router.replace({
    query: open ? forTrafficSettings(query, tab) : { ...query, settings: undefined },
  })
  const details = dialog ?? (canInspect && tab === 'analysis' && errorType ? { type: 'errors', kind: errorType } as const : null)
  const setFilters = (next: Filters) => void router.replace({ query: filterQuery(query, next) })
  const toggleFullscreen = () => void router.replace({ query: { ...query, fullscreen: inFullscreen ? undefined : '1' } })
  const close = () => {
    setDialog(null)
    if (errorType) void router.replace({ query: forTrafficSection(query, 'analysis', 'performance') })
  }
  const openRequests = (preset?: OpsRequestDetailsPreset) => setDialog({
    type: 'requests', preset: { kind: 'all', sort: 'created_at_desc', ...preset,
      title: preset?.title || t('admin.ops.requestDetails.title') },
  })
  const openErrors = (kind: ErrorKind) => setDialog({ type: 'errors', kind })
  const openError = (id: string) => setDialog({
    type: 'error', id, kind: details?.type === 'errors' ? details.kind : 'request',
  })
  const detailFilters = {
    timeRange: filters.timeRange, customStartTime: filters.start, customEndTime: filters.end,
    platform: filters.platform, groupId: filters.groupId || null,
  }

  useEffect(() => {
    if (!inFullscreen || details || configure) return
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !event.defaultPrevented && !document.querySelector('[role="dialog"]')) {
        void router.replace({ query: { ...query, fullscreen: undefined } })
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [inFullscreen, query, router, details, configure])

  const loading = <LoadingState variant="page" />
  const fullscreenLabel = t(inFullscreen ? 'gatewayTraffic.exitFullscreen' : 'admin.ops.fullscreen.enter')
  useEffect(() => { setDialog(null) }, [tab, section])
  const cadence = showHistory && data.seconds > 0 && (
    <span className="text-xs tabular-nums text-muted-foreground">
      {t('gatewayTraffic.cadence', { seconds: data.seconds })}
    </span>
  )
  const tools = (
    <div className="traffic-tools">
      {showHistory && <LiquidButton variant="outline" size="sm" type="button" className="traffic-refresh"
        aria-label={t('common.refresh')} title={t('common.refresh')} disabled={data.loading}
        onClick={() => {
          if (!ops || !admin.loaded) void admin.fetch(true)
          data.refresh()
        }}>
        <Icon name="refresh" size="sm" /><span>{t('common.refresh')}</span>
      </LiquidButton>}
      {canInspect && <LiquidButton variant="ghost" size="icon-sm" type="button" className="traffic-settings"
        title={t('admin.ops.preferences.title')} aria-label={t('admin.ops.preferences.title')}
        aria-haspopup="dialog" aria-expanded={configure} onClick={() => toggleSettings(true)}>
        <Icon name="cog" size="sm" />
      </LiquidButton>}
      <LiquidButton variant="ghost" size="icon-sm" type="button" className="traffic-expand"
        onClick={toggleFullscreen} title={fullscreenLabel} aria-label={fullscreenLabel}>
        <Icon name={inFullscreen ? 'collapse' : 'expand'} size="sm" />
      </LiquidButton>
    </div>
  )
  const top = (
    <LiquidCard glass={false} className="traffic-toolbar flex flex-row flex-wrap items-center justify-between gap-2 p-2.5">
      {inFullscreen && <h1 className="px-2 text-sm font-semibold">{t('nav.gatewayTraffic')}</h1>}
      <nav className="traffic-tabs" aria-label={t('nav.gatewayTraffic')}>
        {tabs.map(key => (
          <RouterLink key={key} to={{ path: gatewayPaths.traffic, query: key === tab && section ? forTrafficSection(query, key, section) : forTrafficTab(query, key) }}
            className={buttonVariants({ variant: 'ghost', size: 'sm' })}
            aria-current={tab === key ? 'page' : undefined}>
            <span className="traffic-tab-icon"><Icon name={icons[key]} size="sm" /></span>
            {t('gatewayTraffic.tabs.' + key)}
          </RouterLink>
        ))}
        {cadence && <div className="traffic-cadence">{cadence}</div>}
        {tools}
      </nav>
      {tab === 'runtime' && ops && ready && (
        <TrafficFilters runtime filters={filters} onChange={setFilters}
          onRequests={canInspect ? () => openRequests() : undefined}
          onErrors={canInspect ? () => openErrors('request') : undefined} />
      )}
      {sections.length > 1 && <nav className="traffic-sections" aria-label={t('gatewayTraffic.tabs.' + tab)}>
        {sections.map(key => <RouterLink key={key} to={{ path: gatewayPaths.traffic, query: forTrafficSection(query, tab, key) }}
          className={buttonVariants({ variant: 'ghost', size: 'sm' })} aria-current={section === key ? 'page' : undefined}>
          {t('gatewayTraffic.sections.' + key)}
        </RouterLink>)}
      </nav>}
    </LiquidCard>
  )

  return (
    <Frame fullscreen={inFullscreen}>
      <AdminPageLayout table={false} className="traffic-page">
        {top}
        {tab === 'overview' && <>
          {live.failed && <p role="alert" className="text-sm text-destructive">{t('gatewayTraffic.liveFailed')}</p>}
          {live.value && <LiveTraffic stats={live.value} updated={live.sampledAt} failed={live.failed} />}
          {!live.value && live.pending && !snapshot.value && loading}
        </>}
        {ready && !ops && tab === 'overview' && <p role="status" className="text-sm text-muted-foreground">
          {t('gatewayTraffic.disabled')}
        </p>}
        {showHistory && ready && ops && <>
          {tab !== 'runtime' && <TrafficFilters filters={filters} onChange={setFilters}
            onRequests={canInspect && tab !== 'overview' ? () => openRequests() : undefined}
            onErrors={canInspect && tab !== 'overview' ? () => openErrors('request') : undefined} />}
          {snapshot.failed && <p role="alert" className="text-sm text-destructive">{t('gatewayTraffic.failed')}</p>}
          {!snapshot.value && snapshot.pending && (tab !== 'overview' || !!live.value || !live.pending) && loading}
          {tab === 'overview' && snapshot.value && (
            <TrafficHistory snapshot={snapshot.value}
              onRequests={canInspect ? () => openRequests() : undefined}
              onErrors={canInspect ? () => openErrors('request') : undefined} />
          )}
        </>}
        {data.optionsFailed && <p role="alert" className="text-sm text-destructive">
          {t('admin.settings.moduleSettings.loadFailed')}
          <LiquidButton size="sm" variant="ghost" onClick={data.reloadOptions}>{t('common.tryAgain')}</LiquidButton>
        </p>}
        <Suspense fallback={loading}>
          {records ? (
            <TrafficRecords key={records} section={records} />
          ) : tab !== 'overview' && tab !== 'billing' && canInspect ? (
            <OpsDashboard thresholdRevision={thresholdRevision} tab={tab} filters={filters} revision={revision} fullscreen={inFullscreen} ruleId={rule}
              loading={snapshot.pending} snapshot={snapshot.value} onRequests={openRequests} onErrors={openErrors}
              onFilter={setFilters} showAlertEvents={data.config?.display_alert_events ?? data.optionsFailed ?? false}
              showTokenStats={data.config?.display_openai_token_stats ?? false} />
          ) : null}
        </Suspense>
        {canInspect && configure && !details && <Suspense fallback={loading}>
          <Settings initial={tab === 'runtime' ? 'thresholds' : tab === 'alerts' ? 'alerts' : 'general'}
            onClose={() => toggleSettings(false)} onSaved={section => {
              if (section === 'general') data.reloadOptions()
              if (section === 'thresholds') setThresholdRevision(n => n + 1)
              toggleSettings(false)
            }} />
        </Suspense>}
        {canInspect && details && <Suspense fallback={null}>
          {details.type === 'requests' && <RequestDetails {...detailFilters} modelValue preset={details.preset}
            onUpdateModelValue={(open: boolean) => { if (!open) close() }} onOpenErrorDetail={openError} />}
          {details.type === 'errors' && <ErrorDetails {...detailFilters} show errorType={details.kind}
            onUpdateShow={(open: boolean) => { if (!open) close() }} onOpenErrorDetail={openError} />}
          {details.type === 'error' && <ErrorDetail show errorId={details.id} errorType={details.kind}
            onUpdateShow={(open: boolean) => { if (!open) close() }} />}
        </Suspense>}
      </AdminPageLayout>
    </Frame>
  )
})
