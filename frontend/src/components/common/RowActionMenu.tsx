import type { ReactNode } from 'react'
import { DropdownMenu, DropdownMenuContent, DropdownMenuTrigger } from '@asukacc/liquid-sc/dropdown-menu'
import Icon from '@/components/icons/Icon'
import { LiquidButton } from '@/components/liquid'
import { useI18n } from '@/i18n'

interface RowActionMenuProps {
  children: ReactNode
  label?: string
  disabled?: boolean
}

export default function RowActionMenu({ children, label, disabled }: RowActionMenuProps) {
  const { t } = useI18n()
  const more = t('common.more')
  return (
    <DropdownMenu>
      <DropdownMenuTrigger disabled={disabled} render={
        <LiquidButton type="button" variant="ghost" size="icon-sm" className="shrink-0"
          title={more} aria-label={label ?? more} />
      }>
        <Icon name="more" size="sm" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" glass={false} className="w-max min-w-36 bg-card text-left">
        {children}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
