import { LiquidButton, LiquidModelSelect, LiquidInput, LiquidCheckboxField } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import { computed, onUnmounted, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import PlatformIcon from '@/components/common/PlatformIcon'
import Icon from '@/components/icons/Icon'
import { adminAPI } from '@/api'
import { useAppStore } from '@/stores/app'
import type { AdminGroup, GroupDynamicRateRule } from '@/types'
import {
  getDynamicRateRuleStatus,
  isLegacyDynamicRateRule,
  localDateTimeToUTC,
  parseAbsoluteWindow,
  toLocalDateTimeInput,
  type DynamicRateRuleStatus,
} from './dynamicRateWindow'
import './GroupDynamicRatesModal.css'

import * as ui from '@/ui/view'

export default ui.view(
  'GroupDynamicRatesModal',
  ['show', 'group'],
  ['onClose', 'onSuccess'],
  ['show'],
  (ctx) => {
    const props = ctx.inputs<{ show: boolean; group: AdminGroup | null }>()
    const emit = ctx.events<{ (event: 'close'): void; (event: 'success'): void }>()
    const { t } = useI18n()
    const appStore = useAppStore()
    const rules = ref<GroupDynamicRateRule[]>([])
    const candidates = ref<string[]>([])
    const modelsFailed = ref(false)
    const modelsLoaded = ref(false)
    const modelOptions = computed(() => [
      ...new Set(
        candidates.value.map((model) => model.trim()).filter((model) => model && !model.includes('*')),
      ),
    ])
    const saving = ref(false)
    const nowTick = ref(Date.now())
    let statusTimer: number | undefined

    const hasLegacyRules = computed(() => rules.value.some((rule) => isLegacyDynamicRateRule(rule)))
    function selectModel(rule: GroupDynamicRateRule) {
      return (event: { target: HTMLSelectElement }) => {
        rule.model = event.target.value
      }
    }
    function cloneRule(rule: GroupDynamicRateRule): GroupDynamicRateRule {
      return {
        ...rule,
        model: rule.model?.trim() || '',
        start_at: rule.start_at || '',
        end_at: rule.end_at || '',
        // Old shared quota values are displayed as the new per-user quota until
        // migration 263 has rewritten the persisted group configuration.
        shared_quota_amount: 0,
        personal_quota_amount: Number(rule.personal_quota_amount ?? rule.shared_quota_amount ?? 0),
        discount_coefficient: Number(rule.discount_coefficient ?? rule.multiplier ?? 1),
        multiplier: undefined,
      }
    }

    function stopRefresh() {
      if (statusTimer !== undefined) window.clearInterval(statusTimer)
      statusTimer = undefined
    }

    function startStatusRefresh() {
      stopRefresh()
      statusTimer = window.setInterval(() => {
        nowTick.value = Date.now()
      }, 1_000)
    }

    watch(
      () => [props.show, props.group] as const,
      async ([show, group], _, onCleanup) => {
        stopRefresh()
        candidates.value = []
        modelsFailed.value = false
        modelsLoaded.value = false
        if (!show || !group) return
        rules.value = (group.dynamic_rate_rules || []).map(cloneRule)
        nowTick.value = Date.now()
        startStatusRefresh()
        let stale = false
        onCleanup(() => {
          stale = true
        })
        try {
          const models = await adminAPI.groups.getModelsListCandidates(
            group.id,
            group.platform,
            'dynamic_rate',
          )
          if (stale) return
          candidates.value = models
          modelsLoaded.value = true
        } catch {
          if (!stale) modelsFailed.value = true
        }
      },
      { immediate: true },
    )

    onUnmounted(stopRefresh)

    function addRule() {
      const id =
        globalThis.crypto?.randomUUID?.() || `rule-${Date.now()}-${Math.random().toString(36).slice(2)}`
      rules.value.push({
        id,
        name: '',
        enabled: true,
        model: '',
        start_at: '',
        end_at: '',
        discount_coefficient: 1,
        activation_spend: 0,
        shared_quota_amount: 0,
        personal_quota_amount: 0,
      })
    }

    function updateDateTime(rule: GroupDynamicRateRule, field: 'start_at' | 'end_at', value: string) {
      rule[field] = localDateTimeToUTC(value)
    }

    function ruleStatus(rule: GroupDynamicRateRule): DynamicRateRuleStatus {
      void nowTick.value
      return getDynamicRateRuleStatus(rule)
    }

    function statusLabel(status: DynamicRateRuleStatus): string {
      switch (status) {
        case 'legacy':
          return t('admin.groups.dynamicRates.legacy')
        case 'not_started':
          return t('admin.groups.dynamicRates.notStarted')
        case 'active':
          return t('admin.groups.dynamicRates.active')
        case 'expired':
          return t('admin.groups.dynamicRates.expired')
        default:
          return t('admin.groups.dynamicRates.invalid')
      }
    }

    function validateRules(): string | null {
      if (hasLegacyRules.value) return 'legacyRules'
      for (const rule of rules.value) {
        if (!rule.start_at || !rule.end_at) return 'timeRequired'
        if (!parseAbsoluteWindow(rule)) return 'invalidRange'
        const personal = Number(rule.personal_quota_amount ?? 0)
        if (!Number.isFinite(personal) || personal < 0) {
          return 'invalidQuota'
        }
        const coefficient = Number(rule.discount_coefficient ?? 1)
        if (!Number.isFinite(coefficient) || coefficient < 0.01 || coefficient > 1)
          return 'invalidCoefficient'
      }
      return null
    }

    function absoluteRuleForSave(rule: GroupDynamicRateRule): GroupDynamicRateRule {
      const window = parseAbsoluteWindow(rule)
      const output = {
        ...rule,
        name: rule.name.trim(),
        start_at: window?.start.toISOString() || '',
        end_at: window?.end.toISOString() || '',
        shared_quota_amount: 0,
        personal_quota_amount: Number(rule.personal_quota_amount ?? 0),
        discount_coefficient: Number(rule.discount_coefficient ?? 1),
      }
      delete output.timezone
      delete output.start_time
      delete output.end_time
      delete output.quota_amount
      delete output.multiplier
      return output
    }

    function close() {
      if (!saving.value) emit('close')
    }

    async function save() {
      if (!props.group) return
      const validationKey = validateRules()
      if (validationKey) {
        appStore.showError(t(`admin.groups.dynamicRates.${validationKey}`))
        return
      }
      saving.value = true
      try {
        const dynamicRateRules = rules.value.map(absoluteRuleForSave)
        await adminAPI.groups.update(props.group.id, { dynamic_rate_rules: dynamicRateRules })
        emit('success')
        emit('close')
      } catch {
        appStore.showError(t('admin.groups.dynamicRates.saveFailed'))
      } finally {
        saving.value = false
      }
    }

    const $ = ui.bindings({
      t,
      close,
      saving,
      save,
      addRule,
      modelsFailed,
      hasLegacyRules,
      rules,
      ruleStatus,
      statusLabel,
      toLocalDateTimeInput,
      updateDateTime,
      modelOptions,
      modelsLoaded,
      selectModel,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          'data-s-9b500fdf9': '',
          show: ctx.props.show,
          title: $.t('admin.groups.dynamicRates.title'),
          width: 'full',
          onClose: $.close,
          slots: {
            footer: () => (
              <div data-s-9b500fdf9="" className="dynamic-rates-modal__footer">
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-9b500fdf9': '',
                      variant: 'outline',
                      type: 'button',
                      className: '',
                      onClick: $.close,
                    })}
                  >
                    {ui.text($.t('common.cancel'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-9b500fdf9': '',
                      type: 'button',
                      className: '',
                      disabled: $.saving,
                      onClick: $.save,
                    })}
                  >
                    {$.saving ? (
                      <Icon {...ui.props({ 'data-s-9b500fdf9': '', name: 'refresh', size: 'sm' })} />
                    ) : null}
                    {ui.text($.saving ? $.t('common.saving') : $.t('common.save'))}
                  </LiquidButton>
                }
              </div>
            ),
          },
        })}
      >
        {ctx.props.group ? (
          <div data-s-9b500fdf9="" className="dynamic-rates-modal">
            {
              <div data-s-9b500fdf9="" className="dynamic-rates-modal__context">
                {
                  <div data-s-9b500fdf9="" className="dynamic-rates-modal__context-icon">
                    {
                      <PlatformIcon
                        {...ui.props({
                          'data-s-9b500fdf9': '',
                          platform: ctx.props.group.platform,
                          size: 'sm',
                        })}
                      />
                    }
                  </div>
                }
                {
                  <div data-s-9b500fdf9="" className="dynamic-rates-modal__context-copy">
                    {<strong data-s-9b500fdf9="">{ui.text(ctx.props.group.name)}</strong>}
                    {<span data-s-9b500fdf9="">{ui.text($.t('admin.groups.dynamicRates.hint'))}</span>}
                  </div>
                }
              </div>
            }
            {
              <section data-s-9b500fdf9="" className="dynamic-rates-modal__section">
                {
                  <div data-s-9b500fdf9="" className="dynamic-rates-modal__section-heading">
                    {<h4 data-s-9b500fdf9="">{ui.text($.t('admin.groups.dynamicRates.dynamicRules'))}</h4>}
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-9b500fdf9': '',
                          variant: 'outline',
                          size: 'sm',
                          type: 'button',
                          className: '',
                          onClick: $.addRule,
                        })}
                      >
                        {<Icon {...ui.props({ 'data-s-9b500fdf9': '', name: 'plus', size: 'sm' })} />}
                        {ui.text($.t('admin.groups.dynamicRates.addRule'))}
                      </LiquidButton>
                    }
                  </div>
                }
                {
                  <p data-s-9b500fdf9="" className="dynamic-rates-modal__quota-hint">
                    {ui.text($.t('admin.groups.dynamicRates.independentQuotaHint'))}
                  </p>
                }
                {$.modelsFailed ? (
                  <p data-s-9b500fdf9="" className="dynamic-rates-modal__legacy-hint" role="alert">
                    {ui.text($.t('admin.groups.dynamicRates.modelsFailed'))}
                  </p>
                ) : null}
                {$.hasLegacyRules ? (
                  <p data-s-9b500fdf9="" className="dynamic-rates-modal__legacy-hint">
                    {ui.text($.t('admin.groups.dynamicRates.legacyHint'))}
                  </p>
                ) : null}
                {$.rules.length === 0 ? (
                  <p data-s-9b500fdf9="" className="dynamic-rates-modal__empty">
                    {ui.text($.t('admin.groups.dynamicRates.noRules'))}
                  </p>
                ) : null}
                {ui.list($.rules, (rule, index) => (
                  <div key={rule.id} data-s-9b500fdf9="" className="dynamic-rates-modal__rule">
                    {
                      <div data-s-9b500fdf9="" className="dynamic-rates-modal__rule-heading">
                        {
                          <div data-s-9b500fdf9="" className="dynamic-rates-modal__rule-title">
                            {
                              <strong data-s-9b500fdf9="">
                                {ui.text(rule.name || $.t('admin.groups.dynamicRates.name'))}
                              </strong>
                            }
                            {
                              <span
                                {...ui.dom({
                                  'data-s-9b500fdf9': '',
                                  className: [
                                    'dynamic-rates-modal__status',
                                    `dynamic-rates-modal__status--${$.ruleStatus(rule)}`,
                                  ],
                                })}
                              >
                                {ui.text($.statusLabel($.ruleStatus(rule)))}
                              </span>
                            }
                          </div>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              'data-s-9b500fdf9': '',
                              variant: 'ghost',
                              type: 'button',
                              className: 'dynamic-rates-modal__delete',
                              title: $.t('common.delete'),
                              onClick: () => {
                                $.rules.splice(index, 1)
                              },
                            })}
                          >
                            {<Icon {...ui.props({ 'data-s-9b500fdf9': '', name: 'trash', size: 'sm' })} />}
                          </LiquidButton>
                        }
                      </div>
                    }
                    {
                      <div data-s-9b500fdf9="" className="dynamic-rates-modal__rule-grid">
                        {
                          <label
                            data-s-9b500fdf9=""
                            className="dynamic-rates-modal__rule-field dynamic-rates-modal__rule-field--name"
                          >
                            {<span data-s-9b500fdf9="">{ui.text($.t('admin.groups.dynamicRates.name'))}</span>}
                            {
                              <LiquidInput
                                {...ui.dom(
                                  { 'data-s-9b500fdf9': '', className: 'input', maxLength: '100' },
                                  ui.control(
                                    'input',
                                    '',
                                    rule.name,
                                    ($next: any) => {
                                      rule.name = $next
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
                          <label
                            data-s-9b500fdf9=""
                            className="dynamic-rates-modal__rule-field dynamic-rates-modal__rule-field--datetime"
                          >
                            {
                              <span data-s-9b500fdf9="">
                                {ui.text($.t('admin.groups.dynamicRates.startAt'))}
                              </span>
                            }
                            {
                              <DateTimePicker
                                {...ui.props({
                                  'data-s-9b500fdf9': '',
                                  modelValue: $.toLocalDateTimeInput(rule.start_at),
                                  className: 'input',
                                  type: 'datetime-local',
                                  step: '1',
                                  onUpdateModelValue: ($event: any) => {
                                    $.updateDateTime(rule, 'start_at', $event)
                                  },
                                })}
                              />
                            }
                          </label>
                        }
                        {
                          <label
                            data-s-9b500fdf9=""
                            className="dynamic-rates-modal__rule-field dynamic-rates-modal__rule-field--datetime"
                          >
                            {<span data-s-9b500fdf9="">{ui.text($.t('admin.groups.dynamicRates.endAt'))}</span>}
                            {
                              <DateTimePicker
                                {...ui.props({
                                  'data-s-9b500fdf9': '',
                                  modelValue: $.toLocalDateTimeInput(rule.end_at),
                                  className: 'input',
                                  type: 'datetime-local',
                                  step: '1',
                                  onUpdateModelValue: ($event: any) => {
                                    $.updateDateTime(rule, 'end_at', $event)
                                  },
                                })}
                              />
                            }
                          </label>
                        }
                        {
                          <label
                            data-s-9b500fdf9=""
                            className="dynamic-rates-modal__rule-field dynamic-rates-modal__rule-field--metric"
                          >
                            {<span data-s-9b500fdf9="">{ui.text($.t('admin.groups.dynamicRates.model'))}</span>}
                            {
                              <LiquidModelSelect
                                {...ui.props({
                                  'data-s-9b500fdf9': '',
                                  className: 'w-full min-w-0',
                                  value: rule.model || '',
                                  title: rule.model || $.t('admin.groups.dynamicRates.allModels'),
                                  models: $.modelOptions,
                                  missingLabel:
                                    $.modelsLoaded && rule.model
                                      ? $.t('admin.groups.dynamicRates.reselectModel', {
                                          model: rule.model,
                                        })
                                      : rule.model,
                                  defaultLabel: $.t('admin.groups.dynamicRates.allModels'),
                                  onChange: $.selectModel(rule),
                                })}
                              />
                            }
                          </label>
                        }
                        {
                          <label
                            data-s-9b500fdf9=""
                            className="dynamic-rates-modal__rule-field dynamic-rates-modal__rule-field--metric"
                          >
                            {
                              <span data-s-9b500fdf9="">
                                {ui.text($.t('admin.groups.dynamicRates.discountCoefficient'))}
                              </span>
                            }
                            {
                              <LiquidInput
                                {...ui.dom(
                                  {
                                    'data-s-9b500fdf9': '',
                                    className: 'input',
                                    type: 'number',
                                    min: '0.01',
                                    max: '1',
                                    step: '0.01',
                                  },
                                  ui.control(
                                    'input',
                                    'number',
                                    rule.discount_coefficient,
                                    ($next: any) => {
                                      rule.discount_coefficient = $next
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
                          <label
                            data-s-9b500fdf9=""
                            className="dynamic-rates-modal__rule-field dynamic-rates-modal__rule-field--metric"
                          >
                            {
                              <span data-s-9b500fdf9="">
                                {ui.text($.t('admin.groups.dynamicRates.activationSpend'))}
                              </span>
                            }
                            {
                              <LiquidInput
                                {...ui.dom(
                                  {
                                    'data-s-9b500fdf9': '',
                                    className: 'input',
                                    type: 'number',
                                    min: '0',
                                    step: '0.01',
                                  },
                                  ui.control(
                                    'input',
                                    'number',
                                    rule.activation_spend,
                                    ($next: any) => {
                                      rule.activation_spend = $next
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
                          <label
                            data-s-9b500fdf9=""
                            className="dynamic-rates-modal__rule-field dynamic-rates-modal__rule-field--metric"
                          >
                            {
                              <span data-s-9b500fdf9="">
                                {ui.text($.t('admin.groups.dynamicRates.personalQuotaAmount'))}
                              </span>
                            }
                            {
                              <LiquidInput
                                {...ui.dom(
                                  {
                                    'data-s-9b500fdf9': '',
                                    className: 'input',
                                    type: 'number',
                                    min: '0',
                                    step: '0.01',
                                  },
                                  ui.control(
                                    'input',
                                    'number',
                                    rule.personal_quota_amount,
                                    ($next: any) => {
                                      rule.personal_quota_amount = $next
                                    },
                                    ['number'],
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
                      <div data-s-9b500fdf9="" className="dynamic-rates-modal__rule-footer">
                        {
                          <label
                            data-s-9b500fdf9=""
                            className="dynamic-rates-modal__check dynamic-rates-modal__check--enabled"
                          >
                            {
                              <LiquidCheckboxField
                                {...ui.props(
                                  { 'data-s-9b500fdf9': '', type: 'checkbox' },
                                  ui.control(
                                    'input',
                                    'checkbox',
                                    rule.enabled,
                                    ($next: any) => {
                                      rule.enabled = $next
                                    },
                                    [],
                                    undefined,
                                  ),
                                )}
                              />
                            }
                            {ui.text($.t('admin.groups.dynamicRates.enabled'))}
                          </label>
                        }
                      </div>
                    }
                  </div>
                ))}
              </section>
            }
          </div>
        ) : null}
      </BaseDialog>
    )
  },
)
