import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import Icon from '@/components/icons/Icon'
import { useAppStore } from '@/stores/app'
import { useI18n } from '@/i18n'
import './Toast.css'

import * as ui from '@/ui/view'

export default ui.view('Toast', [], [], [], (_ctx) => {
  const { t } = useI18n()

  const appStore = useAppStore()

  const toasts = computed(() => appStore.toasts)

  const getToastIconName = (
    type: string,
  ): 'checkCircle' | 'xCircle' | 'exclamationTriangle' | 'infoCircle' => {
    switch (type) {
      case 'success':
        return 'checkCircle'
      case 'error':
        return 'xCircle'
      case 'warning':
        return 'exclamationTriangle'
      case 'info':
      default:
        return 'infoCircle'
    }
  }

  const getIconColor = (type: string): string => {
    const colors: Record<string, string> = {
      success: 'status-text--success',
      error: 'status-text--danger',
      warning: 'status-text--warning',
      info: 'status-text--info',
    }
    return colors[type] || colors.info
  }

  const getBorderColor = (type: string): string => {
    const colors: Record<string, string> = {
      success: 'toast-success',
      error: 'toast-error',
      warning: 'toast-warning',
      info: 'toast-info',
    }
    return colors[type] || colors.info
  }

  const getProgressBarColor = (type: string): string => {
    const colors: Record<string, string> = {
      success: 'status-fill--success',
      error: 'status-fill--danger',
      warning: 'status-fill--warning',
      info: 'status-fill--info',
    }
    return colors[type] || colors.info
  }

  const removeToast = (id: string) => {
    appStore.hideToast(id)
  }

  const $ = ui.bindings({
    toasts,
    getBorderColor,
    getToastIconName,
    getIconColor,
    removeToast,
    t,
    getProgressBarColor,
  })
  return () => (
    <ui.Portal {...ui.props({ 'data-s-518e0e6d4': '', to: 'body' })}>
      {
        <div data-s-518e0e6d4="" className="toast-stack" aria-live="polite" aria-atomic="true">
          {
            <ui.Transition
              {...ui.props({
                'data-s-518e0e6d4': '',
                enterActiveClass: 'toast-motion toast-motion--enter',
                enterFromClass: 'toast-motion--offscreen',
                enterToClass: 'toast-motion--onscreen',
                leaveActiveClass: 'toast-motion toast-motion--leave',
                leaveFromClass: 'toast-motion--onscreen',
                leaveToClass: 'toast-motion--offscreen',
              })}
            >
              {ui.list($.toasts, (toast) => (
                <div
                  key={toast.id}
                  {...ui.dom({
                    'data-s-518e0e6d4': '',
                    className: ['app-toast', $.getBorderColor(toast.type)],
                  })}
                >
                  {
                    <div data-s-518e0e6d4="" className="app-toast__body">
                      {
                        <div data-s-518e0e6d4="" className="app-toast__row">
                          {
                            <div data-s-518e0e6d4="" className="app-toast__icon">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-518e0e6d4': '',
                                    name: $.getToastIconName(toast.type),
                                    size: 'md',
                                    className: $.getIconColor(toast.type),
                                    'aria-hidden': 'true',
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div data-s-518e0e6d4="" className="app-toast__content">
                              {toast.title ? (
                                <p data-s-518e0e6d4="" className="app-toast__title">
                                  {ui.text(toast.title)}
                                </p>
                              ) : null}
                              {
                                <p
                                  {...ui.dom({
                                    'data-s-518e0e6d4': '',
                                    className: [
                                      'app-toast__message',
                                      toast.title
                                        ? 'app-toast__message--with-title'
                                        : 'app-toast__message--standalone',
                                    ],
                                  })}
                                >
                                  {ui.text(toast.message)}
                                </p>
                              }
                            </div>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-518e0e6d4': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.removeToast(toast.id)
                                },
                                className: 'app-toast__close',
                                'aria-label': $.t('common.closeNotification'),
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-518e0e6d4': '', name: 'x', size: 'sm' })} />}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  }
                  {toast.duration ? (
                    <div data-s-518e0e6d4="" className="app-toast__timer">
                      {
                        <div
                          {...ui.dom({
                            'data-s-518e0e6d4': '',
                            className: ['app-toast__progress', $.getProgressBarColor(toast.type)],
                            style: {
                              animationDuration: `${toast.duration}ms`,
                            },
                          })}
                        />
                      }
                    </div>
                  ) : null}
                </div>
              ))}
            </ui.Transition>
          }
        </div>
      }
    </ui.Portal>
  )
})
