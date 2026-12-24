import { LiquidButton, LiquidInput } from '@/components/liquid'
import { defaultFingerprintSignalRows, type FingerprintSignalRow } from '../codexFingerprintSignals'
import { field, fields, OptionSwitch, Panel, type Copy } from './form'
import { Choice } from './RuleSection'
import type { ClientEntry, RuleDraft } from './rules'
import TierRules from './TierRules'

interface Props {
  copy: Copy
  draft: RuleDraft
  update: (patch: Partial<RuleDraft>) => void
}

function Entries({ copy: c, list, allow, set }: {
  copy: Copy; list: ClientEntry[]; allow: boolean; set: (list: ClientEntry[]) => void
}) {
  const title = allow ? c('白名单', 'Allowlist') : c('黑名单', 'Blocklist')
  return <section className="grid min-w-0 gap-3 border-t pt-3">
    <div className="flex items-center justify-between gap-2">
      <h3 className="text-sm font-medium">{title}</h3>
      <LiquidButton type="button" variant="outline" size="sm" aria-label={c('添加', 'Add ') + title}
        onClick={() => set([...list, { originator: '', agents: '', skip: false }])}>{c('添加', 'Add')}</LiquidButton>
    </div>
    {list.map((entry, i) => {
      const patch = (values: Partial<ClientEntry>) => set(list.map((row, j) => j === i ? { ...entry, ...values } : row))
      return <div key={i} className="grid gap-3">
        <div className={fields}>
          <label className={field}>Originator
            <LiquidInput value={entry.originator} onChange={e => patch({ originator: e.currentTarget.value })} />
          </label>
          <label className={field}>{c('User-Agent 包含', 'User-Agent contains')}
            <LiquidInput placeholder={c('多个值用逗号分隔', 'Comma-separated values')}
              value={entry.agents} onChange={e => patch({ agents: e.currentTarget.value })} />
          </label>
        </div>
        <div className="flex flex-wrap items-center justify-between gap-3">
          {allow && <OptionSwitch title={c('跳过引擎指纹校验', 'Skip engine fingerprint check')} checked={entry.skip} onChange={skip => patch({ skip })} />}
          <LiquidButton type="button" size="sm" variant="ghost" className="ml-auto text-destructive"
            onClick={() => set(list.filter((_, j) => j !== i))}>{c('删除', 'Remove')}</LiquidButton>
        </div>
      </div>
    })}
  </section>
}

export default function ClientRules({ copy: c, draft, update }: Props) {
  const { values: p, signals } = draft
  const change = (changes: Partial<typeof p>) => update({ values: { ...p, ...changes } })
  const set = (i: number, patch: Partial<FingerprintSignalRow>) =>
    update({ signals: signals.map((row, index) => index === i ? { ...row, ...patch } : row) })
  return <div className="grid min-w-0 items-start gap-4 xl:grid-cols-2">
    <div className="grid min-w-0 gap-4">
      <TierRules rules={p.openai_fast_policy_settings.rules} copy={c}
        change={rules => change({ openai_fast_policy_settings: { rules } })} />
      <Panel title={c('Codex 设置', 'Codex settings')}>
        <div className={fields}>
          <label className={field}>{c('最低客户端版本', 'Minimum client version')}
            <LiquidInput placeholder={c('不限', 'No minimum')} value={p.min_codex_version}
              onChange={e => change({ min_codex_version: e.currentTarget.value })} />
          </label>
          <label className={field}>{c('最高客户端版本', 'Maximum client version')}
            <LiquidInput placeholder={c('不限', 'No maximum')} value={p.max_codex_version}
              onChange={e => change({ max_codex_version: e.currentTarget.value })} />
          </label>
        </div>
        <Entries copy={c} allow={false} list={draft.denied} set={denied => update({ denied })} />
        <Entries copy={c} allow list={draft.allowed} set={allowed => update({ allowed })} />
      </Panel>
    </div>
    <Panel title={c('Codex 客户端限制', 'Codex client restrictions')}>
      <OptionSwitch title={c('允许第三方 app-server 客户端', 'Allow third-party app-server clients')}
        hint={c('开启后按引擎指纹校验。关闭时仅允许官方客户端和白名单。', 'When enabled, check engine signals. Otherwise allow only official and allowlisted clients.')}
        checked={p.codex_cli_only_allow_app_server_clients}
        onChange={codex_cli_only_allow_app_server_clients => change({ codex_cli_only_allow_app_server_clients })} />
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="mr-auto text-sm font-medium">{c('引擎指纹', 'Engine signals')}</h3>
        <LiquidButton type="button" size="sm" variant="ghost" onClick={() => update({ signals: defaultFingerprintSignalRows() })}>
          {c('恢复默认', 'Restore defaults')}
        </LiquidButton>
        <LiquidButton type="button" size="sm" variant="outline"
          onClick={() => update({ signals: [...signals, { type: 'header_exact', match: '', required: false }] })}>
          {c('添加信号', 'Add signal')}
        </LiquidButton>
      </div>
      {p.codex_cli_only_allow_app_server_clients && !signals.some(signal => signal.required) &&
        <p className="text-sm text-destructive">{c('未设置必需信号。', 'No required signals set.')}</p>}
      {signals.map((row, i) => <div key={i} className="grid min-w-0 gap-3 border-t pt-3">
        <div className={fields}>
          <Choice<FingerprintSignalRow['type']> title={c('类型', 'Type')} value={row.type}
            options={[{ value: 'header_exact', label: c('请求头名称', 'Header name') },
              { value: 'header_prefix', label: c('请求头前缀', 'Header prefix') },
              { value: 'body_path', label: c('请求体路径', 'Body path') }]}
            set={type => set(i, { type })} />
          <label className={field}>{c('匹配值', 'Match')}
            <LiquidInput placeholder={c('多个值用 / 分隔', 'Separate alternatives with /')}
              value={row.match} onChange={e => set(i, { match: e.currentTarget.value })} />
          </label>
        </div>
        <div className="flex items-center justify-between gap-2">
          <OptionSwitch title={c('必需', 'Required')} checked={row.required} onChange={required => set(i, { required })} />
          <LiquidButton type="button" variant="ghost" size="sm" className="text-destructive"
            onClick={() => update({ signals: signals.filter((_, j) => i !== j) })}>{c('删除', 'Remove')}</LiquidButton>
        </div>
      </div>)}
    </Panel>
  </div>
}
