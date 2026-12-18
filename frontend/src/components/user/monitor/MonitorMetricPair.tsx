import Icon from '@/components/icons/Icon'

import * as ui from '@/ui/view'

export default ui.view(
  'MonitorMetricPair',
  [
    'primaryLabel',
    'primaryValue',
    'primaryUnit',
    'primaryIcon',
    'secondaryLabel',
    'secondaryValue',
    'secondaryUnit',
    'secondaryIcon',
  ],
  [],
  [],
  (ctx) => {
    ctx.inputs<{
      primaryLabel: string
      primaryValue: string
      primaryUnit: string
      primaryIcon: 'bolt' | 'globe' | 'clock' | 'link'
      secondaryLabel: string
      secondaryValue: string
      secondaryUnit: string
      secondaryIcon: 'bolt' | 'globe' | 'clock' | 'link'
    }>()

    return () => (
      <div className="components-user-monitor-monitor-metric-pair__panel">
        {
          <div className="components-user-monitor-monitor-metric-pair__panel-2">
            {
              <div className="components-user-monitor-monitor-metric-pair__panel-3">
                {<Icon {...ui.props({ name: ctx.props.primaryIcon, size: 'xs' })} />}
                {<span>{ui.text(ctx.props.primaryLabel)}</span>}
              </div>
            }
            {
              <div className="components-user-monitor-monitor-metric-pair__panel-4">
                {ui.text(ctx.props.primaryValue)}
                {
                  <span className="components-user-monitor-monitor-metric-pair__text">
                    {ui.text(ctx.props.primaryUnit)}
                  </span>
                }
              </div>
            }
          </div>
        }
        {
          <div className="components-user-monitor-monitor-metric-pair__panel-2">
            {
              <div className="components-user-monitor-monitor-metric-pair__panel-3">
                {<Icon {...ui.props({ name: ctx.props.secondaryIcon, size: 'xs' })} />}
                {<span>{ui.text(ctx.props.secondaryLabel)}</span>}
              </div>
            }
            {
              <div className="components-user-monitor-monitor-metric-pair__panel-4">
                {ui.text(ctx.props.secondaryValue)}
                {
                  <span className="components-user-monitor-monitor-metric-pair__text">
                    {ui.text(ctx.props.secondaryUnit)}
                  </span>
                }
              </div>
            }
          </div>
        }
      </div>
    )
  },
)
