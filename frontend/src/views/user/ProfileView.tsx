import { computed, onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { Icon } from '@/components/icons'
import AppLayout from '@/components/layout/AppLayout'
import ProfileBalanceNotifyCard from '@/components/user/profile/ProfileBalanceNotifyCard'
import ProfileInfoCard from '@/components/user/profile/ProfileInfoCard'
import ProfilePasswordForm from '@/components/user/profile/ProfilePasswordForm'
import ProfileTotpCard from '@/components/user/profile/ProfileTotpCard'
import ProfilePasskeyCard from '@/components/user/profile/ProfilePasskeyCard'
import { isWeChatWebOAuthEnabled } from '@/api/auth'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'

import * as ui from '@/ui/view'

export default ui.view('ProfileView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const authStore = useAuthStore()
  const user = computed(() => authStore.user)

  const contactInfo = ref('')
  const balanceLowNotifyEnabled = ref(false)
  const systemDefaultThreshold = ref(0)
  const dingtalkOAuthEnabled = ref(false)
  const wechatOAuthEnabled = ref(false)
  const wechatOAuthOpenEnabled = ref<boolean | undefined>(undefined)
  const wechatOAuthMPEnabled = ref<boolean | undefined>(undefined)
  const oidcOAuthEnabled = ref(false)
  const oidcOAuthProviderName = ref('OIDC')
  const passkeyEnabled = ref(false)

  onMounted(async () => {
    const profileRefresh = authStore.refreshUser().catch((error) => {
      console.error('Failed to refresh profile:', error)
    })

    const settingsLoad = appStore
      .fetchPublicSettings()
      .then((settings) => {
        if (!settings) {
          return
        }
        contactInfo.value = settings.contact_info || ''
        balanceLowNotifyEnabled.value = settings.balance_low_notify_enabled ?? false
        systemDefaultThreshold.value = settings.balance_low_notify_threshold ?? 0
        dingtalkOAuthEnabled.value = settings.dingtalk_oauth_enabled ?? false
        wechatOAuthEnabled.value = isWeChatWebOAuthEnabled(settings)
        wechatOAuthOpenEnabled.value =
          typeof settings.wechat_oauth_open_enabled === 'boolean'
            ? settings.wechat_oauth_open_enabled
            : undefined
        wechatOAuthMPEnabled.value =
          typeof settings.wechat_oauth_mp_enabled === 'boolean' ? settings.wechat_oauth_mp_enabled : undefined
        oidcOAuthEnabled.value = settings.oidc_oauth_enabled ?? false
        oidcOAuthProviderName.value = settings.oidc_oauth_provider_name || 'OIDC'
        passkeyEnabled.value = settings.passkey_enabled === true
      })
      .catch((error) => {
        console.error('Failed to load settings:', error)
      })

    await Promise.all([profileRefresh, settingsLoad])
  })

  const $ = ui.bindings({
    user,
    dingtalkOAuthEnabled,
    oidcOAuthEnabled,
    oidcOAuthProviderName,
    wechatOAuthEnabled,
    wechatOAuthOpenEnabled,
    wechatOAuthMPEnabled,
    t,
    contactInfo,
    systemDefaultThreshold,
    balanceLowNotifyEnabled,
    passkeyEnabled,
  })
  return () => (
    <AppLayout>
      {
        <div data-testid="profile-shell" className="page-stack page-stack--medium">
          {
            <ProfileInfoCard
              {...ui.props({
                user: $.user,
                dingtalkEnabled: $.dingtalkOAuthEnabled,
                oidcEnabled: $.oidcOAuthEnabled,
                oidcProviderName: $.oidcOAuthProviderName,
                wechatEnabled: $.wechatOAuthEnabled,
                wechatOpenEnabled: $.wechatOAuthOpenEnabled,
                wechatMpEnabled: $.wechatOAuthMPEnabled,
              })}
            />
          }
          {$.contactInfo ? (
            <div className="views-user-profile-view__panel-2 card-body card">
              {
                <div className="views-user-profile-view__panel-3">
                  {
                    <div className="views-user-profile-view__panel-4">
                      {<Icon {...ui.props({ name: 'chat', size: 'lg' })} />}
                    </div>
                  }
                  {
                    <div>
                      {
                        <h3 className="views-user-profile-view__heading">
                          {ui.text($.t('common.contactSupport'))}
                        </h3>
                      }
                      {<p className="views-user-profile-view__description">{ui.text($.contactInfo)}</p>}
                    </div>
                  }
                </div>
              }
            </div>
          ) : null}
          {<ProfilePasswordForm />}
          {$.user && $.balanceLowNotifyEnabled ? (
            <ProfileBalanceNotifyCard
              {...ui.props({
                enabled: $.user.balance_notify_enabled ?? true,
                threshold: $.user.balance_notify_threshold,
                extraEmails: $.user.balance_notify_extra_emails ?? [],
                systemDefaultThreshold: $.systemDefaultThreshold,
                userEmail: $.user.email,
              })}
            />
          ) : null}
          {<ProfileTotpCard />}
          {<ProfilePasskeyCard {...ui.props({ enabled: $.passkeyEnabled })} />}
        </div>
      }
    </AppLayout>
  )
})
