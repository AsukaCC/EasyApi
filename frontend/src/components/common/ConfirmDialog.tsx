import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from './BaseDialog'
import './ConfirmDialog.css'

import * as ui from '@/ui/view'

export default ui.view(
  'ConfirmDialog',
  ['show', 'title', 'message', 'danger'],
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
          'data-s-bc0b30d1d': '',
          show: ctx.props.show,
          title: ctx.props.title,
          width: 'narrow',
          onClose: $.handleCancel,
          slots: {
            footer: () => (
              <div data-s-bc0b30d1d="" className="confirm-dialog__actions">
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-bc0b30d1d': '',
                      variant: 'ghost',
                      onClick: $.handleCancel,
                      type: 'button',
                      className: 'confirm-dialog__button confirm-dialog__button--cancel',
                    })}
                  >
                    {ui.text($.cancelText)}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-bc0b30d1d': '',
                      variant: 'ghost',
                      onClick: $.handleConfirm,
                      type: 'button',
                      className: [
                        'confirm-dialog__button',
                        ctx.props.danger
                          ? 'confirm-dialog__button--danger'
                          : 'confirm-dialog__button--confirm',
                      ],
                    })}
                  >
                    {ui.text($.confirmText)}
                  </LiquidButton>
                }
              </div>
            ),
          },
        })}
      >
        {
          <div data-s-bc0b30d1d="" className="confirm-dialog__content">
            {
              <p data-s-bc0b30d1d="" className="confirm-dialog__message">
                {ui.text(ctx.props.message)}
              </p>
            }
            {ctx.slot('default', { 'data-s-bc0b30d1d': '' })}
          </div>
        }
      </BaseDialog>
    )
  },
)
