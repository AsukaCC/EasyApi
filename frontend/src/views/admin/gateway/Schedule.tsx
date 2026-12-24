import { useMemo } from 'react'
import { loadShiftTargets, type GatewayPolicy, type Shift, type ShiftTargets } from '@/api/admin/gateway'
import Select from '@/components/common/Select'
import LoadingState from '@/components/common/LoadingState'
import { LiquidButton, LiquidInput } from '@/components/liquid'
import { field, fields, OptionSwitch, Panel, useDocument, type Copy } from './form'
import { formatMinute, newShift, timeMinute } from './policy'

function Picker({ choices, ids, label, onChange, copy }: {
  choices: ShiftTargets['accounts']; ids: string[]; label: string; onChange: (value: string[]) => void; copy: Copy
}) {
  const byId = useMemo(() => new Map(choices.map(item => [item.id, item.name])), [choices])
  const options = useMemo(() => {
    const names = new Set<string>()
    const repeated = new Set<string>()
    for (const { name } of choices) {
      if (names.has(name)) repeated.add(name)
      names.add(name)
    }
    return choices.map(({ id, name }) => ({
      value: id, label: repeated.has(name) ? name + ' · ' + id.slice(-8) : name, disabled: ids.includes(id),
    }))
  }, [choices, ids])
  return (
    <div className={field}>
      {label}
      <Select modelValue={null} options={options} searchable ariaLabel={label}
        placeholder={copy('搜索并添加', 'Search and add')} onUpdateModelValue={(id: string) => {
          if (id && !ids.includes(id)) onChange([...ids, id])
        }} />
      <div className="flex flex-wrap gap-1">
        {ids.map(id => <LiquidButton type="button" key={id} variant="outline" size="sm"
          className="max-w-full" aria-label={copy('移除 ', 'Remove ') + (byId.get(id) ?? id)}
          onClick={() => onChange(ids.filter(v => v !== id))}>
          <span className="truncate">{byId.get(id) ?? id}</span><span aria-hidden="true">×</span>
        </LiquidButton>)}
      </div>
    </div>
  )
}

export default function Schedule({ policy, change, copy }: {
  policy: GatewayPolicy
  change: (patch: Partial<GatewayPolicy>) => void
  copy: Copy
}) {
  const { value: targets, failed, reload, loading } = useDocument(loadShiftTargets)
  const zones = useMemo(() => {
    const known = (Intl as typeof Intl & { supportedValuesOf?: (key: string) => string[] }).supportedValuesOf?.('timeZone')
    return Array.from(new Set([policy.timezone, 'UTC', 'Asia/Shanghai', ...(known ?? [])])).map(value => ({ label: value, value }))
  }, [policy.timezone])
  const patch = (i: number, update: Partial<Shift>) =>
    change({ shifts: policy.shifts.map((s, k) => k === i ? { ...s, ...update } : s) })
  const week = copy('一 二 三 四 五 六 日', 'Mon Tue Wed Thu Fri Sat Sun').split(' ')

  return (
    <div className="grid min-w-0 gap-4">
      <Panel title={copy('排班设置', 'Schedule')} action={
        <LiquidButton type="button" variant="outline" size="sm" disabled={!targets || policy.shifts.length >= 512}
          onClick={() => change({ shifts: [...policy.shifts, newShift()] })}>{copy('添加班次', 'Add shift')}</LiquidButton>
      }>
        <div className={fields}>
          <div className={field}>
            {copy('时区', 'Time zone')}
            <Select ariaLabel={copy('时区', 'Time zone')} modelValue={policy.timezone} options={zones}
              searchable creatable onUpdateModelValue={(timezone: string) => change({ timezone: timezone.trim() })} />
          </div>
          <OptionSwitch title={copy('班外保留已有会话', 'Keep existing sessions outside shifts')}
            checked={policy.keep_off_shift_sessions} onChange={keep_off_shift_sessions => change({ keep_off_shift_sessions })} />
        </div>
        {loading && <LoadingState />}
        {failed && <div role="alert" className="flex flex-wrap items-center gap-2 text-sm text-destructive">
          {copy('无法获取排班对象。', 'Could not load shift targets.')}
          <LiquidButton type="button" variant="outline" size="sm" onClick={reload}>{copy('重试', 'Retry')}</LiquidButton>
        </div>}
        {targets && <p className="text-sm text-muted-foreground">
          {copy('未排班的账号全天可用。跨午夜班次按开始日计算，多个班次取并集。', 'Unscheduled accounts are always available. Overnight shifts use their starting day. Any matching shift applies.')}
        </p>}
      </Panel>
      {targets && policy.shifts.map((shift, i) => (
        <Panel key={i} title={copy('班次 ', 'Shift ') + (i + 1)} action={
          <LiquidButton variant="ghost" size="sm" type="button" className="text-destructive"
            onClick={() => change({ shifts: policy.shifts.filter((_, k) => k !== i) })}>{copy('删除班次', 'Remove shift')}</LiquidButton>
        }>
          <div className={fields}>
            {targets.allow_groups && <Picker label={copy('分组', 'Groups')} ids={shift.groups} choices={targets.groups}
              onChange={groups => patch(i, { groups })} copy={copy} />}
            <Picker label={copy('账号', 'Accounts')} ids={shift.accounts} choices={targets.accounts}
              onChange={accounts => patch(i, { accounts })} copy={copy} />
          </div>
          <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label={copy('星期', 'Weekdays')}>
            {week.map((label, k) => {
              const day = k + 1
              const selected = shift.days.includes(day)
              return <LiquidButton key={day} type="button" size="sm" aria-pressed={selected}
                variant={selected ? 'default' : 'outline'}
                onClick={() => patch(i, { days: selected ? shift.days.filter(d => d !== day) : [...shift.days, day].sort() })}>
                {label}
              </LiquidButton>
            })}
          </div>
          <div className="grid min-w-0 grid-cols-2 gap-4">
            <label className={field}>{copy('开始时间', 'Start')}
              <LiquidInput type="time" required value={formatMinute(shift.start_minute)}
                onChange={e => patch(i, { start_minute: timeMinute(e.currentTarget.value) })} />
            </label>
            <label className={field}>
              {shift.end_minute <= shift.start_minute || shift.end_minute === 1440
                ? copy('结束时间（次日）', 'End (next day)') : copy('结束时间', 'End')}
              <LiquidInput type="time" required value={formatMinute(shift.end_minute)}
                onChange={e => patch(i, { end_minute: timeMinute(e.currentTarget.value, true) })} />
            </label>
          </div>
        </Panel>
      ))}
    </div>
  )
}
