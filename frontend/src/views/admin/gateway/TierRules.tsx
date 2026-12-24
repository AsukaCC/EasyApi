import { LiquidButton, LiquidInput, LiquidTextarea } from '@/components/liquid'
import type { OpenAIFastPolicyRule as Rule } from '@/api/admin/settings'
import OpenAIFastPolicyUserSelector from '@/views/admin/settings/OpenAIFastPolicyUserSelector'
import { field, fields, Panel, type Copy } from './form'
import { Choice } from './RuleSection'

type Action = Rule['action']

export default function TierRules({ rules, change, copy: c }: {
  rules: Rule[]; change: (rules: Rule[]) => void; copy: Copy
}) {
  const actions: { value: Action; label: string }[] = [
    { value: 'pass', label: c('透传', 'Pass through') },
    { value: 'filter', label: c('移除服务等级', 'Remove tier') },
    { value: 'force_priority', label: c('强制 Priority', 'Force priority') },
    { value: 'block', label: c('拦截', 'Block') },
  ]
  const scopes: { value: Rule['scope']; label: string }[] = [
    { value: 'all', label: c('全部账号', 'All accounts') },
    { value: 'oauth', label: 'OAuth' },
    { value: 'apikey', label: 'API Key' },
  ]
  function add() {
    change([...rules, { service_tier: 'priority', scope: 'all', action: 'filter' }])
  }
  function move(index: number, offset: number) {
    const next = [...rules]
    const [rule] = next.splice(index, 1)
    next.splice(index + offset, 0, rule)
    change(next)
  }
  return <Panel title={c('OpenAI Fast/Flex 策略', 'OpenAI Fast/Flex policy')} action={
    <LiquidButton type="button" variant="outline" size="sm" onClick={add}>{c('新增规则', 'Add rule')}</LiquidButton>
  }>
    {!rules.length && <p className="text-sm text-muted-foreground">{c('暂无规则', 'No rules')}</p>}
    {rules.map((rule, i) => {
      const patch = (update: Partial<Rule>) => change(rules.map((r, j) => j === i ? { ...r, ...update } : r))
      const targeted = rule.model_whitelist?.some(item => item.trim())
      return <section key={i} className="grid min-w-0 gap-3 border-t pt-3">
        <div className="flex flex-wrap items-center gap-2">
          <h3 className="mr-auto text-sm font-medium">{c('规则', 'Rule')} {i + 1}</h3>
          <LiquidButton type="button" variant="ghost" size="sm" disabled={!i} onClick={() => move(i, -1)}>{c('上移', 'Up')}</LiquidButton>
          <LiquidButton type="button" variant="ghost" size="sm" disabled={i === rules.length - 1} onClick={() => move(i, 1)}>{c('下移', 'Down')}</LiquidButton>
          <LiquidButton type="button" variant="ghost" size="sm" className="text-destructive"
            onClick={() => change(rules.filter((_, j) => j !== i))}>{c('删除规则', 'Remove rule')}</LiquidButton>
        </div>
        <div className={fields}>
          <Choice<Rule['service_tier']> title={c('服务等级', 'Service tier')} value={rule.service_tier}
            options={[{ value: 'all', label: c('全部', 'All') }, { value: 'priority', label: 'Priority (Fast)' },
              { value: 'ultrafast', label: 'Ultrafast' }, { value: 'flex', label: 'Flex' }]}
            set={service_tier => patch({ service_tier })} />
          <Choice<Rule['scope']> title={c('账号类型', 'Account type')} value={rule.scope}
            options={rule.scope === 'bedrock' ? [...scopes, { value: 'bedrock', label: c('已停用的账号类型', 'Retired account type') }] : scopes}
            set={scope => patch({ scope })} />
        </div>
        <div className={field}>
          {c('适用用户', 'Users')}
          <OpenAIFastPolicyUserSelector modelValue={rule.user_ids ?? []} onUpdateModelValue={(user_ids: string[]) => patch({ user_ids })} />
        </div>
        <label className={field}>
          {c('匹配模型', 'Models')}
          <LiquidTextarea rows={2} placeholder={c('每行一个，留空匹配全部', 'One per line. Leave blank for all models.')}
            value={rule.model_whitelist?.join('\n') ?? ''}
            onChange={e => patch({ model_whitelist: e.currentTarget.value.split('\n') })} />
        </label>
        <div className={fields}>
          <Choice<Action> title={c('匹配时', 'On match')} value={rule.action} options={actions} set={action => patch({ action })} />
          {targeted && <Choice<Action> title={c('未匹配时', 'Otherwise')} value={rule.fallback_action ?? 'pass'} options={actions}
            set={fallback_action => patch({ fallback_action })} />}
        </div>
        {rule.action === 'block' && <label className={field}>
          {c('拦截提示', 'Rejection message')}
          <LiquidInput value={rule.error_message ?? ''} onChange={e => patch({ error_message: e.currentTarget.value })} />
        </label>}
        {targeted && rule.fallback_action === 'block' && <label className={field}>
          {c('未匹配时的拦截提示', 'Fallback rejection message')}
          <LiquidInput value={rule.fallback_error_message ?? ''} onChange={e => patch({ fallback_error_message: e.currentTarget.value })} />
        </label>}
      </section>
    })}
  </Panel>
}
