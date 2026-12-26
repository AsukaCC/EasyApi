import { LiquidInput, LiquidLabel, LiquidTextarea } from '@/components/liquid'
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
  function update(field: 'name' | 'description', value: string) {
    if (!language.value) return
    emit('update:modelValue', {
      ...props.modelValue,
      [language.value]: { ...props.modelValue[language.value], [field]: value },
    })
  }

  return () => (
    <div className="grid min-w-0 grid-cols-1 gap-2">
      <Select ariaLabel={t('admin.groups.translations')} options={options.value} modelValue={language.value}
        onUpdateModelValue={(value: unknown) => { language.value = typeof value === 'string' ? value : '' }} />
      {language.value && (
        <>
          <LiquidLabel className="grid gap-1.5">
            {t('admin.groups.form.name')}
            <LiquidInput maxLength={100} value={props.modelValue[language.value]?.name || ''}
              onChange={event => update('name', event.currentTarget.value)} />
          </LiquidLabel>
          <LiquidLabel className="grid gap-1.5">
            {t('admin.groups.form.description')}
            <LiquidTextarea rows={2} value={props.modelValue[language.value]?.description || ''}
              onChange={event => update('description', event.currentTarget.value)} />
          </LiquidLabel>
        </>
      )}
    </div>
  )
})
