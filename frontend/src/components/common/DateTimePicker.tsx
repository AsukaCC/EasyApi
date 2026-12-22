import { LiquidButton, LiquidInput, LiquidNativeSelect, LiquidNativeSelectOption } from '@/components/liquid'
import {
  computed,
  getCurrentInstance,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  useAttrs,
  watch,
  type StyleValue,
} from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { useFloatingPanel } from '@/composables/useFloatingPanel'
import {
  dayjs,
  dateLocale,
  parsePickerValue,
  pickerFormat,
  type Dayjs,
  type PickerType,
} from '@/utils/datetime'
import './DateTimePicker.css'

import * as ui from '@/ui/view'

export default ui.view(
  'DateTimePicker',
  [
    'modelValue',
    'type',
    'min',
    'max',
    'step',
    'disabled',
    'readonly',
    'required',
    'clearable',
    'placeholder',
  ],
  ['onUpdateModelValue', 'onChange'],
  ['disabled', 'readonly', 'required'],
  (ctx) => {
    ctx.inherit = false
    const props = ctx.defaults<{
      modelValue?: string | number | null
      type?: PickerType
      min?: string
      max?: string
      step?: string | number
      disabled?: boolean
      readonly?: boolean
      required?: boolean
      clearable?: boolean
      placeholder?: string
    }>({ modelValue: '', type: 'datetime-local', step: 60, clearable: true })
    const emit = ctx.events<{ 'update:modelValue': [value: string]; change: [value: string] }>()
    const { t, locale } = useI18n()
    const attrs = useAttrs()
    const inputAttrs = computed(() =>
      Object.fromEntries(Object.entries(attrs).filter(([key]) => key !== 'class' && key !== 'style')),
    )
    const rootRef = ref<HTMLElement | null>(null)
    const inputRef = ref<HTMLInputElement | null>(null)
    const triggerRef = ref<HTMLButtonElement | null>(null)
    const open = ref(false)
    const panelId = `date-time-panel-${getCurrentInstance()?.uid}`
    const { panelRef, style: panelStyle } = useFloatingPanel(rootRef, open, {
      maxWidth: 320,
      align: 'start',
      minComfortableHeight: 380,
      zIndex: 1100,
    })
    const seconds = computed(() => Number(props.step) < 60 || props.step === 'any')
    const valueFormat = computed(() => pickerFormat(props.type, seconds.value))
    const displayFormat = computed(() => valueFormat.value.replace('T', ' '))
    const text = ref('')
    const invalid = ref(false)
    let pendingInputValue: string | undefined
    const selected = ref(dayjs().startOf('day'))
    const cursor = ref(dayjs().startOf('month'))
    const hour = ref<string | number>(0)
    const minute = ref<string | number>(0)
    const second = ref<string | number>(0)
    const months = computed(() =>
      Array.from({ length: 12 }, (_, month) =>
        dayjs().month(month).locale(dateLocale(locale.value)).format('MMM'),
      ),
    )
    const weekdays = computed(() =>
      Array.from({ length: 7 }, (_, index) =>
        dayjs()
          .day(index + 1)
          .locale(dateLocale(locale.value))
          .format('dd'),
      ),
    )
    const days = computed(() => {
      const first = cursor.value.startOf('month')
      const start = first.subtract((first.day() + 6) % 7, 'day')
      return Array.from({ length: 42 }, (_, index) => start.add(index, 'day'))
    })
    const focusDay = computed(() =>
      selected.value.isSame(cursor.value, 'month') && dayAllowed(selected.value)
        ? selected.value
        : days.value.find((day) => day.month() === cursor.value.month() && dayAllowed(day)),
    )
    const draft = computed(() =>
      selected.value
        .hour(Number(hour.value))
        .minute(Number(minute.value))
        .second(seconds.value ? Number(second.value) : 0)
        .millisecond(0),
    )
    const draftValid = computed(() => {
      const parts =
        props.type === 'date'
          ? []
          : [[hour.value, 23], [minute.value, 59], ...(seconds.value ? [[second.value, 59]] : [])]
      return (
        parts.every(
          ([value, max]) =>
            value !== '' &&
            Number.isInteger(Number(value)) &&
            Number(value) >= 0 &&
            Number(value) <= Number(max),
        ) && valueAllowed(draft.value.format(valueFormat.value))
      )
    })

    function valueAllowed(value: string): boolean {
      const date = parsePickerValue(value, props.type)
      if (!date) return false
      const min = props.min && parsePickerValue(props.min, props.type)
      const max = props.max && parsePickerValue(props.max, props.type)
      if ((min && date.isBefore(min)) || (max && date.isAfter(max))) return false
      if (props.type !== 'date' && props.step !== 'any') {
        const step = Number(props.step)
        const base = min || date.startOf('day')
        if (step > 0 && date.diff(base, 'second') % step !== 0) return false
      }
      return true
    }
    function dayAllowed(day: Dayjs): boolean {
      if (day.year() < 1 || day.year() > 9999) return false
      const min = props.min && parsePickerValue(props.min, props.type)
      const max = props.max && parsePickerValue(props.max, props.type)
      return !(min && day.isBefore(min, 'day')) && !(max && day.isAfter(max, 'day'))
    }
    function syncDraft(date: Dayjs) {
      selected.value = date.startOf('day')
      cursor.value = date.startOf('month')
      hour.value = date.format('HH')
      minute.value = date.format('mm')
      second.value = date.format('ss')
    }
    watch(
      () => props.modelValue,
      (value) => {
        if (pendingInputValue !== undefined && value === pendingInputValue) {
          pendingInputValue = undefined
          return
        }
        pendingInputValue = undefined
        text.value = String(value ?? '').replace('T', ' ')
        validateText()
      },
      { immediate: true },
    )
    watch([() => props.min, () => props.max, () => props.step], validateText)
    watch([() => props.disabled, () => props.readonly], ([disabled, readonly]) => {
      if (disabled || readonly) open.value = false
    })
    function normalizedText(): string {
      const value = text.value.trim().replace(/：/g, ':')
      if (props.type === 'time' && /^24:00(?::00)?$/.test(value)) return value.replace('24:', '00:')
      return props.type === 'datetime-local' ? value.replace(' ', 'T') : value
    }
    function validateText() {
      invalid.value = !!text.value && !valueAllowed(normalizedText())
      inputRef.value?.setCustomValidity(invalid.value ? t('dates.invalidDate') : '')
    }
    function onTextInput(event: Event) {
      text.value = (event.target as HTMLInputElement).value
      validateText()
      pendingInputValue = invalid.value ? '' : normalizedText()
      emit('update:modelValue', pendingInputValue)
    }
    function onTextChange() {
      validateText()
      if (!invalid.value) emit('change', normalizedText())
    }
    async function openPanel() {
      if (props.disabled || props.readonly) return
      syncDraft(parsePickerValue(normalizedText(), props.type) || dayjs().second(0))
      open.value = true
      await nextTick()
      const focus =
        panelRef.value?.querySelector<HTMLElement>('[role="gridcell"][tabindex="0"]:not(:disabled)') ||
        panelRef.value?.querySelector<HTMLElement>('input:not(:disabled)')
      focus?.focus()
    }
    function closePanel() {
      open.value = false
      triggerRef.value?.focus()
    }
    function commit(value: string) {
      text.value = value.replace('T', ' ')
      validateText()
      emit('update:modelValue', value)
      emit('change', value)
    }
    function clear() {
      commit('')
      open.value = false
      inputRef.value?.focus()
    }
    function apply() {
      if (draftValid.value) {
        commit(draft.value.format(valueFormat.value))
        closePanel()
      }
    }
    function selectDay(day: Dayjs) {
      selected.value = day
      cursor.value = day.startOf('month')
      if (props.type === 'date') apply()
    }
    function selectNow() {
      syncDraft(dayjs().second(0))
      if (props.type === 'date') apply()
    }
    function moveMonth(amount: number) {
      cursor.value = cursor.value.add(amount, 'month')
    }
    function setYear(value: string) {
      const year = Number(value)
      if (Number.isInteger(year) && year >= 1 && year <= 9999) cursor.value = cursor.value.year(year)
    }
    async function onDayKey(event: KeyboardEvent, day: Dayjs) {
      const offset: Record<string, number> = {
        ArrowLeft: -1,
        ArrowRight: 1,
        ArrowUp: -7,
        ArrowDown: 7,
        Home: -((day.day() + 6) % 7),
        End: 6 - ((day.day() + 6) % 7),
      }
      let next: Dayjs
      if (event.key in offset) next = day.add(offset[event.key], 'day')
      else if (event.key === 'PageUp' || event.key === 'PageDown')
        next = day.add(event.key === 'PageUp' ? -1 : 1, 'month')
      else return
      event.preventDefault()
      if (!dayAllowed(next)) return
      selected.value = next
      cursor.value = next.startOf('month')
      await nextTick()
      panelRef.value?.querySelector<HTMLElement>(`[data-date="${next.format('YYYY-MM-DD')}"]`)?.focus()
    }
    function onOutside(event: Event) {
      if (rootRef.value?.contains(event.target as Node) || panelRef.value?.contains(event.target as Node))
        return
      open.value = false
    }
    onMounted(() => {
      validateText()
      document.addEventListener('pointerdown', onOutside)
      document.addEventListener('focusin', onOutside)
    })
    onBeforeUnmount(() => {
      document.removeEventListener('pointerdown', onOutside)
      document.removeEventListener('focusin', onOutside)
    })
    const exposedHandle = ctx.expose({
      focus: () => inputRef.value?.focus(),
      checkValidity: () => inputRef.value?.checkValidity() ?? false,
    })

    const $ = ui.bindings({
      inputAttrs,
      text,
      displayFormat,
      t,
      invalid,
      onTextInput,
      onTextChange,
      openPanel,
      closePanel,
      clear,
      open,
      panelId,
      panelStyle,
      cursor,
      moveMonth,
      setYear,
      months,
      weekdays,
      days,
      selected,
      dayjs,
      focusDay,
      dayAllowed,
      selectDay,
      onDayKey,
      hour,
      minute,
      second,
      seconds,
      selectNow,
      draftValid,
      apply,
    })
    return Object.assign(
      () => (
        <div
          {...ui.dom({
            'data-s-2341e664b': '',
            ref: ctx.attach('rootRef', rootRef),
            className: ['date-time-picker', ctx.attrs.class],
            style: ctx.attrs.style as StyleValue,
          })}
        >
          {
            <LiquidInput
              {...ui.dom(
                {
                  'data-s-2341e664b': '',
                  ref: ctx.attach('inputRef', inputRef),
                  type: 'text',
                  className: 'date-time-picker__input',
                  value: $.text,
                  placeholder: ctx.props.placeholder || $.displayFormat,
                  disabled: ctx.props.disabled,
                  readOnly: ctx.props.readonly,
                  required: ctx.props.required,
                  'aria-label':
                    (ctx.attrs['aria-label'] as string) ||
                    $.t(ctx.props.type === 'time' ? 'dates.selectTime' : 'dates.selectDate'),
                  'aria-invalid': $.invalid || undefined,
                  autoComplete: 'off',
                  onInput: $.onTextInput,
                  onNativeChange: $.onTextChange,
                  onKeyDown: ui.chain(
                    ui.event(['down', 'prevent'], $.openPanel),
                    ui.event(['esc', 'stop', 'prevent'], $.closePanel),
                  ),
                },
                $.inputAttrs,
              )}
            />
          }
          {
            <div data-s-2341e664b="" className="date-time-picker__tools">
              {ctx.props.clearable && $.text && !ctx.props.disabled && !ctx.props.readonly ? (
                <LiquidButton
                  {...ui.props({
                    'data-s-2341e664b': '',
                    variant: 'ghost',
                    type: 'button',
                    title: $.t('dates.clear'),
                    'aria-label': $.t('dates.clear'),
                    onClick: $.clear,
                  })}
                >
                  {<Icon {...ui.props({ 'data-s-2341e664b': '', name: 'x', size: 'xs' })} />}
                </LiquidButton>
              ) : null}
              {
                <button
                  {...ui.dom({
                    'data-s-2341e664b': '',
                    ref: ctx.attach('triggerRef', triggerRef),
                    type: 'button',
                    disabled: ctx.props.disabled || ctx.props.readonly,
                    title: $.t(ctx.props.type === 'time' ? 'dates.selectTime' : 'dates.selectDate'),
                    'aria-label': $.t(ctx.props.type === 'time' ? 'dates.selectTime' : 'dates.selectDate'),
                    'aria-haspopup': 'dialog',
                    'aria-expanded': $.open,
                    'aria-controls': $.panelId,
                    onClick: () => {
                      $.open ? $.closePanel() : $.openPanel()
                    },
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-2341e664b': '',
                        name: ctx.props.type === 'time' ? 'clock' : 'calendar',
                        size: 'sm',
                      })}
                    />
                  }
                </button>
              }
            </div>
          }
          {
            <ui.Portal {...ui.props({ 'data-s-2341e664b': '', to: 'body' })}>
              {$.open ? (
                <div
                  {...ui.dom({
                    'data-s-2341e664b': '',
                    id: $.panelId,
                    ref: ctx.attach('panelRef', panelRef),
                    className: 'date-time-panel',
                    'data-date-picker-panel': true,
                    style: $.panelStyle,
                    role: 'dialog',
                    'aria-label': $.t(ctx.props.type === 'time' ? 'dates.selectTime' : 'dates.selectDate'),
                    onClick: ui.event(['stop'], () => {}),
                    onKeyDown: ui.event(['esc', 'stop', 'prevent'], $.closePanel),
                  })}
                >
                  {ctx.props.type !== 'time' ? (
                    <>
                      {
                        <header data-s-2341e664b="" className="date-time-panel__header">
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-2341e664b': '',
                                variant: 'ghost',
                                type: 'button',
                                title: $.t('dates.previousMonth'),
                                'aria-label': $.t('dates.previousMonth'),
                                disabled: $.cursor.year() === 1 && $.cursor.month() === 0,
                                onClick: () => {
                                  $.moveMonth(-1)
                                },
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({ 'data-s-2341e664b': '', name: 'chevronLeft', size: 'sm' })}
                                />
                              }
                            </LiquidButton>
                          }
                          {
                            <LiquidInput
                              {...ui.dom({
                                'data-s-2341e664b': '',
                                type: 'number',
                                min: '1',
                                max: '9999',
                                value: $.cursor.year(),
                                'aria-label': $.t('dates.year'),
                                onNativeChange: ($event: any) => {
                                  $.setYear(($event.target as HTMLInputElement).value)
                                },
                              })}
                            />
                          }
                          {
                            <LiquidNativeSelect
                              {...ui.dom({
                                'data-s-2341e664b': '',
                                value: $.cursor.month(),
                                'aria-label': $.t('dates.month'),
                                onChange: ($event: any) => {
                                  $.cursor = $.cursor.month(
                                    Number(($event.target as HTMLSelectElement).value),
                                  )
                                },
                              })}
                            >
                              {ui.list($.months, (month, index) => (
                                <LiquidNativeSelectOption key={index} {...ui.dom({ 'data-s-2341e664b': '', value: index })}>
                                  {ui.text(month)}
                                </LiquidNativeSelectOption>
                              ))}
                            </LiquidNativeSelect>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-2341e664b': '',
                                variant: 'ghost',
                                type: 'button',
                                title: $.t('dates.nextMonth'),
                                'aria-label': $.t('dates.nextMonth'),
                                disabled: $.cursor.year() === 9999 && $.cursor.month() === 11,
                                onClick: () => {
                                  $.moveMonth(1)
                                },
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({ 'data-s-2341e664b': '', name: 'chevronRight', size: 'sm' })}
                                />
                              }
                            </LiquidButton>
                          }
                        </header>
                      }
                      {
                        <div data-s-2341e664b="" className="date-time-panel__week" aria-hidden="true">
                          {ui.list($.weekdays, (weekday, index) => (
                            <span key={index} data-s-2341e664b="">
                              {ui.text(weekday)}
                            </span>
                          ))}
                        </div>
                      }
                      {
                        <div
                          {...ui.dom({
                            'data-s-2341e664b': '',
                            className: 'date-time-panel__calendar',
                            role: 'grid',
                            'aria-label': $.cursor.format('YYYY-MM'),
                          })}
                        >
                          {ui.list(6, (week) => (
                            <div key={week} data-s-2341e664b="" role="row">
                              {ui.list($.days.slice((week - 1) * 7, week * 7), (day) => (
                                <button
                                  key={day.format('YYYY-MM-DD')}
                                  {...ui.dom({
                                    'data-s-2341e664b': '',
                                    type: 'button',
                                    role: 'gridcell',
                                    'data-date': day.format('YYYY-MM-DD'),
                                    'aria-label': day.format('YYYY-MM-DD'),
                                    'aria-selected': day.isSame($.selected, 'day'),
                                    'aria-current': day.isSame($.dayjs(), 'day') ? 'date' : undefined,
                                    tabIndex: day.isSame($.focusDay, 'day') ? 0 : -1,
                                    disabled: !$.dayAllowed(day),
                                    className: {
                                      'is-outside': day.month() !== $.cursor.month(),
                                      'is-selected': day.isSame($.selected, 'day'),
                                      'is-today': day.isSame($.dayjs(), 'day'),
                                    },
                                    onClick: () => {
                                      $.selectDay(day)
                                    },
                                    onKeyDown: ($event: any) => {
                                      $.onDayKey($event, day)
                                    },
                                  })}
                                >
                                  {ui.text(day.date())}
                                </button>
                              ))}
                            </div>
                          ))}
                        </div>
                      }
                    </>
                  ) : null}
                  {ctx.props.type !== 'date' ? (
                    <div data-s-2341e664b="" className="date-time-panel__time">
                      {<Icon {...ui.props({ 'data-s-2341e664b': '', name: 'clock', size: 'sm' })} />}
                      {
                        <label data-s-2341e664b="">
                          {<span data-s-2341e664b="">{ui.text($.t('dates.hour'))}</span>}
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  'data-s-2341e664b': '',
                                  type: 'number',
                                  min: '0',
                                  max: '23',
                                  'aria-label': $.t('dates.hour'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.hour,
                                  ($next: any) => {
                                    $.hour = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </label>
                      }
                      {<span data-s-2341e664b="">{':'}</span>}
                      {
                        <label data-s-2341e664b="">
                          {<span data-s-2341e664b="">{ui.text($.t('dates.minute'))}</span>}
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  'data-s-2341e664b': '',
                                  type: 'number',
                                  min: '0',
                                  max: '59',
                                  'aria-label': $.t('dates.minute'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.minute,
                                  ($next: any) => {
                                    $.minute = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </label>
                      }
                      {$.seconds ? (
                        <>
                          {<span data-s-2341e664b="">{':'}</span>}
                          {
                            <label data-s-2341e664b="">
                              {<span data-s-2341e664b="">{ui.text($.t('dates.second'))}</span>}
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      'data-s-2341e664b': '',
                                      type: 'number',
                                      min: '0',
                                      max: '59',
                                      'aria-label': $.t('dates.second'),
                                    },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.second,
                                      ($next: any) => {
                                        $.second = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </label>
                          }
                        </>
                      ) : null}
                    </div>
                  ) : null}
                  {
                    <footer data-s-2341e664b="" className="date-time-panel__footer">
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-2341e664b': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: $.selectNow,
                          })}
                        >
                          {ui.text($.t(ctx.props.type === 'date' ? 'dates.today' : 'dates.now'))}
                        </LiquidButton>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-2341e664b': '',
                            variant: 'ghost',
                            type: 'button',
                            className: 'date-time-panel__apply',
                            disabled: !$.draftValid,
                            onClick: $.apply,
                          })}
                        >
                          {ui.text($.t('dates.apply'))}
                        </LiquidButton>
                      }
                    </footer>
                  }
                </div>
              ) : null}
            </ui.Portal>
          }
        </div>
      ),
      { handle: exposedHandle },
    )
  },
)
