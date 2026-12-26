import { useCallback, useState } from 'react'
import * as ui from '@/ui/view'
import { useI18n } from '@/i18n'
import { useStepUp, type StepUpController } from '@/composables/useStepUp'
import { useAppStore } from '@/stores/app'
import { useAdminSettingsStore, useAuthStore } from '@/stores'
import { opsAPI, type OpsOpenAIAccountQuotaAutoPauseSettings as QuotaDefaults } from '@/api/admin/ops'
import { loadRules, saveRules, type GatewayRules } from '@/api/admin/gateway'
import { getCodexOutboundDiagnostics } from '@/api/admin/settings'
import { LiquidButton, LiquidInput } from '@/components/liquid'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import AppLayout from '@/components/layout/AppLayout'
import TotpStepUpDialog from '@/components/auth/TotpStepUpDialog'
import LoadingState from '@/components/common/LoadingState'
import { Confirm, field, LeaveGuard, NumericField, OptionSwitch, Panel, useDocument, type Copy } from './form'
import { Choice, RuleSection, type SectionState } from './RuleSection'
import Cooldowns, { Probe } from './Cooldowns'
import TierRules from './TierRules'
import { initialRules, ruleError, rulePatch, type RuleDraft, type Topic } from './rules'

async function read(signal: AbortSignal) {
  return initialRules(await loadRules(signal))
}

async function readQuota(signal: AbortSignal) {
  return (await opsAPI.getAdvancedSettings({ signal })).openai_account_quota_auto_pause
}

async function saveQuota(next: QuotaDefaults, before: QuotaDefaults) {
  const result = await opsAPI.updateAdvancedSettings({
    changes: { openai_account_quota_auto_pause: next },
    expected: { openai_account_quota_auto_pause: before },
  })
  return result.openai_account_quota_auto_pause
}

const quotaKeys = ['default_threshold_5h', 'default_threshold_7d'] as const

function WindowQuota(props: SectionState) {
  const c = props.copy
  return <Panel title={c('按额度窗口暂停调度', 'Pause scheduling by quota window')}>
    <RuleSection {...props} id="window-quota" read={readQuota} write={saveQuota}
      validate={value => quotaKeys.some(key => !Number.isFinite(value[key]) || value[key] < 0 || value[key] > 1)
        ? c('请输入 0–100 之间的百分比。', 'Enter a percentage from 0 to 100.') : ''}>
      {(data, change) => <>
        <div className="grid min-w-0 gap-3 sm:grid-cols-2">
          {quotaKeys.map((key, i) => <NumericField key={key} min={0} max={100} step={0.01}
            label={i === 0 ? c('5 小时用量阈值（%）', '5-hour usage threshold (%)') : c('7 天用量阈值（%）', '7-day usage threshold (%)')}
            value={Number((data[key] * 100).toFixed(6))} onChange={n => change({ [key]: n / 100 })} />)}
        </div>
        <p className="text-xs text-muted-foreground">{c('0 关闭该窗口的默认阈值。账号单独设置的阈值优先。',
          'Set 0 to disable the window default. Account overrides take precedence.')}</p>
      </>}
    </RuleSection>
  </Panel>
}

function Diagnostics({ copy: c }: { copy: Copy }) {
  const doc = useDocument(getCodexOutboundDiagnostics)
  const data = doc.value
  const source = data?.version_source
  return <Panel title={c('模型目录版本', 'Model catalog version')}>
    {doc.loading ? <LoadingState /> : doc.failed || !data
      ? <div className="flex items-center gap-2 text-sm text-muted-foreground">
        {c('版本信息加载失败。', 'Could not load version details.')}
        <LiquidButton type="button" variant="outline" size="sm" onClick={doc.reload}>{c('重试', 'Retry')}</LiquidButton>
      </div>
      : <dl className="grid min-w-0 gap-2 text-sm">
        {[
          [c('生效版本', 'Effective version'), data.effective_version],
          [c('版本来源', 'Source'), source === 'manual_override' ? c('手动', 'Manual') :
            source === 'auto_sync' ? c('自动同步', 'Auto sync') : c('内置', 'Built-in')],
          [c('同步版本', 'Synced version'), data.synced_version],
          [c('内置版本', 'Built-in version'), data.builtin_default_version],
          [c('最低支持版本', 'Minimum supported'), data.minimum_supported_version],
          ['Originator', data.originator],
          ['User-Agent', data.user_agent],
          [c('Responses 协议头', 'Responses beta header'), data.responses_beta_header],
          [c('连接协议', 'Protocol'), data.protocol_mode],
          [c('代理失败后直连', 'Direct fallback'), data.proxy_direct_fallback_allowed ? c('允许', 'Allowed') : c('禁止', 'Disabled')],
        ].map(([key, value]) => <div key={key} className="flex min-w-0 justify-between gap-4">
          <dt className="shrink-0 text-muted-foreground">{key}</dt><dd className="break-all text-right">{value || '—'}</dd>
        </div>)}
        {(data.rejected_manual_override_version || data.rejected_synced_version) &&
          <div className="text-destructive">{c('未采用的版本', 'Rejected versions')} {[data.rejected_manual_override_version, data.rejected_synced_version].filter(Boolean).join(', ')}</div>}
      </dl>}
  </Panel>
}

function Body({ draft: p, topic, set: change, copy: c }: {
  draft: RuleDraft; topic: Topic; set: (patch: Partial<RuleDraft>) => void; copy: Copy
}) {
  if (topic === 'policies') return <TierRules rules={p.openai_fast_policy_settings.rules} copy={c}
    change={rules => change({ openai_fast_policy_settings: { rules } })} />
  if (topic === 'admission') return <>
    <OptionSwitch title={c('允许未分组密钥调度', 'Allow ungrouped keys')} checked={p.allow_ungrouped_key_scheduling}
      onChange={allow_ungrouped_key_scheduling => change({ allow_ungrouped_key_scheduling })} />
    <NumericField label={c('OpenAI 账号暂停调度阈值（%）', 'OpenAI usage threshold (%)')} min={1} max={100}
      hint={c('1–100，达到阈值暂停调度，100 表示关闭。', 'Use 1–100. Scheduling pauses at the threshold. 100 turns it off.')}
      value={p.account_scheduling_thresholds.openai} onChange={openai => change({ account_scheduling_thresholds: { openai } })} />
  </>
  return <>
    <Choice<GatewayRules['openai_ttft_mode']> title={c('首 Token 统计口径', 'Time to first token')} value={p.openai_ttft_mode}
      options={[{ value: 'visible', label: c('首次可见输出', 'First visible output') }, { value: 'semantic', label: c('首次语义事件', 'First semantic event') }]}
      set={openai_ttft_mode => change({ openai_ttft_mode })} />
    <label className={field}>{c('模型目录请求版本', 'Model catalog request version')}
      <LiquidInput value={p.openai_codex_client_version} placeholder={c('留空使用自动同步或内置版本', 'Leave blank for the synced or built-in version')}
        onChange={e => change({ openai_codex_client_version: e.currentTarget.value })} />
    </label>
    <OptionSwitch title={c('自动同步 Codex 版本', 'Sync Codex version')} checked={p.openai_codex_version_auto_sync_enabled}
      onChange={openai_codex_version_auto_sync_enabled => change({ openai_codex_version_auto_sync_enabled })} />
    <OptionSwitch title={c('允许用户查看错误请求', 'Let users view failed requests')} checked={p.allow_user_view_error_requests}
      onChange={allow_user_view_error_requests => change({ allow_user_view_error_requests })} />
  </>
}

function Editor({ copy: c, step, refresh, monitoring }: { monitoring: boolean; copy: Copy; step: StepUpController; refresh: () => void }) {
  const [topic, setTopic] = useState<Topic>('admission')
  const [pending, setPending] = useState<Topic>()
  const [generation, setGeneration] = useState(0)
  const [states, setStates] = useState<Record<string, { dirty: boolean; saving: boolean }>>({})
  const edited = Object.values(states).some(item => item.dirty)
  const saving = Object.values(states).some(item => item.saving)
  const onState = useCallback((id: string, dirty: boolean, saving: boolean) => {
    setStates(old => ({ ...old, [id]: { dirty, saving } }))
  }, [])
  const shared = { copy: c, onState }
  const labels: Record<Topic, string> = {
    admission: c('准入与探测', 'Admission and probes'),
    forwarding: c('转发与用量', 'Forwarding and usage'),
    cooldown: c('冷却与重试', 'Cooldowns and retries'),
    policies: c('服务等级', 'Service tiers'),
  }
  const validate = (value: RuleDraft) => ruleError(value)
    ? c('请输入 1–100 之间的整数。', 'Enter an integer from 1 to 100.') : ''
  async function write(value: RuleDraft, before: RuleDraft) {
    const patch = rulePatch(before, value)
    if (!Object.keys(patch.changes).length) return before
    const result = await step.run(() => saveRules(patch))
    if (topic === 'forwarding') {
      setGeneration(n => n + 1)
      refresh()
    }
    return initialRules(result)
  }
  const main = <RuleSection {...shared} key={topic} id="rules" read={read} write={write} validate={validate}>
    {(draft, set) => <Body topic={topic} draft={draft} set={set} copy={c} />}
  </RuleSection>
  return <AdminPageLayout table={false} slots={{
    filters: () => <div className="grid w-full grid-cols-2 gap-1 sm:grid-cols-4 xl:flex xl:w-auto xl:gap-2"
      role="group" aria-label={c('请求规则', 'Request rules')}>
      {(Object.keys(labels) as Topic[]).map(id =>
        <LiquidButton key={id} type="button" size="sm" variant={id === topic ? 'default' : 'ghost'}
          className="h-auto min-h-9 min-w-0 whitespace-normal px-2 py-1.5 text-center leading-tight xl:min-h-0 xl:px-3"
          aria-pressed={id === topic} disabled={saving} onClick={() => {
            if (topic !== id) edited ? setPending(id) : setTopic(id)
          }}>{labels[id]}</LiquidButton>)}
    </div>,
  }}>
    <LeaveGuard dirty={edited} copy={c} />
    {pending && <Confirm title={c('放弃未保存的修改？', 'Discard unsaved changes?')}
      text={c('切换后将丢弃当前修改。', 'Switching will discard the current edits.')}
      action={c('放弃修改', 'Discard changes')} copy={c} onClose={() => setPending(undefined)}
      onConfirm={() => { setTopic(pending); setPending(undefined) }} />}
    {topic === 'cooldown' ? <Cooldowns {...shared} /> : topic === 'policies' ? main :
      <div className="grid min-w-0 items-start gap-4 xl:grid-cols-2">
        <div className="grid min-w-0 gap-4">
          <Panel title={topic === 'admission' ? c('请求准入', 'Request admission') : c('请求转发与用量', 'Forwarding and usage')}>
            {main}
          </Panel>
          {topic === 'admission' && monitoring && <WindowQuota {...shared} />}
        </div>
        {topic === 'admission' ? <Probe {...shared} /> : <Diagnostics copy={c} key={generation} />}
      </div>}
  </AdminPageLayout>
}

export default ui.view('GatewayRules', [], [], [], () => {
  const { locale } = useI18n()
  const step = useStepUp()
  const app = useAppStore()
  const admin = useAdminSettingsStore()
  const auth = useAuthStore()
  return () => <AppLayout>
    <Editor monitoring={admin.loaded && admin.opsMonitoringEnabled && !auth.isSimpleMode}
      copy={(zh, en) => locale.value === 'zh' ? zh : en} step={step} refresh={() => {
      void Promise.allSettled([app.fetchPublicSettings(true), admin.fetch(true)])
    }} />
    <TotpStepUpDialog controller={step} />
  </AppLayout>
})
