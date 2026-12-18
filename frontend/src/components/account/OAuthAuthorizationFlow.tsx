import { LiquidButton } from '@/components/liquid'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { ref, computed, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useClipboard } from '@/composables/useClipboard'
import Icon from '@/components/icons/Icon'
import type { AddMethod, AuthInputMethod } from '@/composables/useAccountOAuth'
import type { AccountPlatform } from '@/types'

import * as ui from '@/ui/view'

export default ui.view(
  'OAuthAuthorizationFlow',
  [
    'addMethod',
    'authUrl',
    'sessionId',
    'loading',
    'error',
    'showHelp',
    'showProxyWarning',
    'allowMultiple',
    'methodLabel',
    'showCookieOption',
    'showRefreshTokenOption',
    'showMobileRefreshTokenOption',
    'showSessionTokenOption',
    'showAccessTokenOption',
    'showCodexSessionImportOption',
    'showAgentIdentityOption',
    'showCodexPatOption',
    'showManualOption',
    'initialInputMethod',
    'platform',
  ],
  [
    'onGenerateUrl',
    'onExchangeCode',
    'onCookieAuth',
    'onValidateRefreshToken',
    'onValidateMobileRefreshToken',
    'onValidateSessionToken',
    'onImportAccessToken',
    'onImportCodexSession',
    'onImportCodexPat',
    'onUpdateInputMethod',
  ],
  [],
  (ctx) => {
    interface Props {
      addMethod: AddMethod
      authUrl?: string
      sessionId?: string
      loading?: boolean
      error?: string
      showHelp?: boolean
      showProxyWarning?: boolean
      allowMultiple?: boolean
      methodLabel?: string
      showCookieOption?: boolean // Whether to show cookie auto-auth option
      showRefreshTokenOption?: boolean // Whether to show refresh token input option (OpenAI only)
      showMobileRefreshTokenOption?: boolean // Whether to show mobile refresh token option (OpenAI only)
      showSessionTokenOption?: boolean
      showAccessTokenOption?: boolean
      showCodexSessionImportOption?: boolean
      showAgentIdentityOption?: boolean
      showCodexPatOption?: boolean
      showManualOption?: boolean
      initialInputMethod?: AuthInputMethod
      platform?: AccountPlatform // Platform type for different UI/text
    }

    const props = ctx.defaults<Props>({
      authUrl: '',
      sessionId: '',
      loading: false,
      error: '',
      showHelp: true,
      showProxyWarning: true,
      allowMultiple: false,
      methodLabel: 'Authorization Method',
      showCookieOption: true,
      showRefreshTokenOption: false,
      showMobileRefreshTokenOption: false,
      showSessionTokenOption: false,
      showAccessTokenOption: false,
      showCodexSessionImportOption: false,
      showAgentIdentityOption: false,
      showCodexPatOption: false,
      showManualOption: true,
      initialInputMethod: 'manual',
      platform: 'openai',
    })

    const emit = ctx.events<{
      'generate-url': []
      'exchange-code': [code: string]
      'cookie-auth': [sessionKey: string]
      'validate-refresh-token': [refreshToken: string]
      'validate-mobile-refresh-token': [refreshToken: string]
      'validate-session-token': [sessionToken: string]
      'import-access-token': [accessToken: string]
      'import-codex-session': [content: string]
      'import-codex-pat': [accessToken: string]
      'update:inputMethod': [method: AuthInputMethod]
    }>()

    const { t } = useI18n()
    const showLocalCallbackNotice = computed(() => props.platform === 'openai')

    // Get translation key based on platform
    const getOAuthKey = (key: string) => {
      if (props.platform === 'openai') return `admin.accounts.oauth.openai.${key}`
      return `admin.accounts.oauth.${key}`
    }

    // Computed translations for current platform
    const oauthTitle = computed(() => t(getOAuthKey('title')))
    const oauthFollowSteps = computed(() => t(getOAuthKey('followSteps')))
    const oauthStep1GenerateUrl = computed(() => t(getOAuthKey('step1GenerateUrl')))
    const oauthGenerateAuthUrl = computed(() => t(getOAuthKey('generateAuthUrl')))
    const oauthStep2OpenUrl = computed(() => t(getOAuthKey('step2OpenUrl')))
    const oauthOpenUrlDesc = computed(() => t(getOAuthKey('openUrlDesc')))
    const oauthStep3EnterCode = computed(() => t(getOAuthKey('step3EnterCode')))
    const oauthAuthCodeDesc = computed(() => t(getOAuthKey('authCodeDesc')))
    const oauthAuthCode = computed(() => t(getOAuthKey('authCode')))
    const oauthAuthCodePlaceholder = computed(() => t(getOAuthKey('authCodePlaceholder')))
    const oauthAuthCodeHint = computed(() => t(getOAuthKey('authCodeHint')))
    const oauthImportantNotice = computed(() => {
      if (props.platform === 'openai') return t('admin.accounts.oauth.openai.importantNotice')
      return ''
    })

    // Local state
    const inputMethod = ref<AuthInputMethod>(props.initialInputMethod)
    const isAgentIdentityInput = computed(() => inputMethod.value === 'agent_identity')
    const authCodeInput = ref('')
    const sessionKeyInput = ref('')
    const refreshTokenInput = ref('')
    const sessionTokenInput = ref('')
    const codexSessionInput = ref('')
    const codexPATInput = ref('')
    const showHelpDialog = ref(false)
    const oauthState = ref('')

    // Computed: show method selection only when there is something to choose.
    const methodOptionCount = computed(
      () =>
        [
          props.showManualOption,
          props.showCookieOption,
          props.showRefreshTokenOption,
          props.showMobileRefreshTokenOption,
          props.showSessionTokenOption,
          props.showAccessTokenOption,
          props.showCodexSessionImportOption,
          props.showAgentIdentityOption,
          props.showCodexPatOption,
        ].filter(Boolean).length,
    )
    const showMethodSelection = computed(() => methodOptionCount.value > 1)

    // Clipboard
    const { copied, copyToClipboard } = useClipboard()

    // Computed
    const parsedKeyCount = computed(() => {
      return sessionKeyInput.value
        .split('\n')
        .map((k) => k.trim())
        .filter((k) => k).length
    })

    // Computed: count of refresh tokens entered
    const parsedRefreshTokenCount = computed(() => {
      return refreshTokenInput.value
        .split('\n')
        .map((rt) => rt.trim())
        .filter((rt) => rt).length
    })

    const parsedCodexSessionCount = computed(() => {
      const trimmed = codexSessionInput.value.trim()
      if (!trimmed) return 0
      if (trimmed.startsWith('{') || trimmed.startsWith('[')) return 1
      return trimmed
        .split('\n')
        .map((item) => item.trim())
        .filter((item) => item).length
    })

    // Watchers
    watch(
      () => props.initialInputMethod,
      (newVal) => {
        inputMethod.value = newVal
      },
    )

    watch(inputMethod, (newVal) => {
      emit('update:inputMethod', newVal)
    })

    // Auto-extract code from callback URL (OpenAI)
    // e.g., http://localhost:8085/callback?code=xxx...&state=...
    watch(authCodeInput, (newVal) => {
      if (props.platform !== 'openai') return

      const trimmed = newVal.trim()
      // Check if it looks like a URL with code parameter
      if (trimmed.includes('code=')) {
        try {
          // Try to parse as URL
          const url = trimmed.includes('?')
            ? new URL(trimmed)
            : new URL(`http://localhost/callback?${trimmed.replace(/^\?/, '')}`)
          const code = url.searchParams.get('code')
          const stateParam = url.searchParams.get('state')
          if (stateParam) {
            oauthState.value = stateParam
          }
          if (code && code !== trimmed) {
            // Replace the input with just the code
            authCodeInput.value = code
          }
        } catch {
          // If URL parsing fails, try regex extraction
          const match = trimmed.match(/[?&]code=([^&]+)/)
          const stateMatch = trimmed.match(/[?&]state=([^&]+)/)
          if (stateMatch && stateMatch[1]) {
            oauthState.value = stateMatch[1]
          }
          if (match && match[1] && match[1] !== trimmed) {
            authCodeInput.value = match[1]
          }
        }
      }
    })

    // Methods
    const handleGenerateUrl = () => {
      emit('generate-url')
    }

    const handleCopyUrl = () => {
      if (props.authUrl) {
        copyToClipboard(props.authUrl, 'URL copied to clipboard')
      }
    }

    const handleRegenerate = () => {
      authCodeInput.value = ''
      emit('generate-url')
    }

    const handleCookieAuth = () => {
      if (sessionKeyInput.value.trim()) {
        emit('cookie-auth', sessionKeyInput.value)
      }
    }

    const handleValidateRefreshToken = () => {
      if (refreshTokenInput.value.trim()) {
        if (inputMethod.value === 'mobile_refresh_token') {
          emit('validate-mobile-refresh-token', refreshTokenInput.value.trim())
        } else {
          emit('validate-refresh-token', refreshTokenInput.value.trim())
        }
      }
    }

    const handleImportCodexSession = () => {
      if (codexSessionInput.value.trim()) {
        emit('import-codex-session', codexSessionInput.value.trim())
      }
    }

    const handleImportCodexPAT = () => {
      if (codexPATInput.value.trim()) {
        emit('import-codex-pat', codexPATInput.value.trim())
      }
    }

    // Expose methods and state
    const exposedHandle = ctx.expose({
      authCode: authCodeInput,
      oauthState,
      sessionKey: sessionKeyInput,
      refreshToken: refreshTokenInput,
      sessionToken: sessionTokenInput,
      codexSession: codexSessionInput,
      codexPAT: codexPATInput,
      inputMethod,
      reset: () => {
        authCodeInput.value = ''
        oauthState.value = ''
        sessionKeyInput.value = ''
        refreshTokenInput.value = ''
        sessionTokenInput.value = ''
        codexSessionInput.value = ''
        codexPATInput.value = ''
        inputMethod.value = props.initialInputMethod
        showHelpDialog.value = false
      },
    })

    const $ = ui.bindings({
      oauthTitle,
      inputMethod,
      t,
      getOAuthKey,
      showMethodSelection,
      parsedRefreshTokenCount,
      refreshTokenInput,
      handleValidateRefreshToken,
      isAgentIdentityInput,
      parsedCodexSessionCount,
      codexSessionInput,
      handleImportCodexSession,
      codexPATInput,
      handleImportCodexPAT,
      parsedKeyCount,
      showHelpDialog,
      sessionKeyInput,
      handleCookieAuth,
      oauthFollowSteps,
      oauthStep1GenerateUrl,
      handleGenerateUrl,
      oauthGenerateAuthUrl,
      handleCopyUrl,
      copied,
      handleRegenerate,
      oauthStep2OpenUrl,
      oauthOpenUrlDesc,
      oauthImportantNotice,
      showLocalCallbackNotice,
      oauthStep3EnterCode,
      oauthAuthCodeDesc,
      oauthAuthCode,
      oauthAuthCodePlaceholder,
      authCodeInput,
      oauthAuthCodeHint,
    })
    return Object.assign(
      () => (
        <div className="components-account-oauth-authorization-flow__panel">
          {
            <div className="components-account-oauth-authorization-flow__panel-2">
              {
                <div className="components-account-oauth-authorization-flow__panel-3">
                  {
                    <Icon
                      {...ui.props({
                        name: 'link',
                        size: 'md',
                        className: 'components-account-oauth-authorization-flow__icon',
                      })}
                    />
                  }
                </div>
              }
              {
                <div className="components-account-oauth-authorization-flow__panel-4">
                  {
                    <h4 className="components-account-oauth-authorization-flow__heading">
                      {ui.text($.oauthTitle)}
                    </h4>
                  }
                  {$.showMethodSelection ? (
                    <div className="components-account-oauth-authorization-flow__panel-5">
                      {
                        <label className="components-account-oauth-authorization-flow__label">
                          {ui.text(ctx.props.methodLabel)}
                        </label>
                      }
                      {
                        <div className="components-account-oauth-authorization-flow__panel-6">
                          {ctx.props.showManualOption ? (
                            <label className="components-account-oauth-authorization-flow__label-2">
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'radio',
                                      value: 'manual',
                                      className: 'components-account-oauth-authorization-flow__field',
                                    },
                                    ui.control(
                                      'input',
                                      'radio',
                                      $.inputMethod,
                                      ($next: any) => {
                                        $.inputMethod = $next
                                      },
                                      [],
                                      'manual',
                                    ),
                                  )}
                                />
                              }
                              {
                                <span className="components-account-oauth-authorization-flow__text">
                                  {ui.text($.t('admin.accounts.oauth.manualAuth'))}
                                </span>
                              }
                            </label>
                          ) : null}
                          {ctx.props.showCookieOption ? (
                            <label className="components-account-oauth-authorization-flow__label-2">
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'radio',
                                      value: 'cookie',
                                      className: 'components-account-oauth-authorization-flow__field',
                                    },
                                    ui.control(
                                      'input',
                                      'radio',
                                      $.inputMethod,
                                      ($next: any) => {
                                        $.inputMethod = $next
                                      },
                                      [],
                                      'cookie',
                                    ),
                                  )}
                                />
                              }
                              {
                                <span className="components-account-oauth-authorization-flow__text">
                                  {ui.text($.t('admin.accounts.oauth.cookieAutoAuth'))}
                                </span>
                              }
                            </label>
                          ) : null}
                          {ctx.props.showRefreshTokenOption ? (
                            <label className="components-account-oauth-authorization-flow__label-2">
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'radio',
                                      value: 'refresh_token',
                                      className: 'components-account-oauth-authorization-flow__field',
                                    },
                                    ui.control(
                                      'input',
                                      'radio',
                                      $.inputMethod,
                                      ($next: any) => {
                                        $.inputMethod = $next
                                      },
                                      [],
                                      'refresh_token',
                                    ),
                                  )}
                                />
                              }
                              {
                                <span className="components-account-oauth-authorization-flow__text">
                                  {ui.text($.t($.getOAuthKey('refreshTokenAuth')))}
                                </span>
                              }
                            </label>
                          ) : null}
                          {ctx.props.showMobileRefreshTokenOption ? (
                            <label className="components-account-oauth-authorization-flow__label-2">
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'radio',
                                      value: 'mobile_refresh_token',
                                      className: 'components-account-oauth-authorization-flow__field',
                                    },
                                    ui.control(
                                      'input',
                                      'radio',
                                      $.inputMethod,
                                      ($next: any) => {
                                        $.inputMethod = $next
                                      },
                                      [],
                                      'mobile_refresh_token',
                                    ),
                                  )}
                                />
                              }
                              {
                                <span className="components-account-oauth-authorization-flow__text">
                                  {ui.text($.t('admin.accounts.oauth.openai.mobileRefreshTokenAuth'))}
                                </span>
                              }
                            </label>
                          ) : null}
                          {ctx.props.showSessionTokenOption ? (
                            <label className="components-account-oauth-authorization-flow__label-2">
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'radio',
                                      value: 'session_token',
                                      className: 'components-account-oauth-authorization-flow__field',
                                    },
                                    ui.control(
                                      'input',
                                      'radio',
                                      $.inputMethod,
                                      ($next: any) => {
                                        $.inputMethod = $next
                                      },
                                      [],
                                      'session_token',
                                    ),
                                  )}
                                />
                              }
                              {
                                <span className="components-account-oauth-authorization-flow__text">
                                  {ui.text($.t($.getOAuthKey('sessionTokenAuth')))}
                                </span>
                              }
                            </label>
                          ) : null}
                          {ctx.props.showAccessTokenOption ? (
                            <label className="components-account-oauth-authorization-flow__label-2">
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'radio',
                                      value: 'access_token',
                                      className: 'components-account-oauth-authorization-flow__field',
                                    },
                                    ui.control(
                                      'input',
                                      'radio',
                                      $.inputMethod,
                                      ($next: any) => {
                                        $.inputMethod = $next
                                      },
                                      [],
                                      'access_token',
                                    ),
                                  )}
                                />
                              }
                              {
                                <span className="components-account-oauth-authorization-flow__text">
                                  {ui.text($.t('admin.accounts.oauth.openai.accessTokenAuth'))}
                                </span>
                              }
                            </label>
                          ) : null}
                          {ctx.props.showCodexSessionImportOption ? (
                            <label className="components-account-oauth-authorization-flow__label-2">
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'radio',
                                      value: 'codex_session',
                                      className: 'components-account-oauth-authorization-flow__field',
                                    },
                                    ui.control(
                                      'input',
                                      'radio',
                                      $.inputMethod,
                                      ($next: any) => {
                                        $.inputMethod = $next
                                      },
                                      [],
                                      'codex_session',
                                    ),
                                  )}
                                />
                              }
                              {
                                <span className="components-account-oauth-authorization-flow__text">
                                  {ui.text($.t('admin.accounts.oauth.openai.codexSessionAuth'))}
                                </span>
                              }
                            </label>
                          ) : null}
                          {ctx.props.showAgentIdentityOption ? (
                            <label className="components-account-oauth-authorization-flow__label-2">
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'radio',
                                      value: 'agent_identity',
                                      className: 'components-account-oauth-authorization-flow__field',
                                    },
                                    ui.control(
                                      'input',
                                      'radio',
                                      $.inputMethod,
                                      ($next: any) => {
                                        $.inputMethod = $next
                                      },
                                      [],
                                      'agent_identity',
                                    ),
                                  )}
                                />
                              }
                              {
                                <span className="components-account-oauth-authorization-flow__text">
                                  {ui.text($.t('admin.accounts.oauth.openai.agentIdentityAuth'))}
                                </span>
                              }
                            </label>
                          ) : null}
                          {ctx.props.showCodexPatOption ? (
                            <label className="components-account-oauth-authorization-flow__label-2">
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'radio',
                                      value: 'codex_pat',
                                      className: 'components-account-oauth-authorization-flow__field',
                                    },
                                    ui.control(
                                      'input',
                                      'radio',
                                      $.inputMethod,
                                      ($next: any) => {
                                        $.inputMethod = $next
                                      },
                                      [],
                                      'codex_pat',
                                    ),
                                  )}
                                />
                              }
                              {
                                <span className="components-account-oauth-authorization-flow__text">
                                  {ui.text($.t('admin.accounts.oauth.openai.codexPatAuth'))}
                                </span>
                              }
                            </label>
                          ) : null}
                        </div>
                      }
                    </div>
                  ) : null}
                  {$.inputMethod === 'refresh_token' || $.inputMethod === 'mobile_refresh_token' ? (
                    <div className="components-account-oauth-authorization-flow__panel-7">
                      {
                        <div className="components-account-oauth-authorization-flow__panel-8">
                          {
                            <p className="components-account-oauth-authorization-flow__description">
                              {ui.text($.t($.getOAuthKey('refreshTokenDesc')))}
                            </p>
                          }
                          {
                            <div className="components-account-oauth-authorization-flow__panel-5">
                              {
                                <label className="components-account-oauth-authorization-flow__label-3">
                                  {
                                    <Icon
                                      {...ui.props({
                                        name: 'key',
                                        size: 'sm',
                                        className: 'components-account-oauth-authorization-flow__icon-2',
                                      })}
                                    />
                                  }
                                  {' Refresh Token '}
                                  {$.parsedRefreshTokenCount > 1 ? (
                                    <span className="components-account-oauth-authorization-flow__text-2">
                                      {ui.text(
                                        $.t('admin.accounts.oauth.keysCount', {
                                          count: $.parsedRefreshTokenCount,
                                        }),
                                      )}
                                    </span>
                                  ) : null}
                                </label>
                              }
                              {
                                <textarea
                                  {...ui.dom(
                                    {
                                      rows: '3',
                                      className: 'components-account-oauth-authorization-flow__field-2 input',
                                      placeholder: $.t($.getOAuthKey('refreshTokenPlaceholder')),
                                    },
                                    ui.control(
                                      'textarea',
                                      '',
                                      $.refreshTokenInput,
                                      ($next: any) => {
                                        $.refreshTokenInput = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {$.parsedRefreshTokenCount > 1 ? (
                                <p className="components-account-oauth-authorization-flow__description-2">
                                  {ui.text(
                                    $.t('admin.accounts.oauth.batchCreateAccounts', {
                                      count: $.parsedRefreshTokenCount,
                                    }),
                                  )}
                                </p>
                              ) : null}
                            </div>
                          }
                          {ctx.props.error ? (
                            <div className="components-account-oauth-authorization-flow__panel-9">
                              {
                                <p className="components-account-oauth-authorization-flow__description-3">
                                  {ui.text(ctx.props.error)}
                                </p>
                              }
                            </div>
                          ) : null}
                          {
                            <LiquidButton
                              {...ui.props({
                                'aria-busy': ctx.props.loading,
                                type: 'button',
                                className:
                                  'components-account-oauth-authorization-flow__action btn btn-primary',
                                disabled: ctx.props.loading || !$.refreshTokenInput.trim(),
                                onClick: $.handleValidateRefreshToken,
                              })}
                            >
                              {
                                <LoadingButtonContent
                                  {...ui.props({
                                    loading: ctx.props.loading,
                                    loadingText: $.t($.getOAuthKey('validating')),
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({
                                        name: 'sparkles',
                                        size: 'sm',
                                        className: 'components-account-oauth-authorization-flow__icon-4',
                                      })}
                                    />
                                  }{' '}
                                  {ui.text($.t($.getOAuthKey('validateAndCreate')))}
                                </LoadingButtonContent>
                              }
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                  {$.inputMethod === 'codex_session' || $.inputMethod === 'agent_identity' ? (
                    <div className="components-account-oauth-authorization-flow__panel-7">
                      {
                        <div className="components-account-oauth-authorization-flow__panel-8">
                          {
                            <p className="components-account-oauth-authorization-flow__description">
                              {ui.text(
                                $.t(
                                  $.isAgentIdentityInput
                                    ? 'admin.accounts.oauth.openai.agentIdentityDesc'
                                    : 'admin.accounts.oauth.openai.codexSessionDesc',
                                ),
                              )}
                            </p>
                          }
                          {
                            <div className="components-account-oauth-authorization-flow__panel-5">
                              {
                                <label className="components-account-oauth-authorization-flow__label-3">
                                  {
                                    <Icon
                                      {...ui.props({
                                        name: 'key',
                                        size: 'sm',
                                        className: 'components-account-oauth-authorization-flow__icon-2',
                                      })}
                                    />
                                  }{' '}
                                  {ui.text(
                                    $.t(
                                      $.isAgentIdentityInput
                                        ? 'admin.accounts.oauth.openai.agentIdentityInputLabel'
                                        : 'admin.accounts.oauth.openai.codexSessionInputLabel',
                                    ),
                                  )}{' '}
                                  {$.parsedCodexSessionCount > 1 ? (
                                    <span className="components-account-oauth-authorization-flow__text-2">
                                      {ui.text(
                                        $.t('admin.accounts.oauth.keysCount', {
                                          count: $.parsedCodexSessionCount,
                                        }),
                                      )}
                                    </span>
                                  ) : null}
                                </label>
                              }
                              {
                                <textarea
                                  {...ui.dom(
                                    {
                                      rows: '8',
                                      className: 'components-account-oauth-authorization-flow__field-2 input',
                                      placeholder: $.t(
                                        $.isAgentIdentityInput
                                          ? 'admin.accounts.oauth.openai.agentIdentityPlaceholder'
                                          : 'admin.accounts.oauth.openai.codexSessionPlaceholder',
                                      ),
                                      spellCheck: 'false',
                                    },
                                    ui.control(
                                      'textarea',
                                      '',
                                      $.codexSessionInput,
                                      ($next: any) => {
                                        $.codexSessionInput = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <p className="components-account-oauth-authorization-flow__description-2">
                                  {ui.text(
                                    $.t(
                                      $.isAgentIdentityInput
                                        ? 'admin.accounts.oauth.openai.agentIdentityHint'
                                        : 'admin.accounts.oauth.openai.codexSessionHint',
                                    ),
                                  )}
                                </p>
                              }
                            </div>
                          }
                          {ctx.props.error ? (
                            <div className="components-account-oauth-authorization-flow__panel-9">
                              {
                                <p className="components-account-oauth-authorization-flow__description-3">
                                  {ui.text(ctx.props.error)}
                                </p>
                              }
                            </div>
                          ) : null}
                          {
                            <LiquidButton
                              {...ui.props({
                                'aria-busy': ctx.props.loading,
                                type: 'button',
                                className:
                                  'components-account-oauth-authorization-flow__action btn btn-primary',
                                disabled: ctx.props.loading || !$.codexSessionInput.trim(),
                                onClick: $.handleImportCodexSession,
                              })}
                            >
                              {
                                <LoadingButtonContent
                                  {...ui.props({
                                    loading: ctx.props.loading,
                                    loadingText: $.t('admin.accounts.oauth.openai.validating'),
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({
                                        name: 'sparkles',
                                        size: 'sm',
                                        className: 'components-account-oauth-authorization-flow__icon-4',
                                      })}
                                    />
                                  }{' '}
                                  {ui.text($.t('admin.accounts.oauth.openai.codexSessionImportAndCreate'))}
                                </LoadingButtonContent>
                              }
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                  {$.inputMethod === 'codex_pat' ? (
                    <div className="components-account-oauth-authorization-flow__panel-7">
                      {
                        <div className="components-account-oauth-authorization-flow__panel-8">
                          {
                            <p className="components-account-oauth-authorization-flow__description">
                              {ui.text($.t('admin.accounts.oauth.openai.codexPatDesc'))}
                            </p>
                          }
                          {
                            <div className="components-account-oauth-authorization-flow__panel-5">
                              {
                                <label className="components-account-oauth-authorization-flow__label-3">
                                  {
                                    <Icon
                                      {...ui.props({
                                        name: 'key',
                                        size: 'sm',
                                        className: 'components-account-oauth-authorization-flow__icon-2',
                                      })}
                                    />
                                  }{' '}
                                  {ui.text($.t('admin.accounts.oauth.openai.codexPatInputLabel'))}
                                </label>
                              }
                              {
                                <textarea
                                  {...ui.dom(
                                    {
                                      rows: '3',
                                      className: 'components-account-oauth-authorization-flow__field-2 input',
                                      placeholder: $.t('admin.accounts.oauth.openai.codexPatPlaceholder'),
                                      spellCheck: 'false',
                                    },
                                    ui.control(
                                      'textarea',
                                      '',
                                      $.codexPATInput,
                                      ($next: any) => {
                                        $.codexPATInput = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <p className="components-account-oauth-authorization-flow__description-2">
                                  {ui.text($.t('admin.accounts.oauth.openai.codexPatHint'))}
                                </p>
                              }
                            </div>
                          }
                          {ctx.props.error ? (
                            <div className="components-account-oauth-authorization-flow__panel-9">
                              {
                                <p className="components-account-oauth-authorization-flow__description-3">
                                  {ui.text(ctx.props.error)}
                                </p>
                              }
                            </div>
                          ) : null}
                          {
                            <LiquidButton
                              {...ui.props({
                                'aria-busy': ctx.props.loading,
                                type: 'button',
                                className:
                                  'components-account-oauth-authorization-flow__action btn btn-primary',
                                disabled: ctx.props.loading || !$.codexPATInput.trim(),
                                onClick: $.handleImportCodexPAT,
                              })}
                            >
                              {
                                <LoadingButtonContent
                                  {...ui.props({
                                    loading: ctx.props.loading,
                                    loadingText: $.t('admin.accounts.oauth.openai.validating'),
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({
                                        name: 'sparkles',
                                        size: 'sm',
                                        className: 'components-account-oauth-authorization-flow__icon-4',
                                      })}
                                    />
                                  }{' '}
                                  {ui.text($.t('admin.accounts.oauth.openai.codexPatImportAndCreate'))}
                                </LoadingButtonContent>
                              }
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                  {$.inputMethod === 'cookie' ? (
                    <div className="components-account-oauth-authorization-flow__panel-7">
                      {
                        <div className="components-account-oauth-authorization-flow__panel-8">
                          {
                            <p className="components-account-oauth-authorization-flow__description">
                              {ui.text($.t('admin.accounts.oauth.cookieAutoAuthDesc'))}
                            </p>
                          }
                          {
                            <div className="components-account-oauth-authorization-flow__panel-5">
                              {
                                <label className="components-account-oauth-authorization-flow__label-3">
                                  {
                                    <Icon
                                      {...ui.props({
                                        name: 'key',
                                        size: 'sm',
                                        className: 'components-account-oauth-authorization-flow__icon-2',
                                      })}
                                    />
                                  }{' '}
                                  {ui.text($.t('admin.accounts.oauth.sessionKey'))}{' '}
                                  {$.parsedKeyCount > 1 && ctx.props.allowMultiple ? (
                                    <span className="components-account-oauth-authorization-flow__text-2">
                                      {ui.text(
                                        $.t('admin.accounts.oauth.keysCount', {
                                          count: $.parsedKeyCount,
                                        }),
                                      )}
                                    </span>
                                  ) : null}
                                  {ctx.props.showHelp ? (
                                    <LiquidButton
                                      {...ui.props({
                                        variant: 'ghost',
                                        type: 'button',
                                        className: 'components-account-oauth-authorization-flow__action-2',
                                        onClick: () => {
                                          $.showHelpDialog = !$.showHelpDialog
                                        },
                                      })}
                                    >
                                      {
                                        <svg
                                          {...ui.dom({
                                            className: 'components-account-oauth-authorization-flow__icon-5',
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
                                              d="M9.879 7.519c1.171-1.025 3.071-1.025 4.242 0 1.172 1.025 1.172 2.687 0 3.712-.203.179-.43.326-.67.442-.745.361-1.45.999-1.45 1.827v.75M21 12a9 9 0 11-18 0 9 9 0 0118 0zm-9 5.25h.008v.008H12v-.008z"
                                            />
                                          }
                                        </svg>
                                      }
                                    </LiquidButton>
                                  ) : null}
                                </label>
                              }
                              {
                                <textarea
                                  {...ui.dom(
                                    {
                                      rows: '3',
                                      className: 'components-account-oauth-authorization-flow__field-2 input',
                                      placeholder: ctx.props.allowMultiple
                                        ? $.t('admin.accounts.oauth.sessionKeyPlaceholder')
                                        : $.t('admin.accounts.oauth.sessionKeyPlaceholderSingle'),
                                    },
                                    ui.control(
                                      'textarea',
                                      '',
                                      $.sessionKeyInput,
                                      ($next: any) => {
                                        $.sessionKeyInput = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {$.parsedKeyCount > 1 && ctx.props.allowMultiple ? (
                                <p className="components-account-oauth-authorization-flow__description-2">
                                  {ui.text(
                                    $.t('admin.accounts.oauth.batchCreateAccounts', {
                                      count: $.parsedKeyCount,
                                    }),
                                  )}
                                </p>
                              ) : null}
                            </div>
                          }
                          {$.showHelpDialog && ctx.props.showHelp ? (
                            <div className="components-account-oauth-authorization-flow__panel-10">
                              {
                                <h5 className="components-account-oauth-authorization-flow__h5">
                                  {ui.text($.t('admin.accounts.oauth.howToGetSessionKey'))}
                                </h5>
                              }
                              {
                                <ol className="components-account-oauth-authorization-flow__list">
                                  {<li>{ui.text($.t('admin.accounts.oauth.step1'))}</li>}
                                  {<li>{ui.text($.t('admin.accounts.oauth.step2'))}</li>}
                                  {<li>{ui.text($.t('admin.accounts.oauth.step3'))}</li>}
                                  {<li>{ui.text($.t('admin.accounts.oauth.step4'))}</li>}
                                  {<li>{ui.text($.t('admin.accounts.oauth.step5'))}</li>}
                                  {<li>{ui.text($.t('admin.accounts.oauth.step6'))}</li>}
                                </ol>
                              }
                              {
                                <p className="components-account-oauth-authorization-flow__description-4">
                                  {ui.text($.t('admin.accounts.oauth.sessionKeyFormat'))}
                                </p>
                              }
                            </div>
                          ) : null}
                          {ctx.props.error ? (
                            <div className="components-account-oauth-authorization-flow__panel-9">
                              {
                                <p className="components-account-oauth-authorization-flow__description-3">
                                  {ui.text(ctx.props.error)}
                                </p>
                              }
                            </div>
                          ) : null}
                          {
                            <LiquidButton
                              {...ui.props({
                                'aria-busy': ctx.props.loading,
                                type: 'button',
                                className:
                                  'components-account-oauth-authorization-flow__action btn btn-primary',
                                disabled: ctx.props.loading || !$.sessionKeyInput.trim(),
                                onClick: $.handleCookieAuth,
                              })}
                            >
                              {
                                <LoadingButtonContent
                                  {...ui.props({
                                    loading: ctx.props.loading,
                                    loadingText: $.t('admin.accounts.oauth.authorizing'),
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({
                                        name: 'sparkles',
                                        size: 'sm',
                                        className: 'components-account-oauth-authorization-flow__icon-4',
                                      })}
                                    />
                                  }{' '}
                                  {ui.text($.t('admin.accounts.oauth.startAutoAuth'))}
                                </LoadingButtonContent>
                              }
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                  {$.inputMethod === 'manual' ? (
                    <div className="components-account-oauth-authorization-flow__panel-7">
                      {
                        <p className="components-account-oauth-authorization-flow__description-5">
                          {ui.text($.oauthFollowSteps)}
                        </p>
                      }
                      {
                        <div className="components-account-oauth-authorization-flow__panel-8">
                          {
                            <div className="components-account-oauth-authorization-flow__panel-11">
                              {
                                <div className="components-account-oauth-authorization-flow__panel-12">
                                  {' 1 '}
                                </div>
                              }
                              {
                                <div className="components-account-oauth-authorization-flow__panel-4">
                                  {
                                    <p className="components-account-oauth-authorization-flow__description-6">
                                      {ui.text($.oauthStep1GenerateUrl)}
                                    </p>
                                  }
                                  {!ctx.props.authUrl ? (
                                    <LiquidButton
                                      {...ui.props({
                                        'aria-busy': ctx.props.loading,
                                        type: 'button',
                                        disabled: ctx.props.loading,
                                        className:
                                          'components-account-oauth-authorization-flow__action-3 btn btn-primary',
                                        onClick: $.handleGenerateUrl,
                                      })}
                                    >
                                      {
                                        <LoadingButtonContent
                                          {...ui.props({
                                            loading: ctx.props.loading,
                                            loadingText: $.t('admin.accounts.oauth.generating'),
                                          })}
                                        >
                                          {
                                            <Icon
                                              {...ui.props({
                                                name: 'link',
                                                size: 'sm',
                                                className:
                                                  'components-account-oauth-authorization-flow__icon-4',
                                              })}
                                            />
                                          }{' '}
                                          {ui.text($.oauthGenerateAuthUrl)}
                                        </LoadingButtonContent>
                                      }
                                    </LiquidButton>
                                  ) : (
                                    <div className="components-account-oauth-authorization-flow__panel-14">
                                      {
                                        <div className="components-account-oauth-authorization-flow__label-4">
                                          {
                                            <input
                                              {...ui.dom({
                                                value: ctx.props.authUrl,
                                                readOnly: true,
                                                type: 'text',
                                                className:
                                                  'components-account-oauth-authorization-flow__field-4 input',
                                              })}
                                            />
                                          }
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                variant: 'outline',
                                                type: 'button',
                                                className:
                                                  'components-account-oauth-authorization-flow__action-4 btn btn-secondary',
                                                title: $.t('common.copy'),
                                                onClick: $.handleCopyUrl,
                                              })}
                                            >
                                              {!$.copied ? (
                                                <svg
                                                  {...ui.dom({
                                                    className:
                                                      'components-account-oauth-authorization-flow__icon-5',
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
                                                      d="M15.666 3.888A2.25 2.25 0 0013.5 2.25h-3c-1.03 0-1.9.693-2.166 1.638m7.332 0c.055.194.084.4.084.612v0a.75.75 0 01-.75.75H9a.75.75 0 01-.75-.75v0c0-.212.03-.418.084-.612m7.332 0c.646.049 1.288.11 1.927.184 1.1.128 1.907 1.077 1.907 2.185V19.5a2.25 2.25 0 01-2.25 2.25H6.75A2.25 2.25 0 014.5 19.5V6.257c0-1.108.806-2.057 1.907-2.185a48.208 48.208 0 011.927-.184"
                                                    />
                                                  }
                                                </svg>
                                              ) : (
                                                <Icon
                                                  {...ui.props({
                                                    name: 'check',
                                                    size: 'sm',
                                                    className:
                                                      'components-account-oauth-authorization-flow__icon-7',
                                                    strokeWidth: 2,
                                                  })}
                                                />
                                              )}
                                            </LiquidButton>
                                          }
                                        </div>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            variant: 'ghost',
                                            type: 'button',
                                            className:
                                              'components-account-oauth-authorization-flow__action-5',
                                            onClick: $.handleRegenerate,
                                          })}
                                        >
                                          {
                                            <Icon
                                              {...ui.props({
                                                name: 'refresh',
                                                size: 'xs',
                                                className:
                                                  'components-account-oauth-authorization-flow__icon-8',
                                              })}
                                            />
                                          }{' '}
                                          {ui.text($.t('admin.accounts.oauth.regenerate'))}
                                        </LiquidButton>
                                      }
                                    </div>
                                  )}
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <div className="components-account-oauth-authorization-flow__panel-8">
                          {
                            <div className="components-account-oauth-authorization-flow__panel-11">
                              {
                                <div className="components-account-oauth-authorization-flow__panel-12">
                                  {' 2 '}
                                </div>
                              }
                              {
                                <div className="components-account-oauth-authorization-flow__panel-4">
                                  {
                                    <p className="components-account-oauth-authorization-flow__description-6">
                                      {ui.text($.oauthStep2OpenUrl)}
                                    </p>
                                  }
                                  {
                                    <p className="components-account-oauth-authorization-flow__description-8">
                                      {ui.text($.oauthOpenUrlDesc)}
                                    </p>
                                  }
                                  {$.showLocalCallbackNotice ? (
                                    <div className="components-account-oauth-authorization-flow__panel-15">
                                      {
                                        <p className="components-account-oauth-authorization-flow__description-9">
                                          {ui.text($.oauthImportantNotice)}
                                        </p>
                                      }
                                    </div>
                                  ) : ctx.props.showProxyWarning ? (
                                    <div className="components-account-oauth-authorization-flow__panel-16">
                                      {
                                        <p className="components-account-oauth-authorization-flow__description-10">
                                          {ui.text($.t('admin.accounts.oauth.proxyWarning'))}
                                        </p>
                                      }
                                    </div>
                                  ) : null}
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <div className="components-account-oauth-authorization-flow__panel-8">
                          {
                            <div className="components-account-oauth-authorization-flow__panel-11">
                              {
                                <div className="components-account-oauth-authorization-flow__panel-12">
                                  {' 3 '}
                                </div>
                              }
                              {
                                <div className="components-account-oauth-authorization-flow__panel-4">
                                  {
                                    <p className="components-account-oauth-authorization-flow__description-6">
                                      {ui.text($.oauthStep3EnterCode)}
                                    </p>
                                  }
                                  {
                                    <p className="components-account-oauth-authorization-flow__description">
                                      {ui.text($.oauthAuthCodeDesc)}
                                    </p>
                                  }
                                  {
                                    <div>
                                      {
                                        <label className="input-label">
                                          {
                                            <Icon
                                              {...ui.props({
                                                name: 'key',
                                                size: 'sm',
                                                className:
                                                  'components-account-oauth-authorization-flow__icon-9',
                                              })}
                                            />
                                          }{' '}
                                          {ui.text($.oauthAuthCode)}
                                        </label>
                                      }
                                      {
                                        <textarea
                                          {...ui.dom(
                                            {
                                              rows: '3',
                                              className:
                                                'components-account-oauth-authorization-flow__field-5 input',
                                              placeholder: $.oauthAuthCodePlaceholder,
                                            },
                                            ui.control(
                                              'textarea',
                                              '',
                                              $.authCodeInput,
                                              ($next: any) => {
                                                $.authCodeInput = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                      {
                                        <p className="components-account-oauth-authorization-flow__description-11">
                                          {
                                            <Icon
                                              {...ui.props({
                                                name: 'infoCircle',
                                                size: 'xs',
                                                className:
                                                  'components-account-oauth-authorization-flow__icon-8',
                                              })}
                                            />
                                          }{' '}
                                          {ui.text($.oauthAuthCodeHint)}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {ctx.props.error ? (
                                    <div className="components-account-oauth-authorization-flow__panel-20">
                                      {
                                        <p className="components-account-oauth-authorization-flow__description-3">
                                          {ui.text(ctx.props.error)}
                                        </p>
                                      }
                                    </div>
                                  ) : null}
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                </div>
              }
            </div>
          }
        </div>
      ),
      { handle: exposedHandle },
    )
  },
)
