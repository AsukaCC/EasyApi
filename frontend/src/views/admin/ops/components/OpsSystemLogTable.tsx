import LoadingState from '@/components/common/LoadingState'
import { usePageRequest } from '@/composables/usePageRequest'
import { useListColumns } from '@/composables/useListColumns'
import { LiquidBadge, LiquidButton, LiquidInput, LiquidSwitch } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import { formatDateWithOptions } from '@/utils/datetime'
import { computed, onMounted, reactive, ref, watch } from '@/ui/state'
import DataTable from '@/components/common/DataTable'
import type { Column } from '@/components/common/types'
import { useI18n } from '@/i18n'
import {
  opsAPI,
  type OpsRuntimeLogConfig,
  type OpsSystemLog,
  type OpsSystemLogSinkHealth,
} from '@/api/admin/ops'
import Pagination from '@/components/common/Pagination'
import Select from '@/components/common/Select'
import { useAppStore } from '@/stores'
import { extractApiErrorMessage } from '@/utils/apiError'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
import ListPage, { ListFilterButton } from '@/components/layout/ListPage'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { getPageSizePreferences } from '@/composables/usePersistedPageSize'

import * as ui from '@/ui/view'
import './OpsSystemLogTable.css'

export default ui.view('OpsSystemLogTable', ['platformFilter', 'refreshToken'], [], [], (ctx) => {
  const appStore = useAppStore()
  const { t } = useI18n()

  const props = ctx.defaults<{
    platformFilter?: string
    refreshToken?: number
  }>({
    platformFilter: '',
    refreshToken: 0,
  })

  const loading = ref(false)
  const logs = ref<OpsSystemLog[]>([])
  const total = ref(0)
  const page = ref(1)
  const { pageSize: initialSize, pageSizes } = getPageSizePreferences(200)
  const pageSize = ref(initialSize)
  const expanded = ref(false)
  const configOpen = ref(false)
  const configFailed = ref(false)

  const health = ref<OpsSystemLogSinkHealth>({
    queue_depth: 0,
    queue_capacity: 0,
    dropped_count: 0,
    write_failed_count: 0,
    written_count: 0,
    avg_write_delay_ms: 0,
  })

  const runtimeLoading = ref(false)
  const runtimeSaving = ref(false)
  const runtimeConfig = reactive<OpsRuntimeLogConfig>({
    level: 'info',
    persist_access_logs: false,
    enable_sampling: false,
    sampling_initial: 100,
    sampling_thereafter: 100,
    caller: true,
    stacktrace_level: 'error',
    retention_days: 30,
  })

  const filters = reactive({
    time_range: '1h' as '5m' | '30m' | '1h' | '6h' | '24h' | '7d' | '30d',
    start_time: '',
    end_time: '',
    host: '',
    level: '',
    component: '',
    request_id: '',
    client_request_id: '',
    user_id: '',
    api_key_id: '',
    account_id: '',
    platform: '',
    model: '',
    q: '',
  })

  const runtimeLevelOptions = [
    { value: 'debug', label: 'debug' },
    { value: 'info', label: 'info' },
    { value: 'warn', label: 'warn' },
    { value: 'error', label: 'error' },
  ]

  const stacktraceLevelOptions = [
    { value: 'none', label: 'none' },
    { value: 'error', label: 'error' },
    { value: 'fatal', label: 'fatal' },
  ]

  const timeRangeOptions = [
    { value: '5m', label: '5m' },
    { value: '30m', label: '30m' },
    { value: '1h', label: '1h' },
    { value: '6h', label: '6h' },
    { value: '24h', label: '24h' },
    { value: '7d', label: '7d' },
    { value: '30d', label: '30d' },
  ]

  const filterLevelOptions = computed(() => [
    { value: '', label: t('admin.ops.systemLogs.allLevels') },
    { value: 'debug', label: 'debug' },
    { value: 'info', label: 'info' },
    { value: 'warn', label: 'warn' },
    { value: 'error', label: 'error' },
  ])

  const levelBadgeVariant = (level: string) => {
    const v = String(level || '').toLowerCase()
    if (v === 'error' || v === 'fatal') return 'destructive'
    if (v === 'warn' || v === 'warning') return 'warning'
    if (v === 'debug') return 'secondary'
    return 'info'
  }

  const formatTime = (value: string) => {
    if (!value) return '-'
    const d = new Date(value)
    if (Number.isNaN(d.getTime())) return value
    return formatDateWithOptions(d, undefined, undefined)
  }

  const getExtraString = (extra: Record<string, any> | undefined, key: string) => {
    if (!extra) return ''
    const v = extra[key]
    if (v == null) return ''
    if (typeof v === 'string') return v.trim()
    if (typeof v === 'number' || typeof v === 'boolean') return String(v)
    return ''
  }

  const formatSystemLogDetail = (row: OpsSystemLog) => {
    const parts: string[] = []
    const msg = String(row.message || '').trim()
    if (msg) parts.push(msg)

    const extra = row.extra || {}
    const statusCode = getExtraString(extra, 'status_code')
    const latencyMs = getExtraString(extra, 'latency_ms')
    const method = getExtraString(extra, 'method')
    const path = getExtraString(extra, 'path')
    const clientIP = getExtraString(extra, 'client_ip')
    const protocol = getExtraString(extra, 'protocol')

    const accessParts: string[] = []
    if (statusCode) accessParts.push(`status=${statusCode}`)
    if (latencyMs) accessParts.push(`latency_ms=${latencyMs}`)
    if (method) accessParts.push(`method=${method}`)
    if (path) accessParts.push(`path=${path}`)
    if (clientIP) accessParts.push(`ip=${clientIP}`)
    if (protocol) accessParts.push(`proto=${protocol}`)
    if (accessParts.length > 0) parts.push(accessParts.join(' '))

    const corrParts: string[] = []
    if (row.request_id) corrParts.push(`req=${row.request_id}`)
    if (row.client_request_id) corrParts.push(`client_req=${row.client_request_id}`)
    if (row.user_id != null) corrParts.push(`user=${row.user_id}`)
    if (row.api_key_id != null) corrParts.push(`key=${row.api_key_id}`)
    if (row.account_id != null) corrParts.push(`acc=${row.account_id}`)
    if (row.platform) corrParts.push(`platform=${row.platform}`)
    if (row.model) corrParts.push(`model=${row.model}`)
    if (corrParts.length > 0) parts.push(corrParts.join(' '))

    const errors = getExtraString(extra, 'errors')
    if (errors) parts.push(`errors=${errors}`)
    const err = getExtraString(extra, 'err') || getExtraString(extra, 'error')
    if (err) parts.push(`error=${err}`)

    // 用空格拼接，交给 CSS 自动换行，尽量“填满再换行”。
    return parts.join('  ')
  }

  const toRFC3339 = (value: string) => {
    if (!value) return undefined
    const d = new Date(value)
    if (Number.isNaN(d.getTime())) return undefined
    return d.toISOString()
  }

  const buildQuery = () => {
    const query: Record<string, any> = {
      page: page.value,
      page_size: pageSize.value,
      time_range: filters.time_range,
    }

    if (filters.time_range === '30d') {
      query.time_range = '30d'
    }
    if (filters.start_time) query.start_time = toRFC3339(filters.start_time)
    if (filters.end_time) query.end_time = toRFC3339(filters.end_time)
    if (filters.host.trim()) query.host = filters.host.trim()
    if (filters.level.trim()) query.level = filters.level.trim()
    if (filters.component.trim()) query.component = filters.component.trim()
    if (filters.request_id.trim()) query.request_id = filters.request_id.trim()
    if (filters.client_request_id.trim()) query.client_request_id = filters.client_request_id.trim()
    if (filters.user_id.trim()) {
      query.user_id = filters.user_id.trim()
    }
    if (filters.api_key_id.trim()) {
      query.api_key_id = filters.api_key_id.trim()
    }
    if (filters.account_id.trim()) {
      query.account_id = filters.account_id.trim()
    }
    if (filters.platform.trim()) query.platform = filters.platform.trim()
    if (filters.model.trim()) query.model = filters.model.trim()
    if (filters.q.trim()) query.q = filters.q.trim()
    return query
  }

  const logQuery = usePageRequest(loading)
  const fetchLogs = () => {
    const query = buildQuery()
    return logQuery.load(page.value,
      next => opsAPI.listSystemLogs({ ...query, page: next }),
      res => {
        logs.value = res.items || []
        page.value = res.page
        total.value = res.total || 0
      },
      () => {
        logs.value = []
        page.value = 1
        total.value = 0
        appStore.showError(t('admin.ops.systemLogs.loadFailed'))
      },
    )
  }

  const fetchHealth = async () => {
    try {
      health.value = await opsAPI.getSystemLogSinkHealth()
    } catch {
      // 忽略健康数据读取失败，不影响主流程。
    }
  }

  const loadRuntimeConfig = async () => {
    runtimeLoading.value = true
    configFailed.value = false
    try {
      const cfg = await opsAPI.getRuntimeLogConfig()
      runtimeConfig.level = cfg.level
      runtimeConfig.persist_access_logs = cfg.persist_access_logs
      runtimeConfig.enable_sampling = cfg.enable_sampling
      runtimeConfig.sampling_initial = cfg.sampling_initial
      runtimeConfig.sampling_thereafter = cfg.sampling_thereafter
      runtimeConfig.caller = cfg.caller
      runtimeConfig.stacktrace_level = cfg.stacktrace_level
      runtimeConfig.retention_days = cfg.retention_days
    } catch {
      configFailed.value = true
    } finally {
      runtimeLoading.value = false
    }
  }

  const saveRuntimeConfig = async () => {
    runtimeSaving.value = true
    try {
      const saved = await opsAPI.updateRuntimeLogConfig({ ...runtimeConfig })
      runtimeConfig.level = saved.level
      runtimeConfig.persist_access_logs = saved.persist_access_logs
      runtimeConfig.enable_sampling = saved.enable_sampling
      runtimeConfig.sampling_initial = saved.sampling_initial
      runtimeConfig.sampling_thereafter = saved.sampling_thereafter
      runtimeConfig.caller = saved.caller
      runtimeConfig.stacktrace_level = saved.stacktrace_level
      runtimeConfig.retention_days = saved.retention_days
      configOpen.value = false
      appStore.showSuccess(t('admin.ops.systemLogs.runtimeConfigActive'))
    } catch (err: any) {
      console.error('[OpsSystemLogTable] Failed to save runtime log config', err)
      appStore.showError(err?.response?.data?.detail || t('admin.ops.systemLogs.runtimeConfigSaveFailed'))
    } finally {
      runtimeSaving.value = false
    }
  }

  const resetRuntimeConfig = async () => {
    const ok = window.confirm(t('admin.ops.systemLogs.resetRuntimeConfigConfirm'))
    if (!ok) return

    runtimeSaving.value = true
    try {
      const saved = await opsAPI.resetRuntimeLogConfig()
      runtimeConfig.level = saved.level
      runtimeConfig.persist_access_logs = saved.persist_access_logs
      runtimeConfig.enable_sampling = saved.enable_sampling
      runtimeConfig.sampling_initial = saved.sampling_initial
      runtimeConfig.sampling_thereafter = saved.sampling_thereafter
      runtimeConfig.caller = saved.caller
      runtimeConfig.stacktrace_level = saved.stacktrace_level
      runtimeConfig.retention_days = saved.retention_days
      appStore.showSuccess(t('admin.ops.systemLogs.runtimeConfigReset'))
      await fetchHealth()
    } catch (err: any) {
      console.error('[OpsSystemLogTable] Failed to reset runtime log config', err)
      appStore.showError(err?.response?.data?.detail || t('admin.ops.systemLogs.runtimeConfigResetFailed'))
    } finally {
      runtimeSaving.value = false
    }
  }

  const cleanupCurrentFilter = async () => {
    const ok = window.confirm(t('admin.ops.systemLogs.cleanupConfirm'))
    if (!ok) return
    try {
      const payload = {
        start_time: toRFC3339(filters.start_time),
        end_time: toRFC3339(filters.end_time),
        host: filters.host.trim() || undefined,
        level: filters.level.trim() || undefined,
        component: filters.component.trim() || undefined,
        request_id: filters.request_id.trim() || undefined,
        client_request_id: filters.client_request_id.trim() || undefined,
        user_id: filters.user_id.trim() || undefined,
        api_key_id: filters.api_key_id.trim() || undefined,
        account_id: filters.account_id.trim() || undefined,
        platform: filters.platform.trim() || undefined,
        model: filters.model.trim() || undefined,
        q: filters.q.trim() || undefined,
      }
      const res = await opsAPI.cleanupSystemLogs(payload)
      appStore.showSuccess(t('admin.ops.systemLogs.cleanupSuccess', { count: res.deleted || 0 }))
      page.value = 1
      await Promise.all([fetchLogs(), fetchHealth()])
    } catch (err: any) {
      console.error('[OpsSystemLogTable] Failed to cleanup logs', err)
      appStore.showError(
        extractApiErrorMessage(err, t('admin.ops.systemLogs.cleanupFailed'), {
          OPS_SYSTEM_LOG_CLEANUP_FILTER_REQUIRED: t('admin.ops.systemLogs.cleanupFilterRequired'),
        }),
      )
    }
  }

  const resetFilters = () => {
    filters.time_range = '1h'
    filters.start_time = ''
    filters.end_time = ''
    filters.host = ''
    filters.level = ''
    filters.component = ''
    filters.request_id = ''
    filters.client_request_id = ''
    filters.user_id = ''
    filters.api_key_id = ''
    filters.account_id = ''
    filters.platform = props.platformFilter || ''
    filters.model = ''
    filters.q = ''
    page.value = 1
    fetchLogs()
  }

  watch(
    () => props.platformFilter,
    (v) => {
      if (v && !filters.platform) {
        filters.platform = v
        page.value = 1
        fetchLogs()
      }
    },
  )

  watch(
    () => props.refreshToken,
    () => {
      fetchLogs()
      fetchHealth()
    },
  )

  const onPageChange = (next: number) => {
    page.value = next
    fetchLogs()
  }

  const onPageSizeChange = (next: number) => {
    pageSize.value = next
    page.value = 1
    fetchLogs()
  }

  const applyFilters = () => {
    page.value = 1
    fetchLogs()
  }

  const allColumns = computed<Column[]>(() => [
    { key: 'created_at', label: t('admin.ops.systemLogs.time'), formatter: formatTime },
    { key: 'host', label: t('admin.ops.systemLogs.host') },
    { key: 'level', label: t('admin.ops.systemLogs.level') },
    { key: 'message', label: t('admin.ops.systemLogs.logDetails'), minWidth: '18rem' },
  ])
  const columnSettings = useListColumns('system-logs', () => allColumns.value)
  const { columns } = columnSettings

  onMounted(async () => {
    if (props.platformFilter) {
      filters.platform = props.platformFilter
    }
    await Promise.all([fetchLogs(), fetchHealth()])
  })

  const key = 'admin.ops.systemLogs'
  const extraFields = [
    ['component', 'component'], ['host', 'host'], ['request_id', 'requestId'],
    ['client_request_id', 'clientRequestId'], ['user_id', 'userId'], ['api_key_id', 'keyId'],
    ['account_id', 'accountId'], ['platform', 'platform'], ['model', 'model'],
  ] as const
  const timeFields = [['start_time', 'startTime'], ['end_time', 'endTime']] as const
  const numericOptions = [
    ['sampling_initial', 'samplingInitial'], ['sampling_thereafter', 'samplingThereafter'], ['retention_days', 'retentionDays'],
  ] as const
  const switches = [
    ['caller', 'caller'], ['enable_sampling', 'sampling'], ['persist_access_logs', 'persistAccessLogs'],
  ] as const
  const extraCount = computed(() => [...timeFields, ...extraFields].filter(([field]) =>
    field === 'platform' ? filters[field] !== props.platformFilter : filters[field].trim(),
  ).length)
  const label = (name: string) => t(`${key}.${name}`)
  const renderFilters = () => (
    <form id="system-log-search" className="contents" onSubmit={event => { event.preventDefault(); applyFilters() }}>
      <InputGroup className="w-full sm:w-72">
        <InputGroupAddon align="inline-start"><Icon name="search" size="sm" /></InputGroupAddon>
        <InputGroupInput type="search" aria-label={label('keyword')} placeholder={label('keywordPlaceholder')}
          value={filters.q} onChange={event => { filters.q = event.currentTarget.value }} />
      </InputGroup>
      <Select className="w-24" options={timeRangeOptions} ariaLabel={label('timeRange')} modelValue={filters.time_range}
        onUpdateModelValue={(value: typeof filters.time_range) => { filters.time_range = value }} />
      <Select className="w-32" options={filterLevelOptions.value} ariaLabel={label('level')} modelValue={filters.level}
        onUpdateModelValue={(value: string) => { filters.level = value }} />
      <ListFilterButton expanded={expanded.value} count={extraCount.value} onClick={() => { expanded.value = !expanded.value }} />
    </form>
  )

  const renderAdvanced = () => expanded.value && (
    <div className="log-filters">
      {timeFields.map(([field, name]) => (
        <label key={field} className="grid min-w-0 gap-1 text-sm">
          {label(name)}
          <DateTimePicker type="datetime-local" aria-label={label(name)} modelValue={filters[field]}
            onUpdateModelValue={(value: string) => { filters[field] = value }} />
        </label>
      ))}
      {extraFields.map(([field, name]) => (
        <label key={field} className="grid min-w-0 gap-1 text-sm">
          {label(name)}
          <LiquidInput form="system-log-search" type="text" value={filters[field]}
            placeholder={field === 'component' ? label('componentPlaceholder') : undefined}
            onChange={event => { filters[field] = event.currentTarget.value }} />
        </label>
      ))}
    </div>
  )

  const renderActions = () => (
    <>
      {columnSettings.picker()}
      <LiquidButton type="submit" form="system-log-search" disabled={loading.value}>{label('search')}</LiquidButton>
      <LiquidButton type="button" variant="outline" onClick={resetFilters}>{t('common.reset')}</LiquidButton>
      <LiquidButton type="button" variant="outline" size="icon-sm" title={label('refreshHealth')}
        aria-label={label('refreshHealth')} onClick={fetchHealth}><Icon name="refresh" size="sm" /></LiquidButton>
      <LiquidButton type="button" variant="outline" size="icon-sm" title={label('runtimeConfig')}
        aria-label={label('runtimeConfig')} disabled={runtimeLoading.value}
        onClick={() => { configOpen.value = true; void loadRuntimeConfig() }}><Icon name="cog" size="sm" /></LiquidButton>
      <LiquidButton type="button" variant="outline" size="icon-sm" className="text-destructive" title={label('cleanCurrentFilters')}
        aria-label={label('cleanCurrentFilters')} onClick={cleanupCurrentFilter}><Icon name="trash" size="sm" /></LiquidButton>
    </>
  )

  const renderHealth = () => (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs tabular-nums text-muted-foreground">
      <span>{label('queue')} {health.value.queue_depth}/{health.value.queue_capacity}</span>
      <span>{label('written')} {health.value.written_count}</span>
      <span className={health.value.dropped_count > 0 ? 'text-destructive' : ''}>{label('dropped')} {health.value.dropped_count}</span>
      <span className={health.value.write_failed_count > 0 ? 'text-destructive' : ''}>{label('failed')} {health.value.write_failed_count}</span>
      {health.value.last_error && <span className="break-all text-destructive">{label('latestWriteError')} {health.value.last_error}</span>}
    </div>
  )

  const renderConfig = () => configOpen.value && (
    <BaseDialog show title={label('runtimeConfig')} width="normal" onClose={() => { if (!runtimeSaving.value) configOpen.value = false }}>
      {runtimeLoading.value ? <LoadingState variant="section" /> : configFailed.value ? (
        <div className="flex items-center justify-between gap-4">
          <span role="alert">{label('configLoadFailed')}</span>
          <LiquidButton type="button" variant="outline" onClick={loadRuntimeConfig}>{t('common.retry')}</LiquidButton>
        </div>
      ) : (
        <form className="grid min-w-0 gap-4 text-sm" onSubmit={event => { event.preventDefault(); void saveRuntimeConfig() }}>
          <div className="grid min-w-0 gap-3 sm:grid-cols-2">
            <label className="grid min-w-0 gap-1">
              {label('level')}
              <Select ariaLabel={label('level')} modelValue={runtimeConfig.level} options={runtimeLevelOptions}
                onUpdateModelValue={(value: OpsRuntimeLogConfig['level']) => { runtimeConfig.level = value }} />
            </label>
            <label className="grid min-w-0 gap-1">
              {label('stacktraceThreshold')}
              <Select ariaLabel={label('stacktraceThreshold')} modelValue={runtimeConfig.stacktrace_level} options={stacktraceLevelOptions}
                onUpdateModelValue={(value: OpsRuntimeLogConfig['stacktrace_level']) => { runtimeConfig.stacktrace_level = value }} />
            </label>
            {numericOptions.map(([field, name]) => (
              <label key={field} className="grid min-w-0 gap-1">
                {label(name)}
                <LiquidInput type="number" min={1} required max={field === 'retention_days' ? 3650 : undefined}
                  aria-label={label(name)} value={runtimeConfig[field] || ''}
                  onChange={event => { runtimeConfig[field] = Number(event.currentTarget.value) }} />
                {field === 'retention_days' && <span className="text-xs text-muted-foreground">{label('retentionDaysHint')}</span>}
              </label>
            ))}
          </div>
          {switches.map(([field, name]) => (
            <label className="flex items-center justify-between gap-4" key={field}>
              <span>{label(name)}
                {field === 'persist_access_logs' && <span className="mt-1 block text-xs text-muted-foreground">{label('persistAccessLogsHint')}</span>}
              </span>
              <LiquidSwitch className="shrink-0" aria-label={label(name)} checked={runtimeConfig[field]}
                onCheckedChange={value => { runtimeConfig[field] = value }} />
            </label>
          ))}
          <div className="flex flex-wrap justify-end gap-2">
            <LiquidButton type="button" variant="outline" disabled={runtimeSaving.value} onClick={resetRuntimeConfig}>
              {label('resetDefaults')}
            </LiquidButton>
            <LiquidButton type="submit" disabled={runtimeSaving.value}>
              {runtimeSaving.value ? t('common.saving') : label('saveAndApply')}
            </LiquidButton>
          </div>
        </form>
      )}
    </BaseDialog>
  )

  return () => (
    <>
      <ListPage filters={renderFilters()} actions={renderActions()} expanded={renderAdvanced()} summary={renderHealth()}
        pagination={<Pagination total={total.value} page={page.value} pageSize={pageSize.value} pageSizeOptions={pageSizes}
          onUpdatePage={onPageChange} onUpdatePageSize={onPageSizeChange} />}>
        <DataTable
          columns={columns.value}
          data={logs.value}
          loading={loading.value}
          rowKey="id"
          stickyFirstColumn={false}
          slots={{
            empty: () => t('admin.ops.systemLogs.empty'),
            'cell-host': ({ row }: { row: OpsSystemLog }) => (
              <span className="block max-w-44 truncate" title={row.host || '-'}>{row.host || '-'}</span>
            ),
            'cell-level': ({ row }: { row: OpsSystemLog }) => (
              <LiquidBadge size="sm" variant={levelBadgeVariant(row.level)}>{row.level}</LiquidBadge>
            ),
            'cell-message': ({ row }: { row: OpsSystemLog }) => (
              <span className="block whitespace-pre-wrap text-start font-mono text-xs [overflow-wrap:anywhere]">
                {formatSystemLogDetail(row)}
              </span>
            ),
          }}
        />
      </ListPage>
      {renderConfig()}
    </>
  )
})
