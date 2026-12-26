import { createPortal } from 'react-dom'
import { observer } from 'mobx-react-lite'
import { LiquidButton } from '@/components/liquid'
import Icon from '@/components/icons/Icon'
import { useAppStore } from '@/stores/app'
import { useI18n } from '@/i18n'
import type { ToastType } from '@/types'

const appearance = {
  success: ['checkCircle', 'status-text--success'],
  error: ['xCircle', 'status-text--danger'],
  warning: ['exclamationTriangle', 'status-text--warning'],
  info: ['infoCircle', 'status-text--info'],
} as const satisfies Record<ToastType, readonly [string, string]>

export default observer(function Toast() {
  const { t } = useI18n()
  const app = useAppStore()

  return createPortal(
    <div className="toast-stack" aria-live="polite" aria-relevant="additions">
      {app.toasts.map(toast => {
        const [icon, color] = appearance[toast.type]
        return (
          <div key={toast.id} className="app-toast">
            <Icon name={icon} size="sm" className={color} aria-hidden />
            <div className="min-w-0 text-sm leading-5 wrap-anywhere">
              {toast.title && <p className="font-medium">{toast.title}</p>}
              <p className={toast.title ? 'text-muted-foreground' : undefined}>{toast.message}</p>
            </div>
            <LiquidButton type="button" size="icon-sm" variant="ghost" glass={false}
              className="text-muted-foreground" aria-label={t('common.closeNotification')}
              onClick={() => app.hideToast(toast.id)}>
              <Icon name="x" size="sm" aria-hidden />
            </LiquidButton>
          </div>
        )
      })}
    </div>,
    document.body,
  )
})
