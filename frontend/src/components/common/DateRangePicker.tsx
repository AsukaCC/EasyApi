import { LiquidButton } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import { dayjs, formatDateValue, parsePickerValue } from '@/utils/datetime'
import { ref, computed, watch, onMounted, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { useFloatingPanel } from '@/composables/useFloatingPanel'
import './DateRangePicker.css'

import * as ui from '@/ui/view'

export default ui.view(
  'DateRangePicker',
  ['startDate', 'endDate'],
  ['onUpdateStartDate', 'onUpdateEndDate', 'onChange'],
  [],
  (ctx) => {
    interface DatePreset {
      labelKey: string
      value: string
      getRange: () => { start: string; end: string }
    }

    interface Props {
      startDate: string
      endDate: string
    }

    interface Emits {
      (e: 'update:startDate', value: string): void
      (e: 'update:endDate', value: string): void
      (e: 'change', range: { startDate: string; endDate: string; preset: string | null }): void
    }

    const props = ctx.inputs<Props>()
    const emit = ctx.events<Emits>()

    const { t, locale } = useI18n()

    const isOpen = ref(false)
    const containerRef = ref<HTMLElement | null>(null)
    const triggerRef = ref<HTMLButtonElement | null>(null)
    const { panelRef, style: panelStyle } = useFloatingPanel(triggerRef, isOpen, {
      maxWidth: 360,
      align: 'start',
      minComfortableHeight: 280,
    })
    const localStartDate = ref(props.startDate)
    const localEndDate = ref(props.endDate)
    const activePreset = ref<string | null>('last24Hours')
    const rangeValid = computed(
      () =>
        !!parsePickerValue(localStartDate.value, 'date') &&
        !!parsePickerValue(localEndDate.value, 'date') &&
        localStartDate.value <= localEndDate.value &&
        localEndDate.value <= tomorrow(),
    )

    const today = () => {
      // Use local timezone to avoid UTC timezone issues
      return dayjs().format('YYYY-MM-DD')
    }

    // Tomorrow's date - used for max date to handle timezone differences
    // When user is in a timezone behind the server, "today" on server might be "tomorrow" locally
    const tomorrow = () => {
      const d = new Date()
      d.setDate(d.getDate() + 1)
      return formatDateToString(d)
    }

    // Helper function to format date to YYYY-MM-DD using local timezone
    const formatDateToString = (date: Date): string => {
      return formatDateValue(date, 'YYYY-MM-DD')
    }

    const presets: DatePreset[] = [
      {
        labelKey: 'dates.today',
        value: 'today',
        getRange: () => {
          const t = today()
          return { start: t, end: t }
        },
      },
      {
        labelKey: 'dates.yesterday',
        value: 'yesterday',
        getRange: () => {
          const d = new Date()
          d.setDate(d.getDate() - 1)
          const yesterday = formatDateToString(d)
          return { start: yesterday, end: yesterday }
        },
      },
      {
        labelKey: 'dates.last24Hours',
        value: 'last24Hours',
        getRange: () => {
          const end = new Date()
          const start = new Date(end.getTime() - 24 * 60 * 60 * 1000)
          return {
            start: formatDateToString(start),
            end: formatDateToString(end),
          }
        },
      },
      {
        labelKey: 'dates.last7Days',
        value: '7days',
        getRange: () => {
          const end = today()
          const d = new Date()
          d.setDate(d.getDate() - 6)
          const start = formatDateToString(d)
          return { start, end }
        },
      },
      {
        labelKey: 'dates.last14Days',
        value: '14days',
        getRange: () => {
          const end = today()
          const d = new Date()
          d.setDate(d.getDate() - 13)
          const start = formatDateToString(d)
          return { start, end }
        },
      },
      {
        labelKey: 'dates.last30Days',
        value: '30days',
        getRange: () => {
          const end = today()
          const d = new Date()
          d.setDate(d.getDate() - 29)
          const start = formatDateToString(d)
          return { start, end }
        },
      },
      {
        labelKey: 'dates.thisMonth',
        value: 'thisMonth',
        getRange: () => {
          const now = new Date()
          const start = formatDateToString(new Date(now.getFullYear(), now.getMonth(), 1))
          return { start, end: today() }
        },
      },
      {
        labelKey: 'dates.lastMonth',
        value: 'lastMonth',
        getRange: () => {
          const now = new Date()
          const start = formatDateToString(new Date(now.getFullYear(), now.getMonth() - 1, 1))
          const end = formatDateToString(new Date(now.getFullYear(), now.getMonth(), 0))
          return { start, end }
        },
      },
    ]

    const displayValue = computed(() => {
      if (activePreset.value) {
        const preset = presets.find((p) => p.value === activePreset.value)
        if (preset) return t(preset.labelKey)
      }

      if (localStartDate.value && localEndDate.value) {
        if (localStartDate.value === localEndDate.value) {
          return formatDate(localStartDate.value)
        }
        return `${formatDate(localStartDate.value)} - ${formatDate(localEndDate.value)}`
      }

      return t('dates.selectDateRange')
    })

    const formatDate = (dateStr: string): string => {
      return formatDateValue(dateStr, 'YYYY-MM-DD', locale.value)
    }

    const isPresetActive = (preset: DatePreset): boolean => {
      return activePreset.value === preset.value
    }

    const selectPreset = (preset: DatePreset) => {
      const range = preset.getRange()
      localStartDate.value = range.start
      localEndDate.value = range.end
      activePreset.value = preset.value
    }

    const onDateChange = () => {
      // Check if current dates match any preset
      activePreset.value = null
      for (const preset of presets) {
        const range = preset.getRange()
        if (range.start === localStartDate.value && range.end === localEndDate.value) {
          activePreset.value = preset.value
          break
        }
      }
    }

    const toggle = () => {
      isOpen.value = !isOpen.value
    }

    const apply = () => {
      if (!rangeValid.value) return
      emit('update:startDate', localStartDate.value)
      emit('update:endDate', localEndDate.value)
      emit('change', {
        startDate: localStartDate.value,
        endDate: localEndDate.value,
        preset: activePreset.value,
      })
      isOpen.value = false
    }

    const handleClickOutside = (event: MouseEvent) => {
      const target = event.target as Node
      if (target instanceof Element && target.closest('[data-date-picker-panel]')) return
      if (containerRef.value?.contains(target) || panelRef.value?.contains(target)) return
      isOpen.value = false
    }

    const handleEscape = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && isOpen.value) {
        isOpen.value = false
      }
    }

    // Restore the applied range after dismissal, including parent updates from Apply.
    watch(
      isOpen,
      (open) => {
        if (open) return
        localStartDate.value = props.startDate
        localEndDate.value = props.endDate
        onDateChange()
      },
      { flush: 'post' },
    )

    // Sync local state with props
    watch(
      () => props.startDate,
      (val) => {
        localStartDate.value = val
        onDateChange()
      },
    )

    watch(
      () => props.endDate,
      (val) => {
        localEndDate.value = val
        onDateChange()
      },
    )

    onMounted(() => {
      document.addEventListener('click', handleClickOutside)
      document.addEventListener('keydown', handleEscape)
      // Initialize active preset detection
      onDateChange()
    })

    onUnmounted(() => {
      document.removeEventListener('click', handleClickOutside)
      document.removeEventListener('keydown', handleEscape)
    })

    const $ = ui.bindings({
      isOpen,
      toggle,
      displayValue,
      panelStyle,
      presets,
      selectPreset,
      isPresetActive,
      t,
      localEndDate,
      tomorrow,
      onDateChange,
      localStartDate,
      apply,
      rangeValid,
    })
    return () => (
      <div
        {...ui.dom({
          'data-s-85598e4c3': '',
          className: 'date-range-picker',
          ref: ctx.attach('containerRef', containerRef),
        })}
      >
        {
          <button
            {...ui.dom({
              'data-s-85598e4c3': '',
              ref: ctx.attach('triggerRef', triggerRef),
              type: 'button',
              'aria-expanded': $.isOpen,
              'aria-haspopup': 'dialog',
              onClick: $.toggle,
              className: ['date-range-picker__trigger', $.isOpen && 'date-range-picker__trigger--open'],
            })}
          >
            {
              <span data-s-85598e4c3="" className="date-range-picker__calendar">
                {<Icon {...ui.props({ 'data-s-85598e4c3': '', name: 'calendar', size: 'sm' })} />}
              </span>
            }
            {
              <span data-s-85598e4c3="" className="date-range-picker__value">
                {ui.text($.displayValue)}
              </span>
            }
            {
              <span data-s-85598e4c3="" className="date-range-picker__chevron">
                {
                  <Icon
                    {...ui.props({
                      'data-s-85598e4c3': '',
                      name: 'chevronDown',
                      size: 'sm',
                      className: [
                        'date-range-picker__chevron-icon',
                        $.isOpen && 'date-range-picker__chevron-icon--open',
                      ],
                    })}
                  />
                }
              </span>
            }
          </button>
        }
        {
          <ui.Portal {...ui.props({ 'data-s-85598e4c3': '', to: 'body' })}>
            {
              <ui.Transition {...ui.props({ 'data-s-85598e4c3': '', name: 'date-picker-dropdown' })}>
                {$.isOpen ? (
                  <div
                    {...ui.dom({
                      'data-s-85598e4c3': '',
                      ref: ctx.attach('panelRef', panelRef),
                      className: 'date-range-dropdown dropdown dropdown--portal',
                      style: $.panelStyle,
                      onClick: ui.event(['stop'], () => {}),
                    })}
                  >
                    {
                      <div data-s-85598e4c3="" className="date-range-dropdown__presets">
                        {ui.list($.presets, (preset) => (
                          <LiquidButton
                            key={preset.value}
                            {...ui.props({
                              'data-s-85598e4c3': '',
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.selectPreset(preset)
                              },
                              className: [
                                'date-range-dropdown__preset',
                                $.isPresetActive(preset) && 'date-range-dropdown__preset--active',
                              ],
                            })}
                          >
                            {ui.text($.t(preset.labelKey))}
                          </LiquidButton>
                        ))}
                      </div>
                    }
                    {<div data-s-85598e4c3="" className="date-range-dropdown__divider" />}
                    {
                      <div data-s-85598e4c3="" className="date-range-dropdown__custom">
                        {
                          <div data-s-85598e4c3="" className="date-range-dropdown__field">
                            {
                              <label data-s-85598e4c3="" className="date-range-dropdown__label">
                                {ui.text($.t('dates.startDate'))}
                              </label>
                            }
                            {
                              <DateTimePicker
                                {...ui.props({
                                  'data-s-85598e4c3': '',
                                  type: 'date',
                                  max: $.localEndDate || $.tomorrow(),
                                  className: 'date-range-dropdown__input',
                                  'aria-label': $.t('dates.startDate'),
                                  onChange: $.onDateChange,
                                  modelValue: $.localStartDate,
                                  onUpdateModelValue: ($next: any) => {
                                    $.localStartDate = $next
                                  },
                                })}
                              />
                            }
                          </div>
                        }
                        {
                          <div data-s-85598e4c3="" className="date-range-dropdown__separator">
                            {
                              <Icon
                                {...ui.props({
                                  'data-s-85598e4c3': '',
                                  name: 'arrowRight',
                                  size: 'sm',
                                  className: 'date-range-dropdown__arrow',
                                })}
                              />
                            }
                          </div>
                        }
                        {
                          <div data-s-85598e4c3="" className="date-range-dropdown__field">
                            {
                              <label data-s-85598e4c3="" className="date-range-dropdown__label">
                                {ui.text($.t('dates.endDate'))}
                              </label>
                            }
                            {
                              <DateTimePicker
                                {...ui.props({
                                  'data-s-85598e4c3': '',
                                  type: 'date',
                                  min: $.localStartDate,
                                  max: $.tomorrow(),
                                  className: 'date-range-dropdown__input',
                                  'aria-label': $.t('dates.endDate'),
                                  onChange: $.onDateChange,
                                  modelValue: $.localEndDate,
                                  onUpdateModelValue: ($next: any) => {
                                    $.localEndDate = $next
                                  },
                                })}
                              />
                            }
                          </div>
                        }
                      </div>
                    }
                    {
                      <div data-s-85598e4c3="" className="date-range-dropdown__actions">
                        {
                          <LiquidButton
                            {...ui.props({
                              'data-s-85598e4c3': '',
                              variant: 'ghost',
                              type: 'button',
                              onClick: $.apply,
                              disabled: !$.rangeValid,
                              className: 'date-range-dropdown__apply',
                            })}
                          >
                            {ui.text($.t('dates.apply'))}
                          </LiquidButton>
                        }
                      </div>
                    }
                  </div>
                ) : null}
              </ui.Transition>
            }
          </ui.Portal>
        }
      </div>
    )
  },
)
