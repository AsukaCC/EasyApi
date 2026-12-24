import * as ui from '@/ui/view'
import ListPage, { ListToolbar } from './ListPage'
import './AdminPageLayout.css'

export { ListToolbar as AdminToolbar }

export default ui.view('AdminPageLayout', ['table'], [], [], (ctx) => {
  const props = ctx.inputs<{ table?: boolean }>()
  return () => {
    const filters = ctx.slot('filters', {})
    const actions = ctx.slot('actions', {})
    const expanded = ctx.slot('expanded', {})
    const summary = ctx.slot('summary', {})
    const content = ctx.slot('default', {})
    const pagination = ctx.slot('pagination', {})
    if (props.table === false) {
      return (
        <div className="admin-page-layout">
          <ListToolbar filters={filters} actions={actions} expanded={expanded} />
          {summary}
          {content}
          {pagination}
        </div>
      )
    }
    return (
      <ListPage className="admin-page-layout admin-page-layout--table" filters={filters}
        actions={actions} expanded={expanded} summary={summary} pagination={pagination}>
        {content}
      </ListPage>
    )
  }
})
