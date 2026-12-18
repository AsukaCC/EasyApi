import { useRef, useEffect, type ComponentProps } from 'react'
import Icon from '@/components/icons/Icon'
import './SearchInput.css'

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
    <div {...attrs} data-s-d32dca15a="" className={`search-input ${className}`}>
      <div data-s-d32dca15a="" className="search-input__leading-icon">
        <Icon data-s-d32dca15a="" name="search" size="md" className="search-input__icon" />
      </div>
      <input
        data-s-d32dca15a=""
        type="text"
        className="search-input__field input"
        placeholder={placeholder}
        value={modelValue}
        onChange={(event) => {
          const value = event.currentTarget.value
          onUpdateModelValue?.(value)
          window.clearTimeout(timer.current)
          timer.current = window.setTimeout(() => onSearch?.(value), debounceMs)
        }}
      />
    </div>
  )
}
