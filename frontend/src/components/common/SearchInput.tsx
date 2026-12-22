import { useRef, useEffect, type ComponentProps } from 'react'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import Icon from '@/components/icons/Icon'

type Props = ComponentProps<'div'> & {
  modelValue: string
  placeholder?: string
  debounceMs?: number
  onUpdateModelValue?: (value: string) => void
  onSearch?: (value: string) => void
}

export default function SearchInput({
  modelValue,
  onUpdateModelValue,
  onSearch,
  placeholder = 'Search...',
  debounceMs = 300,
  className = '',
  ...attrs
}: Props) {
  const timer = useRef<number | undefined>(undefined)
  useEffect(() => () => window.clearTimeout(timer.current), [])
  return (
    <InputGroup {...attrs} className={`w-full ${className}`.trim()}>
      <InputGroupAddon align="inline-start">
        <Icon name="search" size="sm" className="text-muted-foreground" />
      </InputGroupAddon>
      <InputGroupInput
        type="text"
        placeholder={placeholder}
        aria-label={placeholder}
        value={modelValue}
        onChange={(event) => {
          const value = event.currentTarget.value
          onUpdateModelValue?.(value)
          window.clearTimeout(timer.current)
          timer.current = window.setTimeout(() => onSearch?.(value), debounceMs)
        }}
      />
    </InputGroup>
  )
}
