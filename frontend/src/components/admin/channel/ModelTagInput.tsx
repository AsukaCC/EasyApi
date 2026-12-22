import { LiquidButton, LiquidInput } from '@/components/liquid'
import { ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { getPlatformTagClass } from './types'

import * as ui from '@/ui/view'

export default ui.view(
  'ModelTagInput',
  ['models', 'placeholder', 'platform'],
  ['onUpdateModels'],
  [],
  (ctx) => {
    const { t } = useI18n()

    const props = ctx.inputs<{
      models: string[]
      placeholder?: string
      platform?: string
    }>()

    const emit = ctx.events<{
      'update:models': [models: string[]]
    }>()

    const inputValue = ref('')
    const inputRef = ref<HTMLInputElement>()

    function addModel() {
      const val = inputValue.value.trim()
      if (!val) return
      if (!props.models.includes(val)) {
        emit('update:models', [...props.models, val])
      }
      inputValue.value = ''
    }

    function removeModel(idx: number) {
      const newModels = [...props.models]
      newModels.splice(idx, 1)
      emit('update:models', newModels)
    }

    function handleBackspace(event: KeyboardEvent) {
      if (event.isComposing) return
      if (inputValue.value === '' && props.models.length > 0) {
        removeModel(props.models.length - 1)
      }
    }

    function handleEnter(event: KeyboardEvent) {
      if (event.isComposing) return
      event.preventDefault()
      addModel()
    }
    function handleTab(event: KeyboardEvent) {
      if (event.isComposing || !inputValue.value.trim()) return
      event.preventDefault()
      addModel()
    }

    function handlePaste(e: ClipboardEvent) {
      e.preventDefault()
      const text = e.clipboardData?.getData('text') || ''
      const items = text
        .split(/[,\n;]+/)
        .map((s) => s.trim())
        .filter(Boolean)
      if (items.length === 0) return
      const unique = [...new Set([...props.models, ...items])]
      emit('update:models', unique)
      inputValue.value = ''
    }

    const $ = ui.bindings({
      getPlatformTagClass,
      props,
      removeModel,
      handleEnter,
      handleTab,
      handleBackspace,
      handlePaste,
      addModel,
      inputValue,
      t,
    })
    return () => (
      <div>
        {
          <div className="components-admin-channel-model-tag-input__panel">
            {ui.list(ctx.props.models, (model, idx) => (
              <span
                key={idx}
                {...ui.dom({
                  className: [
                    'components-admin-channel-model-tag-input__text',
                    $.getPlatformTagClass($.props.platform || ''),
                  ],
                })}
              >
                {ui.text(model)}{' '}
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      type: 'button',
                      onClick: () => {
                        $.removeModel(idx)
                      },
                      className: 'components-admin-channel-model-tag-input__action',
                    })}
                  >
                    {<Icon {...ui.props({ name: 'x', size: 'xs' })} />}
                  </LiquidButton>
                }
              </span>
            ))}
            {
              <LiquidInput
                {...ui.dom(
                  {
                    ref: ctx.attach('inputRef', inputRef),
                    type: 'text',
                    className: 'components-admin-channel-model-tag-input__field',
                    placeholder: ctx.props.models.length === 0 ? ctx.props.placeholder : '',
                    onKeyDown: ui.chain(
                      ui.chain(ui.event(['enter'], $.handleEnter), ui.event(['tab'], $.handleTab)),
                      ui.event(['backspace'], $.handleBackspace),
                    ),
                    onPaste: $.handlePaste,
                    onBlur: $.addModel,
                  },
                  ui.control(
                    'input',
                    'text',
                    $.inputValue,
                    ($next: any) => {
                      $.inputValue = $next
                    },
                    [],
                    undefined,
                  ),
                )}
              />
            }
          </div>
        }
        {
          <p className="components-admin-channel-model-tag-input__description">
            {ui.text(
              $.t(
                'admin.channels.form.modelInputHint',
                'Press Enter to add, supports paste for batch import.',
              ),
            )}
          </p>
        }
      </div>
    )
  },
)
