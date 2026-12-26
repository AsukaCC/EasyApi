import { observer } from 'mobx-react-lite'
import {
  DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuTrigger,
} from '@asukacc/liquid-sc/dropdown-menu'
import Icon from '@/components/icons/Icon'
import { LiquidButton } from '@/components/liquid'
import { useI18n } from '@/i18n'
import type { Column } from './types'

type ColumnPickerProps = {
  columns: readonly Pick<Column, 'key' | 'label'>[]
  isVisible: (key: string) => boolean
  onToggle: (key: string) => void
  isFixed?: (key: string) => boolean
}

export default observer(function ColumnPicker({ columns, isVisible, onToggle, isFixed }: ColumnPickerProps) {
  const { t } = useI18n()
  if (!columns.length) return null
  const label = t('common.columnSettings')
  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={
        <LiquidButton type="button" variant="outline" size="icon-sm"
          className="column-picker" aria-label={label} title={label} />
      }>
        <Icon name="columns" size="sm" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" glass={false} aria-label={label}
        className="max-h-[min(70dvh,var(--available-height))] w-max min-w-44 max-w-[calc(100vw-2rem)] overflow-y-auto bg-card text-left">
        {columns.map(({ key, label }) => (
          <DropdownMenuCheckboxItem key={key} checked={isVisible(key)} closeOnClick={false}
            disabled={isFixed?.(key)} title={isFixed?.(key) ? t('common.fixedColumn') : undefined}
            onCheckedChange={() => onToggle(key)}>
            <span className="truncate">{label}</span>
          </DropdownMenuCheckboxItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  )
})
