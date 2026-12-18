import { LiquidInput } from '@/components/liquid'
import { computed, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import Select from '@/components/common/Select'
import { fingerprintDailyLimit } from '@/api/admin/modelFingerprint'
import './FingerprintScheduleWindow.css'

import * as ui from '@/ui/view'

export default ui.view(
  'FingerprintScheduleWindow',
  ['timezone', 'disabled', 'startHour', 'endHour', 'testsPerDay'],
  ['onUpdateStartHour', 'onUpdateEndHour', 'onUpdateTestsPerDay'],
  ['disabled'],
  (ctx) => {
    ctx.inputs<{ timezone: string; disabled: boolean }>()
    const startHour = ctx.model<string>('startHour', { required: true })
    const endHour = ctx.model<string>('endHour', { required: true })
    const testsPerDay = ctx.model<number>('testsPerDay', { required: true })
    const { t } = useI18n()
    const maxTestsPerDay = computed(() => fingerprintDailyLimit(startHour.value, endHour.value))
    const hourOption = (hour: number) => ({
      value: String(hour),
      label: `${String(hour).padStart(2, '0')}:00`,
    })
    const startHourOptions = Array.from({ length: 24 }, (_, hour) => hourOption(hour))
    const endHourOptions = computed(() =>
      Array.from({ length: 24 - Number(startHour.value) }, (_, index) =>
        hourOption(Number(startHour.value) + index + 1),
      ),
    )
    watch(
      startHour,
      (value) => {
        if (Number(endHour.value) <= Number(value)) endHour.value = String(Number(value) + 1)
      },
      { flush: 'sync' },
    )

    const $ = ui.bindings({
      t,
      testsPerDay,
      maxTestsPerDay,
      startHourOptions,
      startHour,
      endHourOptions,
      endHour,
    })
    return () => (
      <fieldset
        {...ui.dom({ 'data-s-3085e5499': '', className: 'fingerprint-window', disabled: ctx.props.disabled })}
      >
        {
          <legend data-s-3085e5499="" className="fingerprint-label">
            {ui.text(
              $.t('admin.accounts.fingerprint.dailyWindow', {
                timezone: ctx.props.timezone,
              }),
            )}
          </legend>
        }
        {
          <div data-s-3085e5499="" className="fingerprint-window-fields">
            {
              <div data-s-3085e5499="">
                {
                  <label
                    data-s-3085e5499=""
                    htmlFor="fingerprint-tests-per-day"
                    className="fingerprint-label"
                  >
                    {ui.text($.t('admin.accounts.fingerprint.testsPerDay'))}
                  </label>
                }
                {
                  <LiquidInput
                    {...ui.props({
                      'data-s-3085e5499': '',
                      id: 'fingerprint-tests-per-day',
                      value: $.testsPerDay,
                      onInput: (event: Event) =>
                        ($.testsPerDay = Number((event.target as HTMLInputElement).value)),
                      className: 'input',
                      type: 'number',
                      min: '1',
                      max: $.maxTestsPerDay,
                      step: '1',
                    })}
                  />
                }
              </div>
            }
            {
              <div data-s-3085e5499="">
                {
                  <label data-s-3085e5499="" htmlFor="fingerprint-start-hour" className="fingerprint-label">
                    {ui.text($.t('admin.accounts.fingerprint.startHour'))}
                  </label>
                }
                {
                  <Select
                    {...ui.props({
                      'data-s-3085e5499': '',
                      id: 'fingerprint-start-hour',
                      options: $.startHourOptions,
                      disabled: ctx.props.disabled,
                      modelValue: $.startHour,
                      onUpdateModelValue: ($next: any) => {
                        $.startHour = $next
                      },
                    })}
                  />
                }
              </div>
            }
            {
              <div data-s-3085e5499="">
                {
                  <label data-s-3085e5499="" htmlFor="fingerprint-end-hour" className="fingerprint-label">
                    {ui.text($.t('admin.accounts.fingerprint.endHour'))}
                  </label>
                }
                {
                  <Select
                    {...ui.props({
                      'data-s-3085e5499': '',
                      id: 'fingerprint-end-hour',
                      options: $.endHourOptions,
                      disabled: ctx.props.disabled,
                      modelValue: $.endHour,
                      onUpdateModelValue: ($next: any) => {
                        $.endHour = $next
                      },
                    })}
                  />
                }
              </div>
            }
          </div>
        }
      </fieldset>
    )
  },
)
