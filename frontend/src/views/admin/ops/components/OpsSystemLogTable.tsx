import { LiquidButton } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import { formatDateWithOptions } from '@/utils/datetime'
import { computed, onMounted, reactive, ref, watch } from '@/ui/state'
import { useMediaQuery } from '@/ui/browser'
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
import './OpsSystemLogTable.css'

import * as ui from '@/ui/view'

export default ui.view('OpsSystemLogTable', ['platformFilter', 'refreshToken'], [], [], (ctx) => {
  const appStore = useAppStore()
  const { t } = useI18n()

  // 与 DataTable 一致：< 768px 切换为卡片视图，避免宽表在移动端被截断。
  const isDesktopViewport = useMediaQuery('(min-width: 768px)')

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
  const pageSize = ref(20)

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
    { value: '', label: t('admin.ops.systemLogs.all') },
    { value: 'debug', label: 'debug' },
    { value: 'info', label: 'info' },
    { value: 'warn', label: 'warn' },
    { value: 'error', label: 'error' },
  ])

  const levelBadgeClass = (level: string) => {
    const v = String(level || '').toLowerCase()
    if (v === 'error' || v === 'fatal') return 'views-admin-ops-components-ops-system-log-table__state'
    if (v === 'warn' || v === 'warning') return 'views-admin-ops-components-ops-system-log-table__state-2'
    if (v === 'debug') return 'views-admin-ops-components-ops-system-log-table__state-3'
    return 'views-admin-ops-components-ops-system-log-table__state-4'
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

  const fetchLogs = async () => {
    loading.value = true
    try {
      const res = await opsAPI.listSystemLogs(buildQuery())
      logs.value = res.items || []
      total.value = res.total || 0
    } catch (err: any) {
      console.error('[OpsSystemLogTable] Failed to fetch logs', err)
      appStore.showError(err?.response?.data?.detail || t('admin.ops.systemLogs.loadFailed'))
    } finally {
      loading.value = false
    }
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
    } catch (err: any) {
      console.error('[OpsSystemLogTable] Failed to load runtime log config', err)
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

  const hasData = computed(() => logs.value.length > 0)

  onMounted(async () => {
    if (props.platformFilter) {
      filters.platform = props.platformFilter
    }
    await Promise.all([fetchLogs(), fetchHealth(), loadRuntimeConfig()])
  })

  const $ = ui.bindings({
    t,
    health,
    runtimeLoading,
    runtimeLevelOptions,
    runtimeConfig,
    stacktraceLevelOptions,
    runtimeSaving,
    saveRuntimeConfig,
    resetRuntimeConfig,
    timeRangeOptions,
    filters,
    filterLevelOptions,
    applyFilters,
    resetFilters,
    cleanupCurrentFilter,
    fetchHealth,
    loading,
    hasData,
    logs,
    levelBadgeClass,
    formatTime,
    formatSystemLogDetail,
    isDesktopViewport,
    total,
    page,
    pageSize,
    onPageChange,
    onPageSizeChange,
  })
  return () => (
    <section data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__section">
      {
        <div data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__panel">
          {
            <div data-s-9874f9f58="">
              {
                <h3 data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__heading">
                  {ui.text($.t('admin.ops.systemLogs.title'))}
                </h3>
              }
              {
                <p
                  data-s-9874f9f58=""
                  className="views-admin-ops-components-ops-system-log-table__description"
                >
                  {ui.text($.t('admin.ops.systemLogs.description'))}
                </p>
              }
            </div>
          }
          {
            <div data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__panel-2">
              {
                <span data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__text">
                  {ui.text($.t('admin.ops.systemLogs.queue'))} {ui.text($.health.queue_depth)}
                  {'/'}
                  {ui.text($.health.queue_capacity)}
                </span>
              }
              {
                <span data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__text">
                  {ui.text($.t('admin.ops.systemLogs.written'))} {ui.text($.health.written_count)}
                </span>
              }
              {
                <span data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__text-2">
                  {ui.text($.t('admin.ops.systemLogs.dropped'))} {ui.text($.health.dropped_count)}
                </span>
              }
              {
                <span data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__text-3">
                  {ui.text($.t('admin.ops.systemLogs.failed'))} {ui.text($.health.write_failed_count)}
                </span>
              }
            </div>
          }
        </div>
      }
      {
        <div data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__panel-3">
          {
            <div data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__panel-4">
              {
                <div data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__panel-5">
                  {ui.text($.t('admin.ops.systemLogs.runtimeConfig'))}
                </div>
              }
              {$.runtimeLoading ? (
                <span data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__text-4">
                  {ui.text($.t('common.loading'))}
                </span>
              ) : null}
            </div>
          }
          {
            <div data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__panel-6">
              {
                <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
                  {ui.text($.t('admin.ops.systemLogs.level'))}{' '}
                  {
                    <Select
                      {...ui.props({
                        'data-s-9874f9f58': '',
                        className: 'views-admin-ops-components-ops-system-log-table__field',
                        options: $.runtimeLevelOptions,
                        modelValue: $.runtimeConfig.level,
                        onUpdateModelValue: ($next: any) => {
                          $.runtimeConfig.level = $next
                        },
                      })}
                    />
                  }
                </label>
              }
              {
                <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
                  {ui.text($.t('admin.ops.systemLogs.stacktraceThreshold'))}{' '}
                  {
                    <Select
                      {...ui.props({
                        'data-s-9874f9f58': '',
                        className: 'views-admin-ops-components-ops-system-log-table__field',
                        options: $.stacktraceLevelOptions,
                        modelValue: $.runtimeConfig.stacktrace_level,
                        onUpdateModelValue: ($next: any) => {
                          $.runtimeConfig.stacktrace_level = $next
                        },
                      })}
                    />
                  }
                </label>
              }
              {
                <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
                  {ui.text($.t('admin.ops.systemLogs.samplingInitial'))}{' '}
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-9874f9f58': '',
                          type: 'number',
                          min: '1',
                          className: 'views-admin-ops-components-ops-system-log-table__field input',
                        },
                        ui.control(
                          'input',
                          'number',
                          $.runtimeConfig.sampling_initial,
                          ($next: any) => {
                            $.runtimeConfig.sampling_initial = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                </label>
              }
              {
                <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
                  {ui.text($.t('admin.ops.systemLogs.samplingThereafter'))}{' '}
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-9874f9f58': '',
                          type: 'number',
                          min: '1',
                          className: 'views-admin-ops-components-ops-system-log-table__field input',
                        },
                        ui.control(
                          'input',
                          'number',
                          $.runtimeConfig.sampling_thereafter,
                          ($next: any) => {
                            $.runtimeConfig.sampling_thereafter = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                </label>
              }
              {
                <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
                  {ui.text($.t('admin.ops.systemLogs.retentionDays'))}{' '}
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-9874f9f58': '',
                          type: 'number',
                          min: '1',
                          max: '3650',
                          className: 'views-admin-ops-components-ops-system-log-table__field input',
                        },
                        ui.control(
                          'input',
                          'number',
                          $.runtimeConfig.retention_days,
                          ($next: any) => {
                            $.runtimeConfig.retention_days = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <span data-s-9874f9f58="" className="ops-log-hint ops-log-hint--inline">
                      {ui.text($.t('admin.ops.systemLogs.retentionDaysHint'))}
                    </span>
                  }
                </label>
              }
              {
                <div data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__panel-7">
                  {
                    <div
                      data-s-9874f9f58=""
                      className="views-admin-ops-components-ops-system-log-table__panel-8"
                    >
                      {
                        <div
                          data-s-9874f9f58=""
                          className="views-admin-ops-components-ops-system-log-table__panel-9"
                        >
                          {
                            <label
                              data-s-9874f9f58=""
                              className="views-admin-ops-components-ops-system-log-table__label-2"
                            >
                              {
                                <input
                                  {...ui.dom(
                                    { 'data-s-9874f9f58': '', type: 'checkbox' },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.runtimeConfig.caller,
                                      ($next: any) => {
                                        $.runtimeConfig.caller = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }{' '}
                              {ui.text($.t('admin.ops.systemLogs.caller'))}
                            </label>
                          }
                          {
                            <label
                              data-s-9874f9f58=""
                              className="views-admin-ops-components-ops-system-log-table__label-2"
                            >
                              {
                                <input
                                  {...ui.dom(
                                    { 'data-s-9874f9f58': '', type: 'checkbox' },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.runtimeConfig.enable_sampling,
                                      ($next: any) => {
                                        $.runtimeConfig.enable_sampling = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }{' '}
                              {ui.text($.t('admin.ops.systemLogs.sampling'))}
                            </label>
                          }
                          {
                            <label
                              data-s-9874f9f58=""
                              className="inline-flex items-center gap-2 text-xs text-gray-600 dark:text-gray-300"
                            >
                              {
                                <input
                                  {...ui.dom(
                                    { 'data-s-9874f9f58': '', type: 'checkbox' },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.runtimeConfig.persist_access_logs,
                                      ($next: any) => {
                                        $.runtimeConfig.persist_access_logs = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }{' '}
                              {ui.text($.t('admin.ops.systemLogs.persistAccessLogs'))}
                            </label>
                          }
                        </div>
                      }
                      {
                        <div
                          data-s-9874f9f58=""
                          className="views-admin-ops-components-ops-system-log-table__panel-10"
                        >
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-9874f9f58': '',
                                size: 'sm',
                                type: 'button',
                                className: 'btn btn-primary btn-sm',
                                disabled: $.runtimeSaving,
                                onClick: $.saveRuntimeConfig,
                              })}
                            >
                              {ui.text(
                                $.runtimeSaving
                                  ? $.t('common.saving')
                                  : $.t('admin.ops.systemLogs.saveAndApply'),
                              )}
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-9874f9f58': '',
                                variant: 'outline',
                                size: 'sm',
                                type: 'button',
                                className: 'btn btn-secondary btn-sm',
                                disabled: $.runtimeSaving,
                                onClick: $.resetRuntimeConfig,
                              })}
                            >
                              {ui.text($.t('admin.ops.systemLogs.resetDefaults'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          }
          {
            <p data-s-9874f9f58="" className="ops-log-hint">
              {ui.text($.t('admin.ops.systemLogs.persistAccessLogsHint'))}
            </p>
          }
          {$.health.last_error ? (
            <p data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__description-2">
              {ui.text($.t('admin.ops.systemLogs.latestWriteError'))} {ui.text($.health.last_error)}
            </p>
          ) : null}
        </div>
      }
      {
        <div data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__panel-11">
          {
            <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
              {ui.text($.t('admin.ops.systemLogs.timeRange'))}{' '}
              {
                <Select
                  {...ui.props({
                    'data-s-9874f9f58': '',
                    className: 'views-admin-ops-components-ops-system-log-table__field',
                    options: $.timeRangeOptions,
                    modelValue: $.filters.time_range,
                    onUpdateModelValue: ($next: any) => {
                      $.filters.time_range = $next
                    },
                  })}
                />
              }
            </label>
          }
          {
            <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
              {ui.text($.t('admin.ops.systemLogs.startTime'))}{' '}
              {
                <DateTimePicker
                  {...ui.props({
                    'data-s-9874f9f58': '',
                    type: 'datetime-local',
                    className: 'views-admin-ops-components-ops-system-log-table__field input',
                    modelValue: $.filters.start_time,
                    onUpdateModelValue: ($next: any) => {
                      $.filters.start_time = $next
                    },
                  })}
                />
              }
            </label>
          }
          {
            <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
              {ui.text($.t('admin.ops.systemLogs.endTime'))}{' '}
              {
                <DateTimePicker
                  {...ui.props({
                    'data-s-9874f9f58': '',
                    type: 'datetime-local',
                    className: 'views-admin-ops-components-ops-system-log-table__field input',
                    modelValue: $.filters.end_time,
                    onUpdateModelValue: ($next: any) => {
                      $.filters.end_time = $next
                    },
                  })}
                />
              }
            </label>
          }
          {
            <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
              {ui.text($.t('admin.ops.systemLogs.level'))}{' '}
              {
                <Select
                  {...ui.props({
                    'data-s-9874f9f58': '',
                    className: 'views-admin-ops-components-ops-system-log-table__field',
                    options: $.filterLevelOptions,
                    modelValue: $.filters.level,
                    onUpdateModelValue: ($next: any) => {
                      $.filters.level = $next
                    },
                  })}
                />
              }
            </label>
          }
          {
            <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
              {ui.text($.t('admin.ops.systemLogs.component'))}{' '}
              {
                <input
                  {...ui.dom(
                    {
                      'data-s-9874f9f58': '',
                      type: 'text',
                      className: 'views-admin-ops-components-ops-system-log-table__field input',
                      placeholder: $.t('admin.ops.systemLogs.componentPlaceholder'),
                    },
                    ui.control(
                      'input',
                      'text',
                      $.filters.component,
                      ($next: any) => {
                        $.filters.component = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
              {ui.text($.t('admin.ops.systemLogs.host'))}{' '}
              {
                <input
                  {...ui.dom(
                    {
                      'data-s-9874f9f58': '',
                      type: 'text',
                      className: 'views-admin-ops-components-ops-system-log-table__field input',
                    },
                    ui.control(
                      'input',
                      'text',
                      $.filters.host,
                      ($next: any) => {
                        $.filters.host = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
              {' request_id '}
              {
                <input
                  {...ui.dom(
                    {
                      'data-s-9874f9f58': '',
                      type: 'text',
                      className: 'views-admin-ops-components-ops-system-log-table__field input',
                    },
                    ui.control(
                      'input',
                      'text',
                      $.filters.request_id,
                      ($next: any) => {
                        $.filters.request_id = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
              {' client_request_id '}
              {
                <input
                  {...ui.dom(
                    {
                      'data-s-9874f9f58': '',
                      type: 'text',
                      className: 'views-admin-ops-components-ops-system-log-table__field input',
                    },
                    ui.control(
                      'input',
                      'text',
                      $.filters.client_request_id,
                      ($next: any) => {
                        $.filters.client_request_id = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
              {' user_id '}
              {
                <input
                  {...ui.dom(
                    {
                      'data-s-9874f9f58': '',
                      type: 'text',
                      className: 'views-admin-ops-components-ops-system-log-table__field input',
                    },
                    ui.control(
                      'input',
                      'text',
                      $.filters.user_id,
                      ($next: any) => {
                        $.filters.user_id = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
              {ui.text($.t('admin.ops.systemLogs.keyId'))}{' '}
              {
                <input
                  {...ui.dom(
                    {
                      'data-s-9874f9f58': '',
                      type: 'text',
                      className: 'views-admin-ops-components-ops-system-log-table__field input',
                    },
                    ui.control(
                      'input',
                      'text',
                      $.filters.api_key_id,
                      ($next: any) => {
                        $.filters.api_key_id = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
              {' account_id '}
              {
                <input
                  {...ui.dom(
                    {
                      'data-s-9874f9f58': '',
                      type: 'text',
                      className: 'views-admin-ops-components-ops-system-log-table__field input',
                    },
                    ui.control(
                      'input',
                      'text',
                      $.filters.account_id,
                      ($next: any) => {
                        $.filters.account_id = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
              {ui.text($.t('admin.ops.systemLogs.platform'))}{' '}
              {
                <input
                  {...ui.dom(
                    {
                      'data-s-9874f9f58': '',
                      type: 'text',
                      className: 'views-admin-ops-components-ops-system-log-table__field input',
                    },
                    ui.control(
                      'input',
                      'text',
                      $.filters.platform,
                      ($next: any) => {
                        $.filters.platform = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
              {ui.text($.t('admin.ops.systemLogs.model'))}{' '}
              {
                <input
                  {...ui.dom(
                    {
                      'data-s-9874f9f58': '',
                      type: 'text',
                      className: 'views-admin-ops-components-ops-system-log-table__field input',
                    },
                    ui.control(
                      'input',
                      'text',
                      $.filters.model,
                      ($next: any) => {
                        $.filters.model = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__label">
              {ui.text($.t('admin.ops.systemLogs.keyword'))}{' '}
              {
                <input
                  {...ui.dom(
                    {
                      'data-s-9874f9f58': '',
                      type: 'text',
                      className: 'views-admin-ops-components-ops-system-log-table__field input',
                      placeholder: $.t('admin.ops.systemLogs.keywordPlaceholder'),
                    },
                    ui.control(
                      'input',
                      'text',
                      $.filters.q,
                      ($next: any) => {
                        $.filters.q = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
        </div>
      }
      {
        <div data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__panel-12">
          {
            <LiquidButton
              {...ui.props({
                'data-s-9874f9f58': '',
                size: 'sm',
                type: 'button',
                className: 'btn btn-primary btn-sm',
                onClick: $.applyFilters,
              })}
            >
              {ui.text($.t('admin.ops.systemLogs.search'))}
            </LiquidButton>
          }
          {
            <LiquidButton
              {...ui.props({
                'data-s-9874f9f58': '',
                variant: 'outline',
                size: 'sm',
                type: 'button',
                className: 'btn btn-secondary btn-sm',
                onClick: $.resetFilters,
              })}
            >
              {ui.text($.t('common.reset'))}
            </LiquidButton>
          }
          {
            <LiquidButton
              {...ui.props({
                'data-s-9874f9f58': '',
                variant: 'destructive',
                size: 'sm',
                type: 'button',
                className: 'btn btn-danger btn-sm',
                onClick: $.cleanupCurrentFilter,
              })}
            >
              {ui.text($.t('admin.ops.systemLogs.cleanCurrentFilters'))}
            </LiquidButton>
          }
          {
            <LiquidButton
              {...ui.props({
                'data-s-9874f9f58': '',
                variant: 'outline',
                size: 'sm',
                type: 'button',
                className: 'btn btn-secondary btn-sm',
                onClick: $.fetchHealth,
              })}
            >
              {ui.text($.t('admin.ops.systemLogs.refreshHealth'))}
            </LiquidButton>
          }
        </div>
      }
      {
        <div data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__panel-13">
          {$.loading ? (
            <div data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__panel-14">
              {ui.text($.t('common.loading'))}
            </div>
          ) : !$.hasData ? (
            <div data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__panel-14">
              {ui.text($.t('admin.ops.systemLogs.empty'))}
            </div>
          ) : !$.isDesktopViewport ? (
            <div data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__panel-15">
              {ui.list($.logs, (row) => (
                <div
                  key={row.id}
                  data-s-9874f9f58=""
                  className="views-admin-ops-components-ops-system-log-table__panel-16"
                >
                  {
                    <div
                      data-s-9874f9f58=""
                      className="views-admin-ops-components-ops-system-log-table__panel-17"
                    >
                      {
                        <span
                          {...ui.dom({
                            'data-s-9874f9f58': '',
                            className: [
                              'views-admin-ops-components-ops-system-log-table__text-5',
                              $.levelBadgeClass(row.level),
                            ],
                          })}
                        >
                          {ui.text(row.level)}
                        </span>
                      }
                      {
                        <span
                          data-s-9874f9f58=""
                          className="views-admin-ops-components-ops-system-log-table__text-6"
                        >
                          {ui.text($.formatTime(row.created_at))}
                        </span>
                      }
                    </div>
                  }
                  {row.host ? (
                    <div
                      {...ui.dom({
                        'data-s-9874f9f58': '',
                        className: 'views-admin-ops-components-ops-system-log-table__panel-18',
                        title: row.host,
                      })}
                    >
                      {ui.text(row.host)}
                    </div>
                  ) : null}
                  {
                    <div
                      data-s-9874f9f58=""
                      className="views-admin-ops-components-ops-system-log-table__panel-19"
                    >
                      {ui.text($.formatSystemLogDetail(row))}
                    </div>
                  }
                </div>
              ))}
            </div>
          ) : (
            <div data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__panel-20">
              {
                <table data-s-9874f9f58="" className="views-admin-ops-components-ops-system-log-table__table">
                  {
                    <thead
                      data-s-9874f9f58=""
                      className="views-admin-ops-components-ops-system-log-table__header"
                    >
                      {
                        <tr data-s-9874f9f58="">
                          {
                            <th
                              data-s-9874f9f58=""
                              className="views-admin-ops-components-ops-system-log-table__heading-2"
                            >
                              {ui.text($.t('admin.ops.systemLogs.time'))}
                            </th>
                          }
                          {
                            <th
                              data-s-9874f9f58=""
                              className="views-admin-ops-components-ops-system-log-table__heading-3"
                            >
                              {ui.text($.t('admin.ops.systemLogs.host'))}
                            </th>
                          }
                          {
                            <th
                              data-s-9874f9f58=""
                              className="views-admin-ops-components-ops-system-log-table__heading-4"
                            >
                              {ui.text($.t('admin.ops.systemLogs.level'))}
                            </th>
                          }
                          {
                            <th
                              data-s-9874f9f58=""
                              className="views-admin-ops-components-ops-system-log-table__heading-5"
                            >
                              {ui.text($.t('admin.ops.systemLogs.logDetails'))}
                            </th>
                          }
                        </tr>
                      }
                    </thead>
                  }
                  {
                    <tbody
                      data-s-9874f9f58=""
                      className="views-admin-ops-components-ops-system-log-table__panel-15"
                    >
                      {ui.list($.logs, (row) => (
                        <tr
                          key={row.id}
                          data-s-9874f9f58=""
                          className="views-admin-ops-components-ops-system-log-table__row"
                        >
                          {
                            <td
                              data-s-9874f9f58=""
                              className="views-admin-ops-components-ops-system-log-table__cell"
                            >
                              {ui.text($.formatTime(row.created_at))}
                            </td>
                          }
                          {
                            <td
                              data-s-9874f9f58=""
                              className="views-admin-ops-components-ops-system-log-table__cell"
                            >
                              {
                                <span
                                  {...ui.dom({
                                    'data-s-9874f9f58': '',
                                    className: 'views-admin-ops-components-ops-system-log-table__text-7',
                                    title: row.host || '-',
                                  })}
                                >
                                  {ui.text(row.host || '-')}
                                </span>
                              }
                            </td>
                          }
                          {
                            <td
                              data-s-9874f9f58=""
                              className="views-admin-ops-components-ops-system-log-table__cell-2"
                            >
                              {
                                <span
                                  {...ui.dom({
                                    'data-s-9874f9f58': '',
                                    className: [
                                      'views-admin-ops-components-ops-system-log-table__text-8',
                                      $.levelBadgeClass(row.level),
                                    ],
                                  })}
                                >
                                  {ui.text(row.level)}
                                </span>
                              }
                            </td>
                          }
                          {
                            <td
                              data-s-9874f9f58=""
                              className="views-admin-ops-components-ops-system-log-table__cell-3"
                            >
                              {ui.text($.formatSystemLogDetail(row))}
                            </td>
                          }
                        </tr>
                      ))}
                    </tbody>
                  }
                </table>
              }
            </div>
          )}
          {
            <Pagination
              {...ui.props({
                'data-s-9874f9f58': '',
                total: $.total,
                page: $.page,
                pageSize: $.pageSize,
                onUpdatePage: $.onPageChange,
                onUpdatePageSize: $.onPageSizeChange,
              })}
            />
          }
        </div>
      }
    </section>
  )
})
