import { LiquidSwitch } from '@/components/liquid'
import type { ComponentProps } from 'react'
type Props = Omit<ComponentProps<typeof LiquidSwitch>, 'checked' | 'onCheckedChange'> & {
  modelValue: boolean
  onUpdateModelValue?: (next: boolean) => void
}
export default function Toggle({ modelValue, onUpdateModelValue, ...props }: Props) {
  return (
    <LiquidSwitch {...props} checked={modelValue} onCheckedChange={(next) => onUpdateModelValue?.(next)} />
  )
}
