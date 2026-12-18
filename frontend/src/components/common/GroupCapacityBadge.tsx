import * as ui from '@/ui/view'

export default ui.view(
  'GroupCapacityBadge',
  ['concurrencyUsed', 'concurrencyMax', 'sessionsUsed', 'sessionsMax', 'rpmUsed', 'rpmMax'],
  [],
  [],
  (ctx) => {
    interface Props {
      concurrencyUsed: number
      concurrencyMax: number
      sessionsUsed: number
      sessionsMax: number
      rpmUsed: number
      rpmMax: number
    }

    ctx.defaults<Props>({
      concurrencyUsed: 0,
      concurrencyMax: 0,
      sessionsUsed: 0,
      sessionsMax: 0,
      rpmUsed: 0,
      rpmMax: 0,
    })

    function capacityClass(used: number, max: number): string {
      if (max > 0 && used >= max) {
        return 'components-common-group-capacity-badge__state'
      }
      if (used > 0) {
        return 'components-common-group-capacity-badge__state-2'
      }
      return 'components-common-group-capacity-badge__state-3'
    }

    const $ = ui.bindings({ capacityClass })
    return () => (
      <div className="components-common-group-capacity-badge__panel">
        {
          <div className="components-common-group-capacity-badge__panel-2">
            {
              <span
                {...ui.dom({
                  className: [
                    'components-common-group-capacity-badge__text-3',
                    $.capacityClass(ctx.props.concurrencyUsed, ctx.props.concurrencyMax),
                  ],
                })}
              >
                {
                  <svg
                    {...ui.dom({
                      className: 'components-common-group-capacity-badge__icon',
                      fill: 'none',
                      viewBox: '0 0 24 24',
                      stroke: 'currentColor',
                      strokeWidth: '2',
                    })}
                  >
                    {
                      <path
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        d="M3.75 6A2.25 2.25 0 016 3.75h2.25A2.25 2.25 0 0110.5 6v2.25a2.25 2.25 0 01-2.25 2.25H6a2.25 2.25 0 01-2.25-2.25V6zM3.75 15.75A2.25 2.25 0 016 13.5h2.25a2.25 2.25 0 012.25 2.25V18a2.25 2.25 0 01-2.25 2.25H6A2.25 2.25 0 013.75 18v-2.25zM13.5 6a2.25 2.25 0 012.25-2.25H18A2.25 2.25 0 0120.25 6v2.25A2.25 2.25 0 0118 10.5h-2.25a2.25 2.25 0 01-2.25-2.25V6zM13.5 15.75a2.25 2.25 0 012.25-2.25H18a2.25 2.25 0 012.25 2.25V18A2.25 2.25 0 0118 20.25h-2.25A2.25 2.25 0 0113.5 18v-2.25z"
                      />
                    }
                  </svg>
                }
                {
                  <span className="components-common-group-capacity-badge__text">
                    {ui.text(ctx.props.concurrencyUsed)}
                  </span>
                }
                {<span className="components-common-group-capacity-badge__text-2">{'/'}</span>}
                {
                  <span className="components-common-group-capacity-badge__text">
                    {ui.text(ctx.props.concurrencyMax)}
                  </span>
                }
              </span>
            }
          </div>
        }
        {ctx.props.sessionsMax > 0 ? (
          <div className="components-common-group-capacity-badge__panel-2">
            {
              <span
                {...ui.dom({
                  className: [
                    'components-common-group-capacity-badge__text-3',
                    $.capacityClass(ctx.props.sessionsUsed, ctx.props.sessionsMax),
                  ],
                })}
              >
                {
                  <svg
                    {...ui.dom({
                      className: 'components-common-group-capacity-badge__icon',
                      fill: 'none',
                      viewBox: '0 0 24 24',
                      stroke: 'currentColor',
                      strokeWidth: '2',
                    })}
                  >
                    {
                      <path
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        d="M15 19.128a9.38 9.38 0 002.625.372 9.337 9.337 0 004.121-.952 4.125 4.125 0 00-7.533-2.493M15 19.128v-.003c0-1.113-.285-2.16-.786-3.07M15 19.128v.106A12.318 12.318 0 018.624 21c-2.331 0-4.512-.645-6.374-1.766l-.001-.109a6.375 6.375 0 0111.964-3.07M12 6.375a3.375 3.375 0 11-6.75 0 3.375 3.375 0 016.75 0zm8.25 2.25a2.625 2.625 0 11-5.25 0 2.625 2.625 0 015.25 0z"
                      />
                    }
                  </svg>
                }
                {
                  <span className="components-common-group-capacity-badge__text">
                    {ui.text(ctx.props.sessionsUsed)}
                  </span>
                }
                {<span className="components-common-group-capacity-badge__text-2">{'/'}</span>}
                {
                  <span className="components-common-group-capacity-badge__text">
                    {ui.text(ctx.props.sessionsMax)}
                  </span>
                }
              </span>
            }
          </div>
        ) : null}
        {ctx.props.rpmMax > 0 ? (
          <div className="components-common-group-capacity-badge__panel-2">
            {
              <span
                {...ui.dom({
                  className: [
                    'components-common-group-capacity-badge__text-3',
                    $.capacityClass(ctx.props.rpmUsed, ctx.props.rpmMax),
                  ],
                })}
              >
                {
                  <svg
                    {...ui.dom({
                      className: 'components-common-group-capacity-badge__icon',
                      fill: 'none',
                      viewBox: '0 0 24 24',
                      strokeWidth: '1.5',
                      stroke: 'currentColor',
                    })}
                  >
                    {
                      <path
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        d="M12 6v6h4.5m4.5 0a9 9 0 1 1-18 0 9 9 0 0 1 18 0Z"
                      />
                    }
                  </svg>
                }
                {
                  <span className="components-common-group-capacity-badge__text">
                    {ui.text(ctx.props.rpmUsed)}
                  </span>
                }
                {<span className="components-common-group-capacity-badge__text-2">{'/'}</span>}
                {
                  <span className="components-common-group-capacity-badge__text">
                    {ui.text(ctx.props.rpmMax)}
                  </span>
                }
              </span>
            }
          </div>
        ) : null}
      </div>
    )
  },
)
