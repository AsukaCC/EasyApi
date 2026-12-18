import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { marked } from 'marked'
import DOMPurify from 'dompurify'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import Input from '@/components/common/Input'
import Icon from '@/components/icons/Icon'
import { useAdminComplianceStore, useAppStore, useAuthStore } from '@/stores'
import { getLocale } from '@/i18n'
import zhDocument from '../../../../docs/legal/admin-compliance.zh.md?raw'
import enDocument from '../../../../docs/legal/admin-compliance.en.md?raw'
import './AdminComplianceDialog.css'

import * as ui from '@/ui/view'

export default ui.view('AdminComplianceDialog', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const complianceStore = useAdminComplianceStore()
  const authStore = useAuthStore()
  const appStore = useAppStore()
  const typedPhrase = ref('')
  const attemptedSubmit = ref(false)

  marked.setOptions({
    breaks: true,
    gfm: true,
  })

  const visible = computed(() => authStore.isAuthenticated && authStore.isAdmin && complianceStore.shouldShow)
  const expectedPhrase = computed(() => complianceStore.expectedPhrase)
  const canSubmit = computed(() => typedPhrase.value.trim() === expectedPhrase.value)
  const currentDocument = computed(() => (getLocale() === 'zh' ? zhDocument : enDocument))
  const documentUrl = computed(() => {
    if (getLocale() === 'zh') {
      return (
        complianceStore.status?.document_url_zh ||
        'https://github.com/AsukaCC/EasySub2api/blob/main/docs/legal/admin-compliance.zh.md'
      )
    }
    return (
      complianceStore.status?.document_url_en ||
      'https://github.com/AsukaCC/EasySub2api/blob/main/docs/legal/admin-compliance.en.md'
    )
  })
  const inputError = computed(() => {
    if (!attemptedSubmit.value || canSubmit.value) {
      return ''
    }
    return t('adminCompliance.inputMismatch')
  })
  const renderedDocument = computed(() => {
    const html = marked.parse(currentDocument.value) as string
    return DOMPurify.sanitize(html)
  })

  watch(expectedPhrase, () => {
    typedPhrase.value = ''
    attemptedSubmit.value = false
  })

  watch(visible, (isVisible) => {
    if (isVisible) {
      typedPhrase.value = ''
      attemptedSubmit.value = false
    }
  })

  function noop(): void {
    // 强制确认弹窗不允许通过关闭按钮绕过。
  }

  async function submit(): Promise<void> {
    attemptedSubmit.value = true
    if (!canSubmit.value) {
      return
    }

    try {
      const status = await complianceStore.accept(typedPhrase.value.trim())
      if (!status.required) {
        appStore.showSuccess(t('adminCompliance.accepted'))
        typedPhrase.value = ''
        attemptedSubmit.value = false
      }
    } catch (error) {
      const message = (error as { message?: string })?.message || t('adminCompliance.acceptFailed')
      appStore.showError(message)
    }
  }

  async function logout(): Promise<void> {
    await authStore.logout()
    window.location.href = '/login'
  }

  const $ = ui.bindings({
    visible,
    t,
    noop,
    complianceStore,
    logout,
    canSubmit,
    submit,
    renderedDocument,
    documentUrl,
    expectedPhrase,
    inputError,
    typedPhrase,
  })
  return () => (
    <BaseDialog
      {...ui.props({
        'data-s-cb6cc0c95': '',
        show: $.visible,
        title: $.t('adminCompliance.title'),
        width: 'wide',
        closeOnEscape: false,
        closeOnClickOutside: false,
        showCloseButton: false,
        zIndex: 80,
        onClose: $.noop,
        slots: {
          footer: () => (
            <div data-s-cb6cc0c95="" className="components-admin-admin-compliance-dialog__panel-8">
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-cb6cc0c95': '',
                    variant: 'outline',
                    type: 'button',
                    className: 'btn btn-secondary',
                    disabled: $.complianceStore.submitting,
                    onClick: $.logout,
                  })}
                >
                  {ui.text($.t('adminCompliance.logout'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-cb6cc0c95': '',
                    type: 'button',
                    className: 'btn btn-primary',
                    disabled: !$.canSubmit || $.complianceStore.submitting,
                    onClick: $.submit,
                  })}
                >
                  {$.complianceStore.submitting ? (
                    <span data-s-cb6cc0c95="">{ui.text($.t('common.submitting'))}</span>
                  ) : (
                    <span data-s-cb6cc0c95="">{ui.text($.t('adminCompliance.accept'))}</span>
                  )}
                </LiquidButton>
              }
            </div>
          ),
        },
      })}
    >
      {
        <div data-s-cb6cc0c95="" className="components-admin-admin-compliance-dialog__panel">
          {
            <div data-s-cb6cc0c95="" className="components-admin-admin-compliance-dialog__panel-2">
              {
                <div data-s-cb6cc0c95="" className="components-admin-admin-compliance-dialog__panel-3">
                  {
                    <Icon
                      {...ui.props({
                        'data-s-cb6cc0c95': '',
                        name: 'exclamationTriangle',
                        size: 'md',
                        className: 'components-admin-admin-compliance-dialog__icon',
                      })}
                    />
                  }
                  {
                    <div data-s-cb6cc0c95="" className="components-admin-admin-compliance-dialog__panel-4">
                      {
                        <p
                          data-s-cb6cc0c95=""
                          className="components-admin-admin-compliance-dialog__description"
                        >
                          {ui.text($.t('adminCompliance.blockingNotice'))}
                        </p>
                      }
                      {
                        <p
                          data-s-cb6cc0c95=""
                          className="components-admin-admin-compliance-dialog__description-2"
                        >
                          {ui.text($.t('adminCompliance.riskNotice'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          }
          {
            <div data-s-cb6cc0c95="" className="components-admin-admin-compliance-dialog__panel-5">
              {
                <section data-s-cb6cc0c95="" className="components-admin-admin-compliance-dialog__section">
                  {
                    <div
                      {...ui.dom({
                        'data-s-cb6cc0c95': '',
                        className: 'legal-document-content',
                        dangerouslySetInnerHTML: { __html: $.renderedDocument },
                      })}
                    />
                  }
                </section>
              }
              {
                <aside data-s-cb6cc0c95="" className="components-admin-admin-compliance-dialog__aside">
                  {
                    <div data-s-cb6cc0c95="">
                      {
                        <p
                          data-s-cb6cc0c95=""
                          className="components-admin-admin-compliance-dialog__description-3"
                        >
                          {ui.text($.t('adminCompliance.version'))}
                        </p>
                      }
                      {
                        <p
                          data-s-cb6cc0c95=""
                          className="components-admin-admin-compliance-dialog__description-4"
                        >
                          {ui.text($.complianceStore.status?.version || 'v2026.06.10')}
                        </p>
                      }
                    </div>
                  }
                  {
                    <a
                      {...ui.dom({
                        'data-s-cb6cc0c95': '',
                        href: $.documentUrl,
                        target: '_blank',
                        rel: 'noopener noreferrer',
                        className: 'components-admin-admin-compliance-dialog__link',
                      })}
                    >
                      {<Icon {...ui.props({ 'data-s-cb6cc0c95': '', name: 'externalLink', size: 'sm' })} />}{' '}
                      {ui.text($.t('adminCompliance.openDocument'))}
                    </a>
                  }
                  {
                    <p
                      data-s-cb6cc0c95=""
                      className="components-admin-admin-compliance-dialog__description-5"
                    >
                      {ui.text($.t('adminCompliance.documentSource'))}
                    </p>
                  }
                </aside>
              }
            </div>
          }
          {
            <div data-s-cb6cc0c95="" className="components-admin-admin-compliance-dialog__panel-6">
              {
                <label
                  data-s-cb6cc0c95=""
                  htmlFor="admin-compliance-phrase"
                  className="components-admin-admin-compliance-dialog__label"
                >
                  {ui.text($.t('adminCompliance.inputLabel'))}
                </label>
              }
              {
                <div data-s-cb6cc0c95="" className="components-admin-admin-compliance-dialog__panel-7">
                  {ui.text($.expectedPhrase)}
                </div>
              }
              {
                <Input
                  {...ui.props({
                    'data-s-cb6cc0c95': '',
                    id: 'admin-compliance-phrase',
                    placeholder: $.t('adminCompliance.inputPlaceholder'),
                    autoComplete: 'off',
                    disabled: $.complianceStore.submitting,
                    error: $.inputError,
                    onEnter: $.submit,
                    modelValue: $.typedPhrase,
                    onUpdateModelValue: ($next: any) => {
                      $.typedPhrase = $next
                    },
                  })}
                />
              }
            </div>
          }
          {
            <p data-s-cb6cc0c95="" className="components-admin-admin-compliance-dialog__description-6">
              {ui.text($.t('adminCompliance.legalNote'))}
            </p>
          }
        </div>
      }
    </BaseDialog>
  )
})
