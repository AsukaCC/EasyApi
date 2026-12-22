import { LiquidInput, LiquidCheckboxField } from '@/components/liquid'
import { useI18n } from '@/i18n'
import type { BackupMonthlyArchiveConfig } from '@/api/admin/backup'
import './BackupArchiveSettings.css'

import * as ui from '@/ui/view'

export default ui.view('BackupArchiveSettings', ['modelValue'], ['onUpdateModelValue'], [], (ctx) => {
  const props = ctx.inputs<{ modelValue: BackupMonthlyArchiveConfig }>()
  const emit = ctx.events<{ 'update:modelValue': [value: BackupMonthlyArchiveConfig] }>()
  const { t } = useI18n()
  function update(patch: Partial<BackupMonthlyArchiveConfig>) {
    emit('update:modelValue', { ...props.modelValue, ...patch })
  }
  function toggleDay(day: number) {
    update({
      days: props.modelValue.days.includes(day)
        ? props.modelValue.days.filter((value) => value !== day)
        : [...props.modelValue.days, day].sort((a, b) => a - b),
    })
  }

  const $ = ui.bindings({ t, update, toggleDay })
  return () => (
    <section data-s-3500d2ef2="" className="archive-settings">
      {
        <div data-s-3500d2ef2="" className="archive-settings__heading">
          {<h4 data-s-3500d2ef2="">{ui.text($.t('admin.backup.archive.title'))}</h4>}
          {
            <label data-s-3500d2ef2="">
              {
                <LiquidCheckboxField
                  {...ui.props({
                    'data-s-3500d2ef2': '',
                    type: 'checkbox',
                    checked: ctx.props.modelValue.enabled,
                    onNativeChange: ($event: any) => {
                      $.update({
                        enabled: ($event.target as HTMLInputElement).checked,
                      })
                    },
                  })}
                />
              }
              {ui.text($.t('admin.backup.archive.enabled'))}
            </label>
          }
        </div>
      }
      {ctx.props.modelValue.enabled ? (
        <div data-s-3500d2ef2="" className="archive-settings__body">
          {
            <fieldset data-s-3500d2ef2="">
              {<legend data-s-3500d2ef2="">{ui.text($.t('admin.backup.archive.dates'))}</legend>}
              {
                <div data-s-3500d2ef2="" className="archive-settings__days">
                  {ui.list(31, (day) => (
                    <label key={day} data-s-3500d2ef2="">
                      {
                        <LiquidCheckboxField
                          {...ui.props({
                            'data-s-3500d2ef2': '',
                            type: 'checkbox',
                            checked: ctx.props.modelValue.days.includes(day),
                            'aria-label': $.t('admin.backup.archive.day', {
                              day,
                            }),
                            onNativeChange: () => {
                              $.toggleDay(day)
                            },
                          })}
                        />
                      }
                      {ui.text(day)}
                    </label>
                  ))}
                </div>
              }
              {
                <label data-s-3500d2ef2="">
                  {
                    <LiquidCheckboxField
                      {...ui.props({
                        'data-s-3500d2ef2': '',
                        type: 'checkbox',
                        checked: ctx.props.modelValue.include_month_end,
                        onNativeChange: ($event: any) => {
                          $.update({
                            include_month_end: ($event.target as HTMLInputElement).checked,
                          })
                        },
                      })}
                    />
                  }
                  {ui.text($.t('admin.backup.archive.monthEnd'))}
                </label>
              }
            </fieldset>
          }
          {
            <div data-s-3500d2ef2="" className="archive-settings__retention">
              {
                <label data-s-3500d2ef2="">
                  {
                    <LiquidCheckboxField
                      {...ui.props({
                        'data-s-3500d2ef2': '',
                        type: 'checkbox',
                        checked: ctx.props.modelValue.retain_count === 0,
                        onNativeChange: ($event: any) => {
                          $.update({
                            retain_count: ($event.target as HTMLInputElement).checked ? 0 : 12,
                          })
                        },
                      })}
                    />
                  }
                  {ui.text($.t('admin.backup.archive.forever'))}
                </label>
              }
              {ctx.props.modelValue.retain_count !== 0 ? (
                <label data-s-3500d2ef2="">
                  {ui.text($.t('admin.backup.archive.count'))}
                  {
                    <LiquidInput
                      {...ui.dom({
                        'data-s-3500d2ef2': '',
                        value: ctx.props.modelValue.retain_count,
                        type: 'number',
                        min: '1',
                        step: '1',
                        className: 'input',
                        onInput: ($event: any) => {
                          $.update({
                            retain_count: ($event.target as HTMLInputElement).valueAsNumber || Number.NaN,
                          })
                        },
                      })}
                    />
                  }
                </label>
              ) : null}
            </div>
          }
        </div>
      ) : null}
    </section>
  )
})
