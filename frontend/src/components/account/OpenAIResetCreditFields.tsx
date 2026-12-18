import Toggle from '@/components/common/Toggle'
import { LiquidInput } from '@/components/liquid'
import { useI18n } from '@/i18n'
import type { ResetCreditOptions } from './openaiResetCredit'

import * as ui from '@/ui/view'

export default ui.view('OpenAIResetCreditFields', ['modelValue'], ['onUpdateModelValue'], [], (ctx) => {
  const { t } = useI18n()
  const options = ctx.model<ResetCreditOptions>('modelValue', { required: true })
  const windows = [
    { key: 'use5h', other: 'use7d', threshold: 'threshold5h', label: 'resetCredit5h' },
    { key: 'use7d', other: 'use5h', threshold: 'threshold7d', label: 'resetCredit7d' },
  ] as const

  function normalize(key: 'threshold5h' | 'threshold7d') {
    const value = options.value[key]
    options.value[key] = Number.isFinite(value) ? Math.min(100, Math.max(0.1, value)) : 100
  }

  const $ = ui.bindings({ options, t, windows, normalize })
  return () => (
    <div className="mb-4 grid gap-2 text-foreground">
      {
        <label className="flex items-center gap-2">
          {
            <Toggle
              {...ui.props({
                modelValue: $.options.enabled,
                onUpdateModelValue: ($next: any) => {
                  $.options.enabled = $next
                },
              })}
            />
          }
          {ui.text($.t('admin.accounts.openai.autoResetCredit'))}
        </label>
      }
      {$.options.enabled ? (
        <>
          {
            <p className="text-sm text-muted-foreground">
              {ui.text($.t('admin.accounts.openai.autoResetCreditDesc'))}
            </p>
          }
          {ui.list($.windows, (item) => (
            <div key={item.key} className="flex flex-wrap items-center gap-2">
              {
                <label className="flex grow items-center gap-2">
                  {
                    <Toggle
                      {...ui.props({
                        disabled: !$.options[item.other],
                        modelValue: $.options[item.key],
                        onUpdateModelValue: ($next: any) => {
                          $.options[item.key] = $next
                        },
                      })}
                    />
                  }{' '}
                  {ui.text($.t(`admin.accounts.openai.${item.label}`))}
                </label>
              }
              {
                <LiquidInput
                  {...ui.props({
                    className: 'w-24',
                    type: 'number',
                    min: '0.1',
                    max: '100',
                    step: '0.1',
                    required: true,
                    value: $.options[item.threshold],
                    disabled: !$.options[item.key],
                    'aria-label': $.t(`admin.accounts.openai.${item.label}`),
                    onInput: (event: Event) =>
                      ($.options[item.threshold] = Number((event.target as HTMLInputElement).value)),
                    onBlur: () => {
                      $.normalize(item.threshold)
                    },
                  })}
                />
              }
              {<span>{'%'}</span>}
            </div>
          ))}
        </>
      ) : null}
    </div>
  )
})
