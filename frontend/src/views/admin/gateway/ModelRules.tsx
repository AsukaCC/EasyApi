import { useId, useRef, useState } from 'react'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@asukacc/liquid-sc/table'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'
import Icon from '@/components/icons/Icon'
import Pagination from '@/components/common/Pagination'
import { getPersistedPageSize } from '@/composables/usePersistedPageSize'
import { LiquidBadge, LiquidButton, LiquidCheckbox, LiquidInput } from '@/components/liquid'
import type { ModelsListState } from '../groupsModelsList'
import { field, OptionSwitch, Panel, type Copy } from './form'
import { isValidModelForwarding, matchGroupModel, type Mapping } from './models'

function RowAction({ label, name, disabled, onClick }: {
  label: string; name: 'arrowUp' | 'arrowDown' | 'trash'; disabled?: boolean; onClick: () => void
}) {
  return (
    <Tooltip>
      <TooltipTrigger render={<LiquidButton type="button" variant="ghost" size="icon-sm" disabled={disabled}
        aria-label={label} onClick={onClick} className={name === 'trash' ? 'text-destructive' : ''} />}>
        <Icon name={name} size="sm" />
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  )
}

export function Mappings({ rows, candidates, onChange, copy: c }: {
  rows: Mapping[]; candidates: string[]; onChange: (rows: Mapping[]) => void; copy: Copy
}) {
  const [probe, setProbe] = useState('')
  const targetsId = useId()
  const targets = [...new Set(candidates)].filter(name => /^[^\s*]+$/.test(name))
  const valid = isValidModelForwarding(rows)
  const update = (index: number, values: Partial<Mapping>) =>
    onChange(rows.map((row, k) => index === k ? { ...row, ...values } : row))
  return (
    <div className="grid min-w-0 items-start gap-4 xl:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]">
      <Panel title={c('模型转发', 'Model forwarding')} action={
        <LiquidButton variant="outline" size="sm" type="button"
          onClick={() => onChange([...rows, { from: '', to: '' }])}>
          <Icon name="plus" size="sm" />{c('添加映射', 'Add mapping')}
        </LiquidButton>
      }>
        <span className="text-xs text-muted-foreground">{c('先匹配完整名称，再匹配最长的 * 前缀。只转发一次。', 'Exact names come first, then the longest wildcard prefix. Rules apply once.')}</span>
        {rows.length === 0 ? <p className="py-6 text-center text-sm text-muted-foreground">
          {c('未设置映射，沿用请求模型。', 'No mappings. Request names pass through.')}
        </p> : rows.map((row, index) => (
          <div key={index} className="grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-end gap-2 border-t border-border pt-3">
            <div className="grid min-w-0 items-end gap-2 md:grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)]">
              <label className={field}>
                <span className={index ? 'md:sr-only' : ''}>{c('请求模型', 'Request model')}</span>
                <LiquidInput autoComplete="off" value={row.from} placeholder="chat-*" aria-label={c('请求模型 ', 'Request model ') + (index + 1)}
                  onChange={e => update(index, { from: e.currentTarget.value })} />
              </label>
              <span className="hidden pb-2 text-muted-foreground md:block"><Icon name="arrowRight" size="sm" /></span>
              <label className={field}>
                <span className={index ? 'md:sr-only' : ''}>{c('目标模型', 'Target model')}</span>
                <LiquidInput autoComplete="off" list={targetsId} value={row.to} placeholder="gpt-4.1-mini" aria-label={c('目标模型 ', 'Target model ') + (index + 1)}
                  onChange={e => update(index, { to: e.currentTarget.value })} />
              </label>
            </div>
            <RowAction label={c('删除映射 ', 'Delete mapping ') + (index + 1)} name="trash"
              onClick={() => onChange(rows.filter((_, k) => k !== index))} />
          </div>
        ))}
        <datalist id={targetsId}>
          {targets.map(name => <option key={name} value={name} />)}
        </datalist>
      </Panel>
      <Panel title={c('分组转发预览', 'Preview group routing')}>
        <label className={field}>
          {c('输入模型名称', 'Model name')}
          <LiquidInput value={probe} placeholder="chat-mini" autoComplete="off" onChange={e => setProbe(e.currentTarget.value)} />
        </label>
        <div aria-live="polite" className="flex flex-wrap items-center gap-2 text-sm">
          <span className="text-muted-foreground">{c('转发到', 'Routes to')}</span>
          <strong className="break-all">{!valid ? c('请检查映射', 'Check mappings') : matchGroupModel(rows, probe) || '—'}</strong>
        </div>
      </Panel>
    </div>
  )
}

export function Catalog({ value, onChange, copy: c }: {
  value: ModelsListState; onChange: (next: ModelsListState) => void; copy: Copy
}) {
  const [search, setSearch] = useState('')
  const [page, setPage] = useState(1)
  const [size, setSize] = useState(() => getPersistedPageSize())
  const tableStart = useRef<HTMLDivElement>(null)
  const [name, setName] = useState('')
  const [error, setError] = useState('')
  const { enabled, items } = value
  const filtered = items.map((item, i) => ({ ...item, index: i }))
    .filter(item => item.id.toLowerCase().includes(search.trim().toLowerCase()))
  const selected = items.filter(item => item.selected).length
  const current = Math.min(page, Math.max(1, Math.ceil(filtered.length / size)))
  const rows = filtered.slice((current - 1) * size, current * size)
  function changePage(next: number) {
    setPage(next)
    const start = tableStart.current
    if (start && start.getBoundingClientRect().top < 0) start.scrollIntoView?.({ block: 'start' })
  }
  function add() {
    const id = name.trim()
    if (!id || /[\s*]/.test(id)) {
      setError(c('请输入不含空格或 * 的模型 ID。', 'Enter a model ID without spaces or *.'))
      return
    }
    const existing = items.find(item => item.id === id)
    if (existing?.selected) {
      setError(c('该模型已在展示列表中。', 'This model is already displayed.'))
      return
    }
    const next = existing ? items.map(item => item.id === id ? { id, selected: true } : item)
      : [...items, { id, selected: true }]
    onChange({ ...value, items: next })
    setName('')
    setSearch('')
    setPage(Math.floor(next.findIndex(item => item.id === id) / size) + 1)
    setError('')
  }
  function move(i: number, delta: number) {
    const next = items.slice()
    next.splice(i + delta, 0, ...next.splice(i, 1))
    setPage(Math.floor((i + delta) / size) + 1)
    onChange({ ...value, items: next })
  }
  function toggle(ids: Set<string>, mode: 'all' | 'invert') {
    onChange({ ...value, items: items.map(item => ids.has(item.id)
      ? { ...item, selected: mode === 'all' || !item.selected } : item) })
  }
  return (
    <Panel title={c('模型展示', 'Model visibility')} action={<LiquidBadge variant="secondary" size="sm">/v1/models</LiquidBadge>}>
      <OptionSwitch title={c('自定义展示列表', 'Customize the model list')} checked={enabled}
        onChange={enabled => onChange({ ...value, enabled })}
        hint={c('关闭时使用默认目录。展示顺序不影响请求权限。', 'Turn off to use the default catalog. Ordering does not change access.')} />
      <div className="flex flex-wrap items-center gap-2">
        <InputGroup className="w-full sm:max-w-72">
          <InputGroupAddon align="inline-start"><Icon name="search" size="sm" /></InputGroupAddon>
          <InputGroupInput type="search" aria-label={c('搜索模型', 'Search models')} placeholder={c('搜索模型', 'Search models')}
            value={search} onChange={e => { setSearch(e.currentTarget.value); setPage(1) }} />
        </InputGroup>
        {enabled && <div className="flex min-w-0 flex-1 flex-wrap gap-2">
          <LiquidInput className="min-w-36 flex-1" value={name} placeholder={c('自定义模型 ID', 'Custom model ID')}
            aria-label={c('自定义模型 ID', 'Custom model ID')} autoComplete="off"
            onChange={e => { setName(e.currentTarget.value); setError('') }}
            onKeyDown={e => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) { e.preventDefault(); add() } }} />
          <LiquidButton type="button" variant="outline" disabled={!name.trim()} onClick={add}>
            <Icon name="plus" size="sm" />{c('添加模型', 'Add model')}
          </LiquidButton>
        </div>}
      </div>
      {error && <div role="alert" className="text-sm text-destructive">{error}</div>}
      {enabled && <div className="flex flex-wrap items-center gap-2">
        <LiquidButton type="button" size="sm" variant="outline" disabled={!filtered.length}
          onClick={() => toggle(new Set(filtered.map(i => i.id)), 'all')}>{c('全选当前结果', 'Select results')}</LiquidButton>
        <LiquidButton type="button" size="sm" variant="ghost" disabled={!filtered.length}
          onClick={() => toggle(new Set(filtered.map(i => i.id)), 'invert')}>{c('反选', 'Invert')}</LiquidButton>
        <span className="ml-auto text-sm tabular-nums text-muted-foreground">{c('已选 ', 'Selected ')}{selected} / {items.length}</span>
      </div>}
      <div ref={tableStart} className="min-w-0">
        {filtered.length ? <Table glass={false} className="w-full table-fixed text-sm">
          <TableHeader><TableRow>
            {enabled && <TableHead className="w-14">{c('展示', 'Show')}</TableHead>}
            <TableHead>{c('模型 ID', 'Model ID')}</TableHead>
            {enabled && <TableHead className="w-24 text-right">{c('顺序', 'Order')}</TableHead>}
          </TableRow></TableHeader>
          <TableBody>{rows.map(({ id, selected: checked, index }) => <TableRow key={id}>
            {enabled && <TableCell><LiquidCheckbox checked={checked} aria-label={id}
              onCheckedChange={() => toggle(new Set([id]), 'invert')} /></TableCell>}
            <TableCell className="whitespace-normal break-all font-medium">{id}</TableCell>
            {enabled && <TableCell className="text-right"><span className="inline-flex">
              <RowAction name="arrowUp" label={c('上移 ', 'Move up ') + id} disabled={index === 0 || !!search.trim()} onClick={() => move(index, -1)} />
              <RowAction name="arrowDown" label={c('下移 ', 'Move down ') + id} disabled={index === items.length - 1 || !!search.trim()} onClick={() => move(index, 1)} />
            </span></TableCell>}
          </TableRow>)}</TableBody>
        </Table> : <p className="py-6 text-center text-sm text-muted-foreground">{c('没有匹配的模型', 'No matching models')}</p>}
      </div>
      <Pagination page={current} pageSize={size} total={filtered.length}
        onUpdatePage={changePage} onUpdatePageSize={(next: number) => { setSize(next); changePage(1) }} />
    </Panel>
  )
}
