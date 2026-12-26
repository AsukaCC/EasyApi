import { useState } from 'react'
import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import { useAdminSettingsStore, useAppStore } from '@/stores'
import { adminAPI } from '@/api'
import type { OpsAdvancedSettings } from '@/api/admin/ops'
import { LiquidButton, LiquidInput } from '@/components/liquid'
import { isStepUpCancelled, useStepUp } from '@/composables/useStepUp'
import TotpStepUpDialog from '@/components/auth/TotpStepUpDialog'
import { errorFields, retentionFields } from './ops/preferences'
import { field, pair, SettingNumber, SettingSwitch } from './ops/components/PreferenceFields'

const CollectionDefaults = observer(function CollectionDefaults() {
  const { t } = useI18n()
  const admin = useAdminSettingsStore()
  const app = useAppStore()
  const [step] = useState(useStepUp)
  const [busy, setBusy] = useState(false)
  const active = admin.opsRealtimeMonitoringEnabled
  const mode = admin.opsQueryModeDefault
  const seconds = admin.opsMetricsIntervalSeconds
  if (!admin.loaded || (active && mode === 'auto' && seconds === 60)) return null

  async function restore() {
    setBusy(true)
    try {
      await step.run(() => adminAPI.settings.updateSettings({
        ops_realtime_monitoring_enabled: true, ops_query_mode_default: 'auto', ops_metrics_interval_seconds: 60,
      }))
      await admin.fetch(true)
      app.showSuccess(t('common.saved'))
    } catch (error) {
      if (!isStepUpCancelled(error)) app.showError(t('admin.settings.moduleSettings.saveFailed'))
    } finally {
      setBusy(false)
    }
  }

  return <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg bg-muted/50 p-3">
    <div className="min-w-0 space-y-1 text-xs text-muted-foreground">
      <div className="font-medium text-foreground">{t('admin.ops.preferences.legacy')}</div>
      {t('admin.ops.preferences.overrides', {
        state: t(active ? 'admin.ops.preferences.on' : 'admin.ops.preferences.off'),
        mode: t('admin.ops.queryMode.' + mode), seconds,
      })}
    </div>
    <LiquidButton type="button" size="sm" variant="outline" disabled={busy} onClick={restore}>
      {t('admin.ops.preferences.restore')}
    </LiquidButton>
    <TotpStepUpDialog controller={step} />
  </div>
})

export default observer(function TrafficPreferences({ value, onChange }: {
  value: OpsAdvancedSettings
  onChange: (value: OpsAdvancedSettings) => void
}) {
  const { t } = useI18n()
  const label = (key: string) => t('admin.ops.preferences.' + key)
  const change = (patch: Partial<OpsAdvancedSettings>) => onChange({ ...value, ...patch })
  const retention = value.data_retention
  const keep = (patch: Partial<typeof retention>) => change({ data_retention: { ...retention, ...patch } })
  return <div className="grid min-w-0 gap-4">
    <CollectionDefaults />
    <div className="grid gap-3">
      <SettingSwitch label={label('refresh')} checked={value.auto_refresh_enabled}
        onChange={auto_refresh_enabled => change({ auto_refresh_enabled })} />
      {value.auto_refresh_enabled && <SettingNumber label={label('seconds')} min={15} max={300}
        value={value.auto_refresh_interval_seconds} onChange={n => change({ auto_refresh_interval_seconds: n ?? NaN })} />}
      {(['display_alert_events', 'display_openai_token_stats'] as const).map(key => (
        <SettingSwitch key={key} label={label(key)} checked={value[key]} onChange={checked => change({ [key]: checked })} />
      ))}
    </div>
    <div className="grid gap-3 border-t border-border pt-4">
      <SettingSwitch label={label('cleanup')} checked={retention.cleanup_enabled}
        onChange={cleanup_enabled => keep({ cleanup_enabled })} />
      {retention.cleanup_enabled && <>
        <div className={pair}>
          <label className={field}>{label('schedule')}
            <LiquidInput required value={retention.cleanup_schedule} placeholder="0 2 * * *" className="font-mono"
              onChange={event => keep({ cleanup_schedule: event.currentTarget.value })} />
          </label>
          {retentionFields.map(key => (
            <SettingNumber key={key} label={label(key)} min={0} max={365} value={retention[key]}
              onChange={n => keep({ [key]: n ?? NaN })} />
          ))}
        </div>
        <p className={'text-xs ' + (retentionFields.some(key => retention[key] === 0) ? 'text-destructive' : 'text-muted-foreground')}>
          {label('retentionHint')}
        </p>
      </>}
    </div>
    <details className="border-t border-border pt-4">
      <summary className="cursor-pointer text-sm font-medium">{label('ignore')}</summary>
      <div className="mt-3 grid gap-3">
        {errorFields.map(key => (
          <SettingSwitch key={key} label={label(key)} checked={value[key]} onChange={checked => change({ [key]: checked })} />
        ))}
      </div>
    </details>
  </div>
})
