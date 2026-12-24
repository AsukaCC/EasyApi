import { LiquidButton, LiquidInput, LiquidCard } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, onMounted, reactive, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import Select from '@/components/common/Select'
import Toggle from '@/components/common/Toggle'
import OpsRuntimeSettingsCard from '@/views/admin/ops/components/OpsRuntimeSettingsCard'
import OpsSettingsDialog from '@/views/admin/ops/components/OpsSettingsDialog'
import { adminAPI } from '@/api'
import { useAdminSettingsStore, useAppStore } from '@/stores'
import * as ui from '@/ui/view'

export default ui.view('OpsFeatureSettingsView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const adminSettingsStore = useAdminSettingsStore()
  const loading = ref(true)
  const saving = ref(false)
  const failed = ref(false)
  const showAdvanced = ref(false)
  const section = ref<'collection' | 'runtime'>('collection')
  const form = reactive({
    ops_realtime_monitoring_enabled: true,
    ops_query_mode_default: 'auto',
    ops_metrics_interval_seconds: '60',
  })

  const queryModeOptions = computed(() => [
    { value: 'auto', label: t('admin.ops.queryMode.auto') },
    { value: 'raw', label: t('admin.ops.queryMode.raw') },
    { value: 'preagg', label: t('admin.ops.queryMode.preagg') },
  ])

  async function load() {
    loading.value = true
    failed.value = false
    try {
      const settings = await adminSettingsStore.loadSettings()
      form.ops_realtime_monitoring_enabled = settings.ops_realtime_monitoring_enabled ?? true
      form.ops_query_mode_default = settings.ops_query_mode_default || 'auto'
      form.ops_metrics_interval_seconds = String(settings.ops_metrics_interval_seconds || 60)
    } catch {
      failed.value = true
    } finally {
      loading.value = false
    }
  }

  async function save() {
    const interval = Number(form.ops_metrics_interval_seconds)
    if (!Number.isInteger(interval) || interval < 60 || interval > 3600) {
      appStore.showError(t('admin.settings.moduleSettings.opsSettings.intervalError'))
      return
    }
    saving.value = true
    try {
      await adminAPI.settings.updateSettings({
        ops_realtime_monitoring_enabled: form.ops_realtime_monitoring_enabled,
        ops_query_mode_default: form.ops_query_mode_default,
        ops_metrics_interval_seconds: interval,
      })
      await adminSettingsStore.fetch(true)
      appStore.showSuccess(t('common.saved'))
    } catch {
      appStore.showError(t('admin.settings.moduleSettings.saveFailed'))
    } finally {
      saving.value = false
    }
  }

  onMounted(load)

  const label = (key: string) => t('admin.settings.moduleSettings.opsSettings.' + key)
  return () => {
    if (loading.value) return <LoadingState variant="page" />
    if (failed.value) return (
      <div role="alert" className="flex flex-wrap items-center gap-3 text-sm text-destructive">
        {t('admin.settings.moduleSettings.loadFailed')}
        <LiquidButton size="sm" variant="outline" onClick={load}>{t('common.tryAgain')}</LiquidButton>
      </div>
    )
    return (
      <>
        <div className="flex flex-wrap items-center gap-2">
          {(['collection', 'runtime'] as const).map(key => (
            <LiquidButton key={key} type="button" size="sm" variant={section.value === key ? 'default' : 'outline'}
              aria-pressed={section.value === key} onClick={() => { section.value = key }}>
              {t(key === 'collection' ? 'admin.ops.collectionSettings' : 'admin.ops.runtime.title')}
            </LiquidButton>
          ))}
          <LiquidButton type="button" size="sm" variant="outline" onClick={() => { showAdvanced.value = true }}>
            <Icon name="cog" size="sm" />{t('admin.ops.policySettings')}
          </LiquidButton>
        </div>
        {section.value === 'runtime' ? <OpsRuntimeSettingsCard /> : (
          <LiquidCard glass={false} className="min-w-0 gap-5 p-4 sm:p-6">
            <div className="flex items-center justify-between gap-4 border-b border-border pb-4">
              <span className="text-sm font-medium">{label('realtime')}</span>
              <Toggle className="shrink-0" aria-label={label('realtime')} modelValue={form.ops_realtime_monitoring_enabled}
                onUpdateModelValue={v => { form.ops_realtime_monitoring_enabled = v }} />
            </div>
            <div className="grid min-w-0 gap-4 md:grid-cols-2">
              <div className="grid min-w-0 gap-2">
                <span className="text-sm font-medium">{label('queryMode')}</span>
                <Select ariaLabel={label('queryMode')} modelValue={form.ops_query_mode_default}
                  options={queryModeOptions.value} onUpdateModelValue={(v: string) => { form.ops_query_mode_default = v }} />
              </div>
              <label className="grid min-w-0 gap-2">
                <span className="text-sm font-medium">{label('metricsInterval')}</span>
                <LiquidInput type="number" min={60} max={3600} step={1} value={form.ops_metrics_interval_seconds}
                  onChange={event => { form.ops_metrics_interval_seconds = event.target.value }} />
              </label>
            </div>
            <div className="flex justify-end">
              <LiquidButton type="button" disabled={saving.value} onClick={save}>
                {t(saving.value ? 'common.saving' : 'common.save')}
              </LiquidButton>
            </div>
          </LiquidCard>
        )}
        <OpsSettingsDialog show={showAdvanced.value} onClose={() => { showAdvanced.value = false }}
          onSaved={() => { showAdvanced.value = false }} />
      </>
    )
  }
})
