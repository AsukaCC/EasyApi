import { LiquidButton } from '@/components/liquid'
import { computed, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRoute } from '@/router/navigation'
import {
  hasExplicitWeChatOAuthCapabilities,
  resolveWeChatOAuthStartStrict,
  type WeChatOAuthPublicSettings,
} from '@/api/auth'
import { bindEmailIdentity, sendEmailBindingCode, startOAuthBinding, unbindAuthIdentity } from '@/api/user'
import Icon from '@/components/icons/Icon'
import { useAppStore, useAuthStore } from '@/stores'
import type { User, UserAuthBindingStatus, UserAuthProvider } from '@/types'

import * as ui from '@/ui/view'

export default ui.view(
  'ProfileIdentityBindingsSection',
  [
    'user',
    'dingtalkEnabled',
    'oidcEnabled',
    'oidcProviderName',
    'wechatEnabled',
    'wechatOpenEnabled',
    'wechatMpEnabled',
    'embedded',
  ],
  [],
  [],
  (ctx) => {
    type BindableProvider = Exclude<UserAuthProvider, 'email'>

    const props = ctx.defaults<{
      user: User | null
      dingtalkEnabled?: boolean
      oidcEnabled?: boolean
      oidcProviderName?: string
      wechatEnabled?: boolean
      wechatOpenEnabled?: boolean
      wechatMpEnabled?: boolean
      embedded?: boolean
      compact?: boolean
    }>({
      dingtalkEnabled: false,
      oidcEnabled: false,
      oidcProviderName: 'OIDC',
      wechatEnabled: false,
      wechatOpenEnabled: undefined,
      wechatMpEnabled: undefined,
      embedded: false,
      compact: false,
    })

    const { t } = useI18n()
    const route = useRoute()
    const appStore = useAppStore()
    const authStore = useAuthStore()

    const localUser = ref<User | null>(null)
    const isSendingEmailCode = ref(false)
    const isBindingEmail = ref(false)
    const isEmailBindingFormDirty = ref(false)
    const isEmailFormExpanded = ref(!props.compact)
    const unbindingProvider = ref<BindableProvider | null>(null)
    const emailBindingForm = reactive({
      email: '',
      verifyCode: '',
      password: '',
    })

    function resetEmailBindingForm(user: User | null): void {
      emailBindingForm.email =
        typeof user?.email === 'string' && !user.email.endsWith('.invalid') ? user.email : ''
      emailBindingForm.verifyCode = ''
      emailBindingForm.password = ''
      isEmailBindingFormDirty.value = false
    }

    watch(
      () => props.user,
      (user, previousUser) => {
        localUser.value = null
        // Profile polling must not overwrite an in-progress email verification flow.
        if (user?.id !== previousUser?.id || !isEmailBindingFormDirty.value) {
          resetEmailBindingForm(user)
        }
      },
      { immediate: true },
    )

    watch(
      () => props.compact,
      (value) => {
        if (!value) {
          isEmailFormExpanded.value = true
        }
      },
      { immediate: true },
    )

    const currentUser = computed(() => localUser.value ?? props.user)
    const compact = computed(() => props.compact)
    const rowClass = computed(() =>
      props.embedded
        ? compact.value
          ? 'components-user-profile-profile-identity-bindings-section__state'
          : 'components-user-profile-profile-identity-bindings-section__state-2'
        : 'components-user-profile-profile-identity-bindings-section__state-3',
    )
    const emailBound = computed(() => getBindingStatus('email'))
    const showEmailForm = computed(() => !compact.value || isEmailFormExpanded.value)
    const emailPasswordPlaceholder = computed(() =>
      emailBound.value
        ? t('profile.authBindings.replaceEmailPasswordPlaceholder')
        : t('profile.authBindings.passwordPlaceholder'),
    )
    const emailSubmitActionLabel = computed(() =>
      emailBound.value
        ? t('profile.authBindings.confirmEmailReplaceAction')
        : t('profile.authBindings.confirmEmailBindAction'),
    )
    const legacyBindingNoteKeys: Record<string, string> = {
      'Primary account email is managed from the profile form.':
        'profile.authBindings.notes.emailManagedFromProfile',
      'You can unbind this sign-in method.': 'profile.authBindings.notes.canUnbind',
      'Bind another sign-in method before unbinding.': 'profile.authBindings.notes.bindAnotherBeforeUnbind',
    }

    function resolveLegacyCompatibleWeChatSettings(settings: WeChatOAuthPublicSettings | null | undefined):
      | (WeChatOAuthPublicSettings & {
          wechat_oauth_open_enabled: boolean
          wechat_oauth_mp_enabled: boolean
        })
      | null {
      if (!settings) {
        return null
      }

      if (hasExplicitWeChatOAuthCapabilities(settings)) {
        return settings
      }

      if (typeof settings.wechat_oauth_enabled !== 'boolean') {
        return null
      }

      return {
        ...settings,
        wechat_oauth_open_enabled: settings.wechat_oauth_enabled,
        wechat_oauth_mp_enabled: settings.wechat_oauth_enabled,
      }
    }

    const wechatOAuthSettings = computed<WeChatOAuthPublicSettings | null>(() => {
      const cachedSettings = resolveLegacyCompatibleWeChatSettings(appStore.cachedPublicSettings)
      if (cachedSettings) {
        return cachedSettings
      }

      return resolveLegacyCompatibleWeChatSettings({
        wechat_oauth_enabled: props.wechatEnabled,
        wechat_oauth_open_enabled: props.wechatOpenEnabled,
        wechat_oauth_mp_enabled: props.wechatMpEnabled,
      })
    })

    const resolvedWeChatBinding = computed(() => resolveWeChatOAuthStartStrict(wechatOAuthSettings.value))

    function normalizeBindingStatus(binding: boolean | UserAuthBindingStatus | undefined): boolean | null {
      if (typeof binding === 'boolean') {
        return binding
      }
      if (!binding) {
        return null
      }
      if (typeof binding.bound === 'boolean') {
        return binding.bound
      }
      return Boolean(binding.provider_subject || binding.issuer || binding.provider_key)
    }

    function getBindingStatus(provider: UserAuthProvider): boolean {
      return getBindingStatusForUser(currentUser.value, provider)
    }

    function getBindingStatusForUser(user: User | null | undefined, provider: UserAuthProvider): boolean {
      if (provider === 'email') {
        if (typeof user?.email_bound === 'boolean') {
          return user.email_bound
        }
        const nested = user?.auth_bindings?.email ?? user?.identity_bindings?.email
        const normalized = normalizeBindingStatus(nested)
        return normalized ?? false
      }

      const directFlag = user?.[`${provider}_bound` as keyof User]
      if (typeof directFlag === 'boolean') {
        return directFlag
      }

      const nested = user?.auth_bindings?.[provider] ?? user?.identity_bindings?.[provider]
      const normalized = normalizeBindingStatus(nested)
      return normalized ?? false
    }

    function getBindingDetails(provider: UserAuthProvider): UserAuthBindingStatus | null {
      const binding =
        currentUser.value?.auth_bindings?.[provider] ?? currentUser.value?.identity_bindings?.[provider]
      if (!binding || typeof binding === 'boolean') {
        return null
      }
      return binding
    }

    function getDisplayableEmail(user: User | null | undefined): string {
      const email = user?.email?.trim() || ''
      if (!email) {
        return ''
      }
      if (email.endsWith('.invalid') && !getBindingStatusForUser(user, 'email')) {
        return ''
      }
      return email
    }

    function isProviderEnabledForBinding(provider: BindableProvider): boolean {
      if (provider === 'dingtalk') {
        return props.dingtalkEnabled
      }
      if (provider === 'oidc') {
        return props.oidcEnabled
      }
      return resolvedWeChatBinding.value.mode !== null
    }

    const providerItems = computed(() => [
      {
        provider: 'email' as const,
        label: t('profile.authBindings.providers.email'),
        bound: getBindingStatus('email'),
        canBind: false,
        canUnbind: false,
        details: getBindingDetails('email'),
      },
      {
        provider: 'dingtalk' as const,
        label: t('profile.authBindings.providers.dingtalk'),
        bound: getBindingStatus('dingtalk'),
        canBind:
          !getBindingStatus('dingtalk') &&
          isProviderEnabledForBinding('dingtalk') &&
          (getBindingDetails('dingtalk')?.can_bind ?? true),
        canUnbind: Boolean(getBindingStatus('dingtalk') && getBindingDetails('dingtalk')?.can_unbind),
        details: getBindingDetails('dingtalk'),
      },
      {
        provider: 'oidc' as const,
        label: t('profile.authBindings.providers.oidc', { providerName: props.oidcProviderName }),
        bound: getBindingStatus('oidc'),
        canBind:
          !getBindingStatus('oidc') &&
          isProviderEnabledForBinding('oidc') &&
          (getBindingDetails('oidc')?.can_bind ?? true),
        canUnbind: Boolean(getBindingStatus('oidc') && getBindingDetails('oidc')?.can_unbind),
        details: getBindingDetails('oidc'),
      },
      {
        provider: 'wechat' as const,
        label: t('profile.authBindings.providers.wechat'),
        bound: getBindingStatus('wechat'),
        canBind:
          !getBindingStatus('wechat') &&
          isProviderEnabledForBinding('wechat') &&
          (getBindingDetails('wechat')?.can_bind ?? true),
        canUnbind: Boolean(getBindingStatus('wechat') && getBindingDetails('wechat')?.can_unbind),
        details: getBindingDetails('wechat'),
      },
    ])

    function providerInitial(provider: UserAuthProvider): string {
      if (provider === 'dingtalk') {
        return 'D'
      }
      if (provider === 'wechat') {
        return 'W'
      }
      if (provider === 'oidc') {
        return 'O'
      }
      return 'E'
    }

    function providerIconClass(provider: UserAuthProvider): string {
      if (provider === 'dingtalk') {
        return 'components-user-profile-profile-identity-bindings-section__state-5'
      }
      if (provider === 'wechat') {
        return 'components-user-profile-profile-identity-bindings-section__state-6'
      }
      if (provider === 'oidc') {
        return 'components-user-profile-profile-identity-bindings-section__state-7'
      }
      return 'components-user-profile-profile-identity-bindings-section__state-8'
    }

    function providerSummary(provider: UserAuthProvider): string {
      if (provider === 'email') {
        return getDisplayableEmail(currentUser.value)
      }
      return ''
    }

    function bindingCountLabel(details: UserAuthBindingStatus | null): string {
      if (!details || typeof details.bound_count !== 'number' || details.bound_count <= 1) {
        return ''
      }
      return t('profile.authBindings.boundCount', { count: details.bound_count })
    }

    function bindingNote(details: UserAuthBindingStatus | null): string {
      if (!details) {
        return ''
      }

      const noteKey = details.note_key?.trim() || legacyBindingNoteKeys[details.note?.trim() || ''] || ''
      if (noteKey) {
        const translated = t(noteKey)
        if (translated !== noteKey) {
          return translated
        }
      }

      return details.note?.trim() || ''
    }

    function hasBindingDetails(provider: UserAuthProvider, details: UserAuthBindingStatus | null): boolean {
      if (!details) {
        return false
      }

      const showsProviderIdentityDetails =
        provider !== 'email' && Boolean(details.display_name || details.subject_hint)

      return Boolean(showsProviderIdentityDetails || bindingCountLabel(details) || bindingNote(details))
    }

    function toggleEmailForm(): void {
      isEmailFormExpanded.value = !isEmailFormExpanded.value
    }

    function startBinding(provider: UserAuthProvider): void {
      if (provider === 'email') {
        return
      }
      startOAuthBinding(provider, {
        redirectTo: route.fullPath || '/profile',
        wechatOAuthSettings: provider === 'wechat' ? wechatOAuthSettings.value : null,
      })
    }

    function applyUpdatedUser(user: User): void {
      localUser.value = user
      authStore.user = user
    }

    async function handleUnbind(provider: BindableProvider, providerLabel: string): Promise<void> {
      unbindingProvider.value = provider
      try {
        const user = await unbindAuthIdentity(provider)
        applyUpdatedUser(user)
        appStore.showSuccess(t('profile.authBindings.unbindSuccess', { providerName: providerLabel }))
      } catch (error) {
        appStore.showError((error as { message?: string }).message || t('common.tryAgain'))
      } finally {
        unbindingProvider.value = null
      }
    }

    function handleUnbindForItem(provider: UserAuthProvider, providerLabel: string): void {
      if (provider === 'email') {
        return
      }
      void handleUnbind(provider, providerLabel)
    }

    function validateEmailBindingForm(requireCode: boolean): boolean {
      if (!emailBindingForm.email) {
        appStore.showError(t('auth.emailRequired'))
        return false
      }
      if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(emailBindingForm.email)) {
        appStore.showError(t('auth.invalidEmail'))
        return false
      }
      if (requireCode && !emailBindingForm.verifyCode) {
        appStore.showError(t('auth.codeRequired'))
        return false
      }
      if (requireCode && !emailBindingForm.password) {
        appStore.showError(t('auth.passwordRequired'))
        return false
      }
      if (requireCode && !emailBound.value && emailBindingForm.password.length < 6) {
        appStore.showError(t('auth.passwordMinLength'))
        return false
      }
      return true
    }

    async function sendEmailCode(): Promise<void> {
      if (!validateEmailBindingForm(false)) {
        return
      }

      isEmailBindingFormDirty.value = true
      isSendingEmailCode.value = true
      try {
        await sendEmailBindingCode(emailBindingForm.email)
        appStore.showSuccess(t('profile.authBindings.codeSentTo', { email: emailBindingForm.email }))
      } catch (error) {
        appStore.showError((error as { message?: string }).message || t('auth.sendCodeFailed'))
      } finally {
        isSendingEmailCode.value = false
      }
    }

    async function bindEmail(): Promise<void> {
      if (!validateEmailBindingForm(true)) {
        return
      }

      isEmailBindingFormDirty.value = true
      isBindingEmail.value = true
      try {
        const user = await bindEmailIdentity({
          email: emailBindingForm.email,
          verify_code: emailBindingForm.verifyCode,
          password: emailBindingForm.password,
        })
        const replacingBoundEmail = emailBound.value
        applyUpdatedUser(user)
        resetEmailBindingForm(user)
        if (compact.value) {
          isEmailFormExpanded.value = false
        }
        appStore.showSuccess(
          replacingBoundEmail
            ? t('profile.authBindings.replaceSuccess')
            : t('profile.authBindings.bindSuccess'),
        )
      } catch (error) {
        appStore.showError((error as { message?: string }).message || t('common.tryAgain'))
      } finally {
        isBindingEmail.value = false
      }
    }

    const $ = ui.bindings({
      props,
      t,
      providerItems,
      rowClass,
      providerIconClass,
      providerInitial,
      providerSummary,
      bindingCountLabel,
      bindingNote,
      hasBindingDetails,
      isSendingEmailCode,
      isBindingEmail,
      isEmailBindingFormDirty,
      emailBindingForm,
      sendEmailCode,
      emailPasswordPlaceholder,
      bindEmail,
      emailSubmitActionLabel,
      showEmailForm,
      toggleEmailForm,
      compact,
      startBinding,
      unbindingProvider,
      handleUnbindForItem,
    })
    return () => (
      <div
        {...ui.dom({
          className: $.props.embedded
            ? 'components-user-profile-profile-identity-bindings-section__panel-10'
            : 'components-user-profile-profile-identity-bindings-section__panel-11 card',
        })}
      >
        {!$.props.embedded ? (
          <div className="components-user-profile-profile-identity-bindings-section__panel">
            {
              <h2 className="components-user-profile-profile-identity-bindings-section__heading">
                {ui.text($.t('profile.authBindings.title'))}
              </h2>
            }
            {
              <p className="components-user-profile-profile-identity-bindings-section__description">
                {ui.text($.t('profile.authBindings.description'))}
              </p>
            }
          </div>
        ) : null}
        {
          <div
            {...ui.dom({
              className: $.props.embedded
                ? 'components-user-profile-profile-identity-bindings-section__panel-10'
                : 'components-user-profile-profile-identity-bindings-section__panel-12',
            })}
          >
            {$.props.embedded ? (
              <div>
                {
                  <p className="components-user-profile-profile-identity-bindings-section__description-2">
                    {ui.text($.t('profile.authBindings.title'))}
                  </p>
                }
                {
                  <p className="components-user-profile-profile-identity-bindings-section__description">
                    {ui.text($.t('profile.authBindings.description'))}
                  </p>
                }
              </div>
            ) : null}
            {ui.list($.providerItems, (item) => (
              <div key={item.provider} {...ui.dom({ className: $.rowClass })}>
                {
                  <div className="components-user-profile-profile-identity-bindings-section__panel-2">
                    {
                      <div className="components-user-profile-profile-identity-bindings-section__panel-3">
                        {
                          <div
                            {...ui.dom({
                              className: [
                                $.providerIconClass(item.provider),
                                'components-user-profile-profile-identity-bindings-section__panel-4',
                              ],
                            })}
                          >
                            {item.provider === 'email' ? (
                              <Icon
                                {...ui.props({
                                  name: 'mail',
                                  size: 'sm',
                                  className:
                                    'components-user-profile-profile-identity-bindings-section__icon',
                                })}
                              />
                            ) : (
                              <span>{ui.text($.providerInitial(item.provider))}</span>
                            )}
                          </div>
                        }
                        {
                          <div className="components-user-profile-profile-identity-bindings-section__panel-5">
                            {
                              <div className="components-user-profile-profile-identity-bindings-section__panel-6">
                                {
                                  <h3 className="components-user-profile-profile-identity-bindings-section__heading-2">
                                    {ui.text(item.label)}
                                  </h3>
                                }
                                {
                                  <span
                                    {...ui.dom({
                                      'data-testid': `profile-binding-${item.provider}-status`,
                                      className: ['badge', item.bound ? 'badge-success' : 'badge-gray'],
                                    })}
                                  >
                                    {ui.text(
                                      item.bound
                                        ? $.t('profile.authBindings.status.bound')
                                        : $.t('profile.authBindings.status.notBound'),
                                    )}
                                  </span>
                                }
                              </div>
                            }
                            {$.providerSummary(item.provider) ? (
                              <p className="components-user-profile-profile-identity-bindings-section__description-3">
                                {ui.text($.providerSummary(item.provider))}
                              </p>
                            ) : null}
                            {$.hasBindingDetails(item.provider, item.details) ? (
                              <div className="components-user-profile-profile-identity-bindings-section__panel-7">
                                {item.provider !== 'email' && item.details?.display_name ? (
                                  <p className="components-user-profile-profile-identity-bindings-section__description-4">
                                    {ui.text(item.details.display_name)}
                                  </p>
                                ) : null}
                                {item.provider !== 'email' && item.details?.subject_hint ? (
                                  <p>{ui.text(item.details.subject_hint)}</p>
                                ) : null}
                                {$.bindingCountLabel(item.details) ? (
                                  <p>{ui.text($.bindingCountLabel(item.details))}</p>
                                ) : null}
                                {$.bindingNote(item.details) ? (
                                  <p>{ui.text($.bindingNote(item.details))}</p>
                                ) : null}
                              </div>
                            ) : null}
                            {item.provider === 'email' && $.showEmailForm ? (
                              <div
                                data-testid="profile-binding-email-form"
                                className="components-user-profile-profile-identity-bindings-section__panel-8"
                              >
                                {
                                  <input
                                    {...ui.dom(
                                      {
                                        'data-testid': 'profile-binding-email-input',
                                        type: 'email',
                                        className: 'input',
                                        placeholder: $.t('profile.authBindings.emailPlaceholder'),
                                        disabled: $.isSendingEmailCode || $.isBindingEmail,
                                        onInput: () => {
                                          $.isEmailBindingFormDirty = true
                                        },
                                      },
                                      ui.control(
                                        'input',
                                        'email',
                                        $.emailBindingForm.email,
                                        ($next: any) => {
                                          $.emailBindingForm.email = $next
                                        },
                                        ['trim'],
                                        undefined,
                                      ),
                                    )}
                                  />
                                }
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      variant: 'outline',
                                      size: 'sm',
                                      'data-testid': 'profile-binding-email-send-code',
                                      type: 'button',
                                      className: 'btn btn-secondary btn-sm',
                                      disabled: $.isSendingEmailCode || $.isBindingEmail,
                                      onClick: $.sendEmailCode,
                                    })}
                                  >
                                    {ui.text(
                                      $.isSendingEmailCode
                                        ? $.t('common.loading')
                                        : $.t('profile.authBindings.sendCodeAction'),
                                    )}
                                  </LiquidButton>
                                }
                                {
                                  <input
                                    {...ui.dom(
                                      {
                                        'data-testid': 'profile-binding-email-code-input',
                                        type: 'text',
                                        inputMode: 'numeric',
                                        maxLength: '6',
                                        className: 'input',
                                        placeholder: $.t('profile.authBindings.codePlaceholder'),
                                        disabled: $.isBindingEmail,
                                        onInput: () => {
                                          $.isEmailBindingFormDirty = true
                                        },
                                      },
                                      ui.control(
                                        'input',
                                        'text',
                                        $.emailBindingForm.verifyCode,
                                        ($next: any) => {
                                          $.emailBindingForm.verifyCode = $next
                                        },
                                        ['trim'],
                                        undefined,
                                      ),
                                    )}
                                  />
                                }
                                {
                                  <input
                                    {...ui.dom(
                                      {
                                        'data-testid': 'profile-binding-email-password-input',
                                        type: 'password',
                                        className: 'input',
                                        placeholder: $.emailPasswordPlaceholder,
                                        disabled: $.isBindingEmail,
                                        onInput: () => {
                                          $.isEmailBindingFormDirty = true
                                        },
                                      },
                                      ui.control(
                                        'input',
                                        'password',
                                        $.emailBindingForm.password,
                                        ($next: any) => {
                                          $.emailBindingForm.password = $next
                                        },
                                        [],
                                        undefined,
                                      ),
                                    )}
                                  />
                                }
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      size: 'sm',
                                      'data-testid': 'profile-binding-email-submit',
                                      type: 'button',
                                      className:
                                        'components-user-profile-profile-identity-bindings-section__action btn btn-primary btn-sm',
                                      disabled: $.isBindingEmail,
                                      onClick: $.bindEmail,
                                    })}
                                  >
                                    {ui.text(
                                      $.isBindingEmail ? $.t('common.loading') : $.emailSubmitActionLabel,
                                    )}
                                  </LiquidButton>
                                }
                              </div>
                            ) : null}
                          </div>
                        }
                      </div>
                    }
                    {
                      <div className="components-user-profile-profile-identity-bindings-section__panel-9">
                        {item.provider === 'email' && $.compact ? (
                          <LiquidButton
                            {...ui.props({
                              variant: 'outline',
                              size: 'sm',
                              'data-testid': 'profile-binding-email-toggle',
                              type: 'button',
                              className: 'btn btn-secondary btn-sm',
                              onClick: $.toggleEmailForm,
                            })}
                          >
                            {ui.text(
                              $.showEmailForm
                                ? $.t('profile.authBindings.hideEmailFormAction')
                                : $.t('profile.authBindings.manageEmailAction'),
                            )}
                          </LiquidButton>
                        ) : null}
                        {item.canBind ? (
                          <LiquidButton
                            {...ui.props({
                              size: 'sm',
                              'data-testid': `profile-binding-${item.provider}-action`,
                              type: 'button',
                              className: 'btn btn-primary btn-sm',
                              onClick: () => {
                                $.startBinding(item.provider)
                              },
                            })}
                          >
                            {ui.text(
                              $.t('profile.authBindings.bindAction', {
                                providerName: item.label,
                              }),
                            )}
                          </LiquidButton>
                        ) : null}
                        {item.canUnbind ? (
                          <LiquidButton
                            {...ui.props({
                              variant: 'outline',
                              size: 'sm',
                              'data-testid': `profile-binding-${item.provider}-unbind`,
                              type: 'button',
                              className: 'btn btn-secondary btn-sm',
                              disabled: $.unbindingProvider === item.provider,
                              onClick: () => {
                                $.handleUnbindForItem(item.provider, item.label)
                              },
                            })}
                          >
                            {ui.text(
                              $.unbindingProvider === item.provider
                                ? $.t('common.loading')
                                : $.t('profile.authBindings.unbindAction'),
                            )}
                          </LiquidButton>
                        ) : null}
                      </div>
                    }
                  </div>
                }
              </div>
            ))}
          </div>
        }
      </div>
    )
  },
)
