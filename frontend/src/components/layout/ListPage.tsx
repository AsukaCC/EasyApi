import type { ComponentProps, ReactNode } from 'react'
import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { LiquidButton, LiquidCard } from '@/components/liquid'
import './TablePageLayout.css'

export const ListFilterButton = observer(function ListFilterButton({ expanded, count, onClick }: {
  expanded: boolean
  count: number
  onClick: () => void
}) {
  const { t } = useI18n()
  const label = t('common.filterConditions')
  return (
    <LiquidButton type="button" size="sm" className="list-filter-trigger" variant={expanded || count > 0 ? 'secondary' : 'outline'}
      aria-label={label} aria-expanded={expanded} title={label} onClick={onClick}>
      <Icon name="filter" size="sm" />
      {count > 0 && <span className="tabular-nums">{count}</span>}
    </LiquidButton>
  )
})

type Controls = {
  filters?: ReactNode
  actions?: ReactNode
  expanded?: ReactNode
}

export function ListToolbar({ filters, actions, expanded }: Controls) {
  if (!filters && !actions && !expanded) return null
  return (
    <div className="list-toolbar">
      {filters && <div className="list-toolbar__filters">{filters}</div>}
      {actions && <div className="list-toolbar__actions">{actions}</div>}
      {expanded && <div className="list-toolbar__more">{expanded}</div>}
    </div>
  )
}

type ListProps = Controls & Omit<ComponentProps<typeof LiquidCard>, 'actions' | 'glass'> & {
  toolbar?: ReactNode
  summary?: ReactNode
  pagination?: ReactNode
}

export default function ListPage({
  filters, actions, expanded, toolbar, summary, pagination, children, className = '', ...attrs
}: ListProps) {
  return (
    <LiquidCard {...attrs} glass={false} className={`list-page min-w-0 gap-0 p-0 ${className}`}>
      {toolbar ?? <ListToolbar filters={filters} actions={actions} expanded={expanded} />}
      {summary}
      <div className="list-page__body table-scroll-container">{children}</div>
      {pagination && <div className="list-page__footer">{pagination}</div>}
    </LiquidCard>
  )
}
