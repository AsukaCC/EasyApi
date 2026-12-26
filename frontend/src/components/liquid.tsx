import { useLoadingFeedback } from '@/composables/useLoadingFeedback'
import { createElement, type ComponentProps, type ReactNode } from 'react'
import { Badge } from '@asukacc/liquid-sc/badge'
import { Button, buttonVariants } from '@asukacc/liquid-sc/button'
import { Card } from '@asukacc/liquid-sc/card'
import { Checkbox } from '@asukacc/liquid-sc/checkbox'
import { Empty } from '@asukacc/liquid-sc/empty'
import { Input } from '@asukacc/liquid-sc/input'
import { Label } from '@asukacc/liquid-sc/label'
import { LiquidLocaleProvider } from '@asukacc/liquid-sc/locale'
import { NativeSelect, NativeSelectOptGroup, NativeSelectOption } from '@asukacc/liquid-sc/native-select'
import { RadioGroup, RadioGroupItem } from '@asukacc/liquid-sc/radio-group'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@asukacc/liquid-sc/select'
import { Switch } from '@asukacc/liquid-sc/switch'
import { Textarea } from '@asukacc/liquid-sc/textarea'
import { TooltipProvider } from '@asukacc/liquid-sc/tooltip'

type Locale = 'en' | 'zh'

export function LiquidProviders({ locale, children }: { locale: Locale; children: ReactNode }) {
  return (
    <LiquidLocaleProvider locale={locale}>
      <TooltipProvider>{children}</TooltipProvider>
    </LiquidLocaleProvider>
  )
}

export {
  Badge as LiquidBadge,
  Card as LiquidCard,
  Checkbox as LiquidCheckbox,
  Empty as LiquidEmpty,
  buttonVariants,
  Label as LiquidLabel,
  NativeSelect as LiquidNativeSelect,
  NativeSelectOption as LiquidNativeSelectOption,
  NativeSelectOptGroup as LiquidNativeSelectOptGroup,
  RadioGroup as LiquidRadioGroup,
  RadioGroupItem as LiquidRadioGroupItem,
  Switch as LiquidSwitch,
  Input as LiquidInput,
  Textarea as LiquidTextarea,
}

function PendingButton({ loading, disabled, ...props }: ComponentProps<typeof Button>) {
  const visible = useLoadingFeedback(Boolean(loading))
  return <Button {...props} loading={visible} disabled={disabled || loading} aria-busy={loading || props['aria-busy']} />
}

export function LiquidButton(props: ComponentProps<typeof Button>) {
  return 'loading' in props ? <PendingButton {...props} /> : <Button {...props} />
}

export function LiquidRadioField({
  checked,
  disabled,
  className,
  value = 'selected',
  onChange,
  onNativeChange,
  type: _type,
  name: _name,
  ...props
}: {
  checked?: boolean
  disabled?: boolean
  className?: string
  value?: unknown
  type?: string
  name?: string
  onChange?: (event: any) => void
  onNativeChange?: (event: any) => void
  [key: string]: any
}) {
  const token = String(value ?? 'selected')
  return (
    <RadioGroup
      className="inline-flex w-auto shrink-0"
      value={checked ? token : ''}
      disabled={Boolean(disabled)}
      onValueChange={() => {
        const synthetic = { target: { checked: true, value }, currentTarget: { checked: true, value } }
        onChange?.(synthetic)
        onNativeChange?.(synthetic)
      }}
    >
      <RadioGroupItem {...props} value={token} className={className} />
    </RadioGroup>
  )
}

export function LiquidCheckboxField({
  checked,
  indeterminate,
  disabled,
  className,
  onChange,
  onNativeChange,
  onCheckedChange,
  type: _type,
  value: _value,
  ...props
}: {
  checked?: boolean
  indeterminate?: boolean
  disabled?: boolean
  className?: string
  type?: string
  value?: unknown
  onChange?: (event: any) => void
  onNativeChange?: (event: any) => void
  onCheckedChange?: (checked: boolean) => void
  [key: string]: any
}) {
  return (
    <Checkbox
      {...props}
      checked={Boolean(checked)}
      indeterminate={Boolean(indeterminate)}
      disabled={Boolean(disabled)}
      className={className ? `shrink-0 ${className}` : 'shrink-0'}
      onCheckedChange={(next) => {
        const flag = Boolean(next)
        const synthetic = {
          target: { checked: flag },
          currentTarget: { checked: flag },
          stopPropagation() {},
          preventDefault() {},
        }
        onCheckedChange?.(flag)
        onChange?.(synthetic)
        onNativeChange?.(synthetic)
      }}
    />
  )
}

export function LiquidSelect({
  label, options, value, onChange, className,
}: {
  label: string
  options: { value: string; label: string; hidden?: boolean }[]
  value: string
  onChange: (value: string) => void
  className?: string
}) {
  return (
    <Select items={options} value={value} onValueChange={next => {
      if (next !== null) onChange(next)
    }}>
      <SelectTrigger aria-label={label} className={className}>
        <SelectValue className="truncate text-left" />
      </SelectTrigger>
      <SelectContent align="start" alignItemWithTrigger={false}>
        {options.map(option => option.hidden ? null : (
          <SelectItem key={option.value} value={option.value}>
            <span className="truncate">{option.label}</span>
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  )
}

export function LiquidModelSelect({
  models,
  defaultLabel,
  missingLabel,
  value,
  ...props
}: {
  models: string[]
  defaultLabel: string
  missingLabel?: string
  value?: string
}) {
  return createElement(
    NativeSelect,
    { ...props, value },
    value && !models.includes(value)
      ? createElement(NativeSelectOption, { value, disabled: true, hidden: true }, missingLabel || value)
      : null,
    createElement(NativeSelectOption, { key: '', value: '' }, defaultLabel),
    ...models.map((model) => createElement(NativeSelectOption, { key: model, value: model }, model)),
  )
}
