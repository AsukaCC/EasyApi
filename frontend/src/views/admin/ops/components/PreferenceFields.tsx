import { LiquidInput, LiquidSwitch } from '@/components/liquid'

export const field = 'grid min-w-0 gap-1.5 text-sm font-medium'
export const pair = 'grid min-w-0 gap-3 sm:grid-cols-2'

export function SettingSwitch({ label, checked, onChange }: {
  label: string
  checked: boolean
  onChange: (value: boolean) => void
}) {
  return <label className="flex min-h-7 items-center justify-between gap-4 text-sm font-medium">
    {label}
    <LiquidSwitch className="shrink-0" aria-label={label} checked={checked} onCheckedChange={onChange} />
  </label>
}

export function SettingNumber({ label, value, onChange, min = 0, max, optional, placeholder }: {
  label: string
  value?: number | null
  onChange: (value: number | null) => void
  min?: number
  max?: number
  optional?: boolean
  placeholder?: string
}) {
  return <label className={field}>
    {label}
    <LiquidInput aria-label={label} type="number" className="tabular-nums" min={min} max={max}
      step={optional ? 'any' : 1} placeholder={placeholder} required={!optional}
      value={value == null || !Number.isFinite(value) ? '' : value}
      onChange={event => onChange(event.currentTarget.value === '' && optional ? null : event.currentTarget.valueAsNumber)} />
  </label>
}
