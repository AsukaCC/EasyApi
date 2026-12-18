import { LiquidButton } from '@/components/liquid'
import { onBeforeUnmount, onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { mcpAPI, type MCPGrant } from '@/api/mcp'
import BaseDialog from '@/components/common/BaseDialog'
import { Icon } from '@/components/icons'
import AppLayout from '@/components/layout/AppLayout'
import { useClipboard } from '@/composables/useClipboard'
import { useAppStore } from '@/stores/app'
import { formatDate } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view('MCPView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const { copyToClipboard } = useClipboard()
  const endpoint = ref('')
  const connectionLoading = ref(false)
  const connectionError = ref('')
  const grants = ref<MCPGrant[]>([])
  const loading = ref(false)
  const loadError = ref('')
  const revokeTarget = ref<MCPGrant | null>(null)
  const revoking = ref(false)
  const revokeError = ref('')
  let unmounted = false

  function errorMessage(error: unknown, fallback: string): string {
    const message = (error as { message?: unknown } | null)?.message
    return typeof message === 'string' && message ? message : fallback
  }

  async function loadConnection(): Promise<void> {
    if (connectionLoading.value) return
    connectionLoading.value = true
    connectionError.value = ''
    endpoint.value = ''
    try {
      const result = await mcpAPI.getConnectionConfig()
      if (!unmounted) endpoint.value = result.resource
    } catch (error) {
      if (!unmounted) connectionError.value = errorMessage(error, t('mcp.connectionLoadFailed'))
    } finally {
      connectionLoading.value = false
    }
  }

  function isActive(grant: MCPGrant): boolean {
    return !grant.revoked_at && !grant.invalidated && new Date(grant.expires_at).getTime() > Date.now()
  }

  function grantStatus(grant: MCPGrant): string {
    if (grant.revoked_at) return t('mcp.revoked')
    if (grant.invalidated) return t('mcp.invalidated')
    return isActive(grant) ? t('mcp.active') : t('mcp.expired')
  }

  async function loadGrants(): Promise<void> {
    if (loading.value || revoking.value) return
    loading.value = true
    loadError.value = ''
    try {
      const result = await mcpAPI.listGrants()
      if (!unmounted) grants.value = result
    } catch (error) {
      if (!unmounted) loadError.value = errorMessage(error, t('mcp.loadFailed'))
    } finally {
      loading.value = false
    }
  }

  function closeRevoke(): void {
    if (revoking.value) return
    revokeTarget.value = null
    revokeError.value = ''
  }

  async function revokeGrant(): Promise<void> {
    if (!revokeTarget.value || revoking.value || loading.value) return
    revoking.value = true
    revokeError.value = ''
    const id = revokeTarget.value.id
    try {
      await mcpAPI.revokeGrant(id)
      if (unmounted) return
      grants.value = grants.value.map((grant) =>
        grant.id === id ? { ...grant, revoked_at: new Date().toISOString() } : grant,
      )
      revokeTarget.value = null
      appStore.showSuccess(t('mcp.revokeSuccess'))
    } catch (error) {
      if (!unmounted) revokeError.value = errorMessage(error, t('mcp.revokeFailed'))
    } finally {
      revoking.value = false
    }
  }

  onMounted(() => {
    void loadConnection()
    void loadGrants()
  })
  onBeforeUnmount(() => {
    unmounted = true
  })

  const $ = ui.bindings({
    connectionLoading,
    t,
    endpoint,
    copyToClipboard,
    connectionError,
    loadConnection,
    loading,
    revoking,
    loadGrants,
    loadError,
    grants,
    isActive,
    grantStatus,
    formatDate,
    revokeTarget,
    closeRevoke,
    revokeGrant,
    revokeError,
  })
  return () => (
    <AppLayout>
      {
        <div className="page-stack page-stack--medium">
          {
            <section
              {...ui.dom({
                className: 'card p-5 sm:p-6',
                'aria-labelledby': 'mcp-connection-title',
                'aria-busy': $.connectionLoading,
              })}
            >
              {
                <div className="flex items-start gap-3">
                  {
                    <div className="rounded-xl bg-primary-50 p-3 text-primary-600 dark:bg-primary-900/20 dark:text-primary-400">
                      {<Icon {...ui.props({ name: 'mcp', size: 'lg' })} />}
                    </div>
                  }
                  {
                    <div>
                      {
                        <h2
                          id="mcp-connection-title"
                          className="text-lg font-semibold text-gray-900 dark:text-white"
                        >
                          {ui.text($.t('mcp.connectionTitle'))}
                        </h2>
                      }
                      {
                        <p className="mt-1 text-sm text-gray-500 dark:text-gray-400">
                          {ui.text($.t('mcp.connectionDescription'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="mt-5">
                  {
                    <label htmlFor="mcp-endpoint" className="input-label">
                      {ui.text($.t('mcp.endpoint'))}
                    </label>
                  }
                  {
                    <div className="flex flex-col gap-2 sm:flex-row">
                      {
                        <input
                          {...ui.dom({
                            id: 'mcp-endpoint',
                            value: $.endpoint,
                            placeholder: $.connectionLoading ? $.t('mcp.connectionLoading') : '',
                            className: 'input min-w-0 flex-1 font-mono text-sm',
                            readOnly: true,
                          })}
                        />
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'outline',
                            'data-testid': 'copy-endpoint',
                            className: 'btn btn-secondary shrink-0',
                            type: 'button',
                            disabled: !$.endpoint || $.connectionLoading,
                            onClick: () => {
                              $.copyToClipboard($.endpoint)
                            },
                          })}
                        >
                          {ui.text($.t('mcp.copyEndpoint'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                  {$.connectionError ? (
                    <div className="mt-3 flex flex-wrap items-center gap-3">
                      {
                        <p role="alert" className="text-sm text-red-600 dark:text-red-400">
                          {ui.text($.connectionError)}
                        </p>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'outline',
                            size: 'sm',
                            'data-testid': 'retry-connection',
                            className: 'btn btn-secondary btn-sm',
                            type: 'button',
                            disabled: $.connectionLoading,
                            onClick: $.loadConnection,
                          })}
                        >
                          {ui.text($.t('common.refresh'))}
                        </LiquidButton>
                      }
                    </div>
                  ) : null}
                  {
                    <ol className="mt-5 list-decimal space-y-2 pl-5 text-sm text-gray-600 dark:text-gray-300">
                      {<li>{ui.text($.t('mcp.connectStep1'))}</li>}
                      {<li>{ui.text($.t('mcp.connectStep2'))}</li>}
                      {<li>{ui.text($.t('mcp.connectStep3'))}</li>}
                    </ol>
                  }
                </div>
              }
              {
                <p className="mt-5 border-t border-gray-100 pt-4 text-sm text-gray-500 dark:border-dark-700 dark:text-gray-400">
                  {ui.text($.t('mcp.capabilities'))}
                </p>
              }
            </section>
          }
          {
            <section className="card" aria-labelledby="mcp-grants-title">
              {
                <div className="flex flex-wrap items-start justify-between gap-4 border-b border-gray-100 p-5 dark:border-dark-700 sm:p-6">
                  {
                    <div className="max-w-xl">
                      {
                        <h2
                          id="mcp-grants-title"
                          className="text-lg font-semibold text-gray-900 dark:text-white"
                        >
                          {ui.text($.t('mcp.grantsTitle'))}
                        </h2>
                      }
                      {
                        <p className="mt-1 text-sm text-gray-500 dark:text-gray-400">
                          {ui.text($.t('mcp.grantsDescription'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        'data-testid': 'refresh-grants',
                        type: 'button',
                        className: 'btn btn-secondary',
                        disabled: $.loading || $.revoking,
                        onClick: $.loadGrants,
                      })}
                    >
                      {ui.text($.t('common.refresh'))}
                    </LiquidButton>
                  }
                </div>
              }
              {
                <div {...ui.dom({ className: 'p-5 sm:p-6', 'aria-busy': $.loading })}>
                  {$.loadError ? (
                    <p role="alert" className="text-sm text-red-600 dark:text-red-400">
                      {ui.text($.loadError)}
                    </p>
                  ) : $.loading ? (
                    <p role="status" className="py-8 text-center text-sm text-gray-500 dark:text-gray-400">
                      {ui.text($.t('mcp.loading'))}
                    </p>
                  ) : $.grants.length === 0 ? (
                    <p className="rounded-xl border border-dashed border-gray-200 px-4 py-10 text-center text-sm text-gray-500 dark:border-dark-700 dark:text-gray-400">
                      {ui.text($.t('mcp.empty'))}
                    </p>
                  ) : (
                    <ul className="divide-y divide-gray-100 dark:divide-dark-700">
                      {ui.list($.grants, (grant) => (
                        <li
                          key={grant.id}
                          {...ui.dom({
                            className: 'flex items-start justify-between gap-4 py-5 first:pt-0 last:pb-0',
                            'data-grant-id': grant.id,
                          })}
                        >
                          {
                            <div className="min-w-0 space-y-2">
                              {
                                <div className="flex flex-wrap items-center gap-2">
                                  {
                                    <span className="break-all font-medium text-gray-900 dark:text-white">
                                      {ui.text(grant.client_name)}
                                    </span>
                                  }
                                  {
                                    <span className="rounded-md bg-gray-100 px-2 py-0.5 text-xs text-gray-600 dark:bg-dark-700 dark:text-gray-300">
                                      {ui.text(
                                        grant.scope === 'admin'
                                          ? $.t('mcp.adminScope')
                                          : $.t('mcp.userScope'),
                                      )}
                                    </span>
                                  }
                                  {
                                    <span className="rounded-md bg-primary-50 px-2 py-0.5 text-xs text-primary-700 dark:bg-primary-900/20 dark:text-primary-300">
                                      {ui.text(grant.read_only ? $.t('mcp.readOnly') : $.t('mcp.readWrite'))}
                                    </span>
                                  }
                                  {
                                    <span
                                      {...ui.dom({
                                        className: [
                                          'text-xs',
                                          $.isActive(grant)
                                            ? 'text-emerald-600 dark:text-emerald-400'
                                            : 'text-gray-500 dark:text-gray-400',
                                        ],
                                      })}
                                    >
                                      {ui.text($.grantStatus(grant))}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <p
                                  {...ui.dom({
                                    className: 'truncate font-mono text-xs text-gray-500 dark:text-gray-400',
                                    title: grant.client_id,
                                  })}
                                >
                                  {ui.text(grant.client_id)}
                                </p>
                              }
                              {
                                <div className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-gray-500 dark:text-gray-400">
                                  {
                                    <span>
                                      {ui.text(
                                        $.t('mcp.createdAt', {
                                          date: $.formatDate(grant.created_at),
                                        }),
                                      )}
                                    </span>
                                  }
                                  {
                                    <span>
                                      {ui.text(
                                        $.t('mcp.expiresAt', {
                                          date: $.formatDate(grant.expires_at),
                                        }),
                                      )}
                                    </span>
                                  }
                                  {
                                    <span>
                                      {ui.text(
                                        grant.last_used_at
                                          ? $.t('mcp.lastUsedAt', {
                                              date: $.formatDate(grant.last_used_at),
                                            })
                                          : $.t('mcp.neverUsed'),
                                      )}
                                    </span>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {!grant.revoked_at ? (
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                size: 'sm',
                                type: 'button',
                                className:
                                  'btn btn-ghost btn-sm shrink-0 text-red-600 hover:bg-red-50 dark:text-red-400 dark:hover:bg-red-950/20',
                                'aria-label': `${$.t('mcp.revoke')} ${grant.client_name}`,
                                onClick: () => {
                                  $.revokeTarget = grant
                                },
                              })}
                            >
                              {ui.text($.t('mcp.revoke'))}
                            </LiquidButton>
                          ) : null}
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
              }
            </section>
          }
        </div>
      }
      {
        <BaseDialog
          {...ui.props({
            show: !!$.revokeTarget,
            title: $.t('mcp.revokeTitle'),
            width: 'narrow',
            closeOnEscape: !$.revoking,
            showCloseButton: !$.revoking,
            onClose: $.closeRevoke,
            slots: {
              footer: () => (
                <div className="flex justify-end gap-3">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        className: 'btn btn-secondary',
                        disabled: $.revoking,
                        onClick: $.closeRevoke,
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'destructive',
                        'data-testid': 'confirm-revoke',
                        type: 'button',
                        className: 'btn btn-danger',
                        disabled: $.revoking || $.loading,
                        onClick: $.revokeGrant,
                      })}
                    >
                      {ui.text($.revoking ? $.t('common.processing') : $.t('mcp.revoke'))}
                    </LiquidButton>
                  }
                </div>
              ),
            },
          })}
        >
          {
            <p className="text-sm text-gray-600 dark:text-gray-300">
              {ui.text(
                $.t('mcp.revokeConfirm', {
                  name: $.revokeTarget?.client_name || '',
                }),
              )}
            </p>
          }
          {$.revokeError ? (
            <p role="alert" className="mt-3 text-sm text-red-600 dark:text-red-400">
              {ui.text($.revokeError)}
            </p>
          ) : null}
        </BaseDialog>
      }
    </AppLayout>
  )
})
