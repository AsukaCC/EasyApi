import * as ui from '@/ui/view'

export default ui.view('ToggleSwitch', ['label', 'checked'], ['onToggle'], ['checked'], (ctx) => {
  ctx.inputs<{ label: string; checked: boolean }>()
  const emit = ctx.events<{ toggle: [] }>()

  const $ = ui.bindings({ emit })
  return () => (
    <label className="components-payment-toggle-switch__label">
      {<span className="components-payment-toggle-switch__text">{ui.text(ctx.props.label)}</span>}
      {
        <button
          {...ui.dom({
            type: 'button',
            role: 'switch',
            'aria-checked': ctx.props.checked,
            onClick: () => {
              $.emit('toggle')
            },
            className: [
              'components-payment-toggle-switch__action',
              ctx.props.checked
                ? 'components-payment-toggle-switch__action-2'
                : 'components-payment-toggle-switch__action-3',
            ],
          })}
        >
          {
            <span
              {...ui.dom({
                className: [
                  'components-payment-toggle-switch__text-2',
                  ctx.props.checked ? 'toggle-thumb--on' : 'components-payment-toggle-switch__text-3',
                ],
              })}
            />
          }
        </button>
      }
    </label>
  )
})
