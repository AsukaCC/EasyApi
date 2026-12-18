import { LiquidButton } from '@/components/liquid'
import { computed, onMounted } from '@/ui/state'
import { useRoute } from '@/router/navigation'
import { useI18n } from '@/i18n'
import { resolveWeChatOAuthStart, type OAuthLoginStart } from '@/api/auth'
import { useAppStore } from '@/stores'
import { resolveAffiliateReferralCode, storeOAuthAffiliateCode } from '@/utils/oauthAffiliate'

import * as ui from '@/ui/view'

export default ui.view(
  'WechatOAuthSection',
  ['disabled', 'affCode', 'promoCode', 'showDivider'],
  ['onStart'],
  ['disabled'],
  (ctx) => {
    const props = ctx.defaults<{
      disabled?: boolean
      affCode?: string
      promoCode?: string
      showDivider?: boolean
    }>({
      showDivider: true,
    })
    const emit = ctx.events<{
      start: [request: OAuthLoginStart]
    }>()

    const appStore = useAppStore()
    const route = useRoute()
    const { t, locale } = useI18n()
    const providerName = computed(() => t('auth.wechatProviderName'))

    function localizeWeChatHint(zh: string, en: string): string {
      return locale.value.startsWith('zh') ? zh : en
    }

    const resolvedStart = computed(() => resolveWeChatOAuthStart(appStore.cachedPublicSettings))
    const buttonDisabled = computed(() => props.disabled || resolvedStart.value.mode === null)
    const disabledHint = computed(() => {
      if (props.disabled) {
        return ''
      }
      switch (resolvedStart.value.unavailableReason) {
        case 'external_browser_required':
          return t('auth.oauthFlow.wechatSystemBrowserOnly')
        case 'wechat_browser_required':
          return t('auth.oauthFlow.wechatBrowserOnly')
        case 'native_app_required':
          return localizeWeChatHint(
            '当前仅配置微信移动应用登录，需要在原生 App 中通过微信 SDK 发起授权。',
            'This site only has WeChat mobile app login configured. Continue from the native app through the WeChat SDK.',
          )
        case 'not_configured':
          return t('auth.oauthFlow.wechatNotConfigured')
        default:
          return ''
      }
    })

    onMounted(() => {
      if (!appStore.cachedPublicSettings && !appStore.publicSettingsLoaded) {
        appStore.fetchPublicSettings()
      }
    })

    function startLogin(): void {
      if (buttonDisabled.value || !resolvedStart.value.mode) {
        return
      }
      const redirectTo = (route.query.redirect as string) || '/dashboard'
      storeOAuthAffiliateCode(
        resolveAffiliateReferralCode(props.affCode, route.query.aff, route.query.aff_code),
      )
      const mode = resolvedStart.value.mode
      const params: Record<string, string> = { mode, redirect: redirectTo }
      const promoCode = props.promoCode?.trim()
      if (promoCode) {
        params.promo_code = promoCode
      }
      emit('start', {
        provider: 'wechat',
        params,
      })
    }

    const $ = ui.bindings({ buttonDisabled, startLogin, t, providerName, disabledHint })
    return () => (
      <div className="components-auth-wechat-oauth-section__panel">
        {
          <LiquidButton
            {...ui.props({
              variant: 'outline',
              type: 'button',
              disabled: $.buttonDisabled,
              className: 'components-auth-wechat-oauth-section__action btn btn-secondary',
              onClick: $.startLogin,
            })}
          >
            {<span className="components-auth-wechat-oauth-section__text">{' W '}</span>}{' '}
            {ui.text(
              $.t('auth.oidc.signIn', {
                providerName: $.providerName,
              }),
            )}
          </LiquidButton>
        }
        {$.disabledHint ? (
          <p data-testid="wechat-oauth-hint" className="components-auth-wechat-oauth-section__description">
            {ui.text($.disabledHint)}
          </p>
        ) : null}
        {ctx.props.showDivider ? (
          <div className="components-auth-wechat-oauth-section__panel-2">
            {<div className="components-auth-wechat-oauth-section__panel-3" />}
            {
              <span className="components-auth-wechat-oauth-section__text-2">
                {ui.text($.t('auth.oauthOrContinue'))}
              </span>
            }
            {<div className="components-auth-wechat-oauth-section__panel-3" />}
          </div>
        ) : null}
      </div>
    )
  },
)
