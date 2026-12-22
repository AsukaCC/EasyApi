import { LiquidButton, LiquidInput } from '@/components/liquid'
import { ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { userAPI } from '@/api'
import { extractApiErrorMessage } from '@/utils/apiError'

import * as ui from '@/ui/view'

export default ui.view('ProfilePasswordForm', ['embedded'], [], [], (ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const props = ctx.defaults<{
    embedded?: boolean
  }>({
    embedded: false,
  })

  const loading = ref(false)
  const form = ref({
    old_password: '',
    new_password: '',
    confirm_password: '',
  })

  const handleChangePassword = async () => {
    if (form.value.new_password !== form.value.confirm_password) {
      appStore.showError(t('profile.passwordsNotMatch'))
      return
    }

    if (form.value.new_password.length < 8) {
      appStore.showError(t('profile.passwordTooShort'))
      return
    }

    loading.value = true
    try {
      await userAPI.changePassword(form.value.old_password, form.value.new_password)
      form.value = { old_password: '', new_password: '', confirm_password: '' }
      appStore.showSuccess(t('profile.passwordChangeSuccess'))
    } catch (error: unknown) {
      appStore.showError(extractApiErrorMessage(error, t('profile.passwordChangeFailed')))
    } finally {
      loading.value = false
    }
  }

  const $ = ui.bindings({ props, t, handleChangePassword, form, loading })
  return () => (
    <div
      {...ui.dom({
        className: $.props.embedded ? 'components-user-profile-profile-password-form__form' : 'card',
      })}
    >
      {!$.props.embedded ? (
        <div className="components-user-profile-profile-password-form__panel">
          {
            <h2 className="components-user-profile-profile-password-form__heading">
              {ui.text($.t('profile.changePassword'))}
            </h2>
          }
        </div>
      ) : null}
      {
        <div {...ui.dom({ className: $.props.embedded ? '' : 'px-6 py-6' })}>
          {
            <form
              {...ui.dom({
                onSubmit: ui.event(['prevent'], $.handleChangePassword),
                className: 'components-user-profile-profile-password-form__form',
              })}
            >
              {$.props.embedded ? (
                <div>
                  {
                    <p className="components-user-profile-profile-password-form__description">
                      {ui.text($.t('profile.changePassword'))}
                    </p>
                  }
                </div>
              ) : null}
              {
                <div>
                  {
                    <label htmlFor="old_password" className="input-label">
                      {ui.text($.t('profile.currentPassword'))}
                    </label>
                  }
                  {
                    <LiquidInput passwordToggle={false}
                      {...ui.dom(
                        {
                          id: 'old_password',
                          type: 'password',
                          required: true,
                          autoComplete: 'current-password',
                          className: 'input',
                        },
                        ui.control(
                          'input',
                          'password',
                          $.form.old_password,
                          ($next: any) => {
                            $.form.old_password = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                </div>
              }
              {
                <div>
                  {
                    <label htmlFor="new_password" className="input-label">
                      {ui.text($.t('profile.newPassword'))}
                    </label>
                  }
                  {
                    <LiquidInput passwordToggle={false}
                      {...ui.dom(
                        {
                          id: 'new_password',
                          type: 'password',
                          required: true,
                          autoComplete: 'new-password',
                          className: 'input',
                        },
                        ui.control(
                          'input',
                          'password',
                          $.form.new_password,
                          ($next: any) => {
                            $.form.new_password = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {<p className="input-hint">{ui.text($.t('profile.passwordHint'))}</p>}
                </div>
              }
              {
                <div>
                  {
                    <label htmlFor="confirm_password" className="input-label">
                      {ui.text($.t('profile.confirmNewPassword'))}
                    </label>
                  }
                  {
                    <LiquidInput passwordToggle={false}
                      {...ui.dom(
                        {
                          id: 'confirm_password',
                          type: 'password',
                          required: true,
                          autoComplete: 'new-password',
                          className: 'input',
                        },
                        ui.control(
                          'input',
                          'password',
                          $.form.confirm_password,
                          ($next: any) => {
                            $.form.confirm_password = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                </div>
              }
              {
                <div className="components-user-profile-profile-password-form__panel-2">
                  {
                    <LiquidButton
                      {...ui.props({ type: 'submit', disabled: $.loading, className: '' })}
                    >
                      {ui.text(
                        $.loading ? $.t('profile.changingPassword') : $.t('profile.changePasswordButton'),
                      )}
                    </LiquidButton>
                  }
                </div>
              }
            </form>
          }
        </div>
      }
    </div>
  )
})
