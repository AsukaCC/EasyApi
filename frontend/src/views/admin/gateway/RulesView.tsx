import { useCallback, useState } from 'react'
import * as ui from '@/ui/view'
import { useI18n } from '@/i18n'
import { useStepUp, type StepUpController } from '@/composables/useStepUp'
import { useAppStore } from '@/stores/app'
import { useAdminSettingsStore } from '@/stores/adminSettings'
import { loadRules, saveRules, type GatewayRules } from '@/api/admin/gateway'
import { getCodexOutboundDiagnostics } from '@/api/admin/settings'
import { LiquidButton, LiquidInput } from '@/components/liquid'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import AppLayout from '@/components/layout/AppLayout'
import TotpStepUpDialog from '@/components/auth/TotpStepUpDialog'
import LoadingState from '@/components/common/LoadingState'
import { Confirm, field, LeaveGuard, NumericField, OptionSwitch, Panel, useDocument, type Copy } from './form'
import { Choice, RuleSection } from './RuleSection'
import Cooldowns, { Probe } from './Cooldowns'
import ClientRules from './ClientRules'
import { initialRules, ruleError, rulePatch, type RuleDraft, type Topic } from './rules'

async function read(signal: AbortSignal) {
  return initialRules(await loadRules(signal))
}

function Diagnostics({ copy: c }: { copy: Copy }) {
  const doc = useDocument(getCodexOutboundDiagnostics)
  const data = doc.value
  const source = data?.version_source
  return <Panel title={c('出站诊断', 'Outbound diagnostics')}>
    {doc.loading ? <LoadingState /> : doc.failed || !data
      ? <div className="flex items-center gap-2 text-sm text-muted-foreground">
        {c('出站诊断加载失败。', 'Diagnostics unavailable.')}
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

function Body({ draft, topic, set, copy: c }: {
  draft: RuleDraft; topic: Topic; set: (patch: Partial<RuleDraft>) => void; copy: Copy
}) {
  const p = draft.values
  const change = (patch: Partial<GatewayRules>) => set({ values: { ...p, ...patch } })
  if (topic === 'policies') return <ClientRules draft={draft} update={set} copy={c} />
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
    <label className={field}>{c('Codex 客户端版本', 'Codex client version')}
      <LiquidInput value={p.openai_codex_client_version} placeholder={c('留空使用自动同步或内置版本', 'Leave blank for the synced or built-in version')}
        onChange={e => change({ openai_codex_client_version: e.currentTarget.value })} />
    </label>
    <OptionSwitch title={c('自动同步 Codex 版本', 'Sync Codex version')} checked={p.openai_codex_version_auto_sync_enabled}
      onChange={openai_codex_version_auto_sync_enabled => change({ openai_codex_version_auto_sync_enabled })} />
    <OptionSwitch title={c('允许用户查看错误请求', 'Let users view failed requests')} checked={p.allow_user_view_error_requests}
      onChange={allow_user_view_error_requests => change({ allow_user_view_error_requests })} />
  </>
}

function Editor({ copy: c, step, refresh }: { copy: Copy; step: StepUpController; refresh: () => void }) {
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
    policies: c('客户端策略', 'Client policies'),
  }
  const validate = (value: RuleDraft, initial: RuleDraft) => {
    const issue = ruleError(initial, value)
    return issue ? {
      threshold: c('请输入 1–100 之间的整数。', 'Enter an integer from 1 to 100.'),
      allowed: c('白名单需要 Originator 和 User-Agent 匹配值。', 'Allowlist entries need an originator and User-Agent match.'),
      denied: c('黑名单至少填写一个匹配条件。', 'Enter at least one condition for each blocklist entry.'),
      signals: c('请填写每个信号的匹配值。', 'Enter a match for each signal.'),
      version: c('版本号需使用三段数字。', 'Use three numeric version components.'),
    }[issue] : ''
  }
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
    filters: () => (Object.keys(labels) as Topic[]).map(id =>
      <LiquidButton key={id} type="button" size="sm" variant={id === topic ? 'default' : 'ghost'}
        aria-pressed={id === topic} disabled={saving} onClick={() => {
          if (topic !== id) edited ? setPending(id) : setTopic(id)
        }}>{labels[id]}</LiquidButton>),
  }}>
    <LeaveGuard dirty={edited} copy={c} />
    {pending && <Confirm title={c('放弃未保存的修改？', 'Discard unsaved changes?')}
      text={c('切换后将丢弃当前修改。', 'Switching will discard the current edits.')}
      action={c('放弃修改', 'Discard changes')} copy={c} onClose={() => setPending(undefined)}
      onConfirm={() => { setTopic(pending); setPending(undefined) }} />}
    {topic === 'cooldown' ? <Cooldowns {...shared} /> : topic === 'policies' ? main :
      <div className="grid min-w-0 items-start gap-4 xl:grid-cols-2">
        <Panel title={topic === 'admission' ? c('请求准入', 'Request admission') : c('请求转发与用量', 'Forwarding and usage')}>
          {main}
        </Panel>
        {topic === 'admission' ? <Probe {...shared} /> : <Diagnostics copy={c} key={generation} />}
      </div>}
  </AdminPageLayout>
}

export default ui.view('GatewayRules', [], [], [], () => {
  const { locale } = useI18n()
  const step = useStepUp()
  const app = useAppStore()
  const admin = useAdminSettingsStore()
  return () => <AppLayout>
    <Editor copy={(zh, en) => locale.value === 'zh' ? zh : en} step={step} refresh={() => {
      void Promise.allSettled([app.fetchPublicSettings(true), admin.fetch(true)])
    }} />
    <TotpStepUpDialog controller={step} />
  </AppLayout>
})
