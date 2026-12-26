import { useId, useState } from 'react'
import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { LiquidButton } from '@/components/liquid'
import BaseDialog from '@/components/common/BaseDialog'
import LoadingState from '@/components/common/LoadingState'
import { useSample } from '../../gateway/useTraffic'
import TrafficPreferences from '../../OpsFeatureSettingsView'
import OpsEmailNotificationCard from './OpsEmailNotificationCard'
import OpsRuntimeSettingsCard from './OpsRuntimeSettingsCard'
import { pair, SettingNumber } from './PreferenceFields'
import {
  loadPreferences, metricFields, preferenceIssue, reducesRetention, savePreferences, sections,
  type Preferences, type PreferenceSection,
} from '../preferences'

interface Props {
  initial: PreferenceSection
  onClose: () => void
  onSaved: (section: PreferenceSection) => void
}

type Destination = PreferenceSection | 'close' | 'reload'

export default observer(function OpsSettingsDialog({ initial, onClose, onSaved }: Props) {
  const { t } = useI18n()
  const app = useAppStore()
  const label = (key: string) => t('admin.ops.preferences.' + key)
  const id = useId()
  const [section, setSection] = useState(initial)
  const [revision, setRevision] = useState(0)
  const source = useSample(section, revision, signal => loadPreferences(section, signal))
  const [draft, setDraft] = useState<Preferences>()
  const [pending, setPending] = useState<Destination | 'cleanup'>()
  const [problem, setProblem] = useState('')
  const [saving, setSaving] = useState(false)
  const current = draft ?? source.value
  const dirty = !!draft && JSON.stringify(draft) !== JSON.stringify(source.value)
  const conflict = problem === 'conflict'

  function change(next: Preferences) {
    if (saving || pending) return
    setDraft(next)
    if (!conflict) setProblem('')
  }
  function navigate(target: Destination, confirmed = false) {
    if (saving || target === section) return
    if (dirty && !confirmed) return setPending(target)
    setDraft(undefined)
    setPending(undefined)
    setProblem('')
    if (target === 'close') onClose()
    else if (target === 'reload') setRevision(v => v + 1)
    else setSection(target)
  }
  async function save(confirmed = false) {
    if (saving || source.pending || !source.value || !draft || !dirty || conflict) return
    const issue = preferenceIssue(draft)
    if (issue) return setProblem(issue)
    if (!confirmed && reducesRetention(source.value, draft)) return setPending('cleanup')
    setPending(undefined)
    setSaving(true)
    try {
      await savePreferences(source.value, draft)
      app.showSuccess(t('common.saved'))
      onSaved(section)
    } catch (error) {
      const status = (error as { status?: number })?.status
      setProblem(status === 409 ? 'conflict' : status === 400 ? 'invalid' : 'saveFailed')
    } finally {
      setSaving(false)
    }
  }

  return <BaseDialog show width="wide" title={label('title')} onClose={() => navigate('close')}
    closeOnEscape={!saving} showCloseButton={!saving} slots={{
      footer: () => <div className="flex w-full min-w-0 flex-wrap items-center justify-end gap-2">
        {pending ? <>
          <p className="mr-auto min-w-0 text-sm" role="alert">{label(pending === 'cleanup' ? 'cleanupWarning' : 'discardWarning')}</p>
          <LiquidButton type="button" variant="outline" onClick={() => setPending(undefined)}>{t('common.cancel')}</LiquidButton>
          <LiquidButton type="button" variant="destructive"
            onClick={() => pending === 'cleanup' ? void save(true) : navigate(pending, true)}>
            {pending === 'cleanup' ? label('confirmCleanup') : label('discard')}
          </LiquidButton>
        </> : <>
          {problem && <p role="alert" className="mr-auto min-w-0 text-sm text-destructive">{label(problem)}</p>}
          {conflict && <LiquidButton type="button" variant="outline" onClick={() => navigate('reload')}>{label('reload')}</LiquidButton>}
          <LiquidButton type="button" variant="outline" disabled={saving} onClick={() => navigate('close')}>{t('common.cancel')}</LiquidButton>
          <LiquidButton type="submit" form={id} disabled={!dirty || conflict || saving || source.pending}>
            {saving ? t('common.saving') : t('common.save')}
          </LiquidButton>
        </>}
      </div>,
    }}>
    <div className="grid min-w-0 gap-5">
      <div className="grid min-w-0 grid-cols-2 gap-1 rounded-lg bg-muted p-1 sm:grid-cols-4" role="group" aria-label={label('title')}>
        {sections.map(key => <LiquidButton key={key} type="button" size="sm" variant="ghost"
          className={key === section ? 'bg-card text-primary shadow-sm' : 'text-muted-foreground'}
          aria-pressed={section === key} disabled={saving || !!pending} onClick={() => navigate(key)}>
          {label(key)}
        </LiquidButton>)}
      </div>
      {source.pending ? <LoadingState /> : source.failed || !current ?
        <div className="flex flex-wrap items-center justify-between gap-3 text-sm text-muted-foreground" role="alert">
          {t('admin.settings.moduleSettings.loadFailed')}
          <LiquidButton type="button" variant="outline" size="sm" onClick={() => navigate('reload')}>{label('reload')}</LiquidButton>
        </div> :
        <form id={id} onSubmit={e => { e.preventDefault(); if (!pending) void save() }}>
          <fieldset disabled={saving || !!pending} className="grid min-w-0 gap-3">
            {current.section === 'general' && <TrafficPreferences value={current.value}
              onChange={value => change({ section: 'general', value })} />}
            {current.section === 'thresholds' && <>
              <div className={pair}>
                {metricFields.map(key => <SettingNumber key={key} label={label(key)} value={current.value[key]}
                  optional max={key === 'ttft_p99_ms_max' ? undefined : 100} placeholder={label('unset')}
                  onChange={v => change({ section: 'thresholds', value: { ...current.value, [key]: v } })} />)}
              </div>
              <p className="text-xs text-muted-foreground">{label('thresholdHint')}</p>
            </>}
            {current.section === 'alerts' && <OpsRuntimeSettingsCard value={current.value}
              onChange={value => change({ section: 'alerts', value })} />}
            {current.section === 'email' && <OpsEmailNotificationCard value={current.value}
              onChange={value => change({ section: 'email', value })} />}
          </fieldset>
        </form>}
    </div>
  </BaseDialog>
})
