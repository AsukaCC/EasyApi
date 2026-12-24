import * as settings from '@/api/admin/settings'
import { getUpstreamBillingProbeSettings, updateUpstreamBillingProbeSettings } from '@/api/admin/accounts'
import { fields, NumericField, OptionSwitch, Panel } from './form'
import { RuleSection, Choice, type SectionState } from './RuleSection'

function within(value: number, max: number, min = 1) {
  return Number.isInteger(value) && value >= min && value <= max
}

export function Probe(props: SectionState) {
  const c = props.copy
  return <Panel title={c('上游倍率自动探测', 'Upstream billing probe')}>
    <RuleSection {...props} id="probe" read={getUpstreamBillingProbeSettings} write={updateUpstreamBillingProbeSettings}
      validate={p => within(p.interval_minutes, 1440, 5) ? '' : c('请输入 5–1440 分钟。', 'Enter 5–1440 minutes.')}>
      {(p, change) => <>
        <OptionSwitch title={c('定期探测', 'Periodic checks')} checked={p.enabled} onChange={enabled => change({ enabled })}
          hint={c('仅更新已启用同步的账号倍率。', 'Only accounts with synchronization enabled use the reported rate.')} />
        <NumericField label={c('探测间隔（分钟）', 'Check interval (minutes)')} value={p.interval_minutes}
          disabled={!p.enabled} min={5} max={1440} onChange={interval_minutes => change({ interval_minutes })} />
      </>}
    </RuleSection>
  </Panel>
}

export default function Cooldowns(props: SectionState) {
  const c = props.copy
  const minutes = c('冷却时间（分钟）', 'Cooldown (minutes)')
  const range = c('请输入 1–120 分钟。', 'Enter 1–120 minutes.')
  return <div className="grid min-w-0 items-start gap-4 xl:grid-cols-2">
    <Panel title={c('429 默认回避', '429 rate limits')}>
      <RuleSection {...props} id="rate-limit" read={settings.getRateLimit429CooldownSettings} write={settings.updateRateLimit429CooldownSettings}
        validate={p => within(p.cooldown_seconds, 7200) ? '' : c('请输入 1–7200 秒。', 'Enter 1–7200 seconds.')}>
        {(p, change) => <>
          <OptionSwitch title={c('上游未指定重试时间时回避', 'Use a cooldown if retry time is missing')}
            checked={p.enabled} onChange={enabled => change({ enabled })} />
          <NumericField label={c('回避时间（秒）', 'Cooldown (seconds)')} value={p.cooldown_seconds}
            min={1} max={7200} disabled={!p.enabled} onChange={cooldown_seconds => change({ cooldown_seconds })} />
        </>}
      </RuleSection>
    </Panel>
    <Panel title={c('529 过载冷却', '529 overload')}>
      <RuleSection {...props} id="overload" read={settings.getOverloadCooldownSettings} write={settings.updateOverloadCooldownSettings}
        validate={p => within(p.cooldown_minutes, 120) ? '' : range}>
        {(p, change) => <>
          <OptionSwitch title={c('过载时暂停调度', 'Pause overloaded accounts')} checked={p.enabled}
            onChange={enabled => change({ enabled })} />
          <NumericField label={minutes} value={p.cooldown_minutes} disabled={!p.enabled} min={1} max={120}
            onChange={cooldown_minutes => change({ cooldown_minutes })} />
        </>}
      </RuleSection>
    </Panel>
    <Panel title={c('OpenAI 图片 OAuth 不可用冷却', 'OpenAI image OAuth cooldown')}>
      <RuleSection {...props} id="images" read={settings.getOpenAIImagesOAuthUnavailableCooldownSettings}
        write={settings.updateOpenAIImagesOAuthUnavailableCooldownSettings}
        validate={p => within(p.cooldown_minutes, 120) ? '' : range}>
        {(p, change) => <NumericField label={minutes} value={p.cooldown_minutes} min={1} max={120}
          onChange={cooldown_minutes => change({ cooldown_minutes })} />}
      </RuleSection>
    </Panel>
    <Panel title={c('流超时处理', 'Stream timeout')}>
      <RuleSection {...props} id="timeout" read={settings.getStreamTimeoutSettings} write={settings.updateStreamTimeoutSettings}
        validate={p => within(p.temp_unsched_minutes, 60) && within(p.threshold_window_minutes, 60) && within(p.threshold_count, 10)
          ? '' : c('次数范围为 1–10，时间范围为 1–60 分钟。', 'Use 1–10 timeouts and 1–60 minutes.')}>
        {(p, change) => <>
          <OptionSwitch title={c('启用超时处理', 'Handle timeouts')} checked={p.enabled} onChange={enabled => change({ enabled })} />
          <fieldset disabled={!p.enabled} className={fields}>
            <Choice<settings.StreamTimeoutSettings['action']> title={c('达到阈值时', 'At threshold')} value={p.action}
              options={[{ value: 'temp_unsched', label: c('暂停调度', 'Pause scheduling') },
                { value: 'error', label: c('标记异常', 'Mark as error') }, { value: 'none', label: c('不处理', 'No action') }]}
              set={action => change({ action })} />
            {p.action === 'temp_unsched' && <NumericField label={c('暂停时间（分钟）', 'Pause (minutes)')} min={1} max={60}
              value={p.temp_unsched_minutes} onChange={temp_unsched_minutes => change({ temp_unsched_minutes })} />}
            <NumericField label={c('超时次数', 'Timeout count')} value={p.threshold_count} min={1} max={10}
              onChange={threshold_count => change({ threshold_count })} />
            <NumericField label={c('统计窗口（分钟）', 'Window (minutes)')} value={p.threshold_window_minutes}
              min={1} max={60} onChange={threshold_window_minutes => change({ threshold_window_minutes })} />
          </fieldset>
        </>}
      </RuleSection>
    </Panel>
  </div>
}
