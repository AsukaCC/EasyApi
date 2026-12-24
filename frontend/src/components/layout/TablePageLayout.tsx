import * as ui from '@/ui/view'
import ListPage from './ListPage'

export default ui.view('TablePageLayout', [], [], [], (ctx) => {
  return () => (
    <ListPage className="table-page-layout page-shell--wide"
      filters={ctx.slot('filters', {})} actions={ctx.slot('actions', {})}
      expanded={ctx.slot('expanded', {})} summary={ctx.slot('summary', {})}
      pagination={ctx.slot('pagination', {})}>
      {ctx.slot('table', {})}
    </ListPage>
  )
})
