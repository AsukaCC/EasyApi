import { LiquidButton, LiquidInput, LiquidCheckboxField } from '@/components/liquid'
import { ref, computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import IntervalRow from './IntervalRow'
import ModelTagInput from './ModelTagInput'
import TimePricingSection from './TimePricingSection'
import type { PricingFormEntry, IntervalFormEntry } from './types'
import {
  perTokenToMTok,
  getPlatformTagClass,
  isValidPositiveMultiplier,
  validateReasoningEffortMultipliers,
} from './types'
import { REASONING_EFFORT_LEVELS, type ReasoningEffortLevel } from '@/constants/channel'
import type { BillingMode } from '@/api/admin/channels'
import channelsAPI from '@/api/admin/channels'
import './PricingEntryCard.css'

import * as ui from '@/ui/view'

export default ui.view(
  'PricingEntryCard',
  ['entry', 'platform', 'hideTokenIntervals', 'enableTimePricing'],
  ['onUpdate', 'onRemove'],
  [],
  (ctx) => {
    const { t } = useI18n()

    const props = ctx.defaults<{
      entry: PricingFormEntry
      platform?: string
      hideTokenIntervals?: boolean
      enableTimePricing?: boolean
    }>({
      hideTokenIntervals: false,
      enableTimePricing: false,
    })

    const emit = ctx.events<{
      update: [entry: PricingFormEntry]
      remove: []
    }>()

    // Collapse state: entries with existing models default to collapsed
    const collapsed = ref(props.entry.models.length > 0)

    const billingModeOptions = computed(() => [
      { value: 'token', label: t('admin.channels.billingMode.token') },
      { value: 'per_request', label: t('admin.channels.billingMode.perRequest') },
      { value: 'image', label: t('admin.channels.billingMode.image') },
      { value: 'video', label: t('admin.channels.billingMode.video') },
    ])

    const billingModeLabel = computed(() => {
      const opt = billingModeOptions.value.find((o) => o.value === props.entry.billing_mode)
      return opt ? opt.label : props.entry.billing_mode
    })

    const reasoningEffortMultiplierError = computed(() =>
      validateReasoningEffortMultipliers(props.entry.reasoning_effort_multipliers, t),
    )

    function updateReasoningEffortMultiplier(effort: ReasoningEffortLevel, value: string) {
      const multipliers = { ...props.entry.reasoning_effort_multipliers }
      if (value === '') delete multipliers[effort]
      else multipliers[effort] = value
      emit('update', {
        ...props.entry,
        reasoning_effort_multipliers: multipliers,
      })
    }

    function emitField(field: keyof PricingFormEntry, value: string) {
      emit('update', { ...props.entry, [field]: value === '' ? null : value })
    }

    function addInterval() {
      const intervals = [...(props.entry.intervals || [])]
      intervals.push({
        min_tokens: 0,
        max_tokens: null,
        tier_label: '',
        input_price: null,
        output_price: null,
        cache_write_price: null,
        cache_write_1h_price: null,
        cache_write_12h_price: null,
        cache_read_price: null,
        per_request_price: null,
        sort_order: intervals.length,
      })
      emit('update', { ...props.entry, intervals })
    }

    function addMediaTier() {
      const intervals = [...(props.entry.intervals || [])]
      const labels =
        props.entry.billing_mode === 'video' ? ['480p', '720p', '1080p'] : ['1K', '2K', '4K', 'HD']
      intervals.push({
        min_tokens: 0,
        max_tokens: null,
        tier_label: labels[intervals.length] || '',
        input_price: null,
        output_price: null,
        cache_write_price: null,
        cache_write_1h_price: null,
        cache_write_12h_price: null,
        cache_read_price: null,
        per_request_price: null,
        sort_order: intervals.length,
      })
      emit('update', { ...props.entry, intervals })
    }

    function updateInterval(idx: number, updated: IntervalFormEntry) {
      const intervals = [...(props.entry.intervals || [])]
      intervals[idx] = updated
      emit('update', { ...props.entry, intervals })
    }

    function removeInterval(idx: number) {
      const intervals = [...(props.entry.intervals || [])]
      intervals.splice(idx, 1)
      emit('update', { ...props.entry, intervals })
    }

    async function onModelsUpdate(newModels: string[]) {
      const oldModels = props.entry.models
      emit('update', { ...props.entry, models: newModels })

      // 只在新增模型且当前无价格时自动填充
      const addedModels = newModels.filter((m) => !oldModels.includes(m))
      if (addedModels.length === 0) return

      // 检查是否所有价格字段都为空
      const e = props.entry
      const hasPrice =
        e.input_price != null ||
        e.output_price != null ||
        e.cache_write_price != null ||
        e.cache_write_1h_price != null ||
        e.cache_write_12h_price != null ||
        e.cache_read_price != null
      if (hasPrice) return

      // 查询第一个新增模型的默认价格
      try {
        const result = await channelsAPI.getModelDefaultPricing(addedModels[0])
        if (result.found) {
          emit('update', {
            ...props.entry,
            models: newModels,
            input_price: perTokenToMTok(result.input_price ?? null),
            output_price: perTokenToMTok(result.output_price ?? null),
            cache_write_price: perTokenToMTok(result.cache_write_price ?? null),
            cache_write_1h_price: perTokenToMTok(result.cache_write_1h_price ?? null),
            cache_write_12h_price: perTokenToMTok(result.cache_write_12h_price ?? null),
            cache_read_price: perTokenToMTok(result.cache_read_price ?? null),
            image_input_price: perTokenToMTok(result.image_input_price ?? null),
            image_cache_read_price: perTokenToMTok(result.image_cache_read_price ?? null),
            image_output_price: perTokenToMTok(result.image_output_price ?? null),
          })
        }
      } catch {
        // 查询失败不影响用户操作
      }
    }

    const $ = ui.bindings({
      collapsed,
      getPlatformTagClass,
      props,
      t,
      billingModeLabel,
      emit,
      onModelsUpdate,
      billingModeOptions,
      emitField,
      addInterval,
      updateInterval,
      removeInterval,
      addMediaTier,
      REASONING_EFFORT_LEVELS,
      isValidPositiveMultiplier,
      updateReasoningEffortMultiplier,
      reasoningEffortMultiplierError,
    })
    return () => (
      <div data-s-a2ce7afde="" className="components-admin-channel-pricing-entry-card__panel">
        {
          <div
            {...ui.dom({
              'data-s-a2ce7afde': '',
              className: 'components-admin-channel-pricing-entry-card__panel-2',
              onClick: () => {
                $.collapsed = !$.collapsed
              },
            })}
          >
            {
              <Icon
                {...ui.props({
                  'data-s-a2ce7afde': '',
                  name: $.collapsed ? 'chevronRight' : 'chevronDown',
                  size: 'sm',
                  strokeWidth: 2,
                  className: 'components-admin-channel-pricing-entry-card__icon',
                })}
              />
            }
            {$.collapsed ? (
              <div data-s-a2ce7afde="" className="components-admin-channel-pricing-entry-card__panel-3">
                {
                  <div data-s-a2ce7afde="" className="components-admin-channel-pricing-entry-card__panel-4">
                    {ui.list(ctx.props.entry.models.slice(0, 3), (m, i) => (
                      <span
                        key={i}
                        {...ui.dom({
                          'data-s-a2ce7afde': '',
                          className: [
                            'components-admin-channel-pricing-entry-card__text',
                            $.getPlatformTagClass($.props.platform || ''),
                          ],
                        })}
                      >
                        {ui.text(m)}
                      </span>
                    ))}
                    {ctx.props.entry.models.length > 3 ? (
                      <span
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__text-2"
                      >
                        {' +'}
                        {ui.text(ctx.props.entry.models.length - 3)}
                      </span>
                    ) : null}
                    {ctx.props.entry.models.length === 0 ? (
                      <span
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__text-3"
                      >
                        {ui.text($.t('admin.channels.form.noModels'))}
                      </span>
                    ) : null}
                  </div>
                }
                {
                  <span data-s-a2ce7afde="" className="components-admin-channel-pricing-entry-card__text-4">
                    {ui.text($.billingModeLabel)}
                  </span>
                }
              </div>
            ) : (
              <div data-s-a2ce7afde="" className="components-admin-channel-pricing-entry-card__panel-5">
                {ui.text($.t('admin.channels.form.pricingEntry'))}
              </div>
            )}
            {
              <button
                {...ui.dom({
                  'data-s-a2ce7afde': '',
                  type: 'button',
                  onClick: ui.event(['stop'], () => {
                    $.emit('remove')
                  }),
                  className: 'components-admin-channel-pricing-entry-card__action',
                })}
              >
                {<Icon {...ui.props({ 'data-s-a2ce7afde': '', name: 'trash', size: 'sm' })} />}
              </button>
            }
          </div>
        }
        {
          <div
            {...ui.dom({
              'data-s-a2ce7afde': '',
              className: [
                'collapsible-content',
                {
                  'collapsible-content--collapsed': $.collapsed,
                },
              ],
            })}
          >
            {
              <div data-s-a2ce7afde="" className="collapsible-inner">
                {
                  <div data-s-a2ce7afde="" className="components-admin-channel-pricing-entry-card__panel-6">
                    {
                      <div
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__panel-7"
                      >
                        {
                          <label
                            data-s-a2ce7afde=""
                            className="components-admin-channel-pricing-entry-card__label"
                          >
                            {ui.text($.t('admin.channels.form.models'))}{' '}
                            {
                              <span
                                data-s-a2ce7afde=""
                                className="components-admin-channel-pricing-entry-card__text-5"
                              >
                                {'*'}
                              </span>
                            }
                          </label>
                        }
                        {
                          <ModelTagInput
                            {...ui.props({
                              'data-s-a2ce7afde': '',
                              models: ctx.props.entry.models,
                              platform: $.props.platform,
                              onUpdateModels: ($event: any) => {
                                $.onModelsUpdate($event)
                              },
                              placeholder: $.t('admin.channels.form.modelsPlaceholder'),
                              className: 'components-admin-channel-pricing-entry-card__model-tag-input',
                            })}
                          />
                        }
                      </div>
                    }
                    {
                      <div
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__panel-8"
                      >
                        {
                          <label
                            data-s-a2ce7afde=""
                            className="components-admin-channel-pricing-entry-card__label"
                          >
                            {ui.text($.t('admin.channels.form.billingMode'))}
                          </label>
                        }
                        {
                          <Select
                            {...ui.props({
                              'data-s-a2ce7afde': '',
                              modelValue: ctx.props.entry.billing_mode,
                              onUpdateModelValue: ($event: any) => {
                                $.emit('update', {
                                  ...ctx.props.entry,
                                  billing_mode: $event as BillingMode,
                                  intervals: [],
                                  time_pricing: {
                                    ...ctx.props.entry.time_pricing,
                                    periods: [],
                                  },
                                })
                              },
                              options: $.billingModeOptions,
                              className: 'components-admin-channel-pricing-entry-card__model-tag-input',
                            })}
                          />
                        }
                      </div>
                    }
                  </div>
                }
                {ctx.props.entry.billing_mode === 'token' ? (
                  <div data-s-a2ce7afde="">
                    {
                      <label
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__label-2"
                      >
                        {ui.text($.t('admin.channels.form.defaultPrices'))}{' '}
                        {
                          <span
                            data-s-a2ce7afde=""
                            className="components-admin-channel-pricing-entry-card__text-6"
                          >
                            {'$/MTok'}
                          </span>
                        }
                      </label>
                    }
                    {
                      <div
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__panel-9"
                      >
                        {
                          <div data-s-a2ce7afde="">
                            {
                              <label
                                data-s-a2ce7afde=""
                                className="components-admin-channel-pricing-entry-card__label-3"
                              >
                                {ui.text($.t('admin.channels.form.inputPrice'))}
                              </label>
                            }
                            {
                              <LiquidInput
                                {...ui.dom({
                                  'data-s-a2ce7afde': '',
                                  value: ctx.props.entry.input_price,
                                  onInput: ($event: any) => {
                                    $.emitField('input_price', ($event.target as HTMLInputElement).value)
                                  },
                                  type: 'number',
                                  step: 'any',
                                  min: '0',
                                  className: 'components-admin-channel-pricing-entry-card__field input',
                                  placeholder: $.t('admin.channels.form.pricePlaceholder'),
                                })}
                              />
                            }
                          </div>
                        }
                        {
                          <div data-s-a2ce7afde="">
                            {
                              <label
                                data-s-a2ce7afde=""
                                className="components-admin-channel-pricing-entry-card__label-3"
                              >
                                {ui.text($.t('admin.channels.form.outputPrice'))}
                              </label>
                            }
                            {
                              <LiquidInput
                                {...ui.dom({
                                  'data-s-a2ce7afde': '',
                                  value: ctx.props.entry.output_price,
                                  onInput: ($event: any) => {
                                    $.emitField('output_price', ($event.target as HTMLInputElement).value)
                                  },
                                  type: 'number',
                                  step: 'any',
                                  min: '0',
                                  className: 'components-admin-channel-pricing-entry-card__field input',
                                  placeholder: $.t('admin.channels.form.pricePlaceholder'),
                                })}
                              />
                            }
                          </div>
                        }
                        {
                          <div data-s-a2ce7afde="">
                            {
                              <label
                                data-s-a2ce7afde=""
                                className="components-admin-channel-pricing-entry-card__label-3"
                              >
                                {ui.text($.t('admin.channels.form.cacheWrite5mPrice'))}
                              </label>
                            }
                            {
                              <LiquidInput
                                {...ui.dom({
                                  'data-s-a2ce7afde': '',
                                  value: ctx.props.entry.cache_write_price,
                                  onInput: ($event: any) => {
                                    $.emitField(
                                      'cache_write_price',
                                      ($event.target as HTMLInputElement).value,
                                    )
                                  },
                                  type: 'number',
                                  step: 'any',
                                  min: '0',
                                  className: 'components-admin-channel-pricing-entry-card__field input',
                                  placeholder: $.t('admin.channels.form.pricePlaceholder'),
                                })}
                              />
                            }
                          </div>
                        }
                        {
                          <div data-s-a2ce7afde="">
                            {
                              <label
                                data-s-a2ce7afde=""
                                className="components-admin-channel-pricing-entry-card__label-3"
                              >
                                {ui.text($.t('admin.channels.form.cacheWrite1hPrice'))}
                              </label>
                            }
                            {
                              <LiquidInput
                                {...ui.dom({
                                  'data-s-a2ce7afde': '',
                                  value: ctx.props.entry.cache_write_1h_price,
                                  onInput: ($event: any) => {
                                    $.emitField(
                                      'cache_write_1h_price',
                                      ($event.target as HTMLInputElement).value,
                                    )
                                  },
                                  type: 'number',
                                  step: 'any',
                                  min: '0',
                                  className: 'components-admin-channel-pricing-entry-card__field input',
                                  placeholder: $.t('admin.channels.form.pricePlaceholder'),
                                })}
                              />
                            }
                          </div>
                        }
                        {
                          <div data-s-a2ce7afde="">
                            {
                              <label
                                data-s-a2ce7afde=""
                                className="components-admin-channel-pricing-entry-card__label-3"
                              >
                                {ui.text($.t('admin.channels.form.cacheWrite12hPrice'))}
                              </label>
                            }
                            {
                              <LiquidInput
                                {...ui.dom({
                                  'data-s-a2ce7afde': '',
                                  value: ctx.props.entry.cache_write_12h_price,
                                  onInput: ($event: any) => {
                                    $.emitField(
                                      'cache_write_12h_price',
                                      ($event.target as HTMLInputElement).value,
                                    )
                                  },
                                  type: 'number',
                                  step: 'any',
                                  min: '0',
                                  className: 'components-admin-channel-pricing-entry-card__field input',
                                  placeholder: $.t('admin.channels.form.pricePlaceholder'),
                                })}
                              />
                            }
                          </div>
                        }
                        {
                          <div data-s-a2ce7afde="">
                            {
                              <label
                                data-s-a2ce7afde=""
                                className="components-admin-channel-pricing-entry-card__label-3"
                              >
                                {ui.text($.t('admin.channels.form.cacheReadPrice'))}
                              </label>
                            }
                            {
                              <LiquidInput
                                {...ui.dom({
                                  'data-s-a2ce7afde': '',
                                  value: ctx.props.entry.cache_read_price,
                                  onInput: ($event: any) => {
                                    $.emitField('cache_read_price', ($event.target as HTMLInputElement).value)
                                  },
                                  type: 'number',
                                  step: 'any',
                                  min: '0',
                                  className: 'components-admin-channel-pricing-entry-card__field input',
                                  placeholder: $.t('admin.channels.form.pricePlaceholder'),
                                })}
                              />
                            }
                          </div>
                        }
                        {
                          <div data-s-a2ce7afde="">
                            {
                              <label
                                data-s-a2ce7afde=""
                                className="components-admin-channel-pricing-entry-card__label-3"
                              >
                                {ui.text($.t('admin.channels.form.imageInputPrice'))}
                              </label>
                            }
                            {
                              <LiquidInput
                                {...ui.dom({
                                  'data-s-a2ce7afde': '',
                                  value: ctx.props.entry.image_input_price,
                                  onInput: ($event: any) => {
                                    $.emitField(
                                      'image_input_price',
                                      ($event.target as HTMLInputElement).value,
                                    )
                                  },
                                  type: 'number',
                                  step: 'any',
                                  min: '0',
                                  className: 'components-admin-channel-pricing-entry-card__field input',
                                  placeholder: $.t('admin.channels.form.pricePlaceholder'),
                                })}
                              />
                            }
                          </div>
                        }
                        {
                          <div data-s-a2ce7afde="">
                            {
                              <label
                                data-s-a2ce7afde=""
                                className="components-admin-channel-pricing-entry-card__label-3"
                              >
                                {ui.text($.t('admin.channels.form.imageCacheReadPrice'))}
                              </label>
                            }
                            {
                              <LiquidInput
                                {...ui.dom({
                                  'data-s-a2ce7afde': '',
                                  value: ctx.props.entry.image_cache_read_price,
                                  onInput: ($event: any) => {
                                    $.emitField(
                                      'image_cache_read_price',
                                      ($event.target as HTMLInputElement).value,
                                    )
                                  },
                                  type: 'number',
                                  step: 'any',
                                  min: '0',
                                  className: 'components-admin-channel-pricing-entry-card__field input',
                                  placeholder: $.t('admin.channels.form.pricePlaceholder'),
                                })}
                              />
                            }
                          </div>
                        }
                        {
                          <div data-s-a2ce7afde="">
                            {
                              <label
                                data-s-a2ce7afde=""
                                className="components-admin-channel-pricing-entry-card__label-3"
                              >
                                {ui.text($.t('admin.channels.form.imageTokenPrice'))}
                              </label>
                            }
                            {
                              <LiquidInput
                                {...ui.dom({
                                  'data-s-a2ce7afde': '',
                                  value: ctx.props.entry.image_output_price,
                                  onInput: ($event: any) => {
                                    $.emitField(
                                      'image_output_price',
                                      ($event.target as HTMLInputElement).value,
                                    )
                                  },
                                  type: 'number',
                                  step: 'any',
                                  min: '0',
                                  className: 'components-admin-channel-pricing-entry-card__field input',
                                  placeholder: $.t('admin.channels.form.pricePlaceholder'),
                                })}
                              />
                            }
                          </div>
                        }
                      </div>
                    }
                    {!ctx.props.hideTokenIntervals ? (
                      <div
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__panel-10"
                      >
                        {
                          <div
                            data-s-a2ce7afde=""
                            className="components-admin-channel-pricing-entry-card__panel-11"
                          >
                            {
                              <label
                                data-s-a2ce7afde=""
                                className="components-admin-channel-pricing-entry-card__label"
                              >
                                {ui.text($.t('admin.channels.form.intervals'))}{' '}
                                {
                                  <span
                                    data-s-a2ce7afde=""
                                    className="components-admin-channel-pricing-entry-card__text-6"
                                  >
                                    {'(min, max]'}
                                  </span>
                                }
                              </label>
                            }
                            {
                              <LiquidButton
                                {...ui.props({
                                  'data-s-a2ce7afde': '',
                                  variant: 'ghost',
                                  type: 'button',
                                  onClick: $.addInterval,
                                  className: 'components-admin-channel-pricing-entry-card__action-2',
                                })}
                              >
                                {' + '}
                                {ui.text($.t('admin.channels.form.addInterval'))}
                              </LiquidButton>
                            }
                          </div>
                        }
                        {ctx.props.entry.intervals && ctx.props.entry.intervals.length > 0 ? (
                          <div
                            data-s-a2ce7afde=""
                            className="components-admin-channel-pricing-entry-card__panel-12"
                          >
                            {ui.list(ctx.props.entry.intervals, (iv, idx) => (
                              <IntervalRow
                                key={idx}
                                {...ui.props({
                                  'data-s-a2ce7afde': '',
                                  interval: iv,
                                  mode: ctx.props.entry.billing_mode,
                                  onUpdate: ($event: any) => {
                                    $.updateInterval(idx, $event)
                                  },
                                  onRemove: () => {
                                    $.removeInterval(idx)
                                  },
                                })}
                              />
                            ))}
                          </div>
                        ) : null}
                      </div>
                    ) : null}
                    {ctx.props.enableTimePricing ? (
                      <TimePricingSection
                        {...ui.props({
                          'data-s-a2ce7afde': '',
                          modelValue: ctx.props.entry.time_pricing,
                          onUpdateModelValue: ($event: any) => {
                            $.emit('update', {
                              ...ctx.props.entry,
                              time_pricing: $event,
                            })
                          },
                        })}
                      />
                    ) : null}
                  </div>
                ) : ctx.props.entry.billing_mode === 'per_request' ? (
                  <div data-s-a2ce7afde="">
                    {
                      <label
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__label-2"
                      >
                        {ui.text($.t('admin.channels.form.defaultPerRequestPrice'))}{' '}
                        {
                          <span
                            data-s-a2ce7afde=""
                            className="components-admin-channel-pricing-entry-card__text-6"
                          >
                            {'$'}
                          </span>
                        }
                      </label>
                    }
                    {
                      <div
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__panel-13"
                      >
                        {
                          <LiquidInput
                            {...ui.dom({
                              'data-s-a2ce7afde': '',
                              value: ctx.props.entry.per_request_price,
                              onInput: ($event: any) => {
                                $.emitField('per_request_price', ($event.target as HTMLInputElement).value)
                              },
                              type: 'number',
                              step: 'any',
                              min: '0',
                              className: 'components-admin-channel-pricing-entry-card__field-2 input',
                              placeholder: $.t('admin.channels.form.pricePlaceholder'),
                            })}
                          />
                        }
                      </div>
                    }
                    {
                      <div
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__panel-14"
                      >
                        {
                          <label
                            data-s-a2ce7afde=""
                            className="components-admin-channel-pricing-entry-card__label"
                          >
                            {ui.text($.t('admin.channels.form.requestTiers'))}
                          </label>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              'data-s-a2ce7afde': '',
                              variant: 'ghost',
                              type: 'button',
                              onClick: $.addInterval,
                              className: 'components-admin-channel-pricing-entry-card__action-2',
                            })}
                          >
                            {' + '}
                            {ui.text($.t('admin.channels.form.addTier'))}
                          </LiquidButton>
                        }
                      </div>
                    }
                    {ctx.props.entry.intervals && ctx.props.entry.intervals.length > 0 ? (
                      <div
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__panel-12"
                      >
                        {ui.list(ctx.props.entry.intervals, (iv, idx) => (
                          <IntervalRow
                            key={idx}
                            {...ui.props({
                              'data-s-a2ce7afde': '',
                              interval: iv,
                              mode: ctx.props.entry.billing_mode,
                              onUpdate: ($event: any) => {
                                $.updateInterval(idx, $event)
                              },
                              onRemove: () => {
                                $.removeInterval(idx)
                              },
                            })}
                          />
                        ))}
                      </div>
                    ) : (
                      <div
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__panel-15"
                      >
                        {ui.text($.t('admin.channels.form.noTiersYet'))}
                      </div>
                    )}
                  </div>
                ) : ctx.props.entry.billing_mode === 'image' || ctx.props.entry.billing_mode === 'video' ? (
                  <div data-s-a2ce7afde="">
                    {
                      <label
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__label-2"
                      >
                        {ui.text(
                          ctx.props.entry.billing_mode === 'video'
                            ? $.t('admin.channels.form.defaultVideoPrice')
                            : $.t('admin.channels.form.defaultImagePrice'),
                        )}{' '}
                        {
                          <span
                            data-s-a2ce7afde=""
                            className="components-admin-channel-pricing-entry-card__text-6"
                          >
                            {'$'}
                          </span>
                        }
                      </label>
                    }
                    {
                      <div
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__panel-13"
                      >
                        {
                          <LiquidInput
                            {...ui.dom({
                              'data-s-a2ce7afde': '',
                              value: ctx.props.entry.per_request_price,
                              onInput: ($event: any) => {
                                $.emitField('per_request_price', ($event.target as HTMLInputElement).value)
                              },
                              type: 'number',
                              step: 'any',
                              min: '0',
                              className: 'components-admin-channel-pricing-entry-card__field-2 input',
                              placeholder: $.t('admin.channels.form.pricePlaceholder'),
                            })}
                          />
                        }
                      </div>
                    }
                    {
                      <div
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__panel-14"
                      >
                        {
                          <label
                            data-s-a2ce7afde=""
                            className="components-admin-channel-pricing-entry-card__label"
                          >
                            {ui.text(
                              ctx.props.entry.billing_mode === 'video'
                                ? $.t('admin.channels.form.videoTiers')
                                : $.t('admin.channels.form.imageTiers'),
                            )}
                          </label>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              'data-s-a2ce7afde': '',
                              variant: 'ghost',
                              type: 'button',
                              onClick: $.addMediaTier,
                              className: 'components-admin-channel-pricing-entry-card__action-2',
                            })}
                          >
                            {' + '}
                            {ui.text($.t('admin.channels.form.addTier'))}
                          </LiquidButton>
                        }
                      </div>
                    }
                    {ctx.props.entry.intervals && ctx.props.entry.intervals.length > 0 ? (
                      <div
                        data-s-a2ce7afde=""
                        className="components-admin-channel-pricing-entry-card__panel-12"
                      >
                        {ui.list(ctx.props.entry.intervals, (iv, idx) => (
                          <IntervalRow
                            key={idx}
                            {...ui.props({
                              'data-s-a2ce7afde': '',
                              interval: iv,
                              mode: ctx.props.entry.billing_mode,
                              onUpdate: ($event: any) => {
                                $.updateInterval(idx, $event)
                              },
                              onRemove: () => {
                                $.removeInterval(idx)
                              },
                            })}
                          />
                        ))}
                      </div>
                    ) : null}
                  </div>
                ) : null}
                {
                  <div
                    data-s-a2ce7afde=""
                    className="reasoning-pricing"
                    data-testid="reasoning-effort-multipliers"
                  >
                    {
                      <div data-s-a2ce7afde="" className="reasoning-pricing__heading">
                        {
                          <label
                            data-s-a2ce7afde=""
                            className="text-xs font-medium text-gray-500 dark:text-gray-400"
                          >
                            {ui.text($.t('admin.channels.form.reasoningEffortMultipliers'))}
                          </label>
                        }
                        {Object.keys(ctx.props.entry.reasoning_effort_multipliers || {}).length ? (
                          <LiquidButton
                            {...ui.props({
                              'data-s-a2ce7afde': '',
                              variant: 'ghost',
                              type: 'button',
                              className: 'text-xs text-gray-500 hover:text-red-500',
                              onClick: () => {
                                $.emit('update', {
                                  ...ctx.props.entry,
                                  reasoning_effort_multipliers: {},
                                })
                              },
                            })}
                          >
                            {ui.text($.t('admin.channels.form.clearReasoningEffortMultipliers'))}
                          </LiquidButton>
                        ) : null}
                      </div>
                    }
                    {
                      <label data-s-a2ce7afde="" className="reasoning-pricing__inherit">
                        {
                          <LiquidCheckboxField
                            {...ui.props({
                              'data-s-a2ce7afde': '',
                              type: 'checkbox',
                              checked: ctx.props.entry.reasoning_effort_multipliers == null,
                              onNativeChange: ($event: any) => {
                                $.emit('update', {
                                  ...ctx.props.entry,
                                  reasoning_effort_multipliers: ($event.target as HTMLInputElement).checked
                                    ? null
                                    : {},
                                })
                              },
                            })}
                          />
                        }
                        {ui.text($.t('admin.channels.form.inheritReasoningEffortMultipliers'))}
                      </label>
                    }
                    {ctx.props.entry.reasoning_effort_multipliers != null ? (
                      <div data-s-a2ce7afde="" className="reasoning-pricing__grid">
                        {ui.list($.REASONING_EFFORT_LEVELS, (effort) => (
                          <label
                            key={effort}
                            data-s-a2ce7afde=""
                            className="text-xs text-gray-500 dark:text-gray-400"
                          >
                            {ui.text(effort)}{' '}
                            {
                              <LiquidInput
                                {...ui.dom({
                                  'data-s-a2ce7afde': '',
                                  value: ctx.props.entry.reasoning_effort_multipliers?.[effort],
                                  'aria-label': $.t('admin.channels.form.reasoningEffortMultiplierLabel', {
                                    effort,
                                  }),
                                  'aria-invalid': !$.isValidPositiveMultiplier(
                                    ctx.props.entry.reasoning_effort_multipliers?.[effort],
                                  ),
                                  'data-reasoning-effort': effort,
                                  onInput: ($event: any) => {
                                    $.updateReasoningEffortMultiplier(
                                      effort,
                                      ($event.target as HTMLInputElement).value,
                                    )
                                  },
                                  type: 'number',
                                  step: 'any',
                                  min: '0',
                                  className: 'input',
                                  placeholder: $.t('admin.channels.form.reasoningEffortMultiplierDefault'),
                                })}
                              />
                            }
                          </label>
                        ))}
                      </div>
                    ) : null}
                    {$.reasoningEffortMultiplierError ? (
                      <p data-s-a2ce7afde="" role="alert" className="mt-1 text-xs text-red-500">
                        {ui.text($.reasoningEffortMultiplierError)}
                      </p>
                    ) : null}
                  </div>
                }
              </div>
            }
          </div>
        }
      </div>
    )
  },
)
