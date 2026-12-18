import ExportProgressDialog from '@/components/common/ExportProgressDialog'

import * as ui from '@/ui/view'

export default ui.view(
  'UsageExportProgress',
  ['show', 'progress', 'current', 'total', 'estimatedTime'],
  ['onCancel'],
  ['show'],
  (ctx) => {
    ctx.inputs<{ show: boolean; progress: number; current: number; total: number; estimatedTime: string }>()
    ctx.emit

    return () => (
      <ExportProgressDialog
        {...ui.props({
          show: ctx.props.show,
          progress: ctx.props.progress,
          current: ctx.props.current,
          total: ctx.props.total,
          estimatedTime: ctx.props.estimatedTime,
          onCancel: () => {
            ctx.emit('cancel')
          },
        })}
      />
    )
  },
)
