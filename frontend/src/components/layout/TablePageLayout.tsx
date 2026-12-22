import { LiquidCard } from '@/components/liquid'
import './TablePageLayout.css'

import * as ui from '@/ui/view'

export default ui.view('TablePageLayout', [], [], [], (ctx) => {
  return () => (
    <div data-s-374752b29="" className="table-page-layout page-shell--wide">
      {ctx.slots.filters || ctx.slots.actions ? (
        <div className="table-toolbar">
          {ctx.slots.filters ? (
            <div className="table-toolbar__filters">
              {ctx.slot('filters', { 'data-s-374752b29': '' })}
            </div>
          ) : null}
          {ctx.slots.actions ? (
            <div className="table-toolbar__actions">
              {ctx.slot('actions', { 'data-s-374752b29': '' })}
            </div>
          ) : null}
        </div>
      ) : null}
      {
        <div data-s-374752b29="" className="layout-section-scrollable">
          {
            <LiquidCard {...ui.props({ 'data-s-374752b29': '', className: 'table-scroll-container' })}>
              {ctx.slot('table', { 'data-s-374752b29': '' })}
            </LiquidCard>
          }
        </div>
      }
      {ctx.slots.pagination ? (
        <div data-s-374752b29="" className="layout-section-fixed layout-section-pagination">
          {ctx.slot('pagination', { 'data-s-374752b29': '' })}
        </div>
      ) : null}
    </div>
  )
})
