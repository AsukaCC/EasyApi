import type { ReactNode } from 'react'
import Icon from '@/components/icons/Icon'

interface Props {
  title: string
  children: ReactNode
  initiallyOpen?: boolean
}

// Let the browser reveal invalid fields. Collapsing an option must keep its draft intact.
export default function DialogSection({ title, children, initiallyOpen }: Props) {
  return (
    <details className="group/section min-w-0 rounded-xl border border-border bg-muted/20" open={initiallyOpen}>
      <summary className="flex min-h-10 cursor-pointer list-none items-center justify-between gap-3 rounded-xl px-3 py-2 text-sm font-medium hover:bg-muted focus-visible:outline-2 focus-visible:outline-ring [&::-webkit-details-marker]:hidden">
        {title}
        <Icon name="chevronDown" size="sm" className="shrink-0 text-muted-foreground group-open/section:rotate-180" />
      </summary>
      <div className="grid min-w-0 grid-cols-1 gap-4 px-3 pb-3 pt-1">{children}</div>
    </details>
  )
}
