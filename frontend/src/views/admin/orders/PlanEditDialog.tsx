import { LiquidButton } from '@/components/liquid'
import { ref, reactive, computed, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminPaymentAPI } from '@/api/admin/payment'
import { extractApiErrorMessage } from '@/utils/apiError'
import { formatPoints } from '@/utils/format'
import type { SubscriptionPlan } from '@/types/payment'
import type { AdminGroup } from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import GroupBadge from '@/components/common/GroupBadge'
import { platformTextClass } from '@/utils/platformColors'
import './PlanEditDialog.css'

import * as ui from '@/ui/view'

export default ui.view(
  'PlanEditDialog',
  ['show', 'plan', 'groups'],
  ['onClose', 'onSaved'],
  ['show'],
  (ctx) => {
    const props = ctx.inputs<{
      show: boolean
      plan: SubscriptionPlan | null
      groups: AdminGroup[]
    }>()

    const emit = ctx.events<{
      close: []
      saved: []
    }>()

    const { t, locale } = useI18n()
    const localeCode = computed(() => String(locale?.value || ''))
    const appStore = useAppStore()

    const saving = ref(false)
    const planForm = reactive({
      name: '',
      group_id: null as string | null,
      description: '',
      price: 0,
      original_price: 0,
      validity_days: 30,
      validity_unit: 'days',
      reset_card_count: 0,
      reset_card_validity_days: 30,
      sort_order: 0,
      for_sale: true,
      stock_enabled: false,
      stock_quantity: 0,
    })
    const planFeaturesText = ref('')

    const validityUnitOptions = computed(() => [
      { value: 'days', label: t('payment.admin.days') },
      { value: 'weeks', label: t('payment.admin.weeks') },
      { value: 'months', label: t('payment.admin.months') },
    ])

    const groupOptions = computed(() =>
      props.groups
        .filter((g) => g.platform === 'openai' && g.subscription_type === 'subscription')
        .map((g) => ({
          value: g.id,
          label: `${g.name} — ${g.platform} (${g.rate_multiplier}x)`,
          platform: g.platform,
        })),
    )

    const selectedGroupInfo = computed(() => {
      if (!planForm.group_id) return null
      return props.groups.find((g) => g.id === planForm.group_id) || null
    })

    function groupLimitPoints(points: number | null | undefined, legacy: number | null | undefined): string {
      const value = points ?? legacy
      return value == null ? t('payment.admin.unlimited') : formatPoints(value, localeCode.value)
    }

    // Reset form when dialog opens
    watch(
      () => props.show,
      (visible) => {
        if (!visible) return
        if (props.plan) {
          Object.assign(planForm, {
            name: props.plan.name,
            group_id: props.plan.group_id,
            description: props.plan.description,
            price: props.plan.price_points ?? props.plan.price,
            original_price: props.plan.original_price_points ?? props.plan.original_price ?? 0,
            validity_days: props.plan.validity_days,
            validity_unit: props.plan.validity_unit || 'days',
            reset_card_count: props.plan.reset_card_count ?? 0,
            reset_card_validity_days: props.plan.reset_card_validity_days ?? 30,
            sort_order: props.plan.sort_order || 0,
            for_sale: props.plan.for_sale,
            stock_enabled: props.plan.stock_enabled === true,
            stock_quantity: props.plan.stock_quantity ?? 0,
          })
          planFeaturesText.value = (props.plan.features || []).join('\n')
        } else {
          Object.assign(planForm, {
            name: '',
            group_id: null,
            description: '',
            price: 0,
            original_price: 0,
            validity_days: 30,
            validity_unit: 'days',
            reset_card_count: 0,
            reset_card_validity_days: 30,
            sort_order: 0,
            for_sale: true,
            stock_enabled: false,
            stock_quantity: 0,
          })
          planFeaturesText.value = ''
        }
      },
    )

    /** Build request payload with snake_case keys matching backend JSON tags */
    function buildPlanPayload() {
      const features = planFeaturesText.value
        .split('\n')
        .map((f) => f.trim())
        .filter(Boolean)
        .join('\n')
      return {
        name: planForm.name,
        group_id: planForm.group_id,
        description: planForm.description,
        price: planForm.price,
        original_price: planForm.original_price || 0,
        validity_days: planForm.validity_days,
        validity_unit: planForm.validity_unit,
        reset_card_count: planForm.reset_card_count,
        reset_card_validity_days: planForm.reset_card_validity_days,
        sort_order: planForm.sort_order,
        for_sale: planForm.for_sale,
        stock_enabled: planForm.stock_enabled,
        stock_quantity: planForm.stock_enabled ? planForm.stock_quantity : undefined,
        features,
      }
    }

    async function handleSavePlan() {
      if (!planForm.group_id) {
        appStore.showError(t('payment.admin.groupRequired'))
        return
      }
      if (!planForm.price || planForm.price <= 0) {
        appStore.showError(t('payment.admin.priceRequired'))
        return
      }
      if (!planForm.validity_days || planForm.validity_days < 1) {
        appStore.showError(t('payment.admin.validityRequired'))
        return
      }
      if (
        !Number.isInteger(planForm.reset_card_count) ||
        planForm.reset_card_count < 0 ||
        planForm.reset_card_count > 1000
      ) {
        appStore.showError(t('payment.admin.resetCardCountInvalid'))
        return
      }
      if (
        !Number.isInteger(planForm.reset_card_validity_days) ||
        planForm.reset_card_validity_days < 1 ||
        planForm.reset_card_validity_days > 3650
      ) {
        appStore.showError(t('payment.admin.resetCardValidityInvalid'))
        return
      }
      if (
        planForm.stock_enabled &&
        (!Number.isInteger(planForm.stock_quantity) ||
          planForm.stock_quantity < (props.plan?.stock_frozen || 0) ||
          planForm.stock_quantity > 2147483647)
      ) {
        appStore.showError(t('payment.admin.stockInvalid', { frozen: props.plan?.stock_frozen || 0 }))
        return
      }
      saving.value = true
      try {
        const data = buildPlanPayload()
        if (props.plan) {
          await adminPaymentAPI.updatePlan(props.plan.id, data)
        } else {
          await adminPaymentAPI.createPlan(data)
        }
        appStore.showSuccess(t('common.saved'))
        emit('close')
        emit('saved')
      } catch (err: unknown) {
        appStore.showError(extractApiErrorMessage(err, t('common.error')))
      } finally {
        saving.value = false
      }
    }

    const $ = ui.bindings({
      t,
      emit,
      saving,
      handleSavePlan,
      planForm,
      groupOptions,
      platformTextClass,
      selectedGroupInfo,
      groupLimitPoints,
      validityUnitOptions,
      planFeaturesText,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          'data-s-3e9cdeb30': '',
          show: ctx.props.show,
          title: ctx.props.plan ? $.t('payment.admin.editPlan') : $.t('payment.admin.createPlan'),
          width: 'wide',
          onClose: () => {
            $.emit('close')
          },
          slots: {
            footer: () => (
              <div data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__panel-6">
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-3e9cdeb30': '',
                      variant: 'outline',
                      type: 'button',
                      onClick: () => {
                        $.emit('close')
                      },
                      className: 'btn btn-secondary',
                    })}
                  >
                    {ui.text($.t('common.cancel'))}
                  </LiquidButton>
                }
                {
                  <button
                    {...ui.dom({
                      'data-s-3e9cdeb30': '',
                      type: 'submit',
                      form: 'plan-form',
                      disabled: $.saving,
                      className: 'btn btn-primary',
                    })}
                  >
                    {ui.text($.saving ? $.t('common.saving') : $.t('common.save'))}
                  </button>
                }
              </div>
            ),
          },
        })}
      >
        {
          <form
            {...ui.dom({
              'data-s-3e9cdeb30': '',
              id: 'plan-form',
              onSubmit: ui.event(['prevent'], $.handleSavePlan),
              className: 'views-admin-orders-plan-edit-dialog__form',
            })}
          >
            {
              <div data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__panel">
                {
                  <div data-s-3e9cdeb30="">
                    {
                      <label data-s-3e9cdeb30="" className="input-label">
                        {ui.text($.t('payment.admin.planName'))}{' '}
                        {
                          <span data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__text">
                            {'*'}
                          </span>
                        }
                      </label>
                    }
                    {
                      <input
                        {...ui.dom(
                          { 'data-s-3e9cdeb30': '', type: 'text', className: 'input', required: true },
                          ui.control(
                            'input',
                            'text',
                            $.planForm.name,
                            ($next: any) => {
                              $.planForm.name = $next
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
                  <div data-s-3e9cdeb30="">
                    {
                      <label data-s-3e9cdeb30="" className="input-label">
                        {ui.text($.t('payment.admin.group'))}{' '}
                        {
                          <span data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__text">
                            {'*'}
                          </span>
                        }
                      </label>
                    }
                    {
                      <Select
                        {...ui.props({
                          'data-s-3e9cdeb30': '',
                          options: $.groupOptions,
                          placeholder: $.t('payment.admin.selectGroup'),
                          className: 'views-admin-orders-plan-edit-dialog__field',
                          modelValue: $.planForm.group_id,
                          onUpdateModelValue: ($next: any) => {
                            $.planForm.group_id = $next
                          },
                          slots: {
                            selected: ({ option }: any) =>
                              option?.platform ? (
                                <span
                                  {...ui.dom({
                                    'data-s-3e9cdeb30': '',
                                    className: $.platformTextClass(String(option.platform)),
                                  })}
                                >
                                  {ui.text(option.label)}
                                </span>
                              ) : (
                                <span data-s-3e9cdeb30="">
                                  {ui.text(option?.label || $.t('payment.admin.selectGroup'))}
                                </span>
                              ),
                            option: ({ option, selected }: any) => (
                              <>
                                {
                                  <span
                                    {...ui.dom({
                                      'data-s-3e9cdeb30': '',
                                      className: [
                                        'views-admin-orders-plan-edit-dialog__text-2',
                                        option.platform ? $.platformTextClass(String(option.platform)) : '',
                                      ],
                                    })}
                                  >
                                    {ui.text(option.label)}
                                  </span>
                                }
                                {selected ? (
                                  <Icon
                                    {...ui.props({
                                      'data-s-3e9cdeb30': '',
                                      name: 'check',
                                      size: 'sm',
                                      className: 'views-admin-orders-plan-edit-dialog__icon',
                                      strokeWidth: 2,
                                    })}
                                  />
                                ) : null}
                              </>
                            ),
                          },
                        })}
                      />
                    }
                  </div>
                }
              </div>
            }
            {$.selectedGroupInfo ? (
              <div data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__panel-2">
                {
                  <div data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__panel-3">
                    {
                      <GroupBadge
                        {...ui.props({
                          'data-s-3e9cdeb30': '',
                          name: $.selectedGroupInfo.name,
                          platform: $.selectedGroupInfo.platform,
                          rateMultiplier: $.selectedGroupInfo.rate_multiplier,
                        })}
                      />
                    }
                  </div>
                }
                {
                  <div data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__panel-4">
                    {
                      <div data-s-3e9cdeb30="">
                        {
                          <span data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__text-3">
                            {ui.text($.t('payment.admin.dailyLimit'))}
                            {':'}
                          </span>
                        }{' '}
                        {
                          <span data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__text-4">
                            {ui.text(
                              $.groupLimitPoints(
                                $.selectedGroupInfo.daily_limit_points,
                                $.selectedGroupInfo.daily_limit_usd,
                              ),
                            )}
                          </span>
                        }
                      </div>
                    }
                    {
                      <div data-s-3e9cdeb30="">
                        {
                          <span data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__text-3">
                            {ui.text($.t('payment.admin.weeklyLimit'))}
                            {':'}
                          </span>
                        }{' '}
                        {
                          <span data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__text-4">
                            {ui.text(
                              $.groupLimitPoints(
                                $.selectedGroupInfo.weekly_limit_points,
                                $.selectedGroupInfo.weekly_limit_usd,
                              ),
                            )}
                          </span>
                        }
                      </div>
                    }
                    {
                      <div data-s-3e9cdeb30="">
                        {
                          <span data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__text-3">
                            {ui.text($.t('payment.admin.monthlyLimit'))}
                            {':'}
                          </span>
                        }{' '}
                        {
                          <span data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__text-4">
                            {ui.text(
                              $.groupLimitPoints(
                                $.selectedGroupInfo.monthly_limit_points,
                                $.selectedGroupInfo.monthly_limit_usd,
                              ),
                            )}
                          </span>
                        }
                      </div>
                    }
                  </div>
                }
              </div>
            ) : null}
            {
              <div data-s-3e9cdeb30="">
                {
                  <label data-s-3e9cdeb30="" className="input-label">
                    {ui.text($.t('payment.admin.planDescription'))}{' '}
                    {
                      <span data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__text">
                        {'*'}
                      </span>
                    }
                  </label>
                }
                {
                  <textarea
                    {...ui.dom(
                      { 'data-s-3e9cdeb30': '', rows: '2', className: 'input', required: true },
                      ui.control(
                        'textarea',
                        '',
                        $.planForm.description,
                        ($next: any) => {
                          $.planForm.description = $next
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
              <div data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__panel">
                {
                  <div data-s-3e9cdeb30="">
                    {
                      <label data-s-3e9cdeb30="" className="input-label">
                        {ui.text($.t('payment.admin.price'))}{' '}
                        {
                          <span data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__text">
                            {'*'}
                          </span>
                        }
                      </label>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            'data-s-3e9cdeb30': '',
                            type: 'number',
                            step: '0.00000001',
                            min: '0.00000001',
                            className: 'input',
                            required: true,
                          },
                          ui.control(
                            'input',
                            'number',
                            $.planForm.price,
                            ($next: any) => {
                              $.planForm.price = $next
                            },
                            ['number'],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {
                      <p data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__description">
                        {ui.text($.t('payment.admin.planPointsHint'))}
                      </p>
                    }
                  </div>
                }
                {
                  <div data-s-3e9cdeb30="">
                    {
                      <label data-s-3e9cdeb30="" className="input-label">
                        {ui.text($.t('payment.admin.originalPrice'))}
                      </label>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            'data-s-3e9cdeb30': '',
                            type: 'number',
                            step: '0.00000001',
                            min: '0',
                            className: 'input',
                          },
                          ui.control(
                            'input',
                            'number',
                            $.planForm.original_price,
                            ($next: any) => {
                              $.planForm.original_price = $next
                            },
                            ['number'],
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
              <div data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__panel">
                {
                  <div data-s-3e9cdeb30="">
                    {
                      <label data-s-3e9cdeb30="" className="input-label">
                        {ui.text($.t('payment.admin.validity'))}{' '}
                        {
                          <span data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__text">
                            {'*'}
                          </span>
                        }
                      </label>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            'data-s-3e9cdeb30': '',
                            type: 'number',
                            min: '1',
                            className: 'input',
                            required: true,
                          },
                          ui.control(
                            'input',
                            'number',
                            $.planForm.validity_days,
                            ($next: any) => {
                              $.planForm.validity_days = $next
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
                  <div data-s-3e9cdeb30="">
                    {
                      <label data-s-3e9cdeb30="" className="input-label">
                        {ui.text($.t('payment.admin.validityUnit'))}{' '}
                        {
                          <span data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__text">
                            {'*'}
                          </span>
                        }
                      </label>
                    }
                    {
                      <Select
                        {...ui.props({
                          'data-s-3e9cdeb30': '',
                          options: $.validityUnitOptions,
                          modelValue: $.planForm.validity_unit,
                          onUpdateModelValue: ($next: any) => {
                            $.planForm.validity_unit = $next
                          },
                        })}
                      />
                    }
                  </div>
                }
              </div>
            }
            {
              <div data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__panel">
                {
                  <div data-s-3e9cdeb30="">
                    {
                      <label data-s-3e9cdeb30="" className="input-label">
                        {ui.text($.t('payment.admin.resetCardCount'))}
                      </label>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            'data-s-3e9cdeb30': '',
                            type: 'number',
                            min: '0',
                            max: '1000',
                            step: '1',
                            className: 'input',
                          },
                          ui.control(
                            'input',
                            'number',
                            $.planForm.reset_card_count,
                            ($next: any) => {
                              $.planForm.reset_card_count = $next
                            },
                            ['number'],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {
                      <p data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__description">
                        {ui.text($.t('payment.admin.resetCardCountHint'))}
                      </p>
                    }
                  </div>
                }
                {
                  <div data-s-3e9cdeb30="">
                    {
                      <label data-s-3e9cdeb30="" className="input-label">
                        {ui.text($.t('payment.admin.resetCardValidityDays'))}
                      </label>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            'data-s-3e9cdeb30': '',
                            type: 'number',
                            min: '1',
                            max: '3650',
                            step: '1',
                            className: 'input',
                          },
                          ui.control(
                            'input',
                            'number',
                            $.planForm.reset_card_validity_days,
                            ($next: any) => {
                              $.planForm.reset_card_validity_days = $next
                            },
                            ['number'],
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
              <div data-s-3e9cdeb30="">
                {
                  <label data-s-3e9cdeb30="" className="input-label">
                    {ui.text($.t('payment.admin.sortOrder'))}
                  </label>
                }
                {
                  <input
                    {...ui.dom(
                      { 'data-s-3e9cdeb30': '', type: 'number', min: '0', className: 'input' },
                      ui.control(
                        'input',
                        'number',
                        $.planForm.sort_order,
                        ($next: any) => {
                          $.planForm.sort_order = $next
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
              <div data-s-3e9cdeb30="" className="plan-stock">
                {
                  <div data-s-3e9cdeb30="" className="plan-stock__toggle-row">
                    {
                      <label data-s-3e9cdeb30="" className="input-label">
                        {ui.text($.t('payment.admin.stockControl'))}
                      </label>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-3e9cdeb30': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'views-admin-orders-plan-edit-dialog__action',
                            $.planForm.stock_enabled
                              ? 'views-admin-orders-plan-edit-dialog__action-2'
                              : 'views-admin-orders-plan-edit-dialog__action-3',
                          ],
                          onClick: () => {
                            $.planForm.stock_enabled = !$.planForm.stock_enabled
                          },
                        })}
                      >
                        {
                          <span
                            {...ui.dom({
                              'data-s-3e9cdeb30': '',
                              className: [
                                'views-admin-orders-plan-edit-dialog__text-5',
                                $.planForm.stock_enabled
                                  ? 'toggle-thumb--on'
                                  : 'views-admin-orders-plan-edit-dialog__text-6',
                              ],
                            })}
                          />
                        }
                      </LiquidButton>
                    }
                  </div>
                }
                {$.planForm.stock_enabled ? (
                  <div data-s-3e9cdeb30="">
                    {
                      <label data-s-3e9cdeb30="" className="input-label">
                        {ui.text($.t('payment.admin.stockQuantity'))}
                      </label>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            'data-s-3e9cdeb30': '',
                            type: 'number',
                            step: '1',
                            min: ctx.props.plan?.stock_frozen || 0,
                            max: '2147483647',
                            className: 'input',
                            required: true,
                          },
                          ui.control(
                            'input',
                            'number',
                            $.planForm.stock_quantity,
                            ($next: any) => {
                              $.planForm.stock_quantity = $next
                            },
                            ['number'],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {
                      <p data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__description">
                        {ui.text(
                          $.t('payment.admin.stockHint', {
                            frozen: ctx.props.plan?.stock_frozen || 0,
                          }),
                        )}
                      </p>
                    }
                  </div>
                ) : null}
              </div>
            }
            {
              <div data-s-3e9cdeb30="">
                {
                  <label data-s-3e9cdeb30="" className="input-label">
                    {ui.text($.t('payment.admin.features'))}
                  </label>
                }
                {
                  <textarea
                    {...ui.dom(
                      {
                        'data-s-3e9cdeb30': '',
                        rows: '3',
                        className: 'input',
                        placeholder: $.t('payment.admin.featuresPlaceholder'),
                      },
                      ui.control(
                        'textarea',
                        '',
                        $.planFeaturesText,
                        ($next: any) => {
                          $.planFeaturesText = $next
                        },
                        [],
                        undefined,
                      ),
                    )}
                  />
                }
                {
                  <p data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__description-2">
                    {ui.text($.t('payment.admin.featuresHint'))}
                  </p>
                }
              </div>
            }
            {
              <div data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__panel-5">
                {
                  <label data-s-3e9cdeb30="" className="views-admin-orders-plan-edit-dialog__label">
                    {ui.text($.t('payment.admin.forSale'))}
                  </label>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-3e9cdeb30': '',
                      variant: 'ghost',
                      type: 'button',
                      className: [
                        'views-admin-orders-plan-edit-dialog__action',
                        $.planForm.for_sale
                          ? 'views-admin-orders-plan-edit-dialog__action-2'
                          : 'views-admin-orders-plan-edit-dialog__action-3',
                      ],
                      onClick: () => {
                        $.planForm.for_sale = !$.planForm.for_sale
                      },
                    })}
                  >
                    {
                      <span
                        {...ui.dom({
                          'data-s-3e9cdeb30': '',
                          className: [
                            'views-admin-orders-plan-edit-dialog__text-5',
                            $.planForm.for_sale
                              ? 'toggle-thumb--on'
                              : 'views-admin-orders-plan-edit-dialog__text-6',
                          ],
                        })}
                      />
                    }
                  </LiquidButton>
                }
              </div>
            }
          </form>
        }
      </BaseDialog>
    )
  },
)
