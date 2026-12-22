import { shallowRef as handleRef } from '@/ui/state'
import { computed } from '@/ui/state'
import LiquidTextField from './LiquidTextField'

import * as ui from '@/ui/view'

export default ui.view(
  'Input',
  [
    'modelValue',
    'type',
    'label',
    'placeholder',
    'disabled',
    'required',
    'readonly',
    'error',
    'hint',
    'id',
    'autocomplete',
  ],
  ['onUpdateModelValue', 'onChange', 'onBlur', 'onFocus', 'onEnter'],
  [],
  (ctx) => {
    interface Props {
      modelValue: string | number | null | undefined
      type?: string
      label?: string
      placeholder?: string
      disabled?: boolean
      required?: boolean
      readonly?: boolean
      error?: string
      hint?: string
      id?: string
      autocomplete?: string
    }

    const props = ctx.defaults<Props>({
      type: 'text',
      disabled: false,
      required: false,
      readonly: false,
    })

    const emit = ctx.events<{
      (e: 'update:modelValue', value: string): void
      (e: 'change', value: string): void
      (e: 'blur', event: FocusEvent): void
      (e: 'focus', event: FocusEvent): void
      (e: 'enter', event: KeyboardEvent): void
    }>()

    const inputRef = handleRef<React.ComponentRef<typeof LiquidTextField> | null>(null)
    const placeholderText = computed(() => props.placeholder || '')

    const onInput = (event: Event) => {
      const value = (event.target as HTMLInputElement).value
      emit('update:modelValue', value)
    }

    // Expose focus method
    const exposedHandle = ctx.expose({
      focus: () => inputRef.value?.focus(),
      select: () => inputRef.value?.select(),
    })

    const $ = ui.bindings({ placeholderText, onInput })
    return Object.assign(
      () => (
        <div className="components-common-input__panel">
          {ctx.props.label ? (
            <label
              {...ui.dom({ htmlFor: ctx.props.id, className: 'components-common-input__label input-label' })}
            >
              {ui.text(ctx.props.label)}{' '}
              {ctx.props.required ? <span className="components-common-input__text">{'*'}</span> : null}
            </label>
          ) : null}
          {
            <div className="components-common-input__panel-2">
              {ctx.slots.prefix ? (
                <div className="components-common-input__panel-3">{ctx.slot('prefix', {})}</div>
              ) : null}
              {
                <LiquidTextField
                  {...ui.props({
                    id: ctx.props.id,
                    ref: ctx.attach('inputRef', inputRef),
                    type: ctx.props.type,
                    value: ctx.props.modelValue,
                    disabled: ctx.props.disabled,
                    required: ctx.props.required,
                    placeholder: $.placeholderText,
                    autoComplete: ctx.props.autocomplete,
                    readOnly: ctx.props.readonly,
                    'aria-invalid': Boolean(ctx.props.error) || undefined,
                    className: [
                      'components-common-input__field',
                      ctx.slots.prefix ? 'components-common-input__field-2' : '',
                      ctx.slots.suffix ? 'components-common-input__field-3' : '',
                      ctx.props.error ? 'components-common-input__field-4' : '',
                      ctx.props.disabled ? 'components-common-input__field-5' : '',
                    ],
                    onInput: $.onInput,
                    onChange: ($event: any) => {
                      ctx.emit('change', ($event.target as HTMLInputElement).value)
                    },
                    onBlur: ($event: any) => {
                      ctx.emit('blur', $event)
                    },
                    onFocus: ($event: any) => {
                      ctx.emit('focus', $event)
                    },
                    onKeyUp: ui.event(['enter'], ($event: any) => {
                      ctx.emit('enter', $event)
                    }),
                  })}
                />
              }
              {ctx.slots.suffix ? (
                <div className="components-common-input__panel-4">{ctx.slot('suffix', {})}</div>
              ) : null}
            </div>
          }
          {ctx.props.error ? (
            <p className="components-common-input__description input-error-text">
              {ui.text(ctx.props.error)}
            </p>
          ) : ctx.props.hint ? (
            <p className="components-common-input__description input-hint">{ui.text(ctx.props.hint)}</p>
          ) : null}
        </div>
      ),
      { handle: exposedHandle },
    )
  },
)
