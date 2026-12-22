import { shallowRef as handleRef } from '@/ui/state'
import { computed } from '@/ui/state'
import LiquidTextField from './LiquidTextField'

import * as ui from '@/ui/view'

export default ui.view(
  'TextArea',
  ['modelValue', 'label', 'placeholder', 'disabled', 'required', 'readonly', 'error', 'hint', 'id', 'rows'],
  ['onUpdateModelValue', 'onChange', 'onBlur', 'onFocus'],
  [],
  (ctx) => {
    interface Props {
      modelValue: string | null | undefined
      label?: string
      placeholder?: string
      disabled?: boolean
      required?: boolean
      readonly?: boolean
      error?: string
      hint?: string
      id?: string
      rows?: number | string
    }

    const props = ctx.defaults<Props>({
      disabled: false,
      required: false,
      readonly: false,
      rows: 3,
    })

    const emit = ctx.events<{
      (e: 'update:modelValue', value: string): void
      (e: 'change', value: string): void
      (e: 'blur', event: FocusEvent): void
      (e: 'focus', event: FocusEvent): void
    }>()

    const textAreaRef = handleRef<React.ComponentRef<typeof LiquidTextField> | null>(null)
    const placeholderText = computed(() => props.placeholder || '')

    const onInput = (event: Event) => {
      const value = (event.target as HTMLTextAreaElement).value
      emit('update:modelValue', value)
    }

    // Expose focus method
    const exposedHandle = ctx.expose({
      focus: () => textAreaRef.value?.focus(),
      select: () => textAreaRef.value?.select(),
    })

    const $ = ui.bindings({ placeholderText, onInput })
    return Object.assign(
      () => (
        <div className="components-common-text-area__panel">
          {ctx.props.label ? (
            <label
              {...ui.dom({
                htmlFor: ctx.props.id,
                className: 'components-common-text-area__label input-label',
              })}
            >
              {ui.text(ctx.props.label)}{' '}
              {ctx.props.required ? <span className="components-common-text-area__text">{'*'}</span> : null}
            </label>
          ) : null}
          {
            <div className="components-common-text-area__panel-2">
              {
                <LiquidTextField
                  {...ui.props({
                    multiline: true,
                    id: ctx.props.id,
                    ref: ctx.attach('textAreaRef', textAreaRef),
                    value: ctx.props.modelValue,
                    disabled: ctx.props.disabled,
                    required: ctx.props.required,
                    placeholder: $.placeholderText,
                    readOnly: ctx.props.readonly,
                    rows: ctx.props.rows,
                    'aria-invalid': Boolean(ctx.props.error) || undefined,
                    className: [
                      'components-common-text-area__field',
                      ctx.props.error ? 'components-common-text-area__field-2' : '',
                      ctx.props.disabled ? 'components-common-text-area__field-3' : '',
                    ],
                    onInput: $.onInput,
                    onChange: ($event: any) => {
                      ctx.emit('change', ($event.target as HTMLTextAreaElement).value)
                    },
                    onBlur: ($event: any) => {
                      ctx.emit('blur', $event)
                    },
                    onFocus: ($event: any) => {
                      ctx.emit('focus', $event)
                    },
                  })}
                />
              }
            </div>
          }
          {ctx.props.error ? (
            <p className="components-common-text-area__description input-error-text">
              {ui.text(ctx.props.error)}
            </p>
          ) : ctx.props.hint ? (
            <p className="components-common-text-area__description input-hint">{ui.text(ctx.props.hint)}</p>
          ) : null}
        </div>
      ),
      { handle: exposedHandle },
    )
  },
)
