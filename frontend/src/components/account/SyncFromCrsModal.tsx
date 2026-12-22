import { LiquidButton, LiquidInput, LiquidCheckboxField } from '@/components/liquid'
import { computed, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import type { PreviewFromCRSResult } from '@/api/admin/accounts'

import * as ui from '@/ui/view'

export default ui.view('SyncFromCrsModal', ['show'], ['onClose', 'onSynced'], ['show'], (ctx) => {
  interface Props {
    show: boolean
  }

  interface Emits {
    (e: 'close'): void
    (e: 'synced'): void
  }

  const props = ctx.inputs<Props>()
  const emit = ctx.events<Emits>()

  const { t } = useI18n()
  const appStore = useAppStore()

  type Step = 'input' | 'preview' | 'result'
  const currentStep = ref<Step>('input')
  const previewing = ref(false)
  const syncing = ref(false)
  const previewResult = ref<PreviewFromCRSResult | null>(null)
  const selectedIds = ref(new Set<string>())
  const result = ref<Awaited<ReturnType<typeof adminAPI.accounts.syncFromCrs>> | null>(null)

  const form = reactive({
    base_url: '',
    username: '',
    password: '',
    sync_proxies: true,
  })

  const hasNewButNoneSelected = computed(() => {
    if (!previewResult.value) return false
    return previewResult.value.new_accounts.length > 0 && selectedIds.value.size === 0
  })

  const errorItems = computed(() => {
    if (!result.value?.items) return []
    return result.value.items.filter(
      (i) => i.action === 'failed' || (i.action === 'skipped' && i.error !== 'not selected'),
    )
  })

  watch(
    () => props.show,
    (open) => {
      if (open) {
        currentStep.value = 'input'
        previewResult.value = null
        selectedIds.value = new Set()
        result.value = null
        form.base_url = ''
        form.username = ''
        form.password = ''
        form.sync_proxies = true
      }
    },
  )

  const handleClose = () => {
    if (syncing.value || previewing.value) {
      return
    }
    emit('close')
  }

  const handleBack = () => {
    currentStep.value = 'input'
    previewResult.value = null
    selectedIds.value = new Set()
  }

  const selectAll = () => {
    if (!previewResult.value) return
    selectedIds.value = new Set(previewResult.value.new_accounts.map((a) => a.crs_account_id))
  }

  const selectNone = () => {
    selectedIds.value = new Set()
  }

  const toggleSelect = (id: string) => {
    const s = new Set(selectedIds.value)
    if (s.has(id)) {
      s.delete(id)
    } else {
      s.add(id)
    }
    selectedIds.value = s
  }

  const handlePreview = async () => {
    if (!form.base_url.trim() || !form.username.trim() || !form.password.trim()) {
      appStore.showError(t('admin.accounts.syncMissingFields'))
      return
    }

    previewing.value = true
    try {
      const res = await adminAPI.accounts.previewFromCrs({
        base_url: form.base_url.trim(),
        username: form.username.trim(),
        password: form.password,
      })
      previewResult.value = res
      // Auto-select all new accounts
      selectedIds.value = new Set(res.new_accounts.map((a) => a.crs_account_id))
      currentStep.value = 'preview'
    } catch (error: any) {
      appStore.showError(error?.message || t('admin.accounts.crsPreviewFailed'))
    } finally {
      previewing.value = false
    }
  }

  const handleSync = async () => {
    if (!form.base_url.trim() || !form.username.trim() || !form.password.trim()) {
      appStore.showError(t('admin.accounts.syncMissingFields'))
      return
    }

    syncing.value = true
    try {
      const res = await adminAPI.accounts.syncFromCrs({
        base_url: form.base_url.trim(),
        username: form.username.trim(),
        password: form.password,
        sync_proxies: form.sync_proxies,
        selected_account_ids: [...selectedIds.value],
      })
      result.value = res
      currentStep.value = 'result'

      if (res.failed > 0) {
        appStore.showError(t('admin.accounts.syncCompletedWithErrors', res))
      } else {
        appStore.showSuccess(t('admin.accounts.syncCompleted', res))
      }
      emit('synced')
    } catch (error: any) {
      appStore.showError(error?.message || t('admin.accounts.syncFailed'))
    } finally {
      syncing.value = false
    }
  }

  const $ = ui.bindings({
    t,
    handleClose,
    previewing,
    currentStep,
    syncing,
    handleBack,
    hasNewButNoneSelected,
    handleSync,
    handlePreview,
    form,
    previewResult,
    selectAll,
    selectNone,
    selectedIds,
    toggleSelect,
    result,
    errorItems,
  })
  return () => (
    <BaseDialog
      {...ui.props({
        show: ctx.props.show,
        title: $.t('admin.accounts.syncFromCrsTitle'),
        width: 'normal',
        closeOnClickOutside: true,
        onClose: $.handleClose,
        slots: {
          footer: () => (
            <div className="components-account-sync-from-crs-modal__panel-23">
              {$.currentStep === 'input' ? (
                <>
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        className: '',
                        type: 'button',
                        disabled: $.previewing,
                        onClick: $.handleClose,
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        className: '',
                        type: 'submit',
                        form: 'sync-from-crs-form',
                        disabled: $.previewing,
                      })}
                    >
                      {ui.text(
                        $.previewing ? $.t('admin.accounts.crsPreviewing') : $.t('admin.accounts.crsPreview'),
                      )}
                    </LiquidButton>
                  }
                </>
              ) : $.currentStep === 'preview' ? (
                <>
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        className: '',
                        type: 'button',
                        disabled: $.syncing,
                        onClick: $.handleBack,
                      })}
                    >
                      {ui.text($.t('admin.accounts.crsBack'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        className: '',
                        type: 'button',
                        disabled: $.syncing || $.hasNewButNoneSelected,
                        onClick: $.handleSync,
                      })}
                    >
                      {ui.text($.syncing ? $.t('admin.accounts.syncing') : $.t('admin.accounts.syncNow'))}
                    </LiquidButton>
                  }
                </>
              ) : $.currentStep === 'result' ? (
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    className: '',
                    type: 'button',
                    onClick: $.handleClose,
                  })}
                >
                  {ui.text($.t('common.close'))}
                </LiquidButton>
              ) : null}
            </div>
          ),
        },
      })}
    >
      {$.currentStep === 'input' ? (
        <form
          {...ui.dom({
            id: 'sync-from-crs-form',
            className: 'components-account-sync-from-crs-modal__form',
            onSubmit: ui.event(['prevent'], $.handlePreview),
          })}
        >
          {
            <div className="components-account-sync-from-crs-modal__panel">
              {ui.text($.t('admin.accounts.syncFromCrsDesc'))}
            </div>
          }
          {
            <div className="components-account-sync-from-crs-modal__panel-2">
              {ui.text($.t('admin.accounts.crsUpdateBehaviorNote'))}
            </div>
          }
          {
            <div className="components-account-sync-from-crs-modal__panel-3">
              {ui.text($.t('admin.accounts.crsVersionRequirement'))}
            </div>
          }
          {
            <div className="components-account-sync-from-crs-modal__panel-4">
              {
                <div>
                  {
                    <label htmlFor="crs-base-url" className="input-label">
                      {ui.text($.t('admin.accounts.crsBaseUrl'))}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          id: 'crs-base-url',
                          type: 'text',
                          className: 'input',
                          required: true,
                          placeholder: $.t('admin.accounts.crsBaseUrlPlaceholder'),
                        },
                        ui.control(
                          'input',
                          'text',
                          $.form.base_url,
                          ($next: any) => {
                            $.form.base_url = $next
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
                <div className="components-account-sync-from-crs-modal__panel-5">
                  {
                    <div>
                      {
                        <label htmlFor="crs-username" className="input-label">
                          {ui.text($.t('admin.accounts.crsUsername'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              id: 'crs-username',
                              type: 'text',
                              className: 'input',
                              required: true,
                              autoComplete: 'username',
                            },
                            ui.control(
                              'input',
                              'text',
                              $.form.username,
                              ($next: any) => {
                                $.form.username = $next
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
                        <label htmlFor="crs-password" className="input-label">
                          {ui.text($.t('admin.accounts.crsPassword'))}
                        </label>
                      }
                      {
                        <LiquidInput passwordToggle={false}
                          {...ui.dom(
                            {
                              id: 'crs-password',
                              type: 'password',
                              className: 'input',
                              required: true,
                              autoComplete: 'current-password',
                            },
                            ui.control(
                              'input',
                              'password',
                              $.form.password,
                              ($next: any) => {
                                $.form.password = $next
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
                <label className="components-account-sync-from-crs-modal__label">
                  {
                    <LiquidCheckboxField
                      {...ui.props(
                        { type: 'checkbox', className: 'components-account-sync-from-crs-modal__field' },
                        ui.control(
                          'input',
                          'checkbox',
                          $.form.sync_proxies,
                          ($next: any) => {
                            $.form.sync_proxies = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }{' '}
                  {ui.text($.t('admin.accounts.syncProxies'))}
                </label>
              }
            </div>
          }
        </form>
      ) : $.currentStep === 'preview' && $.previewResult ? (
        <div className="components-account-sync-from-crs-modal__form">
          {$.previewResult.existing_accounts.length ? (
            <div className="components-account-sync-from-crs-modal__panel-6">
              {
                <div className="components-account-sync-from-crs-modal__panel-7">
                  {ui.text($.t('admin.accounts.crsExistingAccounts'))}{' '}
                  {
                    <span className="components-account-sync-from-crs-modal__text">
                      {'('}
                      {ui.text($.previewResult.existing_accounts.length)}
                      {')'}
                    </span>
                  }
                </div>
              }
              {
                <div className="components-account-sync-from-crs-modal__panel-8">
                  {ui.list($.previewResult.existing_accounts, (acc) => (
                    <div key={acc.crs_account_id} className="components-account-sync-from-crs-modal__panel-9">
                      {
                        <span className="components-account-sync-from-crs-modal__text-2">
                          {ui.text(acc.platform)}
                          {' / '}
                          {ui.text(acc.type)}
                        </span>
                      }
                      {
                        <span className="components-account-sync-from-crs-modal__text-3">
                          {ui.text(acc.name)}
                        </span>
                      }
                    </div>
                  ))}
                </div>
              }
            </div>
          ) : null}
          {$.previewResult.new_accounts.length ? (
            <div>
              {
                <div className="components-account-sync-from-crs-modal__panel-10">
                  {
                    <div className="components-account-sync-from-crs-modal__panel-11">
                      {ui.text($.t('admin.accounts.crsNewAccounts'))}{' '}
                      {
                        <span className="components-account-sync-from-crs-modal__text">
                          {'('}
                          {ui.text($.previewResult.new_accounts.length)}
                          {')'}
                        </span>
                      }
                    </div>
                  }
                  {
                    <div className="components-account-sync-from-crs-modal__panel-12">
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            className: 'components-account-sync-from-crs-modal__action',
                            onClick: $.selectAll,
                          })}
                        >
                          {ui.text($.t('admin.accounts.crsSelectAll'))}
                        </LiquidButton>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            className: 'components-account-sync-from-crs-modal__action-2',
                            onClick: $.selectNone,
                          })}
                        >
                          {ui.text($.t('admin.accounts.crsSelectNone'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="components-account-sync-from-crs-modal__panel-13">
                  {ui.list($.previewResult.new_accounts, (acc) => (
                    <label
                      key={acc.crs_account_id}
                      className="components-account-sync-from-crs-modal__label-2"
                    >
                      {
                        <LiquidCheckboxField
                          {...ui.props({
                            type: 'checkbox',
                            checked: $.selectedIds.has(acc.crs_account_id),
                            className: 'components-account-sync-from-crs-modal__field',
                            onNativeChange: () => {
                              $.toggleSelect(acc.crs_account_id)
                            },
                          })}
                        />
                      }
                      {
                        <span className="components-account-sync-from-crs-modal__text-4">
                          {ui.text(acc.platform)}
                          {' / '}
                          {ui.text(acc.type)}
                        </span>
                      }
                      {
                        <span className="components-account-sync-from-crs-modal__text-5">
                          {ui.text(acc.name)}
                        </span>
                      }
                    </label>
                  ))}
                </div>
              }
              {
                <div className="components-account-sync-from-crs-modal__panel-14">
                  {ui.text(
                    $.t('admin.accounts.crsSelectedCount', {
                      count: $.selectedIds.size,
                    }),
                  )}
                </div>
              }
            </div>
          ) : null}
          {
            <div className="components-account-sync-from-crs-modal__panel-15">
              {
                <span>
                  {ui.text($.t('admin.accounts.syncProxies'))}
                  {':'}
                </span>
              }
              {
                <span
                  {...ui.dom({
                    className: $.form.sync_proxies
                      ? 'components-account-sync-from-crs-modal__text-6'
                      : 'components-account-sync-from-crs-modal__text-7',
                  })}
                >
                  {ui.text($.form.sync_proxies ? $.t('common.yes') : $.t('common.no'))}
                </span>
              }
            </div>
          }
          {!$.previewResult.new_accounts.length ? (
            <div className="components-account-sync-from-crs-modal__panel-16">
              {ui.text($.t('admin.accounts.crsNoNewAccounts'))}{' '}
              {$.previewResult.existing_accounts.length ? (
                <span>
                  {ui.text(
                    $.t('admin.accounts.crsWillUpdate', {
                      count: $.previewResult.existing_accounts.length,
                    }),
                  )}
                </span>
              ) : null}
            </div>
          ) : null}
        </div>
      ) : $.currentStep === 'result' && $.result ? (
        <div className="components-account-sync-from-crs-modal__form">
          {
            <div className="components-account-sync-from-crs-modal__panel-17">
              {
                <div className="components-account-sync-from-crs-modal__panel-11">
                  {ui.text($.t('admin.accounts.syncResult'))}
                </div>
              }
              {
                <div className="components-account-sync-from-crs-modal__panel-18">
                  {ui.text($.t('admin.accounts.syncResultSummary', $.result))}
                </div>
              }
              {$.errorItems.length ? (
                <div className="components-account-sync-from-crs-modal__panel-19">
                  {
                    <div className="components-account-sync-from-crs-modal__panel-20">
                      {ui.text($.t('admin.accounts.syncErrors'))}
                    </div>
                  }
                  {
                    <div className="components-account-sync-from-crs-modal__panel-21">
                      {ui.list($.errorItems, (item, idx) => (
                        <div key={idx} className="components-account-sync-from-crs-modal__panel-22">
                          {ui.text(item.kind)} {ui.text(item.crs_account_id)}
                          {' — '}
                          {ui.text(item.action)}
                          {ui.text(item.error ? `: ${item.error}` : '')}
                        </div>
                      ))}
                    </div>
                  }
                </div>
              ) : null}
            </div>
          }
        </div>
      ) : null}
    </BaseDialog>
  )
})
