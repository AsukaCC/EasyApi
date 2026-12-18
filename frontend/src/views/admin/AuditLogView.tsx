import { LiquidButton } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import { formatDateWithOptions, formatDateValue } from '@/utils/datetime'
import { computed, onMounted, reactive, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI, type AuditLog } from '@/api/admin'
import { totpAPI } from '@/api'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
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
  const pageSize = ref(20)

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

  const columns = computed<Column[]>(() => [
    { key: 'created_at', label: t('admin.audit.columns.time') },
    { key: 'actor', label: t('admin.audit.columns.actor') },
    { key: 'action', label: t('admin.audit.columns.action') },
    { key: 'status_code', label: t('admin.audit.columns.result') },
    { key: 'latency_ms', label: t('admin.audit.detail.latency') },
    { key: 'client_ip', label: t('admin.audit.columns.clientIp') },
    { key: 'actions', label: t('common.actions') },
  ])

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

  async function fetchLogs() {
    loading.value = true
    try {
      const res = await adminAPI.audit.list(buildQuery())
      logs.value = res.items
      total.value = res.total
    } catch (err: any) {
      appStore.showError(err?.message || t('admin.audit.loadFailed'))
    } finally {
      loading.value = false
    }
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

  function statusBadgeClass(status: number): string {
    const base = 'views-admin-audit-log-view__state'
    if (status >= 500) return base + 'views-admin-audit-log-view__state-2'
    if (status >= 400) return base + 'views-admin-audit-log-view__state-3'
    return base + 'views-admin-audit-log-view__state-4'
  }

  function statusDotClass(status: number): string {
    if (status >= 500) return 'status-fill--danger'
    if (status >= 400) return 'status-fill--warning'
    return 'status-fill--success'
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
    statusBadgeClass,
    statusDotClass,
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
    <AppLayout
      {...ui.props({
        slots: {
          'header-actions': () => (
            <LiquidButton
              {...ui.props({
                variant: 'destructive',
                type: 'button',
                className: 'btn btn-danger',
                onClick: $.openClearDialog,
              })}
            >
              {
                <Icon
                  {...ui.props({
                    name: 'trash',
                    size: 'sm',
                    className: 'views-admin-audit-log-view__icon-2',
                  })}
                />
              }{' '}
              {ui.text($.t('admin.audit.clearAll'))}
            </LiquidButton>
          ),
        },
      })}
    >
      {
        <TablePageLayout
          {...ui.props({
            slots: {
              filters: () => (
                <div className="views-admin-audit-log-view__panel toolbar-surface">
                  {
                    <div className="views-admin-audit-log-view__panel-2">
                      {
                        <div className="views-admin-audit-log-view__panel-3">
                          {
                            <div className="views-admin-audit-log-view__panel-4">
                              {<label className="input-label">{ui.text($.t('admin.audit.filters.q'))}</label>}
                              {
                                <div className="views-admin-audit-log-view__panel-5">
                                  {
                                    <Icon
                                      {...ui.props({
                                        name: 'search',
                                        size: 'md',
                                        className: 'views-admin-audit-log-view__icon',
                                      })}
                                    />
                                  }
                                  {
                                    <input
                                      {...ui.dom(
                                        {
                                          type: 'text',
                                          className: 'views-admin-audit-log-view__field input',
                                          placeholder: $.t('admin.audit.filters.qPlaceholder'),
                                          onKeyUp: ui.event(['enter'], $.search),
                                        },
                                        ui.control(
                                          'input',
                                          'text',
                                          $.filters.q,
                                          ($next: any) => {
                                            $.filters.q = $next
                                          },
                                          ['trim'],
                                          undefined,
                                        ),
                                      )}
                                    />
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-audit-log-view__panel-6">
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.audit.filters.actorEmail'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'text',
                                      className: 'input',
                                      onKeyUp: ui.event(['enter'], $.search),
                                    },
                                    ui.control(
                                      'input',
                                      'text',
                                      $.filters.actor_email,
                                      ($next: any) => {
                                        $.filters.actor_email = $next
                                      },
                                      ['trim'],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-audit-log-view__panel-7">
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.audit.filters.action'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'text',
                                      className: 'input',
                                      onKeyUp: ui.event(['enter'], $.search),
                                    },
                                    ui.control(
                                      'input',
                                      'text',
                                      $.filters.action,
                                      ($next: any) => {
                                        $.filters.action = $next
                                      },
                                      ['trim'],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-audit-log-view__panel-8">
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.audit.filters.clientIp'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'text',
                                      className: 'input',
                                      onKeyUp: ui.event(['enter'], $.search),
                                    },
                                    ui.control(
                                      'input',
                                      'text',
                                      $.filters.client_ip,
                                      ($next: any) => {
                                        $.filters.client_ip = $next
                                      },
                                      ['trim'],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-audit-log-view__panel-9">
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.audit.filters.method'))}
                                </label>
                              }
                              {
                                <Select
                                  {...ui.props({
                                    options: $.methodOptions,
                                    onChange: $.search,
                                    modelValue: $.filters.method,
                                    onUpdateModelValue: ($next: any) => {
                                      $.filters.method = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-audit-log-view__panel-10">
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.audit.filters.authMethod'))}
                                </label>
                              }
                              {
                                <Select
                                  {...ui.props({
                                    options: $.authMethodOptions,
                                    onChange: $.search,
                                    modelValue: $.filters.auth_method,
                                    onUpdateModelValue: ($next: any) => {
                                      $.filters.auth_method = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-audit-log-view__panel-9">
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.audit.filters.result'))}
                                </label>
                              }
                              {
                                <Select
                                  {...ui.props({
                                    options: $.resultOptions,
                                    onChange: $.search,
                                    modelValue: $.filters.success,
                                    onUpdateModelValue: ($next: any) => {
                                      $.filters.success = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-audit-log-view__panel-10">
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.dashboard.timeRange'))}
                                </label>
                              }
                              {
                                <Select
                                  {...ui.props({
                                    modelValue: $.timeRange,
                                    options: $.timeRangeOptions,
                                    onUpdateModelValue: $.handleTimeRangeChange,
                                  })}
                                />
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-audit-log-view__panel-11">
                          {
                            <LiquidButton
                              {...ui.props({
                                type: 'button',
                                className: 'btn btn-primary',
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
                                className: 'btn btn-secondary',
                                disabled: $.loading,
                                onClick: $.resetFilters,
                              })}
                            >
                              {ui.text($.t('common.reset'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              ),
              table: () => (
                <DataTable
                  {...ui.props({
                    columns: $.columns,
                    data: $.logs,
                    loading: $.loading,
                    rowKey: 'id',
                    slots: {
                      'cell-created_at': ({ value }: any) => (
                        <span className="views-admin-audit-log-view__text">
                          {ui.text($.formatTime(value))}
                        </span>
                      ),
                      'cell-actor': ({ row }: any) => (
                        <div className="views-admin-audit-log-view__panel-12">
                          {
                            <div
                              {...ui.dom({
                                className: 'views-admin-audit-log-view__panel-13',
                                title: row.actor_email,
                              })}
                            >
                              {ui.text(row.actor_email || '—')}
                            </div>
                          }
                          {
                            <div className="views-admin-audit-log-view__panel-14">
                              {ui.text(row.actor_role)}
                              {row.auth_method ? (
                                <span>
                                  {' · '}
                                  {ui.text($.authMethodLabel(row.auth_method))}
                                </span>
                              ) : null}
                            </div>
                          }
                        </div>
                      ),
                      'cell-action': ({ row }: any) => (
                        <div className="views-admin-audit-log-view__panel-15">
                          {
                            <div
                              {...ui.dom({
                                className: 'views-admin-audit-log-view__panel-16',
                                title: row.action,
                              })}
                            >
                              {ui.text(row.action)}
                            </div>
                          }
                          {
                            <div
                              {...ui.dom({
                                className: 'views-admin-audit-log-view__panel-17',
                                title: `${row.method} ${row.path}`,
                              })}
                            >
                              {ui.text(row.method)} {ui.text(row.path)}
                            </div>
                          }
                        </div>
                      ),
                      'cell-status_code': ({ row }: any) => (
                        <span {...ui.dom({ className: $.statusBadgeClass(row.status_code) })}>
                          {
                            <span
                              {...ui.dom({
                                className: [
                                  'views-admin-audit-log-view__text-2',
                                  $.statusDotClass(row.status_code),
                                ],
                              })}
                            />
                          }{' '}
                          {ui.text(row.status_code)}
                        </span>
                      ),
                      'cell-latency_ms': ({ value }: any) => (
                        <span className="views-admin-audit-log-view__text-3">
                          {ui.text(value)}
                          {' ms'}
                        </span>
                      ),
                      'cell-client_ip': ({ value }: any) => (
                        <span className="views-admin-audit-log-view__text-4">{ui.text(value || '—')}</span>
                      ),
                      'cell-actions': ({ row }: any) => (
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            className: 'views-admin-audit-log-view__action',
                            onClick: () => {
                              $.openDetail(row.id)
                            },
                          })}
                        >
                          {<Icon {...ui.props({ name: 'eye', size: 'sm' })} />}{' '}
                          {ui.text($.t('admin.audit.columns.detail'))}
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
              pagination: () =>
                $.total > 0 ? (
                  <Pagination
                    {...ui.props({
                      total: $.total,
                      page: $.page,
                      pageSize: $.pageSize,
                      onUpdatePage: $.onPageChange,
                      onUpdatePageSize: $.onPageSizeChange,
                    })}
                  />
                ) : null,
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
            <div className="views-admin-audit-log-view__panel-19">
              {
                <div className="views-admin-audit-log-view__panel-20">
                  {<div className="views-admin-audit-log-view__panel-21" />}
                  {
                    <div className="views-admin-audit-log-view__description">
                      {ui.text($.t('common.loading'))}
                    </div>
                  }
                </div>
              }
            </div>
          ) : $.detail ? (
            <div className="views-admin-audit-log-view__panel-22">
              {
                <div className="views-admin-audit-log-view__panel-23">
                  {
                    <div className="views-admin-audit-log-view__panel-24">
                      {
                        <span {...ui.dom({ className: $.statusBadgeClass($.detail.status_code) })}>
                          {
                            <span
                              {...ui.dom({
                                className: [
                                  'views-admin-audit-log-view__text-2',
                                  $.statusDotClass($.detail.status_code),
                                ],
                              })}
                            />
                          }{' '}
                          {ui.text($.detail.status_code)} {ui.text($.statusText($.detail.status_code))}
                        </span>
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
                        className: 'btn btn-secondary',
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
                        className: 'btn btn-primary',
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
                        className: 'btn btn-secondary',
                        disabled: $.clearing,
                        onClick: $.cancelClearTotp,
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'destructive',
                        type: 'button',
                        className: 'btn btn-danger',
                        disabled: $.clearing || $.clearTotpCode.length !== 6,
                        onClick: $.submitClear,
                      })}
                    >
                      {ui.text($.clearing ? $.t('common.loading') : $.t('admin.audit.clearAll'))}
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
                <input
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
