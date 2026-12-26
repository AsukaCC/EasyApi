import Pagination from '@/components/common/Pagination'
import { useLocalPagination } from '@/composables/useLocalPagination'
import { useListColumns } from '@/composables/useListColumns'
import { LiquidBadge, LiquidButton, LiquidInput, LiquidCheckboxField } from '@/components/liquid'
import { computed, onMounted, ref } from '@/ui/state'
import DataTable from '@/components/common/DataTable'
import type { Column } from '@/components/common/types'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Select, { type SelectOption } from '@/components/common/Select'
import { adminAPI } from '@/api'
import { opsAPI } from '@/api/admin/ops'
import type { AlertRule, MetricType, Operator } from '../types'
import type { OpsSeverity } from '@/api/admin/ops'
import { formatDateTime } from '../utils/opsFormatters'

import * as ui from '@/ui/view'

export default ui.view('OpsAlertRulesCard', ['ruleId'], [], [], (ctx) => {
  const props = ctx.inputs<{ ruleId?: string }>()
  const { t } = useI18n()
  const appStore = useAppStore()

  const loading = ref(false)
  const rules = ref<AlertRule[]>([])

  async function load() {
    loading.value = true
    try {
      rules.value = await opsAPI.listAlertRules()
    } catch (err: any) {
      console.error('[OpsAlertRulesCard] Failed to load rules', err)
      appStore.showError(err?.response?.data?.detail || t('admin.ops.alertRules.loadFailed'))
      rules.value = []
    } finally {
      loading.value = false
    }
  }

  onMounted(async () => {
    void loadGroups()
    await load()
    const linkedRule = props.ruleId && rules.value.find(rule => rule.id === props.ruleId)
    if (linkedRule) openEdit(linkedRule)
  })

  const sortedRules = computed(() => {
    return [...rules.value].sort((a, b) =>
      String(b.created_at || '').localeCompare(String(a.created_at || '')),
    )
  })

  const showEditor = ref(false)
  const saving = ref(false)
  const editingId = ref<string | null>(null)
  const draft = ref<AlertRule | null>(null)

  type MetricGroup = 'system' | 'group' | 'account'

  interface MetricDefinition {
    type: MetricType
    group: MetricGroup
    label: string
    description: string
    recommendedOperator: Operator
    recommendedThreshold: number
    unit?: string
  }

  const groupMetricTypes = new Set<MetricType>([
    'group_available_accounts',
    'group_available_ratio',
    'group_rate_limit_ratio',
  ])

  function parseGroupId(value: unknown): string | null {
    if (typeof value !== 'string') return null
    const id = value.trim()
    return id || null
  }

  const groupOptionsBase = ref<SelectOption[]>([])

  async function loadGroups() {
    try {
      const list = await adminAPI.groups.getAll()
      groupOptionsBase.value = list.map((g) => ({ value: g.id, label: g.name }))
    } catch (err) {
      console.error('[OpsAlertRulesCard] Failed to load groups', err)
      groupOptionsBase.value = []
    }
  }

  const isGroupMetricSelected = computed(() => {
    const metricType = draft.value?.metric_type
    return metricType ? groupMetricTypes.has(metricType) : false
  })

  const draftGroupId = computed<string | null>({
    get() {
      return parseGroupId(draft.value?.filters?.group_id)
    },
    set(value) {
      if (!draft.value) return
      if (value == null) {
        if (!draft.value.filters) return
        delete draft.value.filters.group_id
        if (Object.keys(draft.value.filters).length === 0) {
          delete draft.value.filters
        }
        return
      }
      if (!draft.value.filters) draft.value.filters = {}
      draft.value.filters.group_id = value
    },
  })

  const groupOptions = computed<SelectOption[]>(() => {
    if (isGroupMetricSelected.value) return groupOptionsBase.value
    return [{ value: null, label: t('admin.ops.alertRules.form.allGroups') }, ...groupOptionsBase.value]
  })

  const metricDefinitions = computed(() => {
    return [
      // System-level metrics
      {
        type: 'success_rate',
        group: 'system',
        label: t('admin.ops.alertRules.metrics.successRate'),
        description: t('admin.ops.alertRules.metricDescriptions.successRate'),
        recommendedOperator: '<',
        recommendedThreshold: 99,
        unit: '%',
      },
      {
        type: 'error_rate',
        group: 'system',
        label: t('admin.ops.alertRules.metrics.errorRate'),
        description: t('admin.ops.alertRules.metricDescriptions.errorRate'),
        recommendedOperator: '>',
        recommendedThreshold: 1,
        unit: '%',
      },
      {
        type: 'upstream_error_rate',
        group: 'system',
        label: t('admin.ops.alertRules.metrics.upstreamErrorRate'),
        description: t('admin.ops.alertRules.metricDescriptions.upstreamErrorRate'),
        recommendedOperator: '>',
        recommendedThreshold: 1,
        unit: '%',
      },
      {
        type: 'cpu_usage_percent',
        group: 'system',
        label: t('admin.ops.alertRules.metrics.cpu'),
        description: t('admin.ops.alertRules.metricDescriptions.cpu'),
        recommendedOperator: '>',
        recommendedThreshold: 80,
        unit: '%',
      },
      {
        type: 'memory_usage_percent',
        group: 'system',
        label: t('admin.ops.alertRules.metrics.memory'),
        description: t('admin.ops.alertRules.metricDescriptions.memory'),
        recommendedOperator: '>',
        recommendedThreshold: 80,
        unit: '%',
      },
      {
        type: 'concurrency_queue_depth',
        group: 'system',
        label: t('admin.ops.alertRules.metrics.queueDepth'),
        description: t('admin.ops.alertRules.metricDescriptions.queueDepth'),
        recommendedOperator: '>',
        recommendedThreshold: 10,
      },

      // Group-level metrics (requires group_id filter)
      {
        type: 'group_available_accounts',
        group: 'group',
        label: t('admin.ops.alertRules.metrics.groupAvailableAccounts'),
        description: t('admin.ops.alertRules.metricDescriptions.groupAvailableAccounts'),
        recommendedOperator: '<',
        recommendedThreshold: 1,
      },
      {
        type: 'group_available_ratio',
        group: 'group',
        label: t('admin.ops.alertRules.metrics.groupAvailableRatio'),
        description: t('admin.ops.alertRules.metricDescriptions.groupAvailableRatio'),
        recommendedOperator: '<',
        recommendedThreshold: 50,
        unit: '%',
      },
      {
        type: 'group_rate_limit_ratio',
        group: 'group',
        label: t('admin.ops.alertRules.metrics.groupRateLimitRatio'),
        description: t('admin.ops.alertRules.metricDescriptions.groupRateLimitRatio'),
        recommendedOperator: '>',
        recommendedThreshold: 10,
        unit: '%',
      },

      // Account-level metrics
      {
        type: 'account_rate_limited_count',
        group: 'account',
        label: t('admin.ops.alertRules.metrics.accountRateLimitedCount'),
        description: t('admin.ops.alertRules.metricDescriptions.accountRateLimitedCount'),
        recommendedOperator: '>',
        recommendedThreshold: 0,
      },
      {
        type: 'account_error_count',
        group: 'account',
        label: t('admin.ops.alertRules.metrics.accountErrorCount'),
        description: t('admin.ops.alertRules.metricDescriptions.accountErrorCount'),
        recommendedOperator: '>',
        recommendedThreshold: 0,
      },
      {
        type: 'account_error_ratio',
        group: 'account',
        label: t('admin.ops.alertRules.metrics.accountErrorRatio'),
        description: t('admin.ops.alertRules.metricDescriptions.accountErrorRatio'),
        recommendedOperator: '>',
        recommendedThreshold: 5,
        unit: '%',
      },
      {
        type: 'account_temp_unscheduled_count',
        group: 'account',
        label: t('admin.ops.alertRules.metrics.accountTempUnscheduledCount'),
        description: t('admin.ops.alertRules.metricDescriptions.accountTempUnscheduledCount'),
        recommendedOperator: '>',
        recommendedThreshold: 0,
      },
      {
        type: 'overload_account_count',
        group: 'account',
        label: t('admin.ops.alertRules.metrics.overloadAccountCount'),
        description: t('admin.ops.alertRules.metricDescriptions.overloadAccountCount'),
        recommendedOperator: '>',
        recommendedThreshold: 0,
      },
    ] satisfies MetricDefinition[]
  })

  const selectedMetricDefinition = computed(() => {
    const metricType = draft.value?.metric_type
    if (!metricType) return null
    return metricDefinitions.value.find((m) => m.type === metricType) ?? null
  })

  const metricOptions = computed(() => {
    const buildGroup = (group: MetricGroup): SelectOption[] => {
      const items = metricDefinitions.value.filter((m) => m.group === group)
      if (items.length === 0) return []
      const headerValue = `__group__${group}`
      return [
        {
          value: headerValue,
          label: t(`admin.ops.alertRules.metricGroups.${group}`),
          disabled: true,
          kind: 'group',
        },
        ...items.map((m) => ({ value: m.type, label: m.label })),
      ]
    }

    return [...buildGroup('system'), ...buildGroup('group'), ...buildGroup('account')]
  })

  const operatorOptions = computed(() => {
    const ops: Operator[] = ['>', '>=', '<', '<=', '==', '!=']
    return ops.map((o) => ({ value: o, label: o }))
  })

  const severityOptions = computed(() => {
    const sev: OpsSeverity[] = ['P0', 'P1', 'P2', 'P3']
    return sev.map((s) => ({ value: s, label: s }))
  })

  const windowOptions = computed(() => {
    const windows = [1, 5, 60]
    return windows.map((m) => ({ value: m, label: `${m}m` }))
  })

  function newRuleDraft(): AlertRule {
    return {
      name: '',
      description: '',
      enabled: true,
      metric_type: 'error_rate',
      operator: '>',
      threshold: 1,
      window_minutes: 1,
      sustained_minutes: 2,
      severity: 'P1',
      cooldown_minutes: 10,
      notify_email: true,
    }
  }

  function openCreate() {
    editingId.value = null
    draft.value = newRuleDraft()
    showEditor.value = true
  }

  function openEdit(rule: AlertRule) {
    editingId.value = rule.id ?? null
    draft.value = JSON.parse(JSON.stringify(rule))
    showEditor.value = true
  }

  const editorValidation = computed(() => {
    const errors: string[] = []
    const r = draft.value
    if (!r) return { valid: true, errors }
    if (!r.name || !r.name.trim()) errors.push(t('admin.ops.alertRules.validation.nameRequired'))
    if (!r.metric_type) errors.push(t('admin.ops.alertRules.validation.metricRequired'))
    if (groupMetricTypes.has(r.metric_type) && !parseGroupId(r.filters?.group_id)) {
      errors.push(t('admin.ops.alertRules.validation.groupIdRequired'))
    }
    if (!r.operator) errors.push(t('admin.ops.alertRules.validation.operatorRequired'))
    if (!(typeof r.threshold === 'number' && Number.isFinite(r.threshold)))
      errors.push(t('admin.ops.alertRules.validation.thresholdRequired'))
    if (!(
      typeof r.window_minutes === 'number' &&
      Number.isFinite(r.window_minutes) &&
      [1, 5, 60].includes(r.window_minutes)
    )) {
      errors.push(t('admin.ops.alertRules.validation.windowRange'))
    }
    if (!(
      typeof r.sustained_minutes === 'number' &&
      Number.isInteger(r.sustained_minutes) &&
      r.sustained_minutes >= 1 &&
      r.sustained_minutes <= 1440
    )) {
      errors.push(t('admin.ops.alertRules.validation.sustainedRange'))
    }
    if (!(
      typeof r.cooldown_minutes === 'number' &&
      Number.isInteger(r.cooldown_minutes) &&
      r.cooldown_minutes >= 0 &&
      r.cooldown_minutes <= 1440
    )) {
      errors.push(t('admin.ops.alertRules.validation.cooldownRange'))
    }
    return { valid: errors.length === 0, errors }
  })

  async function save() {
    if (!draft.value) return
    if (!editorValidation.value.valid) {
      appStore.showError(editorValidation.value.errors[0] || t('admin.ops.alertRules.validation.invalid'))
      return
    }
    saving.value = true
    try {
      if (editingId.value) {
        await opsAPI.updateAlertRule(editingId.value, draft.value)
      } else {
        await opsAPI.createAlertRule(draft.value)
      }
      showEditor.value = false
      draft.value = null
      editingId.value = null
      await load()
      appStore.showSuccess(t('admin.ops.alertRules.saveSuccess'))
    } catch (err: any) {
      console.error('[OpsAlertRulesCard] Failed to save rule', err)
      appStore.showError(err?.response?.data?.detail || t('admin.ops.alertRules.saveFailed'))
    } finally {
      saving.value = false
    }
  }

  const showDeleteConfirm = ref(false)
  const pendingDelete = ref<AlertRule | null>(null)

  function requestDelete(rule: AlertRule) {
    pendingDelete.value = rule
    showDeleteConfirm.value = true
  }

  async function confirmDelete() {
    if (!pendingDelete.value?.id) return
    try {
      await opsAPI.deleteAlertRule(pendingDelete.value.id)
      showDeleteConfirm.value = false
      pendingDelete.value = null
      await load()
      appStore.showSuccess(t('admin.ops.alertRules.deleteSuccess'))
    } catch (err: any) {
      console.error('[OpsAlertRulesCard] Failed to delete rule', err)
      appStore.showError(err?.response?.data?.detail || t('admin.ops.alertRules.deleteFailed'))
    }
  }

  function cancelDelete() {
    showDeleteConfirm.value = false
    pendingDelete.value = null
  }

  const allColumns = computed<Column[]>(() => [
    { key: 'name', label: t('admin.ops.alertRules.table.name') },
    { key: 'metric_type', label: t('admin.ops.alertRules.table.metric') },
    { key: 'severity', label: t('admin.ops.alertRules.table.severity') },
    { key: 'enabled', label: t('admin.ops.alertRules.table.enabled') },
    { key: 'actions', label: t('admin.ops.alertRules.table.actions') },
  ])
  const columnSettings = useListColumns('alert-rules', () => allColumns.value)
  const { columns } = columnSettings

  const paging = useLocalPagination(() => sortedRules.value)
  const $ = ui.bindings({
    t,
    loading,
    openCreate,
    load,
    columns,
    showEditor,
    editingId,
    saving,
    save,
    editorValidation,
    draft,
    metricOptions,
    selectedMetricDefinition,
    operatorOptions,
    isGroupMetricSelected,
    groupOptions,
    draftGroupId,
    severityOptions,
    windowOptions,
    showDeleteConfirm,
    confirmDelete,
    cancelDelete,
  })
  return () => (
    <div className="views-admin-ops-components-ops-alert-rules-card__panel card-body">
      {
        <div className="views-admin-ops-components-ops-alert-rules-card__panel-2">
          {
            <div>
              {
                <h3 className="views-admin-ops-components-ops-alert-rules-card__heading">
                  {ui.text($.t('admin.ops.alertRules.title'))}
                </h3>
              }
              {
                <p className="views-admin-ops-components-ops-alert-rules-card__description">
                  {ui.text($.t('admin.ops.alertRules.description'))}
                </p>
              }
            </div>
          }
          {
            <div className="views-admin-ops-components-ops-alert-rules-card__panel-3">
              {columnSettings.picker()}
              {
                <LiquidButton
                  {...ui.props({
                    size: 'sm',
                    className: '',
                    disabled: $.loading,
                    onClick: $.openCreate,
                  })}
                >
                  {ui.text($.t('admin.ops.alertRules.create'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'ghost',
                    className: 'views-admin-ops-components-ops-alert-rules-card__action',
                    disabled: $.loading,
                    onClick: $.load,
                  })}
                >
                  {
                    <svg
                      {...ui.dom({
                        className: [
                          'views-admin-ops-components-ops-alert-rules-card__icon',
                          {
                            'views-admin-ops-components-ops-alert-rules-card__icon-2': $.loading,
                          },
                        ],
                        fill: 'none',
                        viewBox: '0 0 24 24',
                        stroke: 'currentColor',
                      })}
                    >
                      {
                        <path
                          {...ui.dom({
                            strokeLinecap: 'round',
                            strokeLinejoin: 'round',
                            strokeWidth: '2',
                            d: 'M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15',
                          })}
                        />
                      }
                    </svg>
                  }{' '}
                  {ui.text($.t('common.refresh'))}
                </LiquidButton>
              }
            </div>
          }
        </div>
      }
      <div className="max-h-[520px] overflow-auto" key={paging.page.value + '-' + paging.pageSize.value}>
        <DataTable
          className="md:max-h-[520px]"
          columns={$.columns}
          data={paging.rows.value}
          loading={$.loading}
          rowKey="id"
          stickyFirstColumn={false}
          expandableActions={false}
          slots={{
            empty: () => t('admin.ops.alertRules.empty'),
            'cell-name': ({ row }: { row: AlertRule }) => (
              <span className="block max-w-64">
                <span className="block truncate font-semibold" title={row.name}>{row.name}</span>
                {row.description && (
                  <span className="block truncate text-xs text-muted-foreground" title={row.description}>
                    {row.description}
                  </span>
                )}
                {row.updated_at && (
                  <span className="block text-xs tabular-nums text-muted-foreground">
                    {formatDateTime(row.updated_at)}
                  </span>
                )}
              </span>
            ),
            'cell-metric_type': ({ row }: { row: AlertRule }) => (
              <span className="font-mono text-xs tabular-nums">
                {row.metric_type} {row.operator} {row.threshold}
              </span>
            ),
            'cell-severity': ({ row }: { row: AlertRule }) => (
              <LiquidBadge size="sm" variant="secondary">{row.severity}</LiquidBadge>
            ),
            'cell-enabled': ({ row }: { row: AlertRule }) => (
              <LiquidBadge size="sm" variant={row.enabled ? 'success' : 'secondary'}>
                {row.enabled ? t('common.enabled') : t('common.disabled')}
              </LiquidBadge>
            ),
            'cell-actions': ({ row }: { row: AlertRule }) => (
              <span className="inline-flex items-center gap-2">
                <LiquidButton variant="outline" size="sm" onClick={() => openEdit(row)}>
                  {t('common.edit')}
                </LiquidButton>
                <LiquidButton variant="destructive" size="sm" onClick={() => requestDelete(row)}>
                  {t('common.delete')}
                </LiquidButton>
              </span>
            ),
          }}
        />
      </div>
      {paging.total.value > 0 && (
        <Pagination total={paging.total.value} page={paging.page.value} pageSize={paging.pageSize.value}
          onUpdatePage={paging.updatePage} onUpdatePageSize={paging.updateSize} />
      )}
      {($.showEditor && $.draft) && (
        <BaseDialog
          {...ui.props({
            show: $.showEditor,
            title: $.editingId
              ? $.t('admin.ops.alertRules.editTitle')
              : $.t('admin.ops.alertRules.createTitle'),
            width: 'wide',
            onClose: () => {
              $.showEditor = false
            },
            slots: {
              footer: () => (
                <div className="views-admin-ops-components-ops-alert-rules-card__panel-25">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        className: '',
                        disabled: $.saving,
                        onClick: () => {
                          $.showEditor = false
                        },
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({ className: '', disabled: $.saving, onClick: $.save })}
                    >
                      {ui.text($.saving ? $.t('common.saving') : $.t('common.save'))}
                    </LiquidButton>
                  }
                </div>
              ),
            },
          })}
        >
          {
            <div className="views-admin-ops-components-ops-alert-rules-card__panel-18">
              {!$.editorValidation.valid ? (
                <div className="views-admin-ops-components-ops-alert-rules-card__panel-19">
                  {
                    <div className="views-admin-ops-components-ops-alert-rules-card__panel-20">
                      {ui.text($.t('admin.ops.alertRules.validation.title'))}
                    </div>
                  }
                  {
                    <ul className="views-admin-ops-components-ops-alert-rules-card__list">
                      {ui.list($.editorValidation.errors, (e) => (
                        <li key={e}>{ui.text(e)}</li>
                      ))}
                    </ul>
                  }
                </div>
              ) : null}
              {
                <div className="views-admin-ops-components-ops-alert-rules-card__panel-21">
                  {
                    <div className="views-admin-ops-components-ops-alert-rules-card__panel-22">
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.ops.alertRules.form.name'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { className: 'input', type: 'text' },
                            ui.control(
                              'input',
                              'text',
                              $.draft!.name,
                              ($next: any) => {
                                $.draft!.name = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div className="views-admin-ops-components-ops-alert-rules-card__panel-22">
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.ops.alertRules.form.description'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { className: 'input', type: 'text' },
                            ui.control(
                              'input',
                              'text',
                              $.draft!.description,
                              ($next: any) => {
                                $.draft!.description = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.ops.alertRules.form.metric'))}
                        </label>
                      }
                      {
                        <Select
                          {...ui.props({
                            options: $.metricOptions,
                            modelValue: $.draft!.metric_type,
                            onUpdateModelValue: ($next: any) => {
                              $.draft!.metric_type = $next
                            },
                          })}
                        />
                      }
                      {$.selectedMetricDefinition ? (
                        <div className="views-admin-ops-components-ops-alert-rules-card__panel-23">
                          {<p>{ui.text($.selectedMetricDefinition.description)}</p>}
                          {
                            <p>
                              {ui.text(
                                $.t('admin.ops.alertRules.hints.recommended', {
                                  operator: $.selectedMetricDefinition.recommendedOperator,
                                  threshold: $.selectedMetricDefinition.recommendedThreshold,
                                  unit: $.selectedMetricDefinition.unit || '',
                                }),
                              )}
                            </p>
                          }
                        </div>
                      ) : null}
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.ops.alertRules.form.operator'))}
                        </label>
                      }
                      {
                        <Select
                          {...ui.props({
                            options: $.operatorOptions,
                            modelValue: $.draft!.operator,
                            onUpdateModelValue: ($next: any) => {
                              $.draft!.operator = $next
                            },
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <div className="views-admin-ops-components-ops-alert-rules-card__panel-22">
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.ops.alertRules.form.groupId'))}{' '}
                          {$.isGroupMetricSelected ? (
                            <span className="views-admin-ops-components-ops-alert-rules-card__text-4">
                              {'*'}
                            </span>
                          ) : null}
                        </label>
                      }
                      {
                        <Select
                          {...ui.props({
                            options: $.groupOptions,
                            searchable: true,
                            placeholder: $.t('admin.ops.alertRules.form.groupPlaceholder'),
                            error: $.isGroupMetricSelected && !$.draftGroupId,
                            modelValue: $.draftGroupId,
                            onUpdateModelValue: ($next: any) => {
                              $.draftGroupId = $next
                            },
                          })}
                        />
                      }
                      {
                        <p className="views-admin-ops-components-ops-alert-rules-card__description">
                          {ui.text(
                            $.isGroupMetricSelected
                              ? $.t('admin.ops.alertRules.hints.groupRequired')
                              : $.t('admin.ops.alertRules.hints.groupOptional'),
                          )}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.ops.alertRules.form.threshold'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { className: 'input', type: 'number' },
                            ui.control(
                              'input',
                              'number',
                              $.draft!.threshold,
                              ($next: any) => {
                                $.draft!.threshold = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.ops.alertRules.form.severity'))}
                        </label>
                      }
                      {
                        <Select
                          {...ui.props({
                            options: $.severityOptions,
                            modelValue: $.draft!.severity,
                            onUpdateModelValue: ($next: any) => {
                              $.draft!.severity = $next
                            },
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.ops.alertRules.form.window'))}
                        </label>
                      }
                      {
                        <Select
                          {...ui.props({
                            options: $.windowOptions,
                            modelValue: $.draft!.window_minutes,
                            onUpdateModelValue: ($next: any) => {
                              $.draft!.window_minutes = $next
                            },
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.ops.alertRules.form.sustained'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { className: 'input', type: 'number', min: '1', max: '1440' },
                            ui.control(
                              'input',
                              'number',
                              $.draft!.sustained_minutes,
                              ($next: any) => {
                                $.draft!.sustained_minutes = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.ops.alertRules.form.cooldown'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { className: 'input', type: 'number', min: '0', max: '1440' },
                            ui.control(
                              'input',
                              'number',
                              $.draft!.cooldown_minutes,
                              ($next: any) => {
                                $.draft!.cooldown_minutes = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div className="views-admin-ops-components-ops-alert-rules-card__panel-24">
                      {
                        <span className="views-admin-ops-components-ops-alert-rules-card__text-5">
                          {ui.text($.t('admin.ops.alertRules.form.enabled'))}
                        </span>
                      }
                      {
                        <LiquidCheckboxField
                          {...ui.props(
                            {
                              type: 'checkbox',
                              className: 'views-admin-ops-components-ops-alert-rules-card__field',
                            },
                            ui.control(
                              'input',
                              'checkbox',
                              $.draft!.enabled,
                              ($next: any) => {
                                $.draft!.enabled = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div className="views-admin-ops-components-ops-alert-rules-card__panel-24">
                      {
                        <span className="views-admin-ops-components-ops-alert-rules-card__text-5">
                          {ui.text($.t('admin.ops.alertRules.form.notifyEmail'))}
                        </span>
                      }
                      {
                        <LiquidCheckboxField
                          {...ui.props(
                            {
                              type: 'checkbox',
                              className: 'views-admin-ops-components-ops-alert-rules-card__field',
                            },
                            ui.control(
                              'input',
                              'checkbox',
                              $.draft!.notify_email,
                              ($next: any) => {
                                $.draft!.notify_email = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                </div>
              }
            </div>
          }
        </BaseDialog>
      )}
      {
        <ConfirmDialog
          {...ui.props({
            show: $.showDeleteConfirm,
            title: $.t('admin.ops.alertRules.deleteConfirmTitle'),
            message: $.t('admin.ops.alertRules.deleteConfirmMessage'),
            confirmText: $.t('common.delete'),
            cancelText: $.t('common.cancel'),
            onConfirm: $.confirmDelete,
            onCancel: $.cancelDelete,
          })}
        />
      }
    </div>
  )
})
