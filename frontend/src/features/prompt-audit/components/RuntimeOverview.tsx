import { LiquidButton } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { PromptAuditRuntime } from '../types'

import * as ui from '@/ui/view'

export default ui.view(
  'RuntimeOverview',
  ['runtime', 'loading', 'error'],
  ['onRefresh'],
  ['loading'],
  (ctx) => {
    const props = ctx.inputs<{ runtime: PromptAuditRuntime | null; loading: boolean; error: string }>()
    ctx.events<{ (event: 'refresh'): void }>()
    const { t, locale } = useI18n()

    const statusItems = computed(() => {
      const runtime = props.runtime
      if (!runtime) return []
      return [
        {
          label: t('admin.promptAudit.runtime.process'),
          value: t(`admin.promptAudit.status.${runtime.process_status}`),
          dot: statusDot(runtime.process_status),
        },
        {
          label: t('admin.promptAudit.runtime.mode'),
          value: t(`admin.promptAudit.mode.${runtime.effective_mode}`),
        },
        {
          label: t('admin.promptAudit.runtime.version'),
          value: `${runtime.active_config_version} / ${runtime.expected_config_version}`,
        },
        {
          label: t('admin.promptAudit.runtime.workers'),
          value: `${runtime.worker_active} / ${runtime.worker_total}`,
        },
        {
          label: t('admin.promptAudit.runtime.queue'),
          value: `${runtime.queue.active} / ${runtime.queue_capacity}`,
        },
        {
          label: t('admin.promptAudit.runtime.dependencies'),
          value: `DB ${runtime.database_status} · Redis ${runtime.redis_status}`,
        },
      ]
    })

    const guardMetricItems = computed(() => {
      const metrics = props.runtime?.guard_metrics
      if (!metrics) return []
      return [
        { label: t('admin.promptAudit.metrics.total'), value: metrics.total },
        { label: t('admin.promptAudit.metrics.allowed'), value: metrics.allowed },
        { label: t('admin.promptAudit.metrics.flagged'), value: metrics.flagged },
        { label: t('admin.promptAudit.metrics.blocked'), value: metrics.blocked },
        { label: t('admin.promptAudit.metrics.unavailable'), value: metrics.unavailable },
        { label: t('admin.promptAudit.metrics.timeouts'), value: metrics.timeouts },
        { label: t('admin.promptAudit.metrics.failovers'), value: metrics.failovers },
        { label: 'P95', value: metrics.latency_p95_ms != null ? `${metrics.latency_p95_ms} ms` : '—' },
      ]
    })

    function formatDate(value: string): string {
      return formatDateWithOptions(
        new Date(value),
        { dateStyle: 'medium', timeStyle: 'medium' },
        locale.value,
      )
    }

    function statusDot(status: string): string {
      if (status === 'running') return 'status-fill--success'
      if (status === 'disabled') return 'status-fill--neutral'
      if (status === 'degraded') return 'status-fill--warning'
      return 'status-fill--danger'
    }

    const $ = ui.bindings({ t, statusItems, guardMetricItems, formatDate })
    return () => (
      <section
        aria-labelledby="prompt-runtime-title"
        className="features-prompt-audit-components-runtime-overview__section"
      >
        {
          <div className="features-prompt-audit-components-runtime-overview__panel">
            {
              <div>
                {
                  <h2
                    id="prompt-runtime-title"
                    className="features-prompt-audit-components-runtime-overview__heading"
                  >
                    {ui.text($.t('admin.promptAudit.runtime.title'))}
                  </h2>
                }
                {
                  <p className="features-prompt-audit-components-runtime-overview__description">
                    {ui.text($.t('admin.promptAudit.runtime.description'))}
                  </p>
                }
              </div>
            }
            {
              <LiquidButton
                {...ui.props({
                  variant: 'outline',
                  size: 'sm',
                  type: 'button',
                  className: 'btn btn-secondary btn-sm',
                  disabled: ctx.props.loading,
                  onClick: () => {
                    ctx.emit('refresh')
                  },
                })}
              >
                {ui.text($.t('admin.promptAudit.actions.refresh'))}
              </LiquidButton>
            }
          </div>
        }
        {ctx.props.error ? (
          <div role="alert" className="features-prompt-audit-components-runtime-overview__panel-2">
            {ui.text(ctx.props.error)}
          </div>
        ) : ctx.props.loading && !ctx.props.runtime ? (
          <div className="features-prompt-audit-components-runtime-overview__panel-3" aria-busy="true">
            {ui.list(6, (index) => (
              <div key={index} className="features-prompt-audit-components-runtime-overview__panel-4" />
            ))}
          </div>
        ) : ctx.props.runtime ? (
          <>
            {
              <dl className="features-prompt-audit-components-runtime-overview__panel-3">
                {ui.list($.statusItems, (item) => (
                  <div
                    key={item.label}
                    className="features-prompt-audit-components-runtime-overview__panel-5"
                  >
                    {
                      <dt className="features-prompt-audit-components-runtime-overview__dt">
                        {ui.text(item.label)}
                      </dt>
                    }
                    {
                      <dd className="features-prompt-audit-components-runtime-overview__dd">
                        {item.dot ? (
                          <span
                            {...ui.dom({
                              className: [
                                'features-prompt-audit-components-runtime-overview__text',
                                item.dot,
                              ],
                            })}
                          />
                        ) : null}
                        {
                          <span className="features-prompt-audit-components-runtime-overview__text-2">
                            {ui.text(item.value)}
                          </span>
                        }
                      </dd>
                    }
                  </div>
                ))}
              </dl>
            }
            {
              <div className="features-prompt-audit-components-runtime-overview__panel-6">
                {
                  <div className="features-prompt-audit-components-runtime-overview__panel-7">
                    {
                      <h3 className="features-prompt-audit-components-runtime-overview__heading-2">
                        {ui.text($.t('admin.promptAudit.runtime.guardMetrics'))}
                      </h3>
                    }
                    {
                      <div className="features-prompt-audit-components-runtime-overview__panel-8">
                        {ui.list($.guardMetricItems, (metric) => (
                          <div
                            key={metric.label}
                            className="features-prompt-audit-components-runtime-overview__panel-9"
                          >
                            {
                              <p className="features-prompt-audit-components-runtime-overview__description-2">
                                {ui.text(metric.label)}
                              </p>
                            }
                            {
                              <p className="features-prompt-audit-components-runtime-overview__description-3">
                                {ui.text(metric.value)}
                              </p>
                            }
                          </div>
                        ))}
                      </div>
                    }
                    {
                      <p className="features-prompt-audit-components-runtime-overview__description-4">
                        {ui.text(
                          $.t('admin.promptAudit.runtime.queueBreakdown', {
                            queued: ctx.props.runtime.queue.queued,
                            processing: ctx.props.runtime.queue.processing,
                            retry: ctx.props.runtime.queue.retry,
                            done: ctx.props.runtime.queue.done,
                            failed: ctx.props.runtime.queue.failed,
                          }),
                        )}{' '}
                        {
                          <span className="features-prompt-audit-components-runtime-overview__text-3">
                            {'·'}
                          </span>
                        }{' '}
                        {ui.text(
                          $.t('admin.promptAudit.runtime.deliveryTotals', {
                            enqueued: ctx.props.runtime.enqueued_total,
                            dropped: ctx.props.runtime.dropped_total,
                            processed: ctx.props.runtime.processed_total,
                            failed: ctx.props.runtime.failed_total,
                          }),
                        )}
                      </p>
                    }
                  </div>
                }
                {
                  <div className="features-prompt-audit-components-runtime-overview__panel-7">
                    {
                      <h3 className="features-prompt-audit-components-runtime-overview__heading-2">
                        {ui.text($.t('admin.promptAudit.runtime.latest'))}
                      </h3>
                    }
                    {
                      <p className="features-prompt-audit-components-runtime-overview__description-5">
                        {ui.text(
                          ctx.props.runtime.last_processed_at
                            ? $.formatDate(ctx.props.runtime.last_processed_at)
                            : $.t('admin.promptAudit.common.never'),
                        )}
                      </p>
                    }
                    {ctx.props.runtime.last_error_code ? (
                      <p className="features-prompt-audit-components-runtime-overview__description-6">
                        {ui.text(ctx.props.runtime.last_error_code)}
                        {ctx.props.runtime.last_error_message ? (
                          <span>
                            {' · '}
                            {ui.text(ctx.props.runtime.last_error_message)}
                          </span>
                        ) : null}
                      </p>
                    ) : null}
                    {Object.keys(ctx.props.runtime.endpoints).length ? (
                      <div className="features-prompt-audit-components-runtime-overview__panel-10">
                        {ui.list(ctx.props.runtime.endpoints, (probe, id) => (
                          <span
                            key={id}
                            {...ui.dom({
                              className: [
                                'features-prompt-audit-components-runtime-overview__text-4',
                                probe.ok
                                  ? 'features-prompt-audit-components-runtime-overview__text-5'
                                  : 'features-prompt-audit-components-runtime-overview__text-6',
                              ],
                            })}
                          >
                            {ui.text(id)}
                            {' · '}
                            {ui.text(probe.status)}
                            {' · '}
                            {ui.text(probe.latency_ms)}
                            {' ms '}
                          </span>
                        ))}
                      </div>
                    ) : null}
                  </div>
                }
              </div>
            }
          </>
        ) : null}
      </section>
    )
  },
)
