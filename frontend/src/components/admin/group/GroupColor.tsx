import { useId } from 'react'
import { LiquidInput } from '@/components/liquid'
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

interface GroupColorFieldProps {
  label: string
  value: string
  onChange: (color: string) => void
}

export function GroupColorField({ label, value, onChange }: GroupColorFieldProps) {
  const inputId = useId()
  return (
    <div>
      <label className="input-label" htmlFor={inputId}>{label}</label>
      <div className="flex items-center gap-2">
        <LiquidInput id={inputId} type="color" className="w-12 shrink-0 cursor-pointer p-1"
          value={hexColor.test(value) ? value : palette[0]}
          onChange={event => onChange(event.target.value.toUpperCase())} />
        <LiquidInput type="text" aria-label={label + ' HEX'} className="w-32 font-mono"
          required pattern="#[0-9a-fA-F]{6}" maxLength={7} placeholder="#RRGGBB"
          value={value} onChange={event => onChange(event.target.value.toUpperCase())} />
      </div>
    </div>
  )
}
