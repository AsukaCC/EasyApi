import { LiquidButton } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import { ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { passkeyAPI, type PasskeyCredentialSummary } from '@/api'
import { Icon } from '@/components/icons'
import { useAppStore } from '@/stores/app'

import * as ui from '@/ui/view'

export default ui.view('ProfilePasskeyCard', ['enabled'], [], ['enabled'], (ctx) => {
  const props = ctx.inputs<{ enabled: boolean }>()

  const { t } = useI18n()
  const appStore = useAppStore()
  const supported = passkeyAPI.isSupported()
  const loading = ref(false)
  const busy = ref(false)
  const showAddForm = ref(false)
  const newName = ref('')
  const newPassword = ref('')
  const deleteTarget = ref<PasskeyCredentialSummary | null>(null)
  const deletePassword = ref('')
  const credentials = ref<PasskeyCredentialSummary[]>([])

  // apiClient 拦截器把错误规范化为 { code, reason, message }；
  // 透出后端消息（如密码错误），否则回退到通用文案。
  function extractErrorMessage(error: unknown, fallback: string): string {
    const message = (error as { message?: string }).message
    return typeof message === 'string' && message.length > 0 ? message : fallback
  }

  async function loadCredentials(): Promise<void> {
    if (!props.enabled) {
      credentials.value = []
      return
    }
    loading.value = true
    try {
      credentials.value = await passkeyAPI.list()
    } catch (error) {
      // 字符串错误码在 reason 字段（code 是数字状态码）；
      // 设置变更竞态下后端仍可能返回 PASSKEY_DISABLED，静默处理
      const reason = (error as { reason?: string }).reason
      if (reason !== 'PASSKEY_DISABLED') {
        appStore.showError(t('profile.passkey.loadFailed'))
      }
    } finally {
      loading.value = false
    }
  }

  async function addPasskey(): Promise<void> {
    if (newPassword.value.length === 0) return
    busy.value = true
    try {
      await passkeyAPI.register(newName.value.trim(), newPassword.value)
      appStore.showSuccess(t('profile.passkey.added'))
      cancelAdd()
      await loadCredentials()
    } catch (error) {
      if (!(error instanceof DOMException && error.name === 'NotAllowedError')) {
        appStore.showError(extractErrorMessage(error, t('profile.passkey.addFailed')))
      }
    } finally {
      busy.value = false
    }
  }

  function cancelAdd(): void {
    showAddForm.value = false
    newName.value = ''
    newPassword.value = ''
  }

  async function renamePasskey(credential: PasskeyCredentialSummary): Promise<void> {
    const name = window.prompt(t('profile.passkey.renamePrompt'), credential.name)?.trim()
    if (!name || name === credential.name) return
    busy.value = true
    try {
      await passkeyAPI.rename(credential.id, name)
      credential.name = name
      appStore.showSuccess(t('profile.passkey.renamed'))
    } catch {
      appStore.showError(t('profile.passkey.renameFailed'))
    } finally {
      busy.value = false
    }
  }

  function deletePasskey(credential: PasskeyCredentialSummary): void {
    deleteTarget.value = credential
    deletePassword.value = ''
  }

  function closeDeleteDialog(): void {
    deleteTarget.value = null
    deletePassword.value = ''
  }

  async function confirmDelete(): Promise<void> {
    const credential = deleteTarget.value
    if (!credential || deletePassword.value.length === 0) return
    busy.value = true
    try {
      await passkeyAPI.remove(credential.id, deletePassword.value)
      credentials.value = credentials.value.filter((item) => item.id !== credential.id)
      appStore.showSuccess(t('profile.passkey.deleted'))
      closeDeleteDialog()
    } catch (error) {
      // 密码错误等失败保持对话框打开，允许重试
      appStore.showError(extractErrorMessage(error, t('profile.passkey.deleteFailed')))
    } finally {
      busy.value = false
    }
  }

  function formatDate(value: string): string {
    return formatDateWithOptions(
      new Date(value),
      {
        year: 'numeric',
        month: 'short',
        day: 'numeric',
      },
      undefined,
    )
  }

  watch(
    () => props.enabled,
    () => {
      void loadCredentials()
    },
    { immediate: true },
  )

  const $ = ui.bindings({
    t,
    busy,
    showAddForm,
    supported,
    addPasskey,
    newName,
    newPassword,
    cancelAdd,
    loading,
    credentials,
    formatDate,
    renamePasskey,
    deletePasskey,
    closeDeleteDialog,
    deleteTarget,
    confirmDelete,
    deletePassword,
  })
  return () => (
    <div className="card">
      {
        <div className="components-user-profile-profile-passkey-card__panel">
          {
            <div>
              {
                <h2 className="components-user-profile-profile-passkey-card__heading">
                  {ui.text($.t('profile.passkey.title'))}
                </h2>
              }
              {
                <p className="components-user-profile-profile-passkey-card__description">
                  {ui.text($.t('profile.passkey.description'))}
                </p>
              }
            </div>
          }
          {ctx.props.enabled && $.supported && !$.showAddForm ? (
            <LiquidButton
              {...ui.props({
                type: 'button',
                className: 'btn btn-primary',
                disabled: $.busy,
                onClick: () => {
                  $.showAddForm = true
                },
              })}
            >
              {ui.text($.t('profile.passkey.add'))}
            </LiquidButton>
          ) : null}
        </div>
      }
      {
        <div className="components-user-profile-profile-passkey-card__panel-2">
          {!ctx.props.enabled ? (
            <div className="components-user-profile-profile-passkey-card__panel-3">
              {ui.text($.t('profile.passkey.featureDisabled'))}
            </div>
          ) : null}
          {ctx.props.enabled && !$.supported ? (
            <div className="components-user-profile-profile-passkey-card__panel-4">
              {ui.text($.t('profile.passkey.unsupported'))}
            </div>
          ) : null}
          {
            <div>
              {ctx.props.enabled && $.supported && $.showAddForm ? (
                <form
                  {...ui.dom({
                    className: 'components-user-profile-profile-passkey-card__form',
                    onSubmit: ui.event(['prevent'], $.addPasskey),
                  })}
                >
                  {
                    <div className="components-user-profile-profile-passkey-card__panel-5">
                      {
                        <div>
                          {
                            <label htmlFor="passkey-name" className="input-label">
                              {ui.text($.t('profile.passkey.name'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  id: 'passkey-name',
                                  className: 'input',
                                  maxLength: '100',
                                  placeholder: $.t('profile.passkey.namePlaceholder'),
                                  autoFocus: true,
                                },
                                ui.control(
                                  'input',
                                  '',
                                  $.newName,
                                  ($next: any) => {
                                    $.newName = $next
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
                            <label htmlFor="passkey-add-password" className="input-label">
                              {ui.text($.t('profile.currentPassword'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  id: 'passkey-add-password',
                                  type: 'password',
                                  autoComplete: 'current-password',
                                  className: 'input',
                                  placeholder: $.t('profile.passkey.passwordPlaceholder'),
                                },
                                ui.control(
                                  'input',
                                  'password',
                                  $.newPassword,
                                  ($next: any) => {
                                    $.newPassword = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="components-user-profile-profile-passkey-card__panel-6">
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'outline',
                            type: 'button',
                            className: 'btn btn-secondary',
                            disabled: $.busy,
                            onClick: $.cancelAdd,
                          })}
                        >
                          {ui.text($.t('common.cancel'))}
                        </LiquidButton>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            type: 'submit',
                            className: 'btn btn-primary',
                            disabled: $.busy || $.newPassword.length === 0,
                          })}
                        >
                          {ui.text($.busy ? $.t('common.processing') : $.t('profile.passkey.continue'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                </form>
              ) : null}
              {$.loading ? (
                <div className="components-user-profile-profile-passkey-card__panel-7">
                  {<div className="components-user-profile-profile-passkey-card__panel-8" />}
                </div>
              ) : $.credentials.length === 0 ? (
                <div className="components-user-profile-profile-passkey-card__panel-9">
                  {ui.text($.t('profile.passkey.empty'))}
                </div>
              ) : (
                <div className="components-user-profile-profile-passkey-card__panel-10">
                  {ui.list($.credentials, (credential) => (
                    <div
                      key={credential.id}
                      className="components-user-profile-profile-passkey-card__panel-11"
                    >
                      {
                        <div className="components-user-profile-profile-passkey-card__panel-12">
                          {
                            <div className="components-user-profile-profile-passkey-card__panel-13">
                              {
                                <Icon
                                  {...ui.props({
                                    name: 'key',
                                    size: 'md',
                                    className: 'components-user-profile-profile-passkey-card__icon',
                                  })}
                                />
                              }
                              {
                                <p className="components-user-profile-profile-passkey-card__description-2">
                                  {ui.text(credential.name)}
                                </p>
                              }
                              {credential.backup ? (
                                <span className="components-user-profile-profile-passkey-card__text">
                                  {ui.text($.t('profile.passkey.synced'))}
                                </span>
                              ) : null}
                            </div>
                          }
                          {
                            <p className="components-user-profile-profile-passkey-card__description-3">
                              {ui.text(
                                $.t('profile.passkey.createdAt', {
                                  date: $.formatDate(credential.created_at),
                                }),
                              )}{' '}
                              {credential.last_used_at ? (
                                <>
                                  {' · '}
                                  {ui.text(
                                    $.t('profile.passkey.lastUsed', {
                                      date: $.formatDate(credential.last_used_at),
                                    }),
                                  )}
                                </>
                              ) : null}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div className="components-user-profile-profile-passkey-card__panel-14">
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'outline',
                                size: 'sm',
                                type: 'button',
                                className: 'btn btn-secondary btn-sm',
                                disabled: $.busy,
                                onClick: () => {
                                  $.renamePasskey(credential)
                                },
                              })}
                            >
                              {ui.text($.t('common.edit'))}
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                size: 'sm',
                                type: 'button',
                                className:
                                  'components-user-profile-profile-passkey-card__action btn btn-ghost btn-sm',
                                disabled: $.busy,
                                onClick: () => {
                                  $.deletePasskey(credential)
                                },
                              })}
                            >
                              {ui.text($.t('common.delete'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  ))}
                </div>
              )}
            </div>
          }
        </div>
      }
      {$.deleteTarget ? (
        <div className="components-user-profile-profile-passkey-card__panel-15">
          {
            <div className="components-user-profile-profile-passkey-card__panel-16">
              {
                <div
                  {...ui.dom({
                    className: 'components-user-profile-profile-passkey-card__panel-17',
                    onClick: $.closeDeleteDialog,
                  })}
                />
              }
              {
                <div className="components-user-profile-profile-passkey-card__panel-18 card-body">
                  {
                    <h3 className="components-user-profile-profile-passkey-card__heading-2">
                      {ui.text($.t('profile.passkey.deleteTitle'))}
                    </h3>
                  }
                  {
                    <p className="components-user-profile-profile-passkey-card__description-4">
                      {ui.text(
                        $.t('profile.passkey.deleteConfirm', {
                          name: $.deleteTarget.name,
                        }),
                      )}
                    </p>
                  }
                  {
                    <form
                      {...ui.dom({
                        className: 'components-user-profile-profile-passkey-card__form-2',
                        onSubmit: ui.event(['prevent'], $.confirmDelete),
                      })}
                    >
                      {
                        <div>
                          {
                            <label htmlFor="passkey-delete-password" className="input-label">
                              {ui.text($.t('profile.currentPassword'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  id: 'passkey-delete-password',
                                  type: 'password',
                                  autoComplete: 'current-password',
                                  className: 'input',
                                  placeholder: $.t('profile.passkey.passwordPlaceholder'),
                                  autoFocus: true,
                                },
                                ui.control(
                                  'input',
                                  'password',
                                  $.deletePassword,
                                  ($next: any) => {
                                    $.deletePassword = $next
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
                        <div className="components-user-profile-profile-passkey-card__panel-19">
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'outline',
                                type: 'button',
                                className: 'btn btn-secondary',
                                disabled: $.busy,
                                onClick: $.closeDeleteDialog,
                              })}
                            >
                              {ui.text($.t('common.cancel'))}
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'destructive',
                                type: 'submit',
                                className: 'btn btn-danger',
                                disabled: $.busy || $.deletePassword.length === 0,
                              })}
                            >
                              {ui.text($.busy ? $.t('common.processing') : $.t('common.delete'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </form>
                  }
                </div>
              }
            </div>
          }
        </div>
      ) : null}
    </div>
  )
})
