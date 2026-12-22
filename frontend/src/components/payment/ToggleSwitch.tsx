import * as ui from '@/ui/view'
import { LiquidSwitch } from '@/components/liquid'

export default ui.view('ToggleSwitch', ['label', 'checked'], ['onToggle'], ['checked'], (ctx) => {
  ctx.inputs<{ label: string; checked: boolean }>()
  const emit = ctx.events<{ toggle: [] }>()

  const $ = ui.bindings({ emit })
  return () => (
    <label className="inline-flex cursor-pointer items-center gap-2 text-sm text-foreground select-none">
      <LiquidSwitch
        checked={ctx.props.checked}
        aria-label={ctx.props.label}
        onCheckedChange={() => {
          $.emit('toggle')
        }}
      />
      <span>{ui.text(ctx.props.label)}</span>
    </label>
  )
})
