import { useState } from 'react'
import * as ui from '@/ui/view'
import { useI18n } from '@/i18n'
import { loadPolicy, savePolicy, type GatewayPolicy, type PolicyDocument } from '@/api/admin/gateway'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import AppLayout from '@/components/layout/AppLayout'
import LoadingState from '@/components/common/LoadingState'
import Select from '@/components/common/Select'
import { LiquidBadge, LiquidButton } from '@/components/liquid'
import { Confirm, field, fields, LeaveGuard, NumericField, OptionSwitch, Panel, useDocument, type Copy } from './form'
import Schedule from './Schedule'
import { policyError } from './policy'

interface EditorProps {
  policy: GatewayPolicy
  change: (patch: Partial<GatewayPolicy>) => void
  copy: Copy
}

function Routing({ policy: p, change, copy: c, source }: EditorProps & { source: PolicyDocument }) {
  const strategies = [
    ['smart', c('智能调度', 'Smart'), c('综合负载、剩余额度、健康度与响应速度评分。', 'Score load, quota, health and latency.')],
    ['round_robin', c('轮询', 'Round robin'), c('同一优先级的账号按密钥轮流使用。', 'Rotate equal-priority accounts for each key.')],
    ['sticky', c('最近使用优先', 'Sticky'), c('优先使用最近调度过的账号。', 'Prefer recently used accounts.')],
    ['quota_reset_priority', c('额度重置优先', 'Quota reset first'), c('优先使用额度即将重置的账号。', 'Prefer accounts whose quota resets sooner.')],
  ]
  const affinities = [
    ['strict', c('严格', 'Strict'), c('优先等待已绑定的可用账号。', 'Wait for an eligible bound account.')],
    ['preferred', c('优先', 'Preferred'), c('忙时可临时分流，保留原绑定。', 'Allow temporary overflow without replacing the binding.')],
    ['relaxed', c('宽松', 'Relaxed'), c('忽略普通会话绑定，续接仍检查响应归属。', 'Skip ordinary bindings and verify continuation ownership.')],
  ]
  const noLimit = c('0 表示不额外限制', '0 adds no extra limit')
  return (
    <div className="grid min-w-0 items-start gap-4 xl:grid-cols-2">
      <div className="grid min-w-0 gap-4">
        <Panel title={c('账号选择', 'Account selection')}>
          <div className={field}>
            {c('调度方式', 'Strategy')}
            <Select searchable={false} ariaLabel={c('调度方式', 'Strategy')} modelValue={p.strategy}
              options={strategies.map(([value, label]) => ({ label, value }))}
              onUpdateModelValue={(strategy: GatewayPolicy['strategy']) => change({ strategy })} />
            <span className="text-xs font-normal text-muted-foreground">{strategies.find(([v]) => p.strategy === v)?.[2]}</span>
          </div>
          {p.strategy === 'quota_reset_priority' && <NumericField label={c('重置容差（分钟）', 'Reset tolerance (minutes)')}
            value={p.tolerance_minutes} max={1440} onChange={tolerance_minutes => change({ tolerance_minutes })} />}
          <div className={field}>
            {c('会话亲和', 'Session affinity')}
            <Select searchable={false} ariaLabel={c('会话亲和', 'Session affinity')} modelValue={p.affinity}
              options={affinities.map(([value, label]) => ({ label, value }))}
              onUpdateModelValue={(affinity: GatewayPolicy['affinity']) => change({ affinity })} />
            <span className="text-xs font-normal text-muted-foreground">{affinities.find(([v]) => p.affinity === v)?.[2]}</span>
          </div>
          {source.fixed_session_seconds == null
            ? <NumericField label={c('会话有效期（小时）', 'Session lifetime (hours)')} value={p.session_hours}
                min={1} max={720} onChange={session_hours => change({ session_hours })} />
            : <div className="flex justify-between gap-4 text-sm">
                {c('会话有效期（部署固定）', 'Session lifetime (deployment)')}
                <span className="tabular-nums">{source.fixed_session_seconds} s</span>
              </div>}
          <div className="flex justify-between gap-4 text-sm text-muted-foreground">
            {c('响应归属有效期', 'Response ownership lifetime')}
            <span className="tabular-nums">{source.response_seconds} s</span>
          </div>
        </Panel>
        <Panel title={c('诊断', 'Diagnostics')}>
          <OptionSwitch title={c('记录账号选择与评分', 'Log account selection and scores')}
            checked={p.diagnostics} onChange={diagnostics => change({ diagnostics })} />
        </Panel>
      </div>
      <div className="grid min-w-0 gap-4">
        <Panel title={c('重试与换号', 'Retries and rotation')}>
          <div className={fields}>
            <NumericField label={c('同账号重试次数', 'Retries per account')} value={p.same_account_retries}
              max={31} onChange={same_account_retries => change({ same_account_retries })} />
            <NumericField label={c('最多换号次数', 'Max rotations')} value={p.max_rotations}
              max={31} onChange={max_rotations => change({ max_rotations })} />
          </div>
          <NumericField label={c('重试等待上限（秒）', 'Max retry delay (seconds)')} max={4294967295}
            value={p.max_retry_after_seconds} onChange={max_retry_after_seconds => change({ max_retry_after_seconds })} />
        </Panel>
        <Panel title={c('密钥限流', 'API key limits')}>
          <div className={fields}>
            <NumericField label={c('单个密钥并发上限', 'Concurrent requests per key')} value={p.key_concurrency}
              max={4294967295} onChange={key_concurrency => change({ key_concurrency })} />
            <NumericField label={c('每分钟请求上限', 'Requests per minute')} value={p.key_rpm}
              max={4294967295} onChange={key_rpm => change({ key_rpm })} />
          </div>
          <span className="text-xs text-muted-foreground">{noLimit}</span>
        </Panel>
      </div>
    </div>
  )
}

function Scoring({ policy, change, copy: c }: EditorProps) {
  const labels = [c('负载', 'Load'), c('剩余额度', 'Quota headroom'), c('健康度', 'Health'),
    c('首个 Token 延迟', 'First token latency'), c('重置时间', 'Time to reset'), c('排队人数', 'Queue length')]
  const windows = [c('5 小时', '5 hours'), c('7 天', '7 days'), c('30 天', '30 days')]
  function input(name: 'weights' | 'reset_windows', label: string, i: number) {
    return <NumericField key={label} label={label} value={policy[name][i]} max={10} step={0.1}
      onChange={value => change({ [name]: policy[name].map((old, index) => i === index ? value : old) })} />
  }
  return (
    <div className="grid min-w-0 gap-4">
      <Panel title={c('智能调度权重', 'Smart scheduling weights')}>
        <div className="grid min-w-0 grid-cols-2 gap-4 lg:grid-cols-3">{labels.map((label, i) => input('weights', label, i))}</div>
        <p className="text-xs text-muted-foreground">{c('取值 0–10，最多一位小数。至少一项大于 0。排队人数只在账号全忙时参与评分。', 'Use 0–10 with one decimal place. At least one weight must be positive. Queues only count when all accounts are busy.')}</p>
      </Panel>
      <Panel title={c('额度重置窗口权重', 'Quota reset windows')}>
        <div className="grid min-w-0 gap-4 sm:grid-cols-3">{windows.map((label, i) => input('reset_windows', label, i))}</div>
        <p className="text-xs text-muted-foreground">{c('全部为 0 时，智能调度不计算额度重置得分。', 'Set all to zero to exclude reset scores from smart scheduling.')}</p>
      </Panel>
    </div>
  )
}

function Editor({ copy: c }: { copy: Copy }) {
  const doc = useDocument(loadPolicy)
  const [tab, setTab] = useState('routing')
  const [draft, setDraft] = useState<GatewayPolicy>()
  const [saving, setSaving] = useState(false)
  const [saved, setSaved] = useState(false)
  const [problem, setProblem] = useState('')
  const [conflict, setConflict] = useState(false)
  const [confirm, setConfirm] = useState<'reload' | 'reset' | null>(null)
  const policy = draft ?? doc.value?.policy
  const busy = doc.loading || saving
  const dirty = JSON.stringify(doc.value?.policy) !== JSON.stringify(policy)
  const errors = {
    limits: c('请检查会话、重试与限流数值。', 'Check session, retry and rate limits.'),
    weights: c('请检查权重范围和小数位数。', 'Check the range and precision of the weights.'),
    shifts: c('每个班次需要排班对象、星期和有效时段。', 'Each shift needs targets, weekdays and a valid interval.'),
    timezone: c('请选择有效时区。', 'Select a valid time zone.'),
    conflict: c('配置已被修改，请重新加载后再编辑。', 'This policy has changed. Reload before editing.'),
    targets: c('排班对象已失效，请检查分组和账号。', 'Check the selected groups and accounts.'),
    invalid: c('配置无效，请检查时区、权重和排班。', 'Check time zone, weights and shifts.'),
    save: c('无法保存调度策略，请重试。', 'Could not save the scheduling policy. Retry.'),
  }

  function change(patch: Partial<GatewayPolicy>) {
    if (!policy || busy) return
    setDraft({ ...policy, ...patch })
    setSaved(false)
    if (!conflict) setProblem('')
  }

  function reload() {
    setDraft(undefined)
    setProblem('')
    setSaved(false)
    setConflict(false)
    doc.reload()
  }

  async function save(reset = false) {
    if (!doc.value || !policy || busy) return
    const issue = !reset && policyError(policy)
    if (issue) {
      setProblem(errors[issue])
      setTab(issue === 'limits' ? 'routing' : issue === 'weights' ? 'weights' : 'shifts')
      return
    }
    setSaving(true)
    setProblem('')
    setSaved(false)
    try {
      doc.setValue(await savePolicy(doc.value.revision, reset ? null : policy))
      setDraft(undefined)
      setConflict(false)
      setSaved(true)
    } catch (error) {
      const failure = error as { status?: number; reason?: string }
      setConflict(failure.status === 409)
      setProblem(failure.status === 409 ? errors.conflict : failure.reason === 'INVALID_SHIFT_TARGET'
        ? errors.targets : failure.status === 400 ? errors.invalid : errors.save)
    } finally {
      setSaving(false)
    }
  }

  const tabs = [['routing', c('调度与限流', 'Routing and limits')], ['weights', c('评分权重', 'Weights')],
    ['shifts', c('账号排班', 'Schedule')]]
  const resetText = c('恢复部署配置', 'Use deployment settings')
  const reloadText = c('重新加载', 'Reload')
  return (
    <AdminPageLayout table={false} slots={{
      filters: () => (
        <>
          {tabs.map(([id, label]) => <LiquidButton type="button" size="sm" key={id}
            variant={tab === id ? 'default' : 'ghost'} aria-pressed={tab === id} onClick={() => setTab(id)}>
            {label}
          </LiquidButton>)}
          {doc.value && <LiquidBadge variant="secondary" size="sm" className="ml-auto">
            {doc.value.source === 'admin' ? c('后台配置', 'Admin policy') : c('部署配置', 'Deployment')}
          </LiquidBadge>}
        </>
      ),
      actions: () => doc.value && <>
        <LiquidButton type="button" disabled={!dirty || busy || doc.failed || conflict} onClick={() => void save()}>
          {saving ? c('保存中…', 'Saving…') : c('保存策略', 'Save policy')}
        </LiquidButton>
        <LiquidButton type="button" variant="outline" disabled={!dirty || busy}
          onClick={() => { setDraft(undefined); if (!conflict) setProblem(''); setSaved(false) }}>{c('撤销更改', 'Discard changes')}</LiquidButton>
        {doc.value.source === 'admin' && <LiquidButton variant="ghost" type="button" disabled={busy || doc.failed || conflict}
          onClick={() => setConfirm('reset')}>{resetText}</LiquidButton>}
        {saved && <span role="status" className="text-sm text-muted-foreground">{c('已生效', 'Applied')}</span>}
      </>,
    }}>
      <LeaveGuard dirty={dirty} copy={c} />
      {confirm && <Confirm title={confirm === 'reset' ? resetText : reloadText} copy={c}
        text={confirm === 'reset' ? c('将清除后台保存的策略与排班，后续请求使用部署配置。', 'Remove the admin policy and schedule. New requests will use deployment settings.')
          : c('重新加载将丢弃未保存的修改。', 'Reloading discards unsaved changes.')}
        action={confirm === 'reset' ? resetText : reloadText} onClose={() => setConfirm(null)}
        onConfirm={() => { setConfirm(null); if (confirm === 'reset') void save(true); else reload() }} />}
      {(doc.failed || problem) && <div role="alert" className="flex flex-wrap items-center gap-2 text-sm text-destructive">
        {doc.failed ? c('无法加载调度策略。', 'Could not load scheduling policy.') : problem}
        {(doc.failed || conflict) && <LiquidButton type="button" variant="outline" size="sm" disabled={busy}
          onClick={() => dirty ? setConfirm('reload') : reload()}>{reloadText}</LiquidButton>}
      </div>}
      {doc.loading ? <LoadingState variant="page" /> : policy && doc.value && !doc.failed &&
        <fieldset className="min-w-0" disabled={busy}>
          {tab === 'routing' && <Routing policy={policy} source={doc.value} change={change} copy={c} />}
          {tab === 'weights' && <Scoring policy={policy} change={change} copy={c} />}
          {tab === 'shifts' && <Schedule policy={policy} change={change} copy={c} />}
        </fieldset>}
    </AdminPageLayout>
  )
}

export default ui.view('GatewayPolicy', [], [], [], () => {
  const { locale } = useI18n()
  return () => <AppLayout><Editor copy={(zh, en) => locale.value === 'zh' ? zh : en} /></AppLayout>
})
