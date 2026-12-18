import { usePageLoading } from '@/composables/usePageLoading'

import * as ui from '@/ui/view'

export default ui.view('OpsDashboardSkeleton', ['fullscreen'], [], [], (ctx) => {
  usePageLoading(() => true)
  interface Props {
    fullscreen?: boolean
  }

  const props = ctx.defaults<Props>({
    fullscreen: false,
  })

  const $ = ui.bindings({ props })
  return () => (
    <div className="views-admin-ops-components-ops-dashboard-skeleton__panel">
      {
        <div
          {...ui.dom({
            className: [
              'views-admin-ops-components-ops-dashboard-skeleton__panel-29',
              $.props.fullscreen
                ? 'views-admin-ops-components-ops-dashboard-skeleton__panel-30'
                : 'views-admin-ops-components-ops-dashboard-skeleton__panel-31 card-body',
            ],
          })}
        >
          {
            <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-2">
              {
                <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-3">
                  {
                    <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-4 loading-shimmer" />
                  }
                  {
                    <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-5 loading-shimmer" />
                  }
                </div>
              }
              {!$.props.fullscreen ? (
                <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-6">
                  {
                    <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-7 loading-shimmer" />
                  }
                  {
                    <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-8 loading-shimmer" />
                  }
                  {
                    <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-9 loading-shimmer" />
                  }
                  {
                    <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-10 loading-shimmer" />
                  }
                  {
                    <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-11 loading-shimmer" />
                  }
                  {
                    <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-11 loading-shimmer" />
                  }
                  {
                    <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-10 loading-shimmer" />
                  }
                </div>
              ) : null}
            </div>
          }
          {
            <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-12">
              {
                <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-13">
                  {
                    <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-14">
                      {
                        <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-15 loading-shimmer" />
                      }
                      {
                        <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-16">
                          {
                            <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-17 loading-shimmer" />
                          }
                          {
                            <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-18">
                              {ui.list(4, (i) => (
                                <div
                                  key={i}
                                  className="views-admin-ops-components-ops-dashboard-skeleton__panel-19 loading-shimmer"
                                />
                              ))}
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-20">
                  {
                    <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-21">
                      {ui.list(6, (i) => (
                        <div
                          key={i}
                          className="views-admin-ops-components-ops-dashboard-skeleton__panel-22 loading-shimmer"
                        />
                      ))}
                    </div>
                  }
                </div>
              }
            </div>
          }
        </div>
      }
      {
        <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-23">
          {
            <div
              {...ui.dom({
                className: [
                  'views-admin-ops-components-ops-dashboard-skeleton__panel-32',
                  $.props.fullscreen
                    ? 'views-admin-ops-components-ops-dashboard-skeleton__panel-30'
                    : 'views-admin-ops-components-ops-dashboard-skeleton__panel-31 card-body',
                ],
              })}
            >
              {
                <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-24 loading-shimmer" />
              }
              {
                <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-25 loading-shimmer" />
              }
            </div>
          }
          {
            <div
              {...ui.dom({
                className: [
                  'views-admin-ops-components-ops-dashboard-skeleton__panel-32',
                  $.props.fullscreen
                    ? 'views-admin-ops-components-ops-dashboard-skeleton__panel-30'
                    : 'views-admin-ops-components-ops-dashboard-skeleton__panel-31 card-body',
                ],
              })}
            >
              {
                <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-24 loading-shimmer" />
              }
              {
                <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-25 loading-shimmer" />
              }
            </div>
          }
          {
            <div
              {...ui.dom({
                className: [
                  'views-admin-ops-components-ops-dashboard-skeleton__panel-33',
                  $.props.fullscreen
                    ? 'views-admin-ops-components-ops-dashboard-skeleton__panel-30'
                    : 'views-admin-ops-components-ops-dashboard-skeleton__panel-31 card-body',
                ],
              })}
            >
              {
                <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-26 loading-shimmer" />
              }
              {
                <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-25 loading-shimmer" />
              }
            </div>
          }
        </div>
      }
      {
        <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-27">
          {ui.list(3, (i) => (
            <div
              key={i}
              {...ui.dom({
                className: [
                  'views-admin-ops-components-ops-dashboard-skeleton__panel-29',
                  $.props.fullscreen
                    ? 'views-admin-ops-components-ops-dashboard-skeleton__panel-30'
                    : 'views-admin-ops-components-ops-dashboard-skeleton__panel-31 card-body',
                ],
              })}
            >
              {
                <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-24 loading-shimmer" />
              }
              {
                <div className="views-admin-ops-components-ops-dashboard-skeleton__panel-28 loading-shimmer" />
              }
            </div>
          ))}
        </div>
      }
    </div>
  )
})
