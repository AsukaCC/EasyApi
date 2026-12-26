import type { ComponentProps, ReactNode } from 'react'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'
import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import Icon from '@/components/icons/Icon'

interface Props {
  icon: ComponentProps<typeof Icon>['name']
  label: string
  onClick?: () => void
  disabled?: boolean
  className?: string
  children?: ReactNode
}

export function RuntimeAction({ icon, label, onClick, disabled, className = '', children }: Props) {
  return (
    <Tooltip>
      <TooltipTrigger render={<LiquidButton type="button" variant="ghost" size="icon-sm"
        aria-label={label} disabled={disabled} onClick={onClick} className={'shrink-0 ' + className} />}>
        <Icon name={icon} size="sm" />
      </TooltipTrigger>
      <TooltipContent glass={false} className="max-w-64">{children ?? label}</TooltipContent>
    </Tooltip>
  )
}

export function RuntimeHint({ text }: { text: string }) {
  return <RuntimeAction label={text} icon="infoCircle" className="runtime-hint size-5 text-muted-foreground" />
}

export function TrendPlaceholder({ loading, text }: { loading: boolean, text: string }) {
  return (
    <div className="flex min-h-24 flex-1 flex-col items-center justify-center gap-2 rounded-lg bg-muted/35 px-3 py-4 text-center text-sm text-muted-foreground">
      {loading ? <LoadingState variant="section" /> : <><Icon name="chart" size="lg" />{text}</>}
    </div>
  )
}
