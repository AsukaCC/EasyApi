import { useId, useState, type ReactNode } from 'react'
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from '@asukacc/liquid-sc/popover'
import { LiquidButton, LiquidInput, LiquidLabel } from '@/components/liquid'
import { useI18n } from '@/i18n'
import type { Group } from '@/types'

const palette = [
  '#3B82F6', '#EC4899', '#10B981', '#F59E0B', '#8B5CF6', '#06B6D4',
  '#EF4444', '#84CC16', '#6366F1', '#F97316', '#14B8A6', '#D946EF',
]
const hexColor = /^#[0-9a-f]{6}$/i

export function groupColor(group: Group) {
  if (group.color && hexColor.test(group.color)) return group.color.toUpperCase()
  let hash = 0
  for (const char of group.id) hash = (hash * 31 + char.charCodeAt(0)) >>> 0
  return palette[hash % palette.length]
}

export function nextGroupColor(groups: Group[]) {
  const used = new Set(groups.map(groupColor))
  return palette.find(color => !used.has(color)) ?? palette[groups.length % palette.length]
}

export function GroupSwatch({ group }: { group: Group }) {
  return (
    <span role="img" aria-label={group.name}
      className="inline-block size-4 shrink-0 rounded-[4px] border border-foreground/15"
      style={{ backgroundColor: groupColor(group) }} />
  )
}

interface GroupColorPickerProps {
  name: string
  value: string
  saving: boolean
  onSave: (color: string) => Promise<boolean>
}

export function GroupColorPicker({ name, value, saving, onSave }: GroupColorPickerProps) {
  const { t } = useI18n()
  const [open, setOpen] = useState(false)
  const [draft, setDraft] = useState(value)
  const label = t('admin.groups.changeColor', { name })

  async function save(color: string) {
    if (saving || !hexColor.test(color)) return
    if (color === value || await onSave(color)) setOpen(false)
  }

  return (
    <Popover open={open} onOpenChange={next => {
      if (next) setDraft(value)
      setOpen(next)
    }}>
      <PopoverTrigger render={
        <LiquidButton type="button" variant="ghost" size="icon-sm" aria-label={label} aria-description={value}
          aria-busy={saving} disabled={saving} title={label} />
      }>
        <span aria-hidden="true" className="size-4.5 shrink-0 rounded-[4px] border border-foreground/20"
          style={{ backgroundColor: value }} />
      </PopoverTrigger>
      <PopoverContent glass={false} showCloseButton sideOffset={6}
        className="w-72 gap-3 bg-card p-3 [&>[data-slot=popover-close]]:end-2 [&>[data-slot=popover-close]]:top-2">
        <PopoverTitle render={<div />} className="truncate pe-7 text-sm font-semibold" title={name}>{name}</PopoverTitle>
        <div className="grid grid-cols-6 gap-1" role="group" aria-label={t('admin.groups.columns.color')}>
          {palette.map(color => (
            <LiquidButton key={color} type="button" variant="ghost" size="icon" className="w-full min-w-0"
              aria-label={color} aria-pressed={color === value} title={color} disabled={saving}
              onClick={() => save(color)}>
              <span aria-hidden="true" style={{ backgroundColor: color }}
                className={`size-6 shrink-0 rounded-[5px] border border-foreground/15 ${color === value ? 'ring-2 ring-foreground ring-offset-2 ring-offset-card' : ''}`} />
            </LiquidButton>
          ))}
        </div>
        <form className="border-t border-border pt-3" onSubmit={event => {
          event.preventDefault()
          void save(draft)
        }}>
          <GroupColorField label={t('admin.groups.form.color')} value={draft} onChange={setDraft} disabled={saving}
            action={<LiquidButton type="submit" disabled={saving || !hexColor.test(draft) || draft === value}>
              {t(saving ? 'common.saving' : 'common.save')}
            </LiquidButton>} />
        </form>
      </PopoverContent>
    </Popover>
  )
}

interface GroupColorFieldProps {
  label: string
  value: string
  onChange: (color: string) => void
  disabled?: boolean
  action?: ReactNode
}

export function GroupColorField({ label, value, onChange, disabled, action }: GroupColorFieldProps) {
  const inputId = useId()
  return (
    <div>
      <LiquidLabel className="mb-1.5" htmlFor={inputId}>{label}</LiquidLabel>
      <div className="flex items-center gap-2">
        <LiquidInput id={inputId} type="color" className="w-12 shrink-0 cursor-pointer p-1" disabled={disabled}
          value={hexColor.test(value) ? value : palette[0]}
          onChange={event => onChange(event.target.value.toUpperCase())} />
        <LiquidInput type="text" aria-label={label + ' HEX'} className={`min-w-0 font-mono ${action ? 'flex-1' : 'w-32'}`}
          required pattern="#[0-9a-fA-F]{6}" maxLength={7} placeholder="#RRGGBB" disabled={disabled}
          aria-invalid={!hexColor.test(value)}
          value={value} onChange={event => onChange(event.target.value.toUpperCase())} />
        {action}
      </div>
    </div>
  )
}
