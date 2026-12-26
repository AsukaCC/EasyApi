import { LiquidButton } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import { dayjs, formatDateValue, parsePickerValue } from '@/utils/datetime'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from '@/ui/state'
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

    const panelId = 'date-range-' + ctx.uid
    const isOpen = ref(false)
    const containerRef = ref<HTMLElement | null>(null)
    const triggerRef = ref<HTMLButtonElement | null>(null)
    const { panelRef, style: panelStyle } = useFloatingPanel(triggerRef, isOpen, {
      maxWidth: 320,
      viewportPadding: 12,
      gap: 6,
      align: 'start',
      mobileBreakpoint: 0,
      minComfortableHeight: 336,
    })
    const localStartDate = ref(props.startDate)
    const localEndDate = ref(props.endDate)
    const activePreset = ref<string | null>(null)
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

    function matchingPreset(start: string, end: string) {
      return presets.find(preset => {
        const range = preset.getRange()
        return range.start === start && range.end === end
      })
    }

    // The trigger always describes the active query, even while editing a draft.
    function displayValue() {
      const { startDate, endDate } = props
      if (!startDate || !endDate) return t('dates.selectDateRange')
      const preset = matchingPreset(startDate, endDate)
      if (preset) return t(preset.labelKey)
      const start = formatDateValue(startDate, 'YYYY-MM-DD', locale.value)
      if (startDate === endDate) return start
      return (
        <>
          <time dateTime={startDate} className="whitespace-nowrap">{start}</time>
          <span className="date-range-picker__dash"> – </span>
          <time dateTime={endDate} className="whitespace-nowrap">{formatDateValue(endDate, 'YYYY-MM-DD', locale.value)}</time>
        </>
      )
    }

    function resetDraft() {
      localStartDate.value = props.startDate
      localEndDate.value = props.endDate
      activePreset.value = matchingPreset(props.startDate, props.endDate)?.value ?? null
    }

    const selectPreset = (preset: DatePreset) => {
      const range = preset.getRange()
      localStartDate.value = range.start
      localEndDate.value = range.end
      activePreset.value = preset.value
    }

    function updateDate(field: 'start' | 'end', value: string) {
      if (field === 'start') localStartDate.value = value
      else localEndDate.value = value
      activePreset.value = matchingPreset(localStartDate.value, localEndDate.value)?.value ?? null
    }

    const openPanel = (focusPreset: boolean) => {
      if (!isOpen.value) resetDraft()
      isOpen.value = true
      if (focusPreset) {
        void nextTick(() => {
          const panel = panelRef.value
          const active = panel?.querySelector<HTMLElement>('[aria-pressed="true"]')
          const first = panel?.querySelector<HTMLElement>('.date-range-dropdown__preset')
          const target = active ?? first
          target?.focus({ preventScroll: true })
        })
      }
    }

    const closePanel = () => {
      isOpen.value = false
      triggerRef.value?.focus({ preventScroll: true })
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
      closePanel()
    }

    const handleClickOutside = (event: MouseEvent) => {
      const target = event.target as Node
      if (target instanceof Element && target.closest('[data-date-picker-panel]')) return
      if (containerRef.value?.contains(target) || panelRef.value?.contains(target)) return
      isOpen.value = false
    }

    const handleEscape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || !isOpen.value || event.defaultPrevented) return
      // Escape belongs to the nested calendar until it closes.
      if (panelRef.value?.querySelector('[aria-haspopup="dialog"][aria-expanded="true"]')) return
      event.preventDefault()
      event.stopPropagation()
      closePanel()
    }

    watch([() => props.startDate, () => props.endDate], () => {
      if (isOpen.value) resetDraft()
    })

    onMounted(() => {
      document.addEventListener('click', handleClickOutside)
      document.addEventListener('keydown', handleEscape, true)
    })

    onUnmounted(() => {
      document.removeEventListener('click', handleClickOutside)
      document.removeEventListener('keydown', handleEscape, true)
    })

    return () => (
      <div ref={ctx.attach('containerRef', containerRef)} className="date-range-picker min-w-0">
        <LiquidButton
          ref={ctx.attach('triggerRef', triggerRef)}
          type="button"
          variant="outline"
          glass={false}
          className={
            'date-range-picker__trigger h-auto min-h-8 max-w-full gap-2 border-input bg-transparent px-2.5 py-1 text-foreground ' +
            'pointer-coarse:h-auto pointer-coarse:min-h-10 pointer-coarse:px-2.5'
          }
          aria-expanded={isOpen.value}
          aria-controls={isOpen.value ? panelId : undefined}
          aria-haspopup="dialog"
          onClick={event => isOpen.value ? closePanel() : openPanel(event.detail === 0)}
          onKeyDown={event => {
            if (event.key !== 'ArrowDown') return
            event.preventDefault()
            openPanel(true)
          }}
        >
          <Icon name="calendar" size="sm" className="text-muted-foreground" />
          <span className="date-range-picker__value min-w-0 truncate">{displayValue()}</span>
          <Icon name="chevronDown" size="sm"
            className="date-range-picker__chevron text-muted-foreground motion-safe:transition-transform group-aria-expanded/button:rotate-180" />
        </LiquidButton>
        {isOpen.value && (
          <ui.Portal to="body">
            <div
              id={panelId}
              ref={ctx.attach('panelRef', panelRef)}
              className="date-range-dropdown"
              lang={locale.value}
              role="dialog"
              aria-label={t('dates.selectDateRange')}
              style={panelStyle.value}
              onClick={event => event.stopPropagation()}
            >
              <div className="date-range-dropdown__presets">
                {presets.map(preset => (
                  <LiquidButton
                    key={preset.value}
                    type="button"
                    variant="ghost"
                    size="sm"
                    glass={false}
                    className={
                      'date-range-dropdown__preset min-w-0 rounded-md px-1 text-xs text-muted-foreground ' +
                      'aria-pressed:bg-primary/10 aria-pressed:font-semibold aria-pressed:text-primary ' +
                      'pointer-coarse:px-1 pointer-coarse:[@media(max-height:44rem)]:h-8'
                    }
                    aria-pressed={activePreset.value === preset.value}
                    onClick={() => selectPreset(preset)}
                  >
                    {t(preset.labelKey)}
                  </LiquidButton>
                ))}
              </div>
              <div className="date-range-dropdown__custom">
                <label htmlFor={panelId + '-start'}>{t('dates.startDate')}</label>
                <DateTimePicker
                  id={panelId + '-start'}
                  type="date"
                  max={localEndDate.value || tomorrow()}
                  aria-label={t('dates.startDate')}
                  modelValue={localStartDate.value}
                  onUpdateModelValue={(value: string) => updateDate('start', value)}
                />
                <label htmlFor={panelId + '-end'}>{t('dates.endDate')}</label>
                <DateTimePicker
                  id={panelId + '-end'}
                  type="date"
                  min={localStartDate.value}
                  max={tomorrow()}
                  aria-label={t('dates.endDate')}
                  modelValue={localEndDate.value}
                  onUpdateModelValue={(value: string) => updateDate('end', value)}
                />
              </div>
              <div className="flex justify-end">
                <LiquidButton
                  className="date-range-dropdown__apply min-w-16"
                  type="button"
                  size="sm"
                  glass={false}
                  disabled={!rangeValid.value}
                  onClick={apply}
                >
                  {t('dates.apply')}
                </LiquidButton>
              </div>
            </div>
          </ui.Portal>
        )}
      </div>
    )
  },
)
