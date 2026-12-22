import { LiquidButton, LiquidInput } from '@/components/liquid'
import { onMounted, reactive, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import Toggle from '@/components/common/Toggle'
import { adminAPI } from '@/api'
import { useAdminSettingsStore, useAppStore } from '@/stores'
import './RiskControlSystemSettings.css'

import * as ui from '@/ui/view'

export default ui.view('RiskControlSystemSettings', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const adminSettingsStore = useAdminSettingsStore()
  const loading = ref(true)
  const saving = ref(false)
  const form = reactive({ enabled: false, ttl: 3600 })

  async function load() {
    loading.value = true
    try {
      const settings = await adminSettingsStore.loadSettings()
      form.enabled = Boolean(settings.cyber_session_block_enabled)
      form.ttl = settings.cyber_session_block_ttl_seconds || 3600
    } catch {
      appStore.showError(t('admin.settings.featureManagement.loadFailed'))
    } finally {
      loading.value = false
    }
  }

  async function save() {
    const ttl = Math.floor(Number(form.ttl))
    if (form.enabled && (!Number.isInteger(ttl) || ttl < 1 || ttl > 604800)) {
      appStore.showError(t('admin.settings.featureManagement.riskSettings.ttlError'))
      return
    }
    saving.value = true
    try {
      await adminAPI.settings.updateSettings({
        cyber_session_block_enabled: form.enabled,
        cyber_session_block_ttl_seconds: ttl || 3600,
      })
      await adminSettingsStore.fetch(true)
      appStore.showSuccess(t('common.saved'))
    } catch {
      appStore.showError(t('admin.settings.featureManagement.saveFailed'))
    } finally {
      saving.value = false
    }
  }

  onMounted(load)

  const $ = ui.bindings({ t, loading, saving, form, save })
  return () => (
    <section data-s-eb354caad="" className="card risk-system-settings">
      {
        <div data-s-eb354caad="" className="risk-system-settings__heading">
          {
            <div data-s-eb354caad="">
              {
                <h2 data-s-eb354caad="">
                  {ui.text($.t('admin.settings.features.riskControl.cyberSessionBlock'))}
                </h2>
              }
              {
                <p data-s-eb354caad="">
                  {ui.text($.t('admin.settings.features.riskControl.cyberSessionBlockHint'))}
                </p>
              }
            </div>
          }
          {
            <Toggle
              {...ui.props({
                'data-s-eb354caad': '',
                disabled: $.loading || $.saving,
                modelValue: $.form.enabled,
                onUpdateModelValue: ($next: any) => {
                  $.form.enabled = $next
                },
              })}
            />
          }
        </div>
      }
      {$.form.enabled ? (
        <label data-s-eb354caad="" className="risk-system-settings__field">
          {
            <span data-s-eb354caad="">
              {ui.text($.t('admin.settings.features.riskControl.cyberSessionBlockTTL'))}
            </span>
          }
          {
            <LiquidInput
              {...ui.dom(
                { 'data-s-eb354caad': '', className: 'input', type: 'number', min: '1', max: '604800' },
                ui.control(
                  'input',
                  'number',
                  $.form.ttl,
                  ($next: any) => {
                    $.form.ttl = $next
                  },
                  ['number'],
                  undefined,
                ),
              )}
            />
          }
        </label>
      ) : null}
      {
        <div data-s-eb354caad="" className="risk-system-settings__actions">
          {
            <LiquidButton
              {...ui.props({
                'data-s-eb354caad': '',
                type: 'button',
                className: '',
                disabled: $.loading || $.saving,
                onClick: $.save,
              })}
            >
              {ui.text($.saving ? $.t('common.saving') : $.t('common.save'))}
            </LiquidButton>
          }
        </div>
      }
    </section>
  )
})
