import { computed } from '@/ui/state'
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@asukacc/liquid-sc/dialog'
import './BaseDialog.css'

import * as ui from '@/ui/view'

export default ui.view(
  'BaseDialog',
  ['show', 'title', 'width', 'closeOnEscape', 'closeOnClickOutside', 'showCloseButton', 'zIndex'],
  ['onClose'],
  ['show'],
  (ctx) => {
    type DialogWidth = 'narrow' | 'normal' | 'wide' | 'extra-wide' | 'full'

    interface Props {
      show: boolean
      title: string
      width?: DialogWidth
      closeOnEscape?: boolean
      closeOnClickOutside?: boolean
      showCloseButton?: boolean
      zIndex?: number
    }

    interface Emits {
      (e: 'close'): void
    }

    const props = ctx.defaults<Props>({
      width: 'normal',
      closeOnEscape: true,
      closeOnClickOutside: false,
      showCloseButton: true,
      zIndex: 50,
    })

    const emit = ctx.events<Emits>()

    const widthClasses = computed(() => {
      const widths: Record<DialogWidth, string> = {
        narrow: 'sm:max-w-[26rem]',
        normal: 'sm:max-w-[32rem]',
        wide: 'sm:max-w-[42rem]',
        'extra-wide': 'sm:max-w-[54rem]',
        full: 'sm:max-w-[68rem]',
      }
      return widths[props.width]
    })

    const zIndexStyle = computed(() => ({
      zIndex: 500 + ((props.zIndex ?? 50) - 50),
    }))

    const handleOpenChange = (open: boolean, details?: { reason?: string }) => {
      if (open) return
      if (details?.reason === 'escape-key' && !props.closeOnEscape) return
      if (details?.reason === 'outside-press' && !props.closeOnClickOutside) return
      emit('close')
    }

    const $ = ui.bindings({ widthClasses, zIndexStyle, handleOpenChange })
    return () => (
      <Dialog
        open={Boolean(ctx.props.show)}
        disablePointerDismissal={!ctx.props.closeOnClickOutside}
        onOpenChange={(open, details) => $.handleOpenChange(open, details)}
      >
        <DialogContent
          glass={false}
          showCloseButton={ctx.props.showCloseButton}
          style={$.zIndexStyle}
          className={`base-dialog__content w-[calc(100%-2rem)] ${$.widthClasses}`}
        >
          <DialogHeader>
            <DialogTitle className="font-semibold">{ui.text(ctx.props.title)}</DialogTitle>
          </DialogHeader>
          <DialogBody className="base-dialog__body">{ctx.slot('default', {})}</DialogBody>
          {ctx.slots.footer ? <DialogFooter>{ctx.slot('footer', {})}</DialogFooter> : null}
        </DialogContent>
      </Dialog>
    )
  },
)
