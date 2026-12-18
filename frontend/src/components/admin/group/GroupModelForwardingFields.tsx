import { LiquidButton } from '@/components/liquid'
import { computed, useId } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import type { ModelMappingEntry } from '@/composables/useModelWhitelist'
import './GroupModelForwardingFields.css'

import * as ui from '@/ui/view'

export default ui.view(
  'GroupModelForwardingFields',
  ['modelValue', 'candidates'],
  ['onUpdateModelValue'],
  [],
  (ctx) => {
    const props = ctx.inputs<{ modelValue: ModelMappingEntry[]; candidates: string[] }>()
    const emit = ctx.events<{ 'update:modelValue': [rows: ModelMappingEntry[]] }>()
    const { t } = useI18n()
    const listID = useId()
    const targetModels = computed(() => props.candidates.filter((model) => /^[^\s*]+$/.test(model)))

    function updateRow(index: number, field: 'from' | 'to', value: string) {
      emit(
        'update:modelValue',
        props.modelValue.map((row, i) => (i === index ? { ...row, [field]: value } : row)),
      )
    }

    function removeRow(index: number) {
      emit(
        'update:modelValue',
        props.modelValue.filter((_, i) => i !== index),
      )
    }

    const $ = ui.bindings({ t, updateRow, listID, removeRow, targetModels, emit })
    return () => (
      <section data-s-32e0e5a70="" className="model-forwarding" data-testid="group-model-forwarding">
        {
          <h3 data-s-32e0e5a70="" className="input-label">
            {ui.text($.t('admin.groups.modelForwarding'))}
          </h3>
        }
        {
          <p data-s-32e0e5a70="" className="input-hint">
            {ui.text($.t('admin.groups.modelForwardingHint'))}
          </p>
        }
        {ui.list(ctx.props.modelValue, (row, index) => (
          <div key={index} data-s-32e0e5a70="" className="model-forwarding__row">
            {
              <input
                {...ui.dom({
                  'data-s-32e0e5a70': '',
                  value: row.from,
                  className: 'input',
                  required: true,
                  pattern: '[^\\s*]*\\*?',
                  'aria-label': $.t('admin.accounts.requestModel'),
                  placeholder: $.t('admin.accounts.requestModel'),
                  'data-testid': 'forwarding-source',
                  onInput: ($event: any) => {
                    $.updateRow(index, 'from', ($event.target as HTMLInputElement).value)
                  },
                })}
              />
            }
            {
              <span data-s-32e0e5a70="" aria-hidden="true">
                {'→'}
              </span>
            }
            {
              <input
                {...ui.dom({
                  'data-s-32e0e5a70': '',
                  value: row.to,
                  className: 'input',
                  required: true,
                  list: $.listID,
                  'aria-label': $.t('admin.accounts.actualModel'),
                  placeholder: $.t('admin.accounts.actualModel'),
                  'data-testid': 'forwarding-target',
                  onInput: ($event: any) => {
                    $.updateRow(index, 'to', ($event.target as HTMLInputElement).value)
                  },
                })}
              />
            }
            {
              <LiquidButton
                {...ui.props({
                  'data-s-32e0e5a70': '',
                  variant: 'outline',
                  type: 'button',
                  className: 'btn btn-secondary',
                  'aria-label': $.t('common.delete'),
                  onClick: () => {
                    $.removeRow(index)
                  },
                })}
              >
                {<Icon {...ui.props({ 'data-s-32e0e5a70': '', name: 'x', size: 'sm' })} />}
              </LiquidButton>
            }
          </div>
        ))}
        {
          <datalist {...ui.dom({ 'data-s-32e0e5a70': '', id: $.listID })}>
            {ui.list($.targetModels, (model) => (
              <option key={model} {...ui.dom({ 'data-s-32e0e5a70': '', value: model })} />
            ))}
          </datalist>
        }
        {
          <LiquidButton
            {...ui.props({
              'data-s-32e0e5a70': '',
              variant: 'outline',
              type: 'button',
              className: 'btn btn-secondary',
              'data-testid': 'add-forwarding',
              onClick: () => {
                $.emit('update:modelValue', [
                  ...ctx.props.modelValue,
                  {
                    from: '',
                    to: '',
                  },
                ])
              },
            })}
          >
            {ui.text($.t('admin.groups.addModelForwarding'))}
          </LiquidButton>
        }
      </section>
    )
  },
)
