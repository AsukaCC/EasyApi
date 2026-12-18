import { LiquidButton } from '@/components/liquid'
import { buttonVariants } from '@asukacc/liquid-sc/button'
import { computed, onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { marked } from 'marked'
import DOMPurify from 'dompurify'
import AppLayout from '@/components/layout/AppLayout'
import Toggle from '@/components/common/Toggle'
import { adminAPI } from '@/api'
import { useAdminSettingsStore, useAppStore } from '@/stores'
import { RouterLink } from '@/router/navigation'
import './UsageGuideSettingsView.css'

import * as ui from '@/ui/view'

export default ui.view('UsageGuideSettingsView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const adminSettingsStore = useAdminSettingsStore()
  const manageFeatureLinkClass = buttonVariants({ variant: 'outline', size: 'sm' })
  const content = ref('')
  const enabled = ref(false)
  const loading = ref(false)
  const saving = ref(false)
  const maxBytes = 1 << 20
  const contentBytes = computed(() => new TextEncoder().encode(content.value).length)
  const previewHtml = computed(() => DOMPurify.sanitize(marked.parse(content.value || '') as string))

  async function load() {
    loading.value = true
    try {
      const settings = await adminSettingsStore.loadSettings()
      content.value = settings.usage_guide_content_md || ''
      enabled.value = settings.usage_guide_enabled === true
    } catch {
      appStore.showError(t('admin.settings.usageGuide.loadFailed'))
    } finally {
      loading.value = false
    }
  }

  async function save() {
    if (saving.value || contentBytes.value > maxBytes) return
    saving.value = true
    try {
      const updated = await adminAPI.settings.updateSettings({
        usage_guide_enabled: enabled.value,
        usage_guide_content_md: content.value,
      })
      content.value = updated.usage_guide_content_md || ''
      enabled.value = updated.usage_guide_enabled === true
      appStore.showSuccess(t('admin.settings.usageGuide.saved'))
      await Promise.all([appStore.fetchPublicSettings(true), adminSettingsStore.fetch(true)])
    } catch {
      appStore.showError(t('admin.settings.usageGuide.saveFailed'))
    } finally {
      saving.value = false
    }
  }

  onMounted(load)

  const $ = ui.bindings({
    manageFeatureLinkClass,
    t,
    loading,
    saving,
    enabled,
    contentBytes,
    maxBytes,
    content,
    previewHtml,
    save,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-91e7eb4e3': '',
        slots: {
          'header-actions': () => (
            <RouterLink
              {...ui.props({
                'data-s-91e7eb4e3': '',
                className: $.manageFeatureLinkClass,
                to: '/admin/settings/features',
              })}
            >
              {ui.text($.t('admin.settings.usageGuide.manageFeature'))}
            </RouterLink>
          ),
        },
      })}
    >
      {
        <main data-s-91e7eb4e3="" className="usage-guide-settings-page page-stack">
          {
            <section data-s-91e7eb4e3="" className="usage-guide-editor card">
              {
                <div data-s-91e7eb4e3="" className="usage-guide-editor__toolbar">
                  {<span data-s-91e7eb4e3="">{ui.text($.t('admin.settings.usageGuide.contentLabel'))}</span>}
                  {
                    <div data-s-91e7eb4e3="" className="usage-guide-editor__toolbar-actions">
                      {
                        <label data-s-91e7eb4e3="" className="usage-guide-editor__switch">
                          {
                            <span data-s-91e7eb4e3="">
                              {ui.text($.t('admin.settings.usageGuide.enabledLabel'))}
                            </span>
                          }
                          {
                            <Toggle
                              {...ui.props({
                                'data-s-91e7eb4e3': '',
                                disabled: $.loading || $.saving,
                                modelValue: $.enabled,
                                onUpdateModelValue: ($next: any) => {
                                  $.enabled = $next
                                },
                              })}
                            />
                          }
                        </label>
                      }
                      {
                        <span
                          {...ui.dom({
                            'data-s-91e7eb4e3': '',
                            className: $.contentBytes > $.maxBytes ? 'is-invalid' : 'muted',
                          })}
                        >
                          {ui.text($.contentBytes)}
                          {' / '}
                          {ui.text($.maxBytes)}
                          {' bytes'}
                        </span>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-91e7eb4e3="" className="usage-guide-editor__grid">
                  {
                    <textarea
                      {...ui.dom(
                        {
                          'data-s-91e7eb4e3': '',
                          className: 'input usage-guide-editor__textarea',
                          placeholder: $.t('admin.settings.usageGuide.placeholder'),
                        },
                        ui.control(
                          'textarea',
                          '',
                          $.content,
                          ($next: any) => {
                            $.content = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <div
                      {...ui.dom({
                        'data-s-91e7eb4e3': '',
                        className: 'usage-guide-preview markdown-body',
                        dangerouslySetInnerHTML: { __html: $.previewHtml },
                      })}
                    />
                  }
                </div>
              }
              {
                <div data-s-91e7eb4e3="" className="usage-guide-editor__footer">
                  {
                    <span data-s-91e7eb4e3="" className="muted">
                      {ui.text(
                        $.enabled
                          ? $.t('admin.settings.usageGuide.enabledHint')
                          : $.t('admin.settings.usageGuide.disabledHint'),
                      )}
                    </span>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-91e7eb4e3': '',
                        type: 'button',
                        className: 'btn btn-primary',
                        disabled: $.saving || $.contentBytes > $.maxBytes,
                        onClick: $.save,
                      })}
                    >
                      {ui.text($.saving ? $.t('common.saving') : $.t('common.save'))}
                    </LiquidButton>
                  }
                </div>
              }
            </section>
          }
        </main>
      }
    </AppLayout>
  )
})
