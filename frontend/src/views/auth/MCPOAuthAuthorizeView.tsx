import { LiquidButton, LiquidNativeSelect, LiquidNativeSelectOption, buttonVariants } from '@/components/liquid'
import { computed, onBeforeUnmount, ref, watch } from '@/ui/state'
import { useRoute } from '@/router/navigation'
import { useI18n } from '@/i18n'
import { mcpAPI, type MCPAccessScope, type MCPAuthorization, type MCPConsent } from '@/api/mcp'
import TotpStepUpDialog from '@/components/auth/TotpStepUpDialog'
import { Icon } from '@/components/icons'
import { isStepUpBlocked, isStepUpCancelled, stepUpBlockReason, useStepUp } from '@/composables/useStepUp'
import { useAuthStore } from '@/stores/auth'
import { RouterLink } from '@/router/navigation'

import * as ui from '@/ui/view'

export default ui.view('MCPOAuthAuthorizeView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const route = useRoute()
  const authStore = useAuthStore()
  const stepUp = useStepUp()
  const loading = ref(true)
  const submitting = ref(false)
  const previewError = ref('')
  const submitError = ref('')
  const consent = ref<MCPConsent | null>(null)
  const scope = ref<MCPAccessScope>('user')
  const readOnly = ref(true)
  let authorization: MCPAuthorization | null = null
  let generation = 0
  const redirectOrigin = computed(() => (consent.value ? new URL(consent.value.redirect_uri).origin : ''))

  function errorMessage(error: unknown, fallback: string): string {
    const message = (error as { message?: unknown } | null)?.message
    return typeof message === 'string' && message ? message : fallback
  }

  function parseAuthorization(): MCPAuthorization {
    const required = [
      'response_type',
      'client_id',
      'redirect_uri',
      'code_challenge',
      'code_challenge_method',
      'resource',
    ] as const
    const allowed = [...required, 'scope', 'state']
    const values: Record<string, string> = {}
    for (const [key, value] of Object.entries(route.query)) {
      if (!allowed.includes(key) || typeof value !== 'string' || value.length > 4096) {
        throw new Error(t('mcp.invalidRequest'))
      }
      values[key] = value
    }
    if (
      required.some((key) => !values[key]) ||
      values.response_type !== 'code' ||
      values.code_challenge_method !== 'S256' ||
      !/^[A-Za-z0-9_-]{43}$/.test(values.code_challenge) ||
      (values.scope !== undefined && values.scope !== '' && values.scope !== 'mcp')
    ) {
      throw new Error(t('mcp.invalidRequest'))
    }
    return values as unknown as MCPAuthorization
  }

  function validatePreview(result: MCPConsent, request: MCPAuthorization): void {
    if (
      result.client_id !== request.client_id ||
      result.redirect_uri !== request.redirect_uri ||
      result.resource !== request.resource ||
      result.scope !== 'mcp' ||
      typeof result.client_name !== 'string'
    ) {
      throw new Error(t('mcp.invalidRequest'))
    }
    const redirect = new URL(result.redirect_uri)
    if (
      !['https:', 'http:'].includes(redirect.protocol) ||
      redirect.username ||
      redirect.password ||
      redirect.hash
    ) {
      throw new Error(t('mcp.invalidRequest'))
    }
  }

  async function loadConsent(): Promise<void> {
    const current = ++generation
    stepUp.onCancel()
    loading.value = true
    submitting.value = false
    previewError.value = ''
    submitError.value = ''
    consent.value = null
    authorization = null
    scope.value = 'user'
    readOnly.value = true
    try {
      const request = parseAuthorization()
      const result = await mcpAPI.previewAuthorization({ ...request })
      if (current !== generation) return
      validatePreview(result, request)
      authorization = Object.freeze({ ...request })
      consent.value = result
    } catch (error) {
      if (current === generation) previewError.value = errorMessage(error, t('mcp.consentLoadFailed'))
    } finally {
      if (current === generation) loading.value = false
    }
  }

  async function decide(approved: boolean): Promise<void> {
    if (loading.value || submitting.value || !consent.value || !authorization) return
    const current = generation
    const expectedRedirect = new URL(consent.value.redirect_uri)
    const input = {
      authorization: { ...authorization },
      approved,
      scope: approved && authStore.isAdmin ? scope.value : ('user' as const),
      read_only: approved ? readOnly.value : true,
    }
    submitting.value = true
    submitError.value = ''
    try {
      const action = async () => {
        // A changed route or unmounted page must not retry a previous consent.
        if (current !== generation) throw new Error(t('mcp.invalidRequest'))
        try {
          return await mcpAPI.authorize(input)
        } catch (error) {
          // Do not open a step-up prompt for a request that is no longer shown.
          if (current !== generation) throw new Error(t('mcp.invalidRequest'))
          throw error
        }
      }
      const result = approved && input.scope === 'admin' ? await stepUp.run(action) : await action()
      if (current !== generation) return
      const destination = new URL(result.redirect_url)
      if (
        destination.origin !== expectedRedirect.origin ||
        destination.pathname !== expectedRedirect.pathname ||
        destination.username ||
        destination.password ||
        destination.hash
      ) {
        throw new Error(t('mcp.invalidRedirect'))
      }
      window.location.assign(result.redirect_url)
    } catch (error) {
      if (current !== generation) return
      if (!isStepUpCancelled(error)) {
        submitError.value = isStepUpBlocked(error)
          ? stepUpBlockReason(error) === 'STEP_UP_ADMIN_API_KEY_FORBIDDEN'
            ? t('stepUp.adminApiKeyForbidden')
            : t('stepUp.notEnabled')
          : errorMessage(error, t('mcp.consentSubmitFailed'))
      }
      submitting.value = false
    }
  }

  watch(() => route.fullPath, loadConsent, { immediate: true })
  onBeforeUnmount(() => {
    generation++
    authorization = null
    stepUp.onCancel()
  })

  const $ = ui.bindings({
    loading,
    submitting,
    t,
    previewError,
    decide,
    consent,
    redirectOrigin,
    authStore,
    scope,
    readOnly,
    submitError,
    stepUp,
  })
  return () => (
    <main className="min-h-dvh bg-background px-4 py-6 text-foreground sm:py-12">
      {
        <section
          {...ui.dom({
            className: 'card mx-auto max-w-2xl p-5 sm:p-8',
            'aria-labelledby': 'mcp-consent-title',
            'aria-busy': $.loading || $.submitting,
          })}
        >
          {
            <div className="mb-6 flex items-start gap-3">
              {
                <div className="rounded-xl bg-primary-50 p-3 text-primary-600 dark:bg-primary-900/20 dark:text-primary-400">
                  {<Icon {...ui.props({ name: 'mcp', size: 'lg' })} />}
                </div>
              }
              {
                <div>
                  {
                    <h1
                      id="mcp-consent-title"
                      className="text-xl font-semibold text-gray-900 dark:text-white"
                    >
                      {ui.text($.t('mcp.consentTitle'))}
                    </h1>
                  }
                  {
                    <p className="mt-1 text-sm text-muted-foreground">
                      {ui.text($.t('mcp.consentDescription'))}
                    </p>
                  }
                </div>
              }
            </div>
          }
          {$.loading ? (
            <p role="status" className="py-8 text-center text-sm text-muted-foreground">
              {ui.text($.t('mcp.consentLoading'))}
            </p>
          ) : $.previewError ? (
            <div className="space-y-4">
              {
                <p role="alert" className="text-sm text-red-600 dark:text-red-400">
                  {ui.text($.previewError)}
                </p>
              }
              {
                <p className="text-sm text-muted-foreground">
                  {ui.text($.t('mcp.consentRetryHint'))}
                </p>
              }
              {
                <RouterLink {...ui.props({ to: '/settings/mcp', className: buttonVariants({ variant: 'outline' }) })}>
                  {ui.text($.t('mcp.backToConnections'))}
                </RouterLink>
              }
            </div>
          ) : $.consent ? (
            <form
              {...ui.dom({
                className: 'space-y-6',
                onSubmit: ui.event(['prevent'], () => {
                  $.decide(true)
                }),
              })}
            >
              {
                <div className="rounded-xl border border-gray-200 bg-gray-50 p-4 dark:border-dark-700 dark:bg-dark-900">
                  {
                    <dl className="space-y-4 text-sm">
                      {
                        <div>
                          {
                            <dt className="text-muted-foreground">
                              {ui.text($.t('mcp.applicationName'))}
                            </dt>
                          }
                          {
                            <dd
                              data-testid="client-name"
                              className="mt-1 break-all text-lg font-semibold text-gray-900 dark:text-white"
                            >
                              {ui.text($.consent.client_name)}
                            </dd>
                          }
                        </div>
                      }
                      {
                        <div>
                          {
                            <dt className="text-muted-foreground">
                              {ui.text($.t('mcp.clientId'))}
                            </dt>
                          }
                          {
                            <dd
                              {...ui.dom({
                                className: 'mt-1 truncate font-mono text-xs text-gray-700 dark:text-gray-200',
                                title: $.consent.client_id,
                              })}
                            >
                              {ui.text($.consent.client_id)}
                            </dd>
                          }
                        </div>
                      }
                      {
                        <div>
                          {
                            <dt className="text-muted-foreground">
                              {ui.text($.t('mcp.returnAddress'))}
                            </dt>
                          }
                          {
                            <dd
                              data-testid="redirect-origin"
                              className="mt-1 break-all font-semibold text-gray-900 dark:text-white"
                            >
                              {ui.text($.redirectOrigin)}
                            </dd>
                          }
                          {
                            <dd
                              data-testid="redirect-uri"
                              className="mt-1 break-all font-mono text-xs text-gray-600 dark:text-gray-300"
                            >
                              {ui.text($.consent.redirect_uri)}
                            </dd>
                          }
                        </div>
                      }
                      {
                        <div>
                          {
                            <dt className="text-muted-foreground">
                              {ui.text($.t('mcp.requestedAccess'))}
                            </dt>
                          }
                          {
                            <dd className="mt-1 text-gray-700 dark:text-gray-200">
                              {ui.text($.t('mcp.requestedAccessDescription'))}
                            </dd>
                          }
                          {
                            <dd className="mt-1 break-all font-mono text-xs text-gray-600 dark:text-gray-300">
                              {ui.text($.consent.resource)}
                            </dd>
                          }
                        </div>
                      }
                    </dl>
                  }
                  {
                    <p className="mt-4 border-t border-gray-200 pt-4 text-sm text-amber-800 dark:border-dark-700 dark:text-amber-300">
                      {ui.text($.t('mcp.untrustedApplicationHint'))}
                    </p>
                  }
                </div>
              }
              {$.authStore.user?.email ? (
                <p className="break-all text-sm text-gray-600 dark:text-gray-300">
                  {ui.text(
                    $.t('mcp.signedInAs', {
                      email: $.authStore.user.email,
                    }),
                  )}
                </p>
              ) : null}
              {
                <div>
                  {
                    <label htmlFor="mcp-consent-scope" className="input-label">
                      {ui.text($.t('mcp.scope'))}
                    </label>
                  }
                  {
                    <LiquidNativeSelect
                      {...ui.dom(
                        {
                          id: 'mcp-consent-scope',
                          className: 'input',
                          disabled: $.submitting,
                          'aria-describedby': 'mcp-scope-hint',
                        },
                        ui.control(
                          'select',
                          '',
                          $.scope,
                          ($next: any) => {
                            $.scope = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    >
                      {<LiquidNativeSelectOption {...ui.dom({ value: 'user' })}>{ui.text($.t('mcp.userScope'))}</LiquidNativeSelectOption>}
                      {$.authStore.isAdmin ? (
                        <LiquidNativeSelectOption {...ui.dom({ value: 'admin' })}>{ui.text($.t('mcp.adminScope'))}</LiquidNativeSelectOption>
                      ) : null}
                    </LiquidNativeSelect>
                  }
                  {
                    <p id="mcp-scope-hint" className="mt-2 text-xs text-muted-foreground">
                      {ui.text($.scope === 'admin' ? $.t('mcp.adminScopeHint') : $.t('mcp.userScopeHint'))}
                    </p>
                  }
                </div>
              }
              {
                <div>
                  {
                    <label htmlFor="mcp-consent-permissions" className="input-label">
                      {ui.text($.t('mcp.permissions'))}
                    </label>
                  }
                  {
                    <LiquidNativeSelect
                      {...ui.dom(
                        {
                          id: 'mcp-consent-permissions',
                          className: 'input',
                          disabled: $.submitting,
                          'aria-describedby': 'mcp-permissions-hint',
                        },
                        ui.control(
                          'select',
                          '',
                          $.readOnly,
                          ($next: any) => {
                            $.readOnly = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    >
                      {<LiquidNativeSelectOption {...ui.dom({ value: true })}>{ui.text($.t('mcp.readOnly'))}</LiquidNativeSelectOption>}
                      {<LiquidNativeSelectOption {...ui.dom({ value: false })}>{ui.text($.t('mcp.readWrite'))}</LiquidNativeSelectOption>}
                    </LiquidNativeSelect>
                  }
                  {
                    <p
                      {...ui.dom({
                        id: 'mcp-permissions-hint',
                        className: [
                          'mt-2 text-xs',
                          $.readOnly
                            ? 'text-muted-foreground'
                            : 'text-amber-700 dark:text-amber-400',
                        ],
                      })}
                    >
                      {ui.text($.readOnly ? $.t('mcp.readOnlyHint') : $.t('mcp.readWriteHint'))}
                    </p>
                  }
                  {$.scope === 'admin' && !$.readOnly ? (
                    <p
                      data-testid="admin-write-hint"
                      className="mt-1 text-xs text-amber-700 dark:text-amber-400"
                    >
                      {ui.text($.t('mcp.adminWriteHint'))}
                    </p>
                  ) : null}
                </div>
              }
              {$.submitError ? (
                <p role="alert" className="text-sm text-red-600 dark:text-red-400">
                  {ui.text($.submitError)}
                </p>
              ) : null}
              {
                <div className="flex justify-end gap-3 border-t border-gray-100 pt-5 dark:border-dark-700">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        'data-testid': 'deny',
                        type: 'button',
                        className: '',
                        disabled: $.submitting,
                        onClick: () => {
                          $.decide(false)
                        },
                      })}
                    >
                      {ui.text($.t('mcp.deny'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-testid': 'approve',
                        type: 'submit',
                        className: '',
                        disabled: $.submitting,
                      })}
                    >
                      {ui.text($.submitting ? $.t('common.processing') : $.t('mcp.approve'))}
                    </LiquidButton>
                  }
                </div>
              }
            </form>
          ) : null}
        </section>
      }
      {<TotpStepUpDialog {...ui.props({ controller: $.stepUp })} />}
    </main>
  )
})
