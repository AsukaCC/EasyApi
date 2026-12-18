import { useImperativeHandle, useRef, type Ref, type ComponentProps } from 'react'
import { LiquidInput, LiquidTextarea } from '../liquid'

type Handle = { focus: () => void; select: () => void }
type Props = Omit<ComponentProps<'input'>, 'value' | 'ref'> & {
  value?: string | number | null
  multiline?: boolean
  ref?: Ref<Handle>
}

export default function LiquidTextField({ ref, value, multiline, ...attrs }: Props) {
  const input = useRef<HTMLInputElement>(null)
  const area = useRef<HTMLTextAreaElement>(null)
  useImperativeHandle(
    ref,
    () => ({
      focus: () => (input.current ?? area.current)?.focus(),
      select: () => (input.current ?? area.current)?.select(),
    }),
    [],
  )
  if (multiline)
    return <LiquidTextarea {...(attrs as ComponentProps<'textarea'>)} ref={area} value={value ?? ''} />
  return <LiquidInput {...attrs} ref={input} value={value ?? ''} />
}
