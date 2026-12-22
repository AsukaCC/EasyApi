import { LiquidInput } from '@/components/liquid'
import { useI18n } from '@/i18n'
import { formatDateValue } from '@/utils/datetime'
import QuotaNotifyToggle from './QuotaNotifyToggle'
import Select from '@/components/common/Select'
import type { QuotaThresholdType, QuotaResetMode } from '@/constants/account'

import * as ui from '@/ui/view'

export default ui.view(
  'QuotaDimensionRow',
  [
    'dim',
    'label',
    'limit',
    'quotaNotifyGlobalEnabled',
    'notifyEnabled',
    'notifyThreshold',
    'notifyThresholdType',
    'resetMode',
    'resetHour',
    'resetDay',
    'resetTimezone',
    'hintRolling',
    'hintFixed',
    'hourOptions',
    'dayOptions',
    'timezoneOptions',
  ],
  [
    'onUpdateLimit',
    'onUpdateNotifyEnabled',
    'onUpdateNotifyThreshold',
    'onUpdateNotifyThresholdType',
    'onUpdateResetMode',
    'onUpdateResetHour',
    'onUpdateResetDay',
    'onUpdateResetTimezone',
  ],
  ['quotaNotifyGlobalEnabled'],
  (ctx) => {
    const { t } = useI18n()

    const props = ctx.inputs<{
      dim: 'daily' | 'weekly' | 'total'
      label: string
      limit: number | null
      quotaNotifyGlobalEnabled: boolean
      notifyEnabled: boolean | null
      notifyThreshold: number | null
      notifyThresholdType: QuotaThresholdType | null
      // Reset mode (only for daily/weekly, null for total)
      resetMode: QuotaResetMode | null
      resetHour: number | null
      resetDay: number | null // weekly only
      resetTimezone: string | null
      hintRolling: string
      hintFixed: string
      // Shared options passed from parent
      hourOptions: number[]
      dayOptions: { value: number; key: string }[]
      timezoneOptions?: string[]
    }>()

    const emit = ctx.events<{
      'update:limit': [value: number | null]
      'update:notifyEnabled': [value: boolean | null]
      'update:notifyThreshold': [value: number | null]
      'update:notifyThresholdType': [value: QuotaThresholdType | null]
      'update:resetMode': [value: QuotaResetMode | null]
      'update:resetHour': [value: number | null]
      'update:resetDay': [value: number | null]
      'update:resetTimezone': [value: string | null]
    }>()

    const hasResetMode = props.dim !== 'total'

    const onLimitInput = (e: Event) => {
      const raw = (e.target as HTMLInputElement).valueAsNumber
      emit('update:limit', Number.isNaN(raw) ? null : raw)
    }

    const onModeChange = (value: string | number | boolean | null) => {
      const val = value as QuotaResetMode
      emit('update:resetMode', val)
      if (val === 'fixed') {
        if (props.resetHour == null) emit('update:resetHour', 0)
        if (props.dim === 'weekly' && props.resetDay == null) emit('update:resetDay', 1)
        if (!props.resetTimezone) emit('update:resetTimezone', 'UTC')
      }
    }

    function getTimezoneOffsetLabel(tz: string): string {
      try {
        return formatDateValue(new Date(), '[UTC]Z', undefined, tz)
      } catch {
        return ''
      }
    }

    const $ = ui.bindings({ t, onLimitInput, emit, onModeChange, getTimezoneOffsetLabel, hasResetMode })
    return () => (
      <div>
        {ctx.props.quotaNotifyGlobalEnabled ? (
          <div className="components-account-quota-dimension-row__panel">
            {<span className="components-account-quota-dimension-row__text">{ui.text(ctx.props.label)}</span>}
            {ctx.props.limit && ctx.props.limit > 0 ? (
              <span className="components-account-quota-dimension-row__text">
                {ui.text($.t('admin.accounts.quotaNotify.alert'))}
              </span>
            ) : null}
          </div>
        ) : (
          <label className="components-account-quota-dimension-row__label">{ui.text(ctx.props.label)}</label>
        )}
        {
          <div className="components-account-quota-dimension-row__panel-2">
            {
              <div
                {...ui.dom({
                  className: [
                    'components-account-quota-dimension-row__panel-4',
                    ctx.props.quotaNotifyGlobalEnabled
                      ? 'components-account-quota-dimension-row__quota-notify-toggle'
                      : 'components-account-quota-dimension-row__panel-5',
                  ],
                })}
              >
                {<span className="components-account-quota-dimension-row__text-2">{'$'}</span>}
                {
                  <LiquidInput
                    {...ui.dom({
                      value: ctx.props.limit,
                      onInput: $.onLimitInput,
                      type: 'number',
                      min: '0',
                      step: '0.01',
                      className: 'components-account-quota-dimension-row__field input',
                      placeholder: $.t('admin.accounts.quotaLimitPlaceholder'),
                    })}
                  />
                }
              </div>
            }
            {ctx.props.quotaNotifyGlobalEnabled && ctx.props.limit && ctx.props.limit > 0 ? (
              <QuotaNotifyToggle
                {...ui.props({
                  className: 'components-account-quota-dimension-row__quota-notify-toggle',
                  enabled: ctx.props.notifyEnabled,
                  threshold: ctx.props.notifyThreshold,
                  thresholdType: ctx.props.notifyThresholdType,
                  onUpdateEnabled: ($event: any) => {
                    $.emit('update:notifyEnabled', $event)
                  },
                  onUpdateThreshold: ($event: any) => {
                    $.emit('update:notifyThreshold', $event)
                  },
                  onUpdateThresholdType: ($event: any) => {
                    $.emit('update:notifyThresholdType', $event)
                  },
                })}
              />
            ) : null}
          </div>
        }
        {$.hasResetMode ? (
          <div className="components-account-quota-dimension-row__panel-3">
            {
              <label className="components-account-quota-dimension-row__label-2">
                {ui.text($.t('admin.accounts.quotaResetMode'))}
              </label>
            }
            {
              <Select
                {...ui.props({
                  modelValue: ctx.props.resetMode || 'rolling',
                  onChange: $.onModeChange,
                  className: 'components-account-quota-dimension-row__field-2',
                  options: [
                    {
                      value: 'rolling',
                      label: $.t('admin.accounts.quotaResetModeRolling'),
                    },
                    {
                      value: 'fixed',
                      label: $.t('admin.accounts.quotaResetModeFixed'),
                    },
                  ],
                })}
              />
            }
            {ctx.props.resetMode === 'fixed' ? (
              <>
                {ctx.props.dim === 'weekly' ? (
                  <>
                    {
                      <label className="components-account-quota-dimension-row__label-2">
                        {ui.text($.t('admin.accounts.quotaWeeklyResetDay'))}
                      </label>
                    }
                    {
                      <Select
                        {...ui.props({
                          modelValue: ctx.props.resetDay ?? 1,
                          onChange: ($event: any) => {
                            $.emit('update:resetDay', Number($event))
                          },
                          className: 'components-account-quota-dimension-row__field-3',
                          options: ctx.props.dayOptions.map((d: any) => ({
                            value: d.value,
                            label: $.t('admin.accounts.dayOfWeek.' + d.key),
                          })),
                        })}
                      />
                    }
                  </>
                ) : null}
                {
                  <label className="components-account-quota-dimension-row__label-2">
                    {ui.text($.t('admin.accounts.quotaResetHour'))}
                  </label>
                }
                {
                  <Select
                    {...ui.props({
                      modelValue: ctx.props.resetHour ?? 0,
                      onChange: ($event: any) => {
                        $.emit('update:resetHour', Number($event))
                      },
                      className: 'components-account-quota-dimension-row__field-4',
                      options: ctx.props.hourOptions.map((h: any) => ({
                        value: h,
                        label: `${String(h).padStart(2, '0')}:00`,
                      })),
                    })}
                  />
                }
                {ctx.props.timezoneOptions && ctx.props.timezoneOptions.length > 0 ? (
                  <Select
                    {...ui.props({
                      modelValue: ctx.props.resetTimezone || 'UTC',
                      onChange: ($event: any) => {
                        $.emit('update:resetTimezone', String($event))
                      },
                      className: 'components-account-quota-dimension-row__field-2',
                      options: ctx.props.timezoneOptions.map((tz: any) => ({
                        value: tz,
                        label: `${tz} (${$.getTimezoneOffsetLabel(tz)})`,
                      })),
                      searchable: true,
                    })}
                  />
                ) : null}
              </>
            ) : null}
            {
              <span className="components-account-quota-dimension-row__text-3">
                {ctx.props.resetMode === 'fixed'
                  ? ui.text(ctx.props.hintFixed)
                  : ui.text(ctx.props.hintRolling)}
              </span>
            }
          </div>
        ) : null}
        {!$.hasResetMode ? (
          <p className="components-account-quota-dimension-row__description input-hint">
            {ui.text(ctx.props.hintRolling)}
          </p>
        ) : null}
      </div>
    )
  },
)
