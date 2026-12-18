import { LiquidButton } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import { formatDateWithOptions } from '@/utils/datetime'
import { computed, defineComponent, h, reactive, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import Pagination from '@/components/common/Pagination'
import Select from '@/components/common/Select'
import type { PromptAuditEvent, PromptEventFilters } from '../types'
import { cloneData, emptyEventFilters, SCANNER_CATALOG } from '../viewModel'

import * as ui from '@/ui/view'

export default ui.view(
  'EventWorkspace',
  ['events', 'total', 'page', 'pageSize', 'filters', 'selectedIds', 'loading', 'error'],
  [
    'onFiltersChange',
    'onSearch',
    'onSelection',
    'onPage',
    'onPageSize',
    'onView',
    'onDelete',
    'onBatchDelete',
    'onPreviewDelete',
  ],
  ['loading'],
  (ctx) => {
    const props = ctx.inputs<{
      events: PromptAuditEvent[]
      total: number
      page: number
      pageSize: number
      filters: PromptEventFilters
      selectedIds: string[]
      loading: boolean
      error: string
    }>()
    const emit = ctx.events<{
      (event: 'filters-change', value: PromptEventFilters): void
      (event: 'search', value: PromptEventFilters): void
      (event: 'selection', value: string[]): void
      (event: 'page', value: number): void
      (event: 'page-size', value: number): void
      (event: 'view', id: string): void
      (event: 'delete', id: string): void
      (event: 'batch-delete'): void
      (event: 'preview-delete'): void
    }>()
    const { t, locale } = useI18n()
    const localFilters = reactive<PromptEventFilters>(cloneData(props.filters))
    watch(
      () => props.filters,
      (value) => Object.assign(localFilters, cloneData(value)),
      { deep: true },
    )
    const allSelected = computed(
      () => props.events.length > 0 && props.events.every((event) => props.selectedIds.includes(event.id)),
    )

    const FilterInput = defineComponent({
      props: {
        modelValue: { type: String, required: true },
        label: { type: String, required: true },
        type: { type: String, default: 'text' },
      },
      emits: ['update:modelValue', 'change'],
      setup(componentProps, { emit: componentEmit }) {
        return () =>
          h('label', { class: 'features-prompt-audit-components-event-workspace__label' }, [
            h('span', componentProps.label),
            h('input', {
              value: componentProps.modelValue,
              type: componentProps.type,
              class: 'features-prompt-audit-components-event-workspace__field input',
              'aria-label': componentProps.label,
              onInput: (event: Event) =>
                componentEmit('update:modelValue', (event.target as HTMLInputElement).value),
              onChange: () => componentEmit('change'),
            }),
          ])
      },
    })

    const CopyLine = defineComponent({
      props: { label: { type: String, required: true }, value: { type: String, default: '' } },
      setup(componentProps) {
        return () =>
          h('div', { class: 'features-prompt-audit-components-event-workspace__render' }, [
            h(
              'span',
              { class: 'features-prompt-audit-components-event-workspace__render-2' },
              componentProps.label,
            ),
            h(
              'span',
              { class: 'features-prompt-audit-components-event-workspace__render-3' },
              componentProps.value || '—',
            ),
            componentProps.value
              ? h(
                  'button',
                  {
                    type: 'button',
                    class: 'features-prompt-audit-components-event-workspace__render-4',
                    'aria-label': `${t('common.copy')} ${componentProps.label}`,
                    onClick: () => navigator.clipboard?.writeText(componentProps.value),
                  },
                  t('common.copy'),
                )
              : null,
          ])
      },
    })

    function filtersChanged() {
      emit('filters-change', cloneData(localFilters))
    }
    function applyFilters() {
      const value = cloneData(localFilters)
      emit('filters-change', value)
      emit('search', value)
    }
    function resetFilters() {
      Object.assign(localFilters, emptyEventFilters())
      applyFilters()
    }
    function toggleOne(id: string) {
      const selected = new Set(props.selectedIds)
      if (selected.has(id)) selected.delete(id)
      else selected.add(id)
      emit('selection', [...selected])
    }
    function toggleAll() {
      emit('selection', allSelected.value ? [] : props.events.map((event) => event.id))
    }
    function formatDate(value: string): string {
      return formatDateWithOptions(new Date(value), { dateStyle: 'short', timeStyle: 'medium' }, locale.value)
    }
    function decisionClass(decision: string): string {
      if (decision === 'critical') return 'features-prompt-audit-components-event-workspace__state'
      if (decision === 'flag') return 'features-prompt-audit-components-event-workspace__state-2'
      return 'features-prompt-audit-components-event-workspace__state-3'
    }
    const DECISIONS = new Set(['pass', 'flag', 'critical'])
    const RISK_LEVELS = new Set(['low', 'medium', 'high', 'critical'])

    function translateDecision(decision: string): string {
      return DECISIONS.has(decision) ? t(`admin.promptAudit.decisions.${decision}`) : decision
    }
    function translateRiskLevel(riskLevel: string): string {
      return RISK_LEVELS.has(riskLevel) ? t(`admin.promptAudit.riskLevels.${riskLevel}`) : riskLevel
    }
    function translateCategory(category: string): string {
      return SCANNER_CATALOG.some((scanner) => scanner.id === category)
        ? t(`admin.promptAudit.scanners.${category}`)
        : category
    }
    function formatDecisionRisk(decision: string, riskLevel: string): string {
      return `${translateDecision(decision)} · ${translateRiskLevel(riskLevel)}`
    }
    function formatCategories(categories: string[]): string {
      if (!categories.length) return '—'
      return categories.map(translateCategory).join(', ')
    }

    const $ = ui.bindings({
      t,
      applyFilters,
      filtersChanged,
      localFilters,
      resetFilters,
      allSelected,
      toggleAll,
      toggleOne,
      formatDate,
      decisionClass,
      formatDecisionRisk,
      formatCategories,
    })
    return () => (
      <section
        aria-labelledby="prompt-events-title"
        className="features-prompt-audit-components-event-workspace__section"
      >
        {
          <div className="features-prompt-audit-components-event-workspace__panel">
            {
              <div>
                {
                  <h2
                    id="prompt-events-title"
                    className="features-prompt-audit-components-event-workspace__heading"
                  >
                    {ui.text($.t('admin.promptAudit.events.title'))}
                  </h2>
                }
                {
                  <p className="features-prompt-audit-components-event-workspace__description">
                    {ui.text($.t('admin.promptAudit.events.description'))}
                  </p>
                }
              </div>
            }
            {
              <div className="features-prompt-audit-components-event-workspace__panel-2">
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      size: 'sm',
                      type: 'button',
                      className: 'btn btn-secondary btn-sm',
                      disabled: ctx.props.selectedIds.length === 0,
                      onClick: () => {
                        ctx.emit('batch-delete')
                      },
                    })}
                  >
                    {ui.text(
                      $.t('admin.promptAudit.events.deleteSelected', {
                        count: ctx.props.selectedIds.length,
                      }),
                    )}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'destructive',
                      size: 'sm',
                      type: 'button',
                      className: 'btn btn-danger btn-sm',
                      'data-test': 'filter-delete',
                      onClick: () => {
                        ctx.emit('preview-delete')
                      },
                    })}
                  >
                    {ui.text($.t('admin.promptAudit.events.deleteByFilter'))}
                  </LiquidButton>
                }
              </div>
            }
          </div>
        }
        {
          <form
            {...ui.dom({
              className: 'features-prompt-audit-components-event-workspace__form',
              onSubmit: ui.event(['prevent'], $.applyFilters),
            })}
          >
            {
              <label className="features-prompt-audit-components-event-workspace__label">
                {<span>{ui.text($.t('admin.promptAudit.events.decision'))}</span>}
                {
                  <Select
                    {...ui.props({
                      className: 'features-prompt-audit-components-event-workspace__field',
                      'aria-label': $.t('admin.promptAudit.events.decision'),
                      options: [
                        {
                          value: '',
                          label: $.t('common.all'),
                        },
                        {
                          value: 'pass',
                          label: $.t('admin.promptAudit.decisions.pass'),
                        },
                        {
                          value: 'flag',
                          label: $.t('admin.promptAudit.decisions.flag'),
                        },
                        {
                          value: 'critical',
                          label: $.t('admin.promptAudit.decisions.critical'),
                        },
                      ],
                      onChange: $.filtersChanged,
                      modelValue: $.localFilters.decision,
                      onUpdateModelValue: ($next: any) => {
                        $.localFilters.decision = $next
                      },
                    })}
                  />
                }
              </label>
            }
            {
              <label className="features-prompt-audit-components-event-workspace__label">
                {<span>{ui.text($.t('admin.promptAudit.events.risk'))}</span>}
                {
                  <Select
                    {...ui.props({
                      className: 'features-prompt-audit-components-event-workspace__field',
                      'aria-label': $.t('admin.promptAudit.events.risk'),
                      options: [
                        {
                          value: '',
                          label: $.t('common.all'),
                        },
                        {
                          value: 'low',
                          label: $.t('admin.promptAudit.riskLevels.low'),
                        },
                        {
                          value: 'medium',
                          label: $.t('admin.promptAudit.riskLevels.medium'),
                        },
                        {
                          value: 'high',
                          label: $.t('admin.promptAudit.riskLevels.high'),
                        },
                        {
                          value: 'critical',
                          label: $.t('admin.promptAudit.riskLevels.critical'),
                        },
                      ],
                      onChange: $.filtersChanged,
                      modelValue: $.localFilters.risk_level,
                      onUpdateModelValue: ($next: any) => {
                        $.localFilters.risk_level = $next
                      },
                    })}
                  />
                }
              </label>
            }
            {
              <FilterInput
                {...ui.props({
                  label: $.t('admin.promptAudit.events.endpoint'),
                  onChange: $.filtersChanged,
                  modelValue: $.localFilters.endpoint,
                  onUpdateModelValue: ($next: any) => {
                    $.localFilters.endpoint = $next
                  },
                })}
              />
            }
            {
              <FilterInput
                {...ui.props({
                  label: $.t('admin.promptAudit.events.groupId'),
                  type: 'text',
                  onChange: $.filtersChanged,
                  modelValue: $.localFilters.group_id,
                  onUpdateModelValue: ($next: any) => {
                    $.localFilters.group_id = $next
                  },
                })}
              />
            }
            {
              <FilterInput
                {...ui.props({
                  label: $.t('admin.promptAudit.events.userId'),
                  type: 'text',
                  onChange: $.filtersChanged,
                  modelValue: $.localFilters.user_id,
                  onUpdateModelValue: ($next: any) => {
                    $.localFilters.user_id = $next
                  },
                })}
              />
            }
            {
              <FilterInput
                {...ui.props({
                  label: $.t('admin.promptAudit.events.apiKeyId'),
                  type: 'text',
                  onChange: $.filtersChanged,
                  modelValue: $.localFilters.api_key_id,
                  onUpdateModelValue: ($next: any) => {
                    $.localFilters.api_key_id = $next
                  },
                })}
              />
            }
            {
              <FilterInput
                {...ui.props({
                  label: $.t('admin.promptAudit.events.requestId'),
                  onChange: $.filtersChanged,
                  modelValue: $.localFilters.request_id,
                  onUpdateModelValue: ($next: any) => {
                    $.localFilters.request_id = $next
                  },
                })}
              />
            }
            {
              <FilterInput
                {...ui.props({
                  label: $.t('admin.promptAudit.events.promptHash'),
                  onChange: $.filtersChanged,
                  modelValue: $.localFilters.prompt_hash,
                  onUpdateModelValue: ($next: any) => {
                    $.localFilters.prompt_hash = $next
                  },
                })}
              />
            }
            {
              <FilterInput
                {...ui.props({
                  label: $.t('admin.promptAudit.events.keyword'),
                  onChange: $.filtersChanged,
                  modelValue: $.localFilters.keyword,
                  onUpdateModelValue: ($next: any) => {
                    $.localFilters.keyword = $next
                  },
                })}
              />
            }
            {
              <label className="features-prompt-audit-components-event-workspace__label">
                {<span>{ui.text($.t('admin.promptAudit.events.startAt'))}</span>}
                {
                  <DateTimePicker
                    {...ui.props({
                      type: 'datetime-local',
                      className: 'features-prompt-audit-components-event-workspace__field input',
                      'aria-label': $.t('admin.promptAudit.events.startAt'),
                      onChange: $.filtersChanged,
                      modelValue: $.localFilters.start_at,
                      onUpdateModelValue: ($next: any) => {
                        $.localFilters.start_at = $next
                      },
                    })}
                  />
                }
              </label>
            }
            {
              <label className="features-prompt-audit-components-event-workspace__label">
                {<span>{ui.text($.t('admin.promptAudit.events.endAt'))}</span>}
                {
                  <DateTimePicker
                    {...ui.props({
                      type: 'datetime-local',
                      className: 'features-prompt-audit-components-event-workspace__field input',
                      'aria-label': $.t('admin.promptAudit.events.endAt'),
                      onChange: $.filtersChanged,
                      modelValue: $.localFilters.end_at,
                      onUpdateModelValue: ($next: any) => {
                        $.localFilters.end_at = $next
                      },
                    })}
                  />
                }
              </label>
            }
            {
              <div className="features-prompt-audit-components-event-workspace__panel-3">
                {
                  <LiquidButton
                    {...ui.props({ size: 'sm', type: 'submit', className: 'btn btn-primary btn-sm' })}
                  >
                    {ui.text($.t('common.search'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      size: 'sm',
                      type: 'button',
                      className: 'btn btn-ghost btn-sm',
                      onClick: $.resetFilters,
                    })}
                  >
                    {ui.text($.t('common.reset'))}
                  </LiquidButton>
                }
              </div>
            }
          </form>
        }
        {ctx.props.error ? (
          <div role="alert" className="features-prompt-audit-components-event-workspace__panel-4">
            {ui.text(ctx.props.error)}
          </div>
        ) : null}
        {
          <div className="features-prompt-audit-components-event-workspace__panel-5">
            {
              <table className="features-prompt-audit-components-event-workspace__table">
                {
                  <thead className="features-prompt-audit-components-event-workspace__header">
                    {
                      <tr>
                        {
                          <th className="features-prompt-audit-components-event-workspace__heading-2">
                            {
                              <input
                                {...ui.dom({
                                  type: 'checkbox',
                                  checked: $.allSelected,
                                  'aria-label': $.t('admin.promptAudit.events.selectAll'),
                                  onNativeChange: $.toggleAll,
                                })}
                              />
                            }
                          </th>
                        }
                        {
                          <th className="features-prompt-audit-components-event-workspace__heading-3">
                            {ui.text($.t('admin.promptAudit.events.time'))}
                          </th>
                        }
                        {
                          <th className="features-prompt-audit-components-event-workspace__heading-3">
                            {ui.text($.t('admin.promptAudit.events.identity'))}
                          </th>
                        }
                        {
                          <th className="features-prompt-audit-components-event-workspace__heading-3">
                            {ui.text($.t('admin.promptAudit.events.group'))}
                          </th>
                        }
                        {
                          <th className="features-prompt-audit-components-event-workspace__heading-3">
                            {ui.text($.t('admin.promptAudit.events.route'))}
                          </th>
                        }
                        {
                          <th className="features-prompt-audit-components-event-workspace__heading-3">
                            {ui.text($.t('admin.promptAudit.events.result'))}
                          </th>
                        }
                        {
                          <th className="features-prompt-audit-components-event-workspace__heading-3">
                            {ui.text($.t('admin.promptAudit.events.preview'))}
                          </th>
                        }
                        {
                          <th className="features-prompt-audit-components-event-workspace__heading-4">
                            {ui.text($.t('admin.promptAudit.common.actions'))}
                          </th>
                        }
                      </tr>
                    }
                  </thead>
                }
                {
                  <tbody className="features-prompt-audit-components-event-workspace__body">
                    {ctx.props.loading ? (
                      <tr>
                        {
                          <td
                            {...ui.dom({
                              colSpan: '8',
                              className: 'features-prompt-audit-components-event-workspace__cell',
                              'aria-busy': 'true',
                            })}
                          >
                            {ui.text($.t('common.loading'))}
                          </td>
                        }
                      </tr>
                    ) : ctx.props.events.length === 0 ? (
                      <tr>
                        {
                          <td
                            {...ui.dom({
                              colSpan: '8',
                              className: 'features-prompt-audit-components-event-workspace__cell',
                            })}
                          >
                            {ui.text($.t('admin.promptAudit.events.empty'))}
                          </td>
                        }
                      </tr>
                    ) : (
                      ui.list(ctx.props.events, (event) => (
                        <tr
                          key={event.id}
                          {...ui.dom({
                            'data-test': `event-${event.id}`,
                            className: 'features-prompt-audit-components-event-workspace__row',
                          })}
                        >
                          {
                            <td className="features-prompt-audit-components-event-workspace__cell-2">
                              {
                                <input
                                  {...ui.dom({
                                    type: 'checkbox',
                                    checked: ctx.props.selectedIds.includes(event.id),
                                    'aria-label': $.t('admin.promptAudit.events.selectEvent', {
                                      id: event.id,
                                    }),
                                    onNativeChange: () => {
                                      $.toggleOne(event.id)
                                    },
                                  })}
                                />
                              }
                            </td>
                          }
                          {
                            <td className="features-prompt-audit-components-event-workspace__cell-3">
                              {ui.text($.formatDate(event.created_at))}
                            </td>
                          }
                          {
                            <td className="features-prompt-audit-components-event-workspace__cell-2">
                              {
                                <CopyLine
                                  {...ui.props({
                                    label: $.t('admin.promptAudit.events.user'),
                                    value: event.snapshot.username,
                                  })}
                                />
                              }
                              {
                                <CopyLine
                                  {...ui.props({
                                    label: $.t('admin.promptAudit.events.email'),
                                    value: event.snapshot.user_email,
                                  })}
                                />
                              }
                              {
                                <CopyLine
                                  {...ui.props({
                                    label: $.t('admin.promptAudit.events.apiKey'),
                                    value: event.snapshot.api_key_name,
                                  })}
                                />
                              }
                            </td>
                          }
                          {
                            <td className="features-prompt-audit-components-event-workspace__cell-4">
                              {ui.text(event.snapshot.group_name || '—')}
                            </td>
                          }
                          {
                            <td className="features-prompt-audit-components-event-workspace__cell-2">
                              {
                                <p className="features-prompt-audit-components-event-workspace__description-2">
                                  {ui.text(event.snapshot.endpoint)}
                                </p>
                              }
                              {
                                <p className="features-prompt-audit-components-event-workspace__description-3">
                                  {ui.text(event.snapshot.model)}
                                  {' · '}
                                  {ui.text(event.snapshot.protocol)}
                                  {' · '}
                                  {ui.text(event.snapshot.stage || 'http')}
                                </p>
                              }
                            </td>
                          }
                          {
                            <td className="features-prompt-audit-components-event-workspace__cell-2">
                              {
                                <span
                                  {...ui.dom({
                                    className: [
                                      'features-prompt-audit-components-event-workspace__text',
                                      $.decisionClass(event.decision),
                                    ],
                                  })}
                                >
                                  {ui.text($.formatDecisionRisk(event.decision, event.risk_level))}
                                </span>
                              }
                              {
                                <p
                                  {...ui.dom({
                                    className:
                                      'features-prompt-audit-components-event-workspace__description-4',
                                    title: $.formatCategories(event.categories),
                                  })}
                                >
                                  {ui.text($.formatCategories(event.categories))}
                                </p>
                              }
                            </td>
                          }
                          {
                            <td className="features-prompt-audit-components-event-workspace__cell-5">
                              {
                                <p className="features-prompt-audit-components-event-workspace__description-5">
                                  {ui.text(event.snapshot.redacted_preview || '—')}
                                </p>
                              }
                            </td>
                          }
                          {
                            <td className="features-prompt-audit-components-event-workspace__cell-6">
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'ghost',
                                    size: 'sm',
                                    type: 'button',
                                    className: 'btn btn-ghost btn-sm',
                                    onClick: () => {
                                      ctx.emit('view', event.id)
                                    },
                                  })}
                                >
                                  {ui.text($.t('common.view'))}
                                </LiquidButton>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'ghost',
                                    size: 'sm',
                                    type: 'button',
                                    className:
                                      'features-prompt-audit-components-event-workspace__action btn btn-ghost btn-sm',
                                    onClick: () => {
                                      ctx.emit('delete', event.id)
                                    },
                                  })}
                                >
                                  {ui.text($.t('common.delete'))}
                                </LiquidButton>
                              }
                            </td>
                          }
                        </tr>
                      ))
                    )}
                  </tbody>
                }
              </table>
            }
            {
              <Pagination
                {...ui.props({
                  total: ctx.props.total,
                  page: ctx.props.page,
                  pageSize: ctx.props.pageSize,
                  onUpdatePage: ($event: any) => {
                    ctx.emit('page', $event)
                  },
                  onUpdatePageSize: ($event: any) => {
                    ctx.emit('page-size', $event)
                  },
                })}
              />
            }
          </div>
        }
      </section>
    )
  },
)
