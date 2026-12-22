import { LiquidInput, LiquidTextarea } from '@/components/liquid'
import { computed, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import Select from '@/components/common/Select'
import { availableLocales } from '@/i18n'
import type { GroupI18n } from '@/types'

import * as ui from '@/ui/view'

export default ui.view('GroupTranslationsFields', ['modelValue'], ['onUpdateModelValue'], [], (ctx) => {
  const props = ctx.inputs<{ modelValue: GroupI18n }>()
  const emit = ctx.events<{ 'update:modelValue': [value: GroupI18n] }>()
  const { t } = useI18n()
  const language = ref('')
  const options = computed(() => [
    { value: '', label: t('admin.groups.translations') },
    ...availableLocales.map((locale) => ({ value: locale.code, label: locale.name })),
  ])
  function update(field: 'name' | 'description', event: Event) {
    if (!language.value) return
    emit('update:modelValue', {
      ...props.modelValue,
      [language.value]: {
        ...props.modelValue[language.value],
        [field]: (event.target as HTMLInputElement).value,
      },
    })
  }

  const $ = ui.bindings({ t, options, language, update })
  return () => (
    <div>
      {<label className="input-label">{ui.text($.t('admin.groups.translations'))}</label>}
      {
        <Select
          {...ui.props({
            options: $.options,
            modelValue: $.language,
            onUpdateModelValue: ($next: any) => {
              $.language = $next
            },
          })}
        />
      }
      {$.language ? (
        <>
          {<label className="input-label">{ui.text($.t('admin.groups.form.name'))}</label>}
          {
            <LiquidInput
              {...ui.dom({
                className: 'input',
                value: ctx.props.modelValue[$.language]?.name || '',
                maxLength: '100',
                onInput: ($event: any) => {
                  $.update('name', $event)
                },
              })}
            />
          }
          {<label className="input-label">{ui.text($.t('admin.groups.form.description'))}</label>}
          {
            <LiquidTextarea
              {...ui.dom({
                className: 'input',
                rows: '3',
                value: ctx.props.modelValue[$.language]?.description || '',
                onInput: ($event: any) => {
                  $.update('description', $event)
                },
              })}
            />
          }
        </>
      ) : null}
    </div>
  )
})
