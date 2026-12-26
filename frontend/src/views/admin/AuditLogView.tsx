import LoadingState from '@/components/common/LoadingState'
import { usePageRequest } from '@/composables/usePageRequest'
import { getPageSizePreferences } from '@/composables/usePersistedPageSize'
import { useListColumns } from '@/composables/useListColumns'
import { ListFilterButton } from '@/components/layout/ListPage'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { LiquidButton, LiquidInput, LiquidSelect, LiquidBadge } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import { formatDateWithOptions, formatDateValue } from '@/utils/datetime'
import { computed, onMounted, reactive, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI, type AuditLog } from '@/api/admin'
import { totpAPI } from '@/api'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import DataTable from '@/components/common/DataTable'
import type { Column } from '@/components/common/types'
import Pagination from '@/components/common/Pagination'
import Select from '@/components/common/Select'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Icon from '@/components/icons/Icon'
import { useAppStore } from '@/stores'

import * as ui from '@/ui/view'

export default ui.view('AuditLogView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()

  const loading = ref(true)
  const logs = ref<AuditLog[]>([])
  const total = ref(0)
  const page = ref(1)
  const sizes = getPageSizePreferences(200)
  const pageSize = ref(sizes.pageSize)

  const expanded = ref(false)
  const filters = reactive({
    q: '',
    actor_email: '',
    action: '',
    client_ip: '',
    method: '',
    auth_method: '',
    success: '',
  })

  // 时间范围：预设窗口（同 /admin/ops 时间下拉）+ 自定义起止（datetime-local，支持时分）
  const timeRange = ref('')
  const customStartTime = ref('')
  const customEndTime = ref('')
  const showCustomTimeRangeDialog = ref(false)
  const customStartTimeInput = ref('')
  const customEndTimeInput = ref('')

  const TIME_RANGE_MINUTES: Record<string, number> = {
    '30m': 30,
    '1h': 60,
    '6h': 6 * 60,
    '24h': 24 * 60,
    '7d': 7 * 24 * 60,
    '30d': 30 * 24 * 60,
  }

  const timeRangeOptions = computed(() => [
    { value: '', label: t('admin.audit.filters.all') },
    { value: '30m', label: t('admin.ops.timeRange.30m') },
    { value: '1h', label: t('admin.ops.timeRange.1h') },
    { value: '6h', label: t('admin.ops.timeRange.6h') },
    { value: '24h', label: t('admin.ops.timeRange.24h') },
    { value: '7d', label: t('admin.ops.timeRange.7d') },
    { value: '30d', label: t('admin.ops.timeRange.30d') },
    {
      value: 'custom',
      label:
        timeRange.value === 'custom' && customStartTime.value && customEndTime.value
          ? `${t('admin.ops.timeRange.custom')} (${formatCustomTimeRangeLabel(customStartTime.value, customEndTime.value)})`
          : t('admin.ops.timeRange.custom'),
    },
  ])

  function formatCustomTimeRangeLabel(startTime: string, endTime: string): string {
    const fmt = (raw: string) => {
      return formatDateValue(raw, 'MM-DD HH:mm') || raw
    }
    return `${fmt(startTime)} ~ ${fmt(endTime)}`
  }

  function toDatetimeLocal(d: Date): string {
    return formatDateValue(d, 'YYYY-MM-DDTHH:mm')
  }

  function handleTimeRangeChange(val: string | number | boolean | null) {
    const value = String(val ?? '')
    if (value === 'custom') {
      // 预填：已有自定义值沿用，否则默认最近1小时（本地时区）
      const now = new Date()
      customStartTimeInput.value =
        customStartTime.value || toDatetimeLocal(new Date(now.getTime() - 60 * 60 * 1000))
      customEndTimeInput.value = customEndTime.value || toDatetimeLocal(now)
      showCustomTimeRangeDialog.value = true
      return
    }
    timeRange.value = value
    search()
  }

  function handleCustomTimeRangeConfirm() {
    if (!customStartTimeInput.value || !customEndTimeInput.value) return
    customStartTime.value = customStartTimeInput.value
    customEndTime.value = customEndTimeInput.value
    timeRange.value = 'custom'
    showCustomTimeRangeDialog.value = false
    search()
  }

  function handleCustomTimeRangeCancel() {
    // 未确认不改变当前时间范围；Select 是受控组件，展示值保持不变。
    showCustomTimeRangeDialog.value = false
  }

  const allColumns = computed<Column[]>(() => [
    { key: 'created_at', label: t('admin.audit.columns.time') },
    { key: 'actor', label: t('admin.audit.columns.actor') },
    { key: 'action', label: t('admin.audit.columns.action') },
    { key: 'status_code', label: t('admin.audit.columns.result') },
    { key: 'latency_ms', label: t('admin.audit.detail.latency') },
    { key: 'client_ip', label: t('admin.audit.columns.clientIp') },
    { key: 'actions', label: t('common.actions') },
  ])
  const columnSettings = useListColumns('audit', () => allColumns.value)
  const { columns } = columnSettings

  const methodOptions = computed(() => [
    { value: '', label: t('admin.audit.filters.all') },
    { value: 'POST', label: 'POST' },
    { value: 'PUT', label: 'PUT' },
    { value: 'PATCH', label: 'PATCH' },
    { value: 'DELETE', label: 'DELETE' },
    { value: 'GET', label: 'GET' },
  ])

  const authMethodOptions = computed(() => [
    { value: '', label: t('admin.audit.filters.all') },
    { value: 'jwt', label: 'JWT' },
    { value: 'admin_api_key', label: 'Admin API Key' },
    { value: 'mcp_oauth', label: 'MCP OAuth' },
  ])

  const resultOptions = computed(() => [
    { value: '', label: t('admin.audit.filters.all') },
    { value: 'true', label: t('admin.audit.filters.resultSuccess') },
    { value: 'false', label: t('admin.audit.filters.resultFailure') },
  ])

  function authMethodLabel(method: string): string {
    const found = authMethodOptions.value.find((o) => o.value === method)
    return found && found.value ? found.label : method
  }

  function toRFC3339(local: string): string | undefined {
    if (!local) return undefined
    const d = new Date(local)
    if (Number.isNaN(d.getTime())) return undefined
    return d.toISOString()
  }

  function buildTimeRangeQuery(): { start_time?: string; end_time?: string } {
    if (timeRange.value === 'custom') {
      return {
        start_time: toRFC3339(customStartTime.value),
        end_time: toRFC3339(customEndTime.value),
      }
    }
    const minutes = TIME_RANGE_MINUTES[timeRange.value]
    if (!minutes) return {}
    return { start_time: new Date(Date.now() - minutes * 60 * 1000).toISOString() }
  }

  function buildQuery() {
    return {
      page: page.value,
      page_size: pageSize.value,
      q: filters.q || undefined,
      actor_email: filters.actor_email || undefined,
      action: filters.action || undefined,
      client_ip: filters.client_ip || undefined,
      method: filters.method || undefined,
      auth_method: filters.auth_method || undefined,
      success: filters.success || undefined,
      ...buildTimeRangeQuery(),
    }
  }

  const request = usePageRequest(loading)
  function fetchLogs() {
    const query = buildQuery()
    return request.load(page.value,
      page => adminAPI.audit.list({ ...query, page }),
      data => {
        logs.value = data.items
        page.value = data.page
        pageSize.value = data.page_size
        total.value = data.total
      },
      () => {
        logs.value = []
        page.value = 1
        total.value = 0
        appStore.showError(t('admin.audit.loadFailed'))
      },
    )
  }

  function search() {
    page.value = 1
    fetchLogs()
  }

  function resetFilters() {
    filters.q = ''
    filters.actor_email = ''
    filters.action = ''
    filters.client_ip = ''
    filters.method = ''
    filters.auth_method = ''
    filters.success = ''
    timeRange.value = ''
    customStartTime.value = ''
    customEndTime.value = ''
    search()
  }

  function onPageChange(p: number) {
    page.value = p
    fetchLogs()
  }

  function onPageSizeChange(ps: number) {
    pageSize.value = ps
    page.value = 1
    fetchLogs()
  }

  // Detail dialog
  const detailVisible = ref(false)
  const detailLoading = ref(false)
  const detail = ref<AuditLog | null>(null)

  async function openDetail(id: string) {
    detailVisible.value = true
    detailLoading.value = true
    detail.value = null
    try {
      detail.value = await adminAPI.audit.get(id)
    } catch (err: any) {
      appStore.showError(err?.message || t('admin.audit.loadFailed'))
      detailVisible.value = false
    } finally {
      detailLoading.value = false
    }
  }

  function prettyBody(body: string): string {
    try {
      return JSON.stringify(JSON.parse(body), null, 2)
    } catch {
      return body
    }
  }

  // Clear-all flow: confirm → TOTP → clear
  const clearConfirmVisible = ref(false)
  const clearTotpVisible = ref(false)
  const clearTotpCode = ref('')
  const clearing = ref(false)
  const checkingTotpStatus = ref(false)

  // 与其他敏感操作一致：未启用 2FA 时直接提示去个人资料启用 TOTP，
  // 而不是弹出一个无法完成的验证码输入框（后端会以 TOTP_NOT_SETUP 拒绝）。
  async function openClearDialog() {
    if (checkingTotpStatus.value) return
    checkingTotpStatus.value = true
    try {
      const status = await totpAPI.getStatus()
      if (!status.enabled) {
        appStore.showError(t('stepUp.notEnabled'))
        return
      }
    } catch (err: any) {
      appStore.showError(err?.message || t('admin.audit.loadFailed'))
      return
    } finally {
      checkingTotpStatus.value = false
    }
    clearConfirmVisible.value = true
  }

  function onClearConfirmed() {
    clearConfirmVisible.value = false
    clearTotpCode.value = ''
    clearTotpVisible.value = true
  }

  function cancelClearTotp() {
    if (clearing.value) return
    clearTotpVisible.value = false
  }

  async function submitClear() {
    if (clearTotpCode.value.length !== 6) return
    clearing.value = true
    try {
      const res = await adminAPI.audit.clear(clearTotpCode.value)
      clearTotpVisible.value = false
      appStore.showSuccess(t('admin.audit.clearConfirm.success', { count: res.deleted }))
      search()
    } catch (err: any) {
      appStore.showError(err?.message || t('admin.audit.clearConfirm.failed'))
      clearTotpCode.value = ''
    } finally {
      clearing.value = false
    }
  }

  // Helpers
  function formatTime(iso: string): string {
    const d = new Date(iso)
    if (Number.isNaN(d.getTime())) return iso
    return formatDateWithOptions(d, undefined, undefined)
  }

  function statusText(status: number): string {
    return status < 400 ? t('admin.audit.filters.resultSuccess') : t('admin.audit.filters.resultFailure')
  }

  function statusVariant(status: number) {
    return status >= 500 ? 'destructive' : status >= 400 ? 'warning' : 'success'
  }

  onMounted(fetchLogs)

  const $ = ui.bindings({
    openClearDialog,
    t,
    search,
    filters,
    methodOptions,
    authMethodOptions,
    resultOptions,
    timeRange,
    timeRangeOptions,
    handleTimeRangeChange,
    loading,
    resetFilters,
    columns,
    logs,
    formatTime,
    authMethodLabel,
    statusVariant,
    openDetail,
    total,
    page,
    pageSize,
    onPageChange,
    onPageSizeChange,
    detailVisible,
    detailLoading,
    detail,
    statusText,
    prettyBody,
    showCustomTimeRangeDialog,
    handleCustomTimeRangeCancel,
    customStartTimeInput,
    customEndTimeInput,
    handleCustomTimeRangeConfirm,
    clearConfirmVisible,
    onClearConfirmed,
    clearTotpVisible,
    cancelClearTotp,
    clearing,
    clearTotpCode,
    submitClear,
  })
  return () => (
    <AppLayout>
      {
        <AdminPageLayout
          {...ui.props({
            slots: {
              actions: () => (
                <>
                  {columnSettings.picker()}
                  {
                    <LiquidButton
                      {...ui.props({
                        type: 'button',
                        disabled: $.loading,
                        onClick: $.search,
                      })}
                    >
                      {ui.text($.t('common.search'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        disabled: $.loading,
                        onClick: $.resetFilters,
                      })}
                    >
                      {ui.text($.t('common.reset'))}
                    </LiquidButton>
                  }
                  <LiquidButton
                    {...ui.props({
                      variant: 'destructive',
                      type: 'button',
                      onClick: $.openClearDialog,
                    })}
                  >
                    {
                      <Icon name="trash" size="sm" />
                    }{' '}
                    {ui.text($.t('admin.audit.clearAll'))}
                  </LiquidButton>
                </>
              ),
              filters: () => (
                <div className="flex w-full min-w-0 flex-wrap items-center gap-2">
                  <InputGroup className="w-full md:max-w-80 md:flex-1">
                    <InputGroupAddon align="inline-start"><Icon name="search" size="sm" /></InputGroupAddon>
                    <InputGroupInput id="audit-query" type="search" aria-label={$.t('admin.audit.filters.q')}
                      placeholder={$.t('admin.audit.filters.qPlaceholder')} value={$.filters.q}
                      onKeyUp={ui.event(['enter'], $.search)}
                      onChange={event => { $.filters.q = event.currentTarget.value }} />
                  </InputGroup>
                  <div className="min-w-0 flex-1 md:max-w-40">
                    <Select ariaLabel={$.t('admin.dashboard.timeRange')} modelValue={$.timeRange}
                      options={$.timeRangeOptions} onUpdateModelValue={$.handleTimeRangeChange} />
                  </div>
                  <ListFilterButton expanded={expanded.value}
                    count={[$.filters.actor_email, $.filters.action, $.filters.client_ip, $.filters.method,
                      $.filters.auth_method, $.filters.success].filter(Boolean).length}
                    onClick={() => { expanded.value = !expanded.value }} />
                </div>
              ),
              expanded: () => expanded.value && (
                <div className="grid w-full min-w-0 grid-cols-2 items-end gap-3 md:grid-cols-3 xl:grid-cols-6">
                  {([
                    ['actor_email', 'admin.audit.filters.actorEmail'],
                    ['action', 'admin.audit.filters.action'],
                    ['client_ip', 'admin.audit.filters.clientIp'],
                  ] as const).map(([field, label]) => (
                    <label key={field} className="grid min-w-0 gap-1 text-sm font-medium">
                      {$.t(label)}
                      <LiquidInput
                        type="text" aria-label={$.t(label)} value={$.filters[field]}
                        onKeyUp={ui.event(['enter'], $.search)}
                        onChange={(event) => { $.filters[field] = event.currentTarget.value.trim() }}
                      />
                    </label>
                  ))}
                  <div className="grid min-w-0 gap-1">
                    <span className="text-sm font-medium">{$.t('admin.audit.filters.method')}</span>
                    <Select
                      ariaLabel={$.t('admin.audit.filters.method')}
                      options={$.methodOptions}
                      modelValue={$.filters.method}
                      onUpdateModelValue={(value: string) => { $.filters.method = value }}
                      onChange={$.search}
                    />
                  </div>
                  <div className="grid min-w-0 gap-1">
                    <span className="text-sm font-medium">{$.t('admin.audit.filters.authMethod')}</span>
                    <LiquidSelect
                      className="w-full min-w-0"
                      label={$.t('admin.audit.filters.authMethod')}
                      options={$.authMethodOptions}
                      value={$.filters.auth_method}
                      onChange={(value) => {
                        $.filters.auth_method = value
                        $.search()
                      }}
                    />
                  </div>
                  <div className="grid min-w-0 gap-1">
                    <span className="text-sm font-medium">{$.t('admin.audit.filters.result')}</span>
                    <LiquidSelect
                      className="w-full min-w-0"
                      label={$.t('admin.audit.filters.result')}
                      options={$.resultOptions}
                      value={$.filters.success}
                      onChange={(value) => {
                        $.filters.success = value
                        $.search()
                      }}
                    />
                  </div>
                </div>
              ),
              default: () => (
                <DataTable
                  {...ui.props({
                    columns: $.columns,
                    data: $.logs,
                    loading: $.loading,
                    rowKey: 'id',
                    slots: {
                      'cell-created_at': ({ value }: any) => (
                        <span className="text-sm tabular-nums">{$.formatTime(value)}</span>
                      ),
                      'cell-actor': ({ row }: any) => (
                        <div className="max-w-56 space-y-1">
                          <div className="truncate font-semibold" title={row.actor_email}>{row.actor_email || '—'}</div>
                          <div className="truncate text-xs text-muted-foreground">
                            {row.actor_role}{row.auth_method ? ` · ${$.authMethodLabel(row.auth_method)}` : null}
                          </div>
                        </div>
                      ),
                      'cell-action': ({ row }: any) => (
                        <div className="max-w-72 space-y-1">
                          <div className="truncate font-semibold" title={row.action}>{row.action}</div>
                          <div className="truncate text-xs text-muted-foreground" title={`${row.method} ${row.path}`}>
                            {row.method} {row.path}
                          </div>
                        </div>
                      ),
                      'cell-status_code': ({ row }: any) => (
                        <LiquidBadge size="sm" className="tabular-nums" variant={$.statusVariant(row.status_code)}>
                          {row.status_code}
                        </LiquidBadge>
                      ),
                      'cell-latency_ms': ({ value }: any) => <span className="tabular-nums">{value} ms</span>,
                      'cell-client_ip': ({ value }: any) => <span className="font-mono tabular-nums">{value || '—'}</span>,
                      'cell-actions': ({ row }: any) => (
                        <LiquidButton variant="ghost" size="sm" type="button" onClick={() => $.openDetail(row.id)}>
                          <Icon name="eye" size="sm" />
                          {$.t('admin.audit.columns.detail')}
                        </LiquidButton>
                      ),
                      empty: () => (
                        <div className="views-admin-audit-log-view__panel-18">
                          {
                            <Icon
                              {...ui.props({
                                name: 'shield',
                                size: 'xl',
                                className: 'views-admin-audit-log-view__icon-3',
                              })}
                            />
                          }
                          {
                            <p className="views-admin-audit-log-view__description">
                              {ui.text($.t('admin.audit.empty'))}
                            </p>
                          }
                        </div>
                      ),
                    },
                  })}
                />
              ),
              pagination: () => (
                <Pagination
                  {...ui.props({
                    total: $.total,
                    page: $.page,
                    pageSize: $.pageSize,
                    pageSizeOptions: sizes.pageSizes,
                    onUpdatePage: $.onPageChange,
                    onUpdatePageSize: $.onPageSizeChange,
                  })}
                />
              ),
            },
          })}
        />
      }
      {
        <BaseDialog
          {...ui.props({
            show: $.detailVisible,
            title: $.t('admin.audit.detail.title'),
            width: 'wide',
            closeOnClickOutside: true,
            onClose: () => {
              $.detailVisible = false
            },
          })}
        >
          {$.detailLoading ? (
            <LoadingState variant="section" />
          ) : $.detail ? (
            <div className="views-admin-audit-log-view__panel-22">
              {
                <div className="views-admin-audit-log-view__panel-23">
                  {
                    <div className="views-admin-audit-log-view__panel-24">
                      {
                        <LiquidBadge size="sm" className="tabular-nums" variant={$.statusVariant($.detail.status_code)}>
                          {$.detail.status_code} {$.statusText($.detail.status_code)}
                        </LiquidBadge>
                      }
                      {<span className="views-admin-audit-log-view__text-5">{ui.text($.detail.action)}</span>}
                    </div>
                  }
                  {
                    <div className="views-admin-audit-log-view__panel-25">
                      {<span className="views-admin-audit-log-view__text-6">{ui.text($.detail.method)}</span>}
                      {<span className="views-admin-audit-log-view__text-7">{ui.text($.detail.path)}</span>}
                    </div>
                  }
                  {
                    <div className="views-admin-audit-log-view__panel-26">
                      {
                        <span className="views-admin-audit-log-view__text-8">
                          {<Icon {...ui.props({ name: 'clock', size: 'xs' })} />}{' '}
                          {ui.text($.formatTime($.detail.created_at))}
                        </span>
                      }
                      {
                        <span>
                          {ui.text($.t('admin.audit.detail.latency'))} {ui.text($.detail.latency_ms)}
                          {' ms'}
                        </span>
                      }
                      {$.detail.request_id ? (
                        <span className="views-admin-audit-log-view__text-9">
                          {ui.text($.t('admin.audit.detail.requestId'))}{' '}
                          {
                            <span className="views-admin-audit-log-view__text-10">
                              {ui.text($.detail.request_id)}
                            </span>
                          }
                        </span>
                      ) : null}
                    </div>
                  }
                </div>
              }
              {
                <div className="views-admin-audit-log-view__panel-27">
                  {
                    <div className="views-admin-audit-log-view__panel-28">
                      {
                        <div className="views-admin-audit-log-view__panel-29">
                          {ui.text($.t('admin.audit.columns.actor'))}
                        </div>
                      }
                      {
                        <div className="views-admin-audit-log-view__panel-30">
                          {ui.text($.detail.actor_email || '—')}
                        </div>
                      }
                      {
                        <div className="views-admin-audit-log-view__panel-31">
                          {ui.text($.detail.actor_role)}
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="views-admin-audit-log-view__panel-28">
                      {
                        <div className="views-admin-audit-log-view__panel-29">
                          {ui.text($.t('admin.audit.filters.authMethod'))}
                        </div>
                      }
                      {
                        <div className="views-admin-audit-log-view__panel-32">
                          {ui.text($.authMethodLabel($.detail.auth_method) || '—')}
                        </div>
                      }
                      {$.detail.credential_masked ? (
                        <div className="views-admin-audit-log-view__panel-33">
                          {ui.text($.detail.credential_masked)}
                        </div>
                      ) : null}
                    </div>
                  }
                  {
                    <div className="views-admin-audit-log-view__panel-28">
                      {
                        <div className="views-admin-audit-log-view__panel-29">
                          {ui.text($.t('admin.audit.columns.clientIp'))}
                        </div>
                      }
                      {
                        <div className="views-admin-audit-log-view__panel-34">
                          {ui.text($.detail.client_ip || '—')}
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <section>
                  {
                    <h4 className="views-admin-audit-log-view__heading">
                      {ui.text($.t('admin.audit.detail.userAgent'))}
                    </h4>
                  }
                  {
                    <div className="views-admin-audit-log-view__panel-35">
                      {ui.text($.detail.user_agent || '—')}
                    </div>
                  }
                </section>
              }
              {$.detail.request_body ? (
                <section>
                  {
                    <h4 className="views-admin-audit-log-view__heading">
                      {ui.text($.t('admin.audit.detail.requestBody'))}
                    </h4>
                  }
                  {
                    <pre className="views-admin-audit-log-view__pre">
                      {ui.text($.prettyBody($.detail.request_body))}
                    </pre>
                  }
                </section>
              ) : null}
              {$.detail.extra && Object.keys($.detail.extra).length ? (
                <section>
                  {
                    <h4 className="views-admin-audit-log-view__heading">
                      {ui.text($.t('admin.audit.detail.extra'))}
                    </h4>
                  }
                  {
                    <pre className="views-admin-audit-log-view__pre-2">
                      {ui.text(JSON.stringify($.detail.extra, null, 2))}
                    </pre>
                  }
                </section>
              ) : null}
            </div>
          ) : null}
        </BaseDialog>
      }
      {
        <BaseDialog
          {...ui.props({
            show: $.showCustomTimeRangeDialog,
            title: $.t('admin.ops.timeRange.custom'),
            width: 'narrow',
            onClose: $.handleCustomTimeRangeCancel,
            slots: {
              footer: () => (
                <>
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        className: '',
                        onClick: $.handleCustomTimeRangeCancel,
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        type: 'button',
                        className: '',
                        disabled: !$.customStartTimeInput || !$.customEndTimeInput,
                        onClick: $.handleCustomTimeRangeConfirm,
                      })}
                    >
                      {ui.text($.t('common.confirm'))}
                    </LiquidButton>
                  }
                </>
              ),
            },
          })}
        >
          {
            <div className="views-admin-audit-log-view__panel-36">
              {
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.ops.customTimeRange.startTime'))}
                    </label>
                  }
                  {
                    <DateTimePicker
                      {...ui.props({
                        type: 'datetime-local',
                        className: 'input',
                        modelValue: $.customStartTimeInput,
                        onUpdateModelValue: ($next: any) => {
                          $.customStartTimeInput = $next
                        },
                      })}
                    />
                  }
                </div>
              }
              {
                <div>
                  {<label className="input-label">{ui.text($.t('admin.ops.customTimeRange.endTime'))}</label>}
                  {
                    <DateTimePicker
                      {...ui.props({
                        type: 'datetime-local',
                        className: 'input',
                        modelValue: $.customEndTimeInput,
                        onUpdateModelValue: ($next: any) => {
                          $.customEndTimeInput = $next
                        },
                      })}
                    />
                  }
                </div>
              }
            </div>
          }
        </BaseDialog>
      }
      {
        <ConfirmDialog
          {...ui.props({
            show: $.clearConfirmVisible,
            title: $.t('admin.audit.clearConfirm.title'),
            message: $.t('admin.audit.clearConfirm.message'),
            confirmText: $.t('admin.audit.clearAll'),
            cancelText: $.t('common.cancel'),
            danger: true,
            onConfirm: $.onClearConfirmed,
            onCancel: () => {
              $.clearConfirmVisible = false
            },
          })}
        />
      }
      {
        <BaseDialog
          {...ui.props({
            show: $.clearTotpVisible,
            title: $.t('admin.audit.clearConfirm.totpTitle'),
            width: 'narrow',
            zIndex: 60,
            onClose: $.cancelClearTotp,
            slots: {
              footer: () => (
                <>
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        className: '',
                        disabled: $.clearing,
                        onClick: $.cancelClearTotp,
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton loading={$.clearing} loadingText={$.t('common.loading')}
                      {...ui.props({
                        variant: 'destructive',
                        type: 'button',
                        className: '',
                        disabled: $.clearing || $.clearTotpCode.length !== 6,
                        onClick: $.submitClear,
                      })}
                    >
                      {$.t('admin.audit.clearAll')}
                    </LiquidButton>
                  }
                </>
              ),
            },
          })}
        >
          {
            <div className="views-admin-audit-log-view__panel-37">
              {
                <p className="views-admin-audit-log-view__description-2">
                  {ui.text($.t('admin.audit.clearConfirm.totpHint'))}
                </p>
              }
              {
                <LiquidInput
                  {...ui.dom(
                    {
                      type: 'text',
                      inputMode: 'numeric',
                      maxLength: '6',
                      autoComplete: 'one-time-code',
                      className: 'views-admin-audit-log-view__field-2 input',
                      placeholder: '••••••',
                      onKeyUp: ui.event(['enter'], $.submitClear),
                    },
                    ui.control(
                      'input',
                      'text',
                      $.clearTotpCode,
                      ($next: any) => {
                        $.clearTotpCode = $next
                      },
                      ['trim'],
                      undefined,
                    ),
                  )}
                />
              }
            </div>
          }
        </BaseDialog>
      }
    </AppLayout>
  )
})
