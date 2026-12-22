import { LiquidButton, LiquidInput } from '@/components/liquid'
import { getCurrentInstance } from '@/ui/state'
import { useI18n } from '@/i18n'
import Select from '@/components/common/Select'
import DateTimePicker from '@/components/common/DateTimePicker'
import Icon from '@/components/icons/Icon'
import {
  COMMON_TIMEZONES,
  formatTimezoneOffset,
  isValidTimePricingMultiplier,
  type TimePricingFormEntry,
  type TimePricingPeriodFormEntry,
} from './types'

import * as ui from '@/ui/view'

export default ui.view('TimePricingSection', ['modelValue'], ['onUpdateModelValue'], [], (ctx) => {
  const { t } = useI18n()

  const props = ctx.inputs<{ modelValue: TimePricingFormEntry }>()
  const emit = ctx.events<{ 'update:modelValue': [value: TimePricingFormEntry] }>()
  const inputIdPrefix = `time-pricing-${getCurrentInstance()?.uid}`

  const timezoneOptions = COMMON_TIMEZONES.map((value) => {
    const offset = formatTimezoneOffset(value)
    return { value, label: offset ? `${value} (${offset})` : value }
  })

  function updateTimezone(value: string | number | boolean | null) {
    emit('update:modelValue', { ...props.modelValue, timezone: String(value ?? '') })
  }

  function addPeriod() {
    emit('update:modelValue', {
      ...props.modelValue,
      periods: [...props.modelValue.periods, { start_time: '', end_time: '', multiplier: '1.00' }],
    })
  }

  function updatePeriod(index: number, field: keyof TimePricingPeriodFormEntry, value: string) {
    const periods = props.modelValue.periods.map((period, current) =>
      current === index ? { ...period, [field]: value } : period,
    )
    emit('update:modelValue', { ...props.modelValue, periods })
  }

  function formatMultiplier(index: number, value: string) {
    if (!isValidTimePricingMultiplier(value)) return
    updatePeriod(index, 'multiplier', Number(value).toFixed(2))
  }

  function removePeriod(index: number) {
    emit('update:modelValue', {
      ...props.modelValue,
      periods: props.modelValue.periods.filter((_period, current) => current !== index),
    })
  }

  const $ = ui.bindings({
    t,
    timezoneOptions,
    updateTimezone,
    addPeriod,
    inputIdPrefix,
    updatePeriod,
    formatMultiplier,
    removePeriod,
  })
  return () => (
    <section className="components-admin-channel-time-pricing-section__section">
      {
        <div className="components-admin-channel-time-pricing-section__panel">
          {
            <div className="components-admin-channel-time-pricing-section__panel-2">
              {
                <label className="components-admin-channel-time-pricing-section__label">
                  {ui.text($.t('admin.channels.form.timePricing'))}
                </label>
              }
              {
                <label className="components-admin-channel-time-pricing-section__label-2">
                  {ui.text($.t('admin.channels.form.timezone'))}
                </label>
              }
              {
                <Select
                  {...ui.props({
                    modelValue: ctx.props.modelValue.timezone,
                    options: $.timezoneOptions,
                    'aria-label': $.t('admin.channels.form.timezone'),
                    searchable: true,
                    creatable: true,
                    className: 'components-admin-channel-time-pricing-section__field',
                    onUpdateModelValue: $.updateTimezone,
                  })}
                />
              }
            </div>
          }
          {
            <LiquidButton
              {...ui.props({
                variant: 'ghost',
                type: 'button',
                className: 'components-admin-channel-time-pricing-section__action',
                'data-testid': 'add-time-period',
                onClick: $.addPeriod,
              })}
            >
              {' + '}
              {ui.text($.t('admin.channels.form.addTimePeriod'))}
            </LiquidButton>
          }
        </div>
      }
      {ctx.props.modelValue.periods.length > 0 ? (
        <div className="components-admin-channel-time-pricing-section__panel-3">
          {ui.list(ctx.props.modelValue.periods, (period, index) => (
            <div key={index} className="components-admin-channel-time-pricing-section__panel-4">
              {
                <div className="components-admin-channel-time-pricing-section__panel-5">
                  {
                    <label
                      {...ui.dom({
                        htmlFor: `${$.inputIdPrefix}-start-${index}`,
                        className: 'components-admin-channel-time-pricing-section__label-3',
                      })}
                    >
                      {ui.text($.t('admin.channels.form.startTime'))}
                    </label>
                  }
                  {
                    <DateTimePicker
                      {...ui.props({
                        id: `${$.inputIdPrefix}-start-${index}`,
                        modelValue: period.start_time,
                        type: 'time',
                        step: 1,
                        className: 'components-admin-channel-time-pricing-section__field-2 input',
                        onUpdateModelValue: ($event: any) => {
                          $.updatePeriod(index, 'start_time', $event)
                        },
                      })}
                    />
                  }
                </div>
              }
              {
                <div className="components-admin-channel-time-pricing-section__panel-5">
                  {
                    <label
                      {...ui.dom({
                        htmlFor: `${$.inputIdPrefix}-end-${index}`,
                        className: 'components-admin-channel-time-pricing-section__label-3',
                      })}
                    >
                      {ui.text($.t('admin.channels.form.endTime'))}
                    </label>
                  }
                  {
                    <DateTimePicker
                      {...ui.props({
                        id: `${$.inputIdPrefix}-end-${index}`,
                        modelValue: period.end_time,
                        type: 'time',
                        step: 1,
                        className: 'components-admin-channel-time-pricing-section__field-2 input',
                        onUpdateModelValue: ($event: any) => {
                          $.updatePeriod(index, 'end_time', $event)
                        },
                      })}
                    />
                  }
                </div>
              }
              {
                <div className="components-admin-channel-time-pricing-section__panel-5">
                  {
                    <label
                      {...ui.dom({
                        htmlFor: `${$.inputIdPrefix}-multiplier-${index}`,
                        className: 'components-admin-channel-time-pricing-section__label-3',
                      })}
                    >
                      {ui.text($.t('admin.channels.form.multiplier'))}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom({
                        id: `${$.inputIdPrefix}-multiplier-${index}`,
                        value: period.multiplier,
                        type: 'number',
                        min: '0.01',
                        step: '0.01',
                        className: 'components-admin-channel-time-pricing-section__field-2 input',
                        onInput: ($event: any) => {
                          $.updatePeriod(index, 'multiplier', ($event.target as HTMLInputElement).value)
                        },
                        onBlur: ($event: any) => {
                          $.formatMultiplier(index, ($event.target as HTMLInputElement).value)
                        },
                      })}
                    />
                  }
                </div>
              }
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'ghost',
                    type: 'button',
                    className: 'components-admin-channel-time-pricing-section__action-2',
                    title: $.t('admin.channels.form.removeTimePeriod'),
                    'aria-label': $.t('admin.channels.form.removeTimePeriod'),
                    'data-testid': `remove-time-period-${index}`,
                    onClick: () => {
                      $.removePeriod(index)
                    },
                  })}
                >
                  {<Icon {...ui.props({ name: 'trash', size: 'sm' })} />}
                </LiquidButton>
              }
            </div>
          ))}
        </div>
      ) : null}
    </section>
  )
})
