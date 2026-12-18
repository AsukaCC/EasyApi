import { LiquidButton } from '@/components/liquid'
import { ref, watch, computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import QuotaDimensionRow from './QuotaDimensionRow'
import type { QuotaThresholdType, QuotaResetMode } from '@/constants/account'

import * as ui from '@/ui/view'

export default ui.view(
  'QuotaLimitCard',
  [
    'totalLimit',
    'dailyLimit',
    'weeklyLimit',
    'dailyResetMode',
    'dailyResetHour',
    'weeklyResetMode',
    'weeklyResetDay',
    'weeklyResetHour',
    'resetTimezone',
    'quotaNotifyGlobalEnabled',
    'quotaNotifyDailyEnabled',
    'quotaNotifyDailyThreshold',
    'quotaNotifyDailyThresholdType',
    'quotaNotifyWeeklyEnabled',
    'quotaNotifyWeeklyThreshold',
    'quotaNotifyWeeklyThresholdType',
    'quotaNotifyTotalEnabled',
    'quotaNotifyTotalThreshold',
    'quotaNotifyTotalThresholdType',
  ],
  [
    'onUpdateTotalLimit',
    'onUpdateDailyLimit',
    'onUpdateWeeklyLimit',
    'onUpdateDailyResetMode',
    'onUpdateDailyResetHour',
    'onUpdateWeeklyResetMode',
    'onUpdateWeeklyResetDay',
    'onUpdateWeeklyResetHour',
    'onUpdateResetTimezone',
    'onUpdateQuotaNotifyDailyEnabled',
    'onUpdateQuotaNotifyDailyThreshold',
    'onUpdateQuotaNotifyDailyThresholdType',
    'onUpdateQuotaNotifyWeeklyEnabled',
    'onUpdateQuotaNotifyWeeklyThreshold',
    'onUpdateQuotaNotifyWeeklyThresholdType',
    'onUpdateQuotaNotifyTotalEnabled',
    'onUpdateQuotaNotifyTotalThreshold',
    'onUpdateQuotaNotifyTotalThresholdType',
  ],
  [],
  (ctx) => {
    const { t } = useI18n()

    const props = ctx.defaults<{
      totalLimit: number | null
      dailyLimit: number | null
      weeklyLimit: number | null
      dailyResetMode: QuotaResetMode | null
      dailyResetHour: number | null
      weeklyResetMode: QuotaResetMode | null
      weeklyResetDay: number | null
      weeklyResetHour: number | null
      resetTimezone: string | null
      quotaNotifyGlobalEnabled?: boolean
      quotaNotifyDailyEnabled?: boolean | null
      quotaNotifyDailyThreshold?: number | null
      quotaNotifyDailyThresholdType?: QuotaThresholdType | null
      quotaNotifyWeeklyEnabled?: boolean | null
      quotaNotifyWeeklyThreshold?: number | null
      quotaNotifyWeeklyThresholdType?: QuotaThresholdType | null
      quotaNotifyTotalEnabled?: boolean | null
      quotaNotifyTotalThreshold?: number | null
      quotaNotifyTotalThresholdType?: QuotaThresholdType | null
    }>({
      quotaNotifyGlobalEnabled: false,
      quotaNotifyDailyEnabled: null,
      quotaNotifyDailyThreshold: null,
      quotaNotifyDailyThresholdType: null,
      quotaNotifyWeeklyEnabled: null,
      quotaNotifyWeeklyThreshold: null,
      quotaNotifyWeeklyThresholdType: null,
      quotaNotifyTotalEnabled: null,
      quotaNotifyTotalThreshold: null,
      quotaNotifyTotalThresholdType: null,
    })

    const emit = ctx.events<{
      'update:totalLimit': [value: number | null]
      'update:dailyLimit': [value: number | null]
      'update:weeklyLimit': [value: number | null]
      'update:dailyResetMode': [value: QuotaResetMode | null]
      'update:dailyResetHour': [value: number | null]
      'update:weeklyResetMode': [value: QuotaResetMode | null]
      'update:weeklyResetDay': [value: number | null]
      'update:weeklyResetHour': [value: number | null]
      'update:resetTimezone': [value: string | null]
      'update:quotaNotifyDailyEnabled': [value: boolean | null]
      'update:quotaNotifyDailyThreshold': [value: number | null]
      'update:quotaNotifyDailyThresholdType': [value: QuotaThresholdType | null]
      'update:quotaNotifyWeeklyEnabled': [value: boolean | null]
      'update:quotaNotifyWeeklyThreshold': [value: number | null]
      'update:quotaNotifyWeeklyThresholdType': [value: QuotaThresholdType | null]
      'update:quotaNotifyTotalEnabled': [value: boolean | null]
      'update:quotaNotifyTotalThreshold': [value: number | null]
      'update:quotaNotifyTotalThresholdType': [value: QuotaThresholdType | null]
    }>()

    const enabled = computed(
      () =>
        (props.totalLimit != null && props.totalLimit > 0) ||
        (props.dailyLimit != null && props.dailyLimit > 0) ||
        (props.weeklyLimit != null && props.weeklyLimit > 0),
    )

    const localEnabled = ref(enabled.value)
    const collapsed = ref(false)

    // Sync when props change externally
    watch(enabled, (val) => {
      localEnabled.value = val
    })

    // When toggle is turned off, clear all values and expand
    watch(localEnabled, (val) => {
      if (!val) {
        collapsed.value = false
        emit('update:totalLimit', null)
        emit('update:dailyLimit', null)
        emit('update:weeklyLimit', null)
        emit('update:dailyResetMode', null)
        emit('update:dailyResetHour', null)
        emit('update:weeklyResetMode', null)
        emit('update:weeklyResetDay', null)
        emit('update:weeklyResetHour', null)
        emit('update:resetTimezone', null)
      }
    })

    // Common timezone options
    const timezoneOptions = [
      'UTC',
      'Asia/Shanghai',
      'Asia/Tokyo',
      'Asia/Seoul',
      'Asia/Singapore',
      'Asia/Kolkata',
      'Asia/Dubai',
      'Europe/London',
      'Europe/Paris',
      'Europe/Berlin',
      'Europe/Moscow',
      'America/New_York',
      'America/Chicago',
      'America/Denver',
      'America/Los_Angeles',
      'America/Sao_Paulo',
      'Australia/Sydney',
      'Pacific/Auckland',
    ]

    // Hours for dropdown (0-23)
    const hourOptions = Array.from({ length: 24 }, (_, i) => i)

    // Day of week options
    const dayOptions = [
      { value: 1, key: 'monday' },
      { value: 2, key: 'tuesday' },
      { value: 3, key: 'wednesday' },
      { value: 4, key: 'thursday' },
      { value: 5, key: 'friday' },
      { value: 6, key: 'saturday' },
      { value: 0, key: 'sunday' },
    ]

    // Precomputed hint strings for the weekly fixed mode
    const weeklyFixedHint = computed(() => {
      const dayKey = dayOptions.find((d) => d.value === (props.weeklyResetDay ?? 1))?.key || 'monday'
      return t('admin.accounts.quotaWeeklyLimitHintFixed', {
        day: t('admin.accounts.dayOfWeek.' + dayKey),
        hour: String(props.weeklyResetHour ?? 0).padStart(2, '0'),
        timezone: props.resetTimezone || 'UTC',
      })
    })

    const dailyFixedHint = computed(() =>
      t('admin.accounts.quotaDailyLimitHintFixed', {
        hour: String(props.dailyResetHour ?? 0).padStart(2, '0'),
        timezone: props.resetTimezone || 'UTC',
      }),
    )

    const $ = ui.bindings({
      localEnabled,
      collapsed,
      t,
      props,
      dailyFixedHint,
      hourOptions,
      dayOptions,
      timezoneOptions,
      emit,
      weeklyFixedHint,
    })
    return () => (
      <div className="components-account-quota-limit-card__panel">
        {
          <div
            {...ui.dom({
              className: [
                'components-account-quota-limit-card__panel-2',
                {
                  'quota-limit-card__body--expanded': $.localEnabled && !$.collapsed,
                },
              ],
            })}
          >
            {
              <div
                {...ui.dom({
                  className: 'components-account-quota-limit-card__panel-3',
                  onClick: () => {
                    $.localEnabled && ($.collapsed = !$.collapsed)
                  },
                })}
              >
                {$.localEnabled ? (
                  <svg
                    {...ui.dom({
                      className: [
                        'components-account-quota-limit-card__icon',
                        {
                          'components-account-quota-limit-card__icon-2': $.collapsed,
                        },
                      ],
                      viewBox: '0 0 20 20',
                      fill: 'currentColor',
                    })}
                  >
                    {
                      <path
                        {...ui.dom({
                          fillRule: 'evenodd',
                          d: 'M5.23 7.21a.75.75 0 011.06.02L10 11.168l3.71-3.938a.75.75 0 111.08 1.04l-4.25 4.5a.75.75 0 01-1.08 0l-4.25-4.5a.75.75 0 01.02-1.06z',
                          clipRule: 'evenodd',
                        })}
                      />
                    }
                  </svg>
                ) : null}
                {
                  <div>
                    {
                      <label className="components-account-quota-limit-card__label input-label">
                        {ui.text($.t('admin.accounts.quotaLimitToggle'))}
                      </label>
                    }
                    {
                      <p className="components-account-quota-limit-card__description">
                        {ui.text($.t('admin.accounts.quotaLimitToggleHint'))}
                      </p>
                    }
                  </div>
                }
              </div>
            }
            {
              <LiquidButton
                {...ui.props({
                  variant: 'ghost',
                  type: 'button',
                  onClick: () => {
                    $.localEnabled = !$.localEnabled
                  },
                  className: [
                    'components-account-quota-limit-card__action',
                    $.localEnabled
                      ? 'components-account-quota-limit-card__action-2'
                      : 'components-account-quota-limit-card__action-3',
                  ],
                })}
              >
                {
                  <span
                    {...ui.dom({
                      className: [
                        'components-account-quota-limit-card__text',
                        $.localEnabled ? 'toggle-thumb--on' : 'components-account-quota-limit-card__text-2',
                      ],
                    })}
                  />
                }
              </LiquidButton>
            }
          </div>
        }
        {$.localEnabled && !$.collapsed ? (
          <div className="components-account-quota-limit-card__panel-4">
            {
              <QuotaDimensionRow
                {...ui.props({
                  dim: 'daily',
                  label: $.t('admin.accounts.quotaDailyLimit'),
                  limit: ctx.props.dailyLimit,
                  quotaNotifyGlobalEnabled: ctx.props.quotaNotifyGlobalEnabled,
                  notifyEnabled: $.props.quotaNotifyDailyEnabled,
                  notifyThreshold: $.props.quotaNotifyDailyThreshold,
                  notifyThresholdType: $.props.quotaNotifyDailyThresholdType,
                  resetMode: ctx.props.dailyResetMode,
                  resetHour: ctx.props.dailyResetHour,
                  resetDay: null,
                  resetTimezone: ctx.props.resetTimezone,
                  hintRolling: $.t('admin.accounts.quotaDailyLimitHint'),
                  hintFixed: $.dailyFixedHint,
                  hourOptions: $.hourOptions,
                  dayOptions: $.dayOptions,
                  timezoneOptions: $.timezoneOptions,
                  onUpdateLimit: ($event: any) => {
                    $.emit('update:dailyLimit', $event)
                  },
                  onUpdateNotifyEnabled: ($event: any) => {
                    $.emit('update:quotaNotifyDailyEnabled', $event)
                  },
                  onUpdateNotifyThreshold: ($event: any) => {
                    $.emit('update:quotaNotifyDailyThreshold', $event)
                  },
                  onUpdateNotifyThresholdType: ($event: any) => {
                    $.emit('update:quotaNotifyDailyThresholdType', $event)
                  },
                  onUpdateResetMode: ($event: any) => {
                    $.emit('update:dailyResetMode', $event)
                  },
                  onUpdateResetHour: ($event: any) => {
                    $.emit('update:dailyResetHour', $event)
                  },
                  onUpdateResetTimezone: ($event: any) => {
                    $.emit('update:resetTimezone', $event)
                  },
                })}
              />
            }
            {
              <QuotaDimensionRow
                {...ui.props({
                  dim: 'weekly',
                  label: $.t('admin.accounts.quotaWeeklyLimit'),
                  limit: ctx.props.weeklyLimit,
                  quotaNotifyGlobalEnabled: ctx.props.quotaNotifyGlobalEnabled,
                  notifyEnabled: $.props.quotaNotifyWeeklyEnabled,
                  notifyThreshold: $.props.quotaNotifyWeeklyThreshold,
                  notifyThresholdType: $.props.quotaNotifyWeeklyThresholdType,
                  resetMode: ctx.props.weeklyResetMode,
                  resetHour: ctx.props.weeklyResetHour,
                  resetDay: ctx.props.weeklyResetDay,
                  resetTimezone: ctx.props.resetTimezone,
                  hintRolling: $.t('admin.accounts.quotaWeeklyLimitHint'),
                  hintFixed: $.weeklyFixedHint,
                  hourOptions: $.hourOptions,
                  dayOptions: $.dayOptions,
                  timezoneOptions: $.timezoneOptions,
                  onUpdateLimit: ($event: any) => {
                    $.emit('update:weeklyLimit', $event)
                  },
                  onUpdateNotifyEnabled: ($event: any) => {
                    $.emit('update:quotaNotifyWeeklyEnabled', $event)
                  },
                  onUpdateNotifyThreshold: ($event: any) => {
                    $.emit('update:quotaNotifyWeeklyThreshold', $event)
                  },
                  onUpdateNotifyThresholdType: ($event: any) => {
                    $.emit('update:quotaNotifyWeeklyThresholdType', $event)
                  },
                  onUpdateResetMode: ($event: any) => {
                    $.emit('update:weeklyResetMode', $event)
                  },
                  onUpdateResetHour: ($event: any) => {
                    $.emit('update:weeklyResetHour', $event)
                  },
                  onUpdateResetDay: ($event: any) => {
                    $.emit('update:weeklyResetDay', $event)
                  },
                  onUpdateResetTimezone: ($event: any) => {
                    $.emit('update:resetTimezone', $event)
                  },
                })}
              />
            }
            {
              <QuotaDimensionRow
                {...ui.props({
                  dim: 'total',
                  label: $.t('admin.accounts.quotaTotalLimit'),
                  limit: ctx.props.totalLimit,
                  quotaNotifyGlobalEnabled: ctx.props.quotaNotifyGlobalEnabled,
                  notifyEnabled: $.props.quotaNotifyTotalEnabled,
                  notifyThreshold: $.props.quotaNotifyTotalThreshold,
                  notifyThresholdType: $.props.quotaNotifyTotalThresholdType,
                  resetMode: null,
                  resetHour: null,
                  resetDay: null,
                  resetTimezone: null,
                  hintRolling: $.t('admin.accounts.quotaTotalLimitHint'),
                  hintFixed: '',
                  hourOptions: $.hourOptions,
                  dayOptions: $.dayOptions,
                  onUpdateLimit: ($event: any) => {
                    $.emit('update:totalLimit', $event)
                  },
                  onUpdateNotifyEnabled: ($event: any) => {
                    $.emit('update:quotaNotifyTotalEnabled', $event)
                  },
                  onUpdateNotifyThreshold: ($event: any) => {
                    $.emit('update:quotaNotifyTotalThreshold', $event)
                  },
                  onUpdateNotifyThresholdType: ($event: any) => {
                    $.emit('update:quotaNotifyTotalThresholdType', $event)
                  },
                })}
              />
            }
          </div>
        ) : null}
      </div>
    )
  },
)
