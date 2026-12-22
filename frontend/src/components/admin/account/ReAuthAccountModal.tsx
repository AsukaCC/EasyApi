import { shallowRef as handleRef } from '@/ui/state'
import { ref, computed, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import { useOpenAIOAuth, type OpenAITokenInfo } from '@/composables/useOpenAIOAuth'
import { LiquidButton } from '@/components/liquid'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import type { Account, CreateAccountRequest } from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
import OAuthAuthorizationFlow from '@/components/account/OAuthAuthorizationFlow'

import * as ui from '@/ui/view'

export default ui.view(
  'ReAuthAccountModal',
  ['show', 'account', 'queued'],
  ['onClose', 'onReauthorized'],
  ['show'],
  (ctx) => {
    type Target = Account | CreateAccountRequest
    const props = ctx.inputs<{ show: boolean; account: Target | null }>()
    const emit = ctx.events<{ close: []; reauthorized: [account: Account] }>()
    const appStore = useAppStore()
    const { t } = useI18n()
    const oauth = useOpenAIOAuth()
    const { authUrl, sessionId, loading, error } = oauth
    const flow = handleRef<React.ComponentRef<typeof OAuthAuthorizationFlow> | null>(null)
    const saving = ref(false)
    const isOpenAI = computed(() => props.account?.platform === 'openai' && props.account.type === 'oauth')
    let revision = 0
    watch([() => props.show, () => props.account], () => {
      revision++
      oauth.resetState()
      flow.value?.reset()
      saving.value = false
    })

    async function authorize(getToken: (account: Target) => Promise<OpenAITokenInfo | null>) {
      const account = props.account
      if (!props.show || !account || !isOpenAI.value || loading.value || saving.value) return
      const current = revision
      const info = await getToken(account)
      if (!info || current !== revision) return
      saving.value = true
      try {
        const credentials = oauth.buildCredentials(info)
        const extra = oauth.buildExtraInfo(info)
        const updated = 'id' in account
          ? await adminAPI.accounts.applyOAuthCredentials(account.id, { type: 'oauth', credentials, extra })
          : await adminAPI.accounts.create({
              ...account,
              credentials: { ...account.credentials, ...credentials },
              extra: { ...account.extra, ...extra },
            })
        if (current !== revision) return
        appStore.showSuccess(t('id' in account ? 'admin.accounts.reAuthorizedSuccess' : 'admin.accounts.accountCreated'))
        emit('reauthorized', updated)
        if (!ctx.props.queued) emit('close')
      } catch {
        if (current !== revision) return
        error.value = t('admin.accounts.oauth.authFailed')
        appStore.showError(error.value)
      } finally {
        if (current === revision) saving.value = false
      }
    }

    function exchangeCode() {
      const code = flow.value?.authCode.trim()
      if (!code || !sessionId.value) return
      const state = (flow.value?.oauthState || oauth.oauthState.value).trim()
      if (!state) {
        error.value = t('admin.accounts.oauth.authFailed')
        appStore.showError(error.value)
        return
      }
      return authorize((account) => oauth.exchangeAuthCode(code, sessionId.value, state, account.proxy_id))
    }

    function validateRefreshToken(input: string) {
      const token = input.trim()
      if (!token || /[\r\n]/.test(token)) {
        error.value = t('admin.accounts.oauth.authFailed')
        return
      }
      return authorize((account) => {
        const clientId = account.credentials?.client_id
        return oauth.validateRefreshToken(
          token,
          account.proxy_id,
          typeof clientId === 'string' ? clientId : undefined,
        )
      })
    }

    const $ = ui.bindings({
      isOpenAI,
      t,
      emit,
      loading,
      saving,
      flow,
      sessionId,
      exchangeCode,
      authUrl,
      error,
      oauth,
      validateRefreshToken,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show && $.isOpenAI,
          title: $.t(ctx.props.account && 'id' in ctx.props.account ? 'admin.accounts.reAuthorizeAccount' : 'admin.accounts.createAccount'),
          width: 'normal',
          onClose: () => {
            $.emit('close')
          },
          slots: {
            footer: () =>
              ctx.props.account && $.isOpenAI ? (
                <div className="components-admin-account-re-auth-account-modal__panel-6">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        className: '',
                        onClick: () => {
                          $.emit('close')
                        },
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {$.flow?.inputMethod === 'manual' ? (
                    <LiquidButton
                      {...ui.props({
                        type: 'button',
                        'aria-busy': $.loading || $.saving,
                        disabled: !$.flow.authCode.trim() || !$.sessionId || $.loading || $.saving,
                        className: '',
                        onClick: $.exchangeCode,
                      })}
                    >
                      {
                        <LoadingButtonContent
                          {...ui.props({
                            loading: $.loading || $.saving,
                            loadingText: $.t('admin.accounts.oauth.verifying'),
                          })}
                        >
                          {ui.text($.t('admin.accounts.oauth.completeAuth'))}
                        </LoadingButtonContent>
                      }
                    </LiquidButton>
                  ) : null}
                </div>
              ) : null,
          },
        })}
      >
        {ctx.props.account && $.isOpenAI ? (
          <div className="components-admin-account-re-auth-account-modal__panel">
            {
              <div className="components-admin-account-re-auth-account-modal__panel-2">
                {
                  <div className="components-admin-account-re-auth-account-modal__panel-3">
                    {
                      <div className="components-admin-account-re-auth-account-modal__panel-7 components-admin-account-re-auth-account-modal__panel-8">
                        {
                          <Icon
                            {...ui.props({
                              name: 'sparkles',
                              size: 'md',
                              className: 'components-admin-account-re-auth-account-modal__icon',
                            })}
                          />
                        }
                      </div>
                    }
                    {
                      <div>
                        {
                          <span className="components-admin-account-re-auth-account-modal__text">
                            {ui.text(ctx.props.account.name)}
                          </span>
                        }
                        {
                          <span className="components-admin-account-re-auth-account-modal__text-2">
                            {ui.text($.t('admin.accounts.openaiAccount'))}
                          </span>
                        }
                      </div>
                    }
                  </div>
                }
              </div>
            }
            {
              <OAuthAuthorizationFlow
                {...ui.props({
                  ref: ctx.attach('flow', flow),
                  addMethod: 'oauth',
                  platform: 'openai',
                  authUrl: $.authUrl,
                  sessionId: $.sessionId,
                  loading: $.loading || $.saving,
                  error: $.error,
                  showHelp: false,
                  showProxyWarning: false,
                  showCookieOption: false,
                  showRefreshTokenOption: !ctx.props.queued && 'id' in ctx.props.account,
                  allowMultiple: false,
                  methodLabel: $.t('admin.accounts.inputMethod'),
                  onGenerateUrl: () => {
                    $.oauth.generateAuthUrl(ctx.props.account.proxy_id)
                  },
                  onValidateRefreshToken: $.validateRefreshToken,
                })}
              />
            }
          </div>
        ) : null}
      </BaseDialog>
    )
  },
)
