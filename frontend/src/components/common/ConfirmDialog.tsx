import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from './BaseDialog'
import './ConfirmDialog.css'

import * as ui from '@/ui/view'

export default ui.view(
  'ConfirmDialog',
  ['show', 'title', 'message', 'confirmText', 'cancelText', 'danger'],
  ['onConfirm', 'onCancel'],
  ['show'],
  (ctx) => {
    const { t } = useI18n()

    interface Props {
      show: boolean
      title: string
      message: string
      confirmText?: string
      cancelText?: string
      danger?: boolean
    }

    interface Emits {
      (e: 'confirm'): void
      (e: 'cancel'): void
    }

    const props = ctx.defaults<Props>({
      danger: false,
    })

    const confirmText = computed(() => props.confirmText || t('common.confirm'))
    const cancelText = computed(() => props.cancelText || t('common.cancel'))

    const emit = ctx.events<Emits>()

    const handleConfirm = () => {
      emit('confirm')
    }

    const handleCancel = () => {
      emit('cancel')
    }

    const $ = ui.bindings({ handleCancel, cancelText, handleConfirm, confirmText })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: ctx.props.title,
          width: 'narrow',
          onClose: $.handleCancel,
          slots: {
            footer: () => (
              <div className="confirm-dialog__actions">
                <LiquidButton type="button" variant="outline" onClick={$.handleCancel}>
                  {ui.text($.cancelText)}
                </LiquidButton>
                <LiquidButton
                  type="button"
                  variant={ctx.props.danger ? 'destructive' : 'default'}
                  onClick={$.handleConfirm}
                >
                  {ui.text($.confirmText)}
                </LiquidButton>
              </div>
            ),
          },
        })}
      >
        <div className="confirm-dialog__content">
          <p className="confirm-dialog__message">{ui.text(ctx.props.message)}</p>
          {ctx.slot('default', {})}
        </div>
      </BaseDialog>
    )
  },
)
