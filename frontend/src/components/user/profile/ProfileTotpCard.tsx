import { LiquidButton } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import { ref, onMounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { totpAPI } from '@/api'
import type { TotpStatus } from '@/types'
import TotpSetupModal from './TotpSetupModal'
import TotpDisableDialog from './TotpDisableDialog'

import * as ui from '@/ui/view'

export default ui.view('ProfileTotpCard', [], [], [], (_ctx) => {
  const { t } = useI18n()

  const loading = ref(true)
  const status = ref<TotpStatus | null>(null)
  const showSetupModal = ref(false)
  const showDisableDialog = ref(false)

  const loadStatus = async () => {
    loading.value = true
    try {
      status.value = await totpAPI.getStatus()
    } catch (error) {
      console.error('Failed to load TOTP status:', error)
    } finally {
      loading.value = false
    }
  }

  const handleSetupSuccess = () => {
    showSetupModal.value = false
    loadStatus()
  }

  const handleDisableSuccess = () => {
    showDisableDialog.value = false
    loadStatus()
  }

  const formatDate = (timestamp: number) => {
    // Backend returns Unix timestamp in seconds, convert to milliseconds
    const date = new Date(timestamp * 1000)
    return formatDateWithOptions(
      date,
      {
        year: 'numeric',
        month: 'long',
        day: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
      },
      undefined,
    )
  }

  onMounted(() => {
    loadStatus()
  })

  const $ = ui.bindings({
    t,
    loading,
    status,
    formatDate,
    showDisableDialog,
    showSetupModal,
    handleSetupSuccess,
    handleDisableSuccess,
  })
  return () => (
    <div className="card">
      {
        <div className="components-user-profile-profile-totp-card__panel">
          {
            <h2 className="components-user-profile-profile-totp-card__heading">
              {ui.text($.t('profile.totp.title'))}
            </h2>
          }
          {
            <p className="components-user-profile-profile-totp-card__description">
              {ui.text($.t('profile.totp.description'))}
            </p>
          }
        </div>
      }
      {
        <div className="components-user-profile-profile-totp-card__panel-2">
          {$.loading ? (
            <div className="components-user-profile-profile-totp-card__panel-3">
              {<div className="components-user-profile-profile-totp-card__panel-4" />}
            </div>
          ) : $.status && !$.status.feature_enabled ? (
            <div className="components-user-profile-profile-totp-card__panel-5">
              {
                <div className="components-user-profile-profile-totp-card__panel-6">
                  {
                    <svg
                      {...ui.dom({
                        className: 'components-user-profile-profile-totp-card__icon',
                        fill: 'none',
                        viewBox: '0 0 24 24',
                        stroke: 'currentColor',
                        strokeWidth: '1.5',
                      })}
                    >
                      {
                        <path
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          d="M12 9v3.75m-9.303 3.376c-.866 1.5.217 3.374 1.948 3.374h14.71c1.73 0 2.813-1.874 1.948-3.374L13.949 3.378c-.866-1.5-3.032-1.5-3.898 0L2.697 16.126zM12 15.75h.007v.008H12v-.008z"
                        />
                      }
                    </svg>
                  }
                </div>
              }
              {
                <div>
                  {
                    <p className="components-user-profile-profile-totp-card__description-2">
                      {ui.text($.t('profile.totp.featureDisabled'))}
                    </p>
                  }
                  {
                    <p className="components-user-profile-profile-totp-card__description-3">
                      {ui.text($.t('profile.totp.featureDisabledHint'))}
                    </p>
                  }
                </div>
              }
            </div>
          ) : $.status?.enabled ? (
            <div className="components-user-profile-profile-totp-card__panel-7">
              {
                <div className="components-user-profile-profile-totp-card__panel-8">
                  {
                    <div className="components-user-profile-profile-totp-card__panel-9">
                      {
                        <svg
                          {...ui.dom({
                            className: 'components-user-profile-profile-totp-card__icon-2',
                            fill: 'none',
                            viewBox: '0 0 24 24',
                            stroke: 'currentColor',
                            strokeWidth: '1.5',
                          })}
                        >
                          {
                            <path
                              strokeLinecap="round"
                              strokeLinejoin="round"
                              d="M9 12.75L11.25 15 15 9.75m-3-7.036A11.959 11.959 0 013.598 6 11.99 11.99 0 003 9.749c0 5.592 3.824 10.29 9 11.623 5.176-1.332 9-6.03 9-11.622 0-1.31-.21-2.571-.598-3.751h-.152c-3.196 0-6.1-1.248-8.25-3.285z"
                            />
                          }
                        </svg>
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <p className="components-user-profile-profile-totp-card__description-4">
                          {ui.text($.t('profile.totp.enabled'))}
                        </p>
                      }
                      {$.status.enabled_at ? (
                        <p className="components-user-profile-profile-totp-card__description-3">
                          {ui.text($.t('profile.totp.enabledAt'))}
                          {': '}
                          {ui.text($.formatDate($.status.enabled_at))}
                        </p>
                      ) : null}
                    </div>
                  }
                </div>
              }
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'ghost',
                    type: 'button',
                    className: 'btn btn-outline-danger',
                    onClick: () => {
                      $.showDisableDialog = true
                    },
                  })}
                >
                  {ui.text($.t('profile.totp.disable'))}
                </LiquidButton>
              }
            </div>
          ) : (
            <div className="components-user-profile-profile-totp-card__panel-7">
              {
                <div className="components-user-profile-profile-totp-card__panel-8">
                  {
                    <div className="components-user-profile-profile-totp-card__panel-6">
                      {
                        <svg
                          {...ui.dom({
                            className: 'components-user-profile-profile-totp-card__icon',
                            fill: 'none',
                            viewBox: '0 0 24 24',
                            stroke: 'currentColor',
                            strokeWidth: '1.5',
                          })}
                        >
                          {
                            <path
                              strokeLinecap="round"
                              strokeLinejoin="round"
                              d="M9 12.75L11.25 15 15 9.75m-3-7.036A11.959 11.959 0 013.598 6 11.99 11.99 0 003 9.749c0 5.592 3.824 10.29 9 11.623 5.176-1.332 9-6.03 9-11.622 0-1.31-.21-2.571-.598-3.751h-.152c-3.196 0-6.1-1.248-8.25-3.285z"
                            />
                          }
                        </svg>
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <p className="components-user-profile-profile-totp-card__description-2">
                          {ui.text($.t('profile.totp.notEnabled'))}
                        </p>
                      }
                      {
                        <p className="components-user-profile-profile-totp-card__description-3">
                          {ui.text($.t('profile.totp.notEnabledHint'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
              {
                <LiquidButton
                  {...ui.props({
                    type: 'button',
                    className: 'btn btn-primary',
                    onClick: () => {
                      $.showSetupModal = true
                    },
                  })}
                >
                  {ui.text($.t('profile.totp.enable'))}
                </LiquidButton>
              }
            </div>
          )}
        </div>
      }
      {
        <ui.Portal {...ui.props({ to: 'body' })}>
          {$.showSetupModal ? (
            <TotpSetupModal
              {...ui.props({
                onClose: () => {
                  $.showSetupModal = false
                },
                onSuccess: $.handleSetupSuccess,
              })}
            />
          ) : null}
          {$.showDisableDialog ? (
            <TotpDisableDialog
              {...ui.props({
                onClose: () => {
                  $.showDisableDialog = false
                },
                onSuccess: $.handleDisableSuccess,
              })}
            />
          ) : null}
        </ui.Portal>
      }
    </div>
  )
})
