import type { ComponentProps, ReactNode } from 'react'
import { LiquidButton, LiquidInput, LiquidLabel } from '@/components/liquid'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import Icon from '@/components/icons/Icon'

type FieldProps = ComponentProps<typeof LiquidInput> & {
  id: string
  label: ReactNode
  icon: ComponentProps<typeof Icon>['name']
  action?: ReactNode
}

export function AuthField({ id, label, icon, action, ...input }: FieldProps) {
  return (
    <div className="grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-center gap-y-2">
      <LiquidLabel htmlFor={id} className="text-sm font-medium text-foreground">
        {label}
      </LiquidLabel>
      <LiquidInput
        {...input}
        id={id}
        name={id}
        glass={false}
        className="col-span-2 h-11 gap-2.5 rounded-lg bg-background/50 ps-3 [&_[data-slot=input-password-toggle]]:size-8 [&_[data-slot=input-password-toggle]_svg]:size-4 pointer-coarse:h-11"
        startAddon={<Icon name={icon} size="sm" />}
      />
      {action && <div className="col-start-2 row-start-1 text-sm">{action}</div>}
    </div>
  )
}

interface SubmitProps {
  icon: ComponentProps<typeof Icon>['name']
  iconPosition?: 'start' | 'end'
  loading: boolean
  loadingText: string
  disabled: boolean
  children: ReactNode
}

export function AuthSubmit({ icon, iconPosition = 'start', loading, loadingText, disabled, children }: SubmitProps) {
  return (
    <LiquidButton
      type="submit"
      disabled={disabled}
      aria-busy={loading}
      className="mt-1 h-11 w-full rounded-lg text-sm font-semibold pointer-coarse:h-11"
    >
      <LoadingButtonContent loading={loading} loadingText={loadingText}>
        {iconPosition === 'start' && <Icon name={icon} size="sm" />}
        {children}
        {iconPosition === 'end' && <Icon name={icon} size="sm" />}
      </LoadingButtonContent>
    </LiquidButton>
  )
}

interface MethodProps {
  label: string
  children: ReactNode
  disabled?: boolean
  onClick: () => void
}

export function AuthMethodButton({ label, children, ...props }: MethodProps) {
  return (
    <LiquidButton
      type="button"
      variant="outline"
      className="h-11 w-full min-w-0 gap-2 rounded-lg px-3 pointer-coarse:h-11"
      title={label}
      {...props}
    >
      <span className="flex size-4 shrink-0 items-center justify-center" aria-hidden="true">{children}</span>
      <span className="truncate">{label}</span>
    </LiquidButton>
  )
}

export function AuthDivider({ children }: { children: ReactNode }) {
  return (
    <div className="flex items-center gap-3 text-xs text-muted-foreground">
      <span className="h-px flex-1 bg-border" />
      {children}
      <span className="h-px flex-1 bg-border" />
    </div>
  )
}
