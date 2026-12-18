import { createElement, type ReactNode } from 'react'
import { Button } from '@asukacc/liquid-sc/button'
import { Card } from '@asukacc/liquid-sc/card'
import { Empty } from '@asukacc/liquid-sc/empty'
import { NativeSelect, NativeSelectOption } from '@asukacc/liquid-sc/native-select'
import { Input } from '@asukacc/liquid-sc/input'
import { Textarea } from '@asukacc/liquid-sc/textarea'
import { LiquidLocaleProvider } from '@asukacc/liquid-sc/locale'
import { Switch } from '@asukacc/liquid-sc/switch'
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
  Card as LiquidCard,
  Empty as LiquidEmpty,
  Button as LiquidButton,
  Switch as LiquidSwitch,
  Input as LiquidInput,
  Textarea as LiquidTextarea,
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
