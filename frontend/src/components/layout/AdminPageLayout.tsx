import type { ReactNode } from 'react'
import { LiquidCard } from '@/components/liquid'
import * as ui from '@/ui/view'
import './AdminPageLayout.css'

// Stateful filter panels can supply the same rows without lifting their controller.
export function AdminToolbar({ filters, actions, actionsClassName = 'admin-actions' }: {
  filters?: ReactNode
  actions?: ReactNode
  actionsClassName?: string
}) {
  return (
    <>
      {filters && <div className="admin-filters">{filters}</div>}
      {actions && <div className={actionsClassName}>{actions}</div>}
    </>
  )
}

export default ui.view('AdminPageLayout', ['table'], [], [], (ctx) => {
  const props = ctx.inputs<{ table?: boolean }>()
  return () => {
    const table = props.table !== false
    const filters = ctx.slot('filters', {})
    const actions = ctx.slot('actions', {})
    const content = ctx.slot('default', {})
    const pagination = ctx.slot('pagination', {})
    return (
      <div className={table ? 'admin-page-layout admin-page-layout--table' : 'admin-page-layout'}>
        <AdminToolbar filters={filters} actions={actions} />
        {ctx.slot('summary', {})}
        {table ? (
          <LiquidCard glass={false} className="table-scroll-container admin-page-layout__table">
            {content}
          </LiquidCard>
        ) : content}
        {pagination && <div className="admin-page-layout__pagination">{pagination}</div>}
      </div>
    )
  }
})
