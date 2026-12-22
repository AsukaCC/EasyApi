import { LiquidButton, LiquidInput } from '@/components/liquid'
import { ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAuthStore } from '@/stores/auth'
import { useAppStore } from '@/stores/app'
import { userAPI } from '@/api'
import { extractApiErrorMessage } from '@/utils/apiError'

import * as ui from '@/ui/view'

export default ui.view('ProfileEditForm', ['initialUsername', 'embedded'], [], [], (ctx) => {
  const props = ctx.defaults<{
    initialUsername: string
    embedded?: boolean
  }>({
    embedded: false,
  })

  const { t } = useI18n()
  const authStore = useAuthStore()
  const appStore = useAppStore()

  const username = ref(props.initialUsername)
  let savedUsername = props.initialUsername
  const loading = ref(false)

  watch(
    () => props.initialUsername,
    (val) => {
      if (username.value === savedUsername) username.value = val
      savedUsername = val
    },
  )

  const handleUpdateProfile = async () => {
    if (!username.value.trim()) {
      appStore.showError(t('profile.usernameRequired'))
      return
    }

    loading.value = true
    const submittedUsername = username.value
    try {
      const updatedUser = await userAPI.updateProfile({
        username: submittedUsername,
      })
      if (username.value === submittedUsername) username.value = updatedUser.username
      savedUsername = updatedUser.username
      authStore.user = updatedUser
      appStore.showSuccess(t('profile.updateSuccess'))
    } catch (error: unknown) {
      appStore.showError(extractApiErrorMessage(error, t('profile.updateFailed')))
    } finally {
      loading.value = false
    }
  }

  const $ = ui.bindings({ props, t, handleUpdateProfile, username, loading })
  return () => (
    <div
      {...ui.dom({
        className: $.props.embedded ? 'components-user-profile-profile-edit-form__form' : 'card',
      })}
    >
      {!$.props.embedded ? (
        <div className="components-user-profile-profile-edit-form__panel">
          {
            <h2 className="components-user-profile-profile-edit-form__heading">
              {ui.text($.t('profile.editProfile'))}
            </h2>
          }
        </div>
      ) : null}
      {
        <div {...ui.dom({ className: $.props.embedded ? '' : 'px-6 py-6' })}>
          {
            <form
              {...ui.dom({
                onSubmit: ui.event(['prevent'], $.handleUpdateProfile),
                className: 'components-user-profile-profile-edit-form__form',
              })}
            >
              {$.props.embedded ? (
                <div>
                  {
                    <p className="components-user-profile-profile-edit-form__description">
                      {ui.text($.t('profile.editProfile'))}
                    </p>
                  }
                </div>
              ) : null}
              {
                <div>
                  {
                    <label htmlFor="username" className="input-label">
                      {ui.text($.t('profile.username'))}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          id: 'username',
                          type: 'text',
                          className: 'input',
                          placeholder: $.t('profile.enterUsername'),
                        },
                        ui.control(
                          'input',
                          'text',
                          $.username,
                          ($next: any) => {
                            $.username = $next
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
                <div className="components-user-profile-profile-edit-form__panel-2">
                  {
                    <LiquidButton
                      {...ui.props({ type: 'submit', disabled: $.loading, className: '' })}
                    >
                      {ui.text($.loading ? $.t('profile.updating') : $.t('profile.updateProfile'))}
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
