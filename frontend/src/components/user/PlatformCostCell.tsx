import { useI18n } from '@/i18n'
import type { PlatformUsage } from '@/api/admin/dashboard'
import { formatPoints } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view('PlatformCostCell', ['usage'], [], [], (ctx) => {
  ctx.inputs<{
    usage?: PlatformUsage
  }>()

  const { t } = useI18n()

  const $ = ui.bindings({ t, formatPoints })
  return () =>
    ctx.props.usage ? (
      <div className="components-user-platform-cost-cell__panel">
        {
          <div className="components-user-platform-cost-cell__panel-2">
            {
              <span className="components-user-platform-cost-cell__text">
                {ui.text($.t('admin.users.today'))}
                {':'}
              </span>
            }
            {
              <span className="components-user-platform-cost-cell__text-2">
                {ui.text($.formatPoints(ctx.props.usage.today_actual_cost))}
              </span>
            }
          </div>
        }
        {
          <div className="components-user-platform-cost-cell__panel-3">
            {
              <span className="components-user-platform-cost-cell__text">
                {ui.text($.t('admin.users.total'))}
                {':'}
              </span>
            }
            {
              <span className="components-user-platform-cost-cell__text-2">
                {ui.text($.formatPoints(ctx.props.usage.total_actual_cost))}
              </span>
            }
          </div>
        }
      </div>
    ) : (
      <span className="components-user-platform-cost-cell__text-3">{'—'}</span>
    )
})
