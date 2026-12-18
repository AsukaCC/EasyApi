import { ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import type { PromptAuditEvent, PromptIssueSummary } from '../types'
import { SCANNER_CATALOG } from '../viewModel'

import * as ui from '@/ui/view'

export default ui.view(
  'EventDetailDialog',
  ['show', 'event', 'loading'],
  ['onClose'],
  ['show', 'loading'],
  (ctx) => {
    const props = ctx.inputs<{ show: boolean; event: PromptAuditEvent | null; loading: boolean }>()
    ctx.events<{ (event: 'close'): void }>()
    const { t } = useI18n()
    const tabs = ['summary', 'risks', 'technical'] as const
    const activeTab = ref<(typeof tabs)[number]>('summary')
    watch(
      () => props.event?.id,
      () => {
        activeTab.value = 'summary'
      },
    )

    const DECISIONS = new Set(['pass', 'flag', 'critical'])
    const ACTIONS = new Set(['Allow', 'Warn', 'Block'])
    const RISK_LEVELS = new Set(['low', 'medium', 'high', 'critical'])

    function displayPrompt(event: PromptAuditEvent): string {
      return event.snapshot.full_prompt || event.snapshot.redacted_preview || '—'
    }

    function formatDecisionAction(decision: string, action: string): string {
      const decisionLabel = DECISIONS.has(decision) ? t(`admin.promptAudit.decisions.${decision}`) : decision
      const actionLabel = ACTIONS.has(action) ? t(`admin.promptAudit.actions.${action}`) : action
      return `${decisionLabel} · ${actionLabel}`
    }
    function translateCategory(category: string): string {
      return SCANNER_CATALOG.some((scanner) => scanner.id === category)
        ? t(`admin.promptAudit.scanners.${category}`)
        : category
    }
    function formatCategories(categories: string[]): string {
      if (!categories.length) return '—'
      return categories.map(translateCategory).join(', ')
    }
    function translateEvidence(value: string): string {
      const byId = SCANNER_CATALOG.find((scanner) => scanner.id === value)
      if (byId) return t(`admin.promptAudit.scanners.${byId.id}`)
      const byLabel = SCANNER_CATALOG.find((scanner) => scanner.label === value)
      if (byLabel) return t(`admin.promptAudit.scanners.${byLabel.id}`)
      return value
    }
    function formatGuardReturn(event: PromptAuditEvent): string {
      const evidence: Record<string, string> = {}
      for (const [key, value] of Object.entries(event.scanner_evidence || {})) {
        evidence[key] = translateEvidence(value)
      }
      return JSON.stringify(
        {
          decision: DECISIONS.has(event.decision)
            ? t(`admin.promptAudit.decisions.${event.decision}`)
            : event.decision,
          risk_level: RISK_LEVELS.has(event.risk_level)
            ? t(`admin.promptAudit.riskLevels.${event.risk_level}`)
            : event.risk_level,
          action: ACTIONS.has(event.action) ? t(`admin.promptAudit.actions.${event.action}`) : event.action,
          categories: event.categories.map(translateCategory),
          matched_scanners: event.matched_scanners.map(translateCategory),
          scanner_scores: event.scanner_scores,
          scanner_evidence: evidence,
          scanner_backend: event.scanner_backend,
          scanner_version: event.scanner_version,
          guard_endpoint_id: event.guard_endpoint_id,
          chunk_total: event.chunk_total,
          latency_ms: event.latency_ms,
        },
        null,
        2,
      )
    }
    function issueTitle(issue: PromptIssueSummary): string {
      return translateCategory(issue.category || issue.scanner_id) || issue.title
    }
    function issueDescription(issue: PromptIssueSummary): string {
      const category = issue.category || issue.scanner_id
      const key = `admin.promptAudit.scannerDescriptions.${category}`
      const label = t(key)
      return label === key ? issue.description : label
    }
    function issueSeverity(issue: PromptIssueSummary): string {
      return RISK_LEVELS.has(issue.severity)
        ? t(`admin.promptAudit.riskLevels.${issue.severity}`)
        : issue.severity_label || issue.severity
    }
    function issueAction(issue: PromptIssueSummary): string {
      return ACTIONS.has(issue.action)
        ? t(`admin.promptAudit.actions.${issue.action}`)
        : issue.action_label || issue.action
    }

    const $ = ui.bindings({
      t,
      tabs,
      activeTab,
      displayPrompt,
      formatDecisionAction,
      formatCategories,
      formatGuardReturn,
      issueTitle,
      issueSeverity,
      issueAction,
      issueDescription,
      translateCategory,
      translateEvidence,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('admin.promptAudit.events.detailTitle'),
          width: 'extra-wide',
          onClose: () => {
            ctx.emit('close')
          },
        })}
      >
        {ctx.props.loading ? (
          <div className="features-prompt-audit-components-event-detail-dialog__panel" aria-busy="true">
            {ui.text($.t('common.loading'))}
          </div>
        ) : ctx.props.event ? (
          <div className="features-prompt-audit-components-event-detail-dialog__panel-2">
            {
              <div className="features-prompt-audit-components-event-detail-dialog__panel-3" role="tablist">
                {ui.list($.tabs, (tab) => (
                  <button
                    key={tab}
                    {...ui.dom({
                      type: 'button',
                      role: 'tab',
                      'aria-selected': $.activeTab === tab,
                      className: [
                        'features-prompt-audit-components-event-detail-dialog__action',
                        $.activeTab === tab
                          ? 'features-prompt-audit-components-event-detail-dialog__action-2'
                          : 'features-prompt-audit-components-event-detail-dialog__action-3',
                      ],
                      onClick: () => {
                        $.activeTab = tab
                      },
                    })}
                  >
                    {ui.text($.t(`admin.promptAudit.events.tabs.${tab}`))}
                  </button>
                ))}
              </div>
            }
            {
              <div
                className="features-prompt-audit-components-event-detail-dialog__panel-4"
                data-test="event-detail-tab-panel"
              >
                {
                  <div
                    {...ui.dom({
                      hidden: !($.activeTab === 'summary'),
                      className: 'features-prompt-audit-components-event-detail-dialog__panel-5',
                      role: 'tabpanel',
                    })}
                  >
                    {
                      <div>
                        {
                          <h4 className="features-prompt-audit-components-event-detail-dialog__heading">
                            {ui.text($.t('admin.promptAudit.events.promptFull'))}
                          </h4>
                        }
                        {
                          <pre
                            className="features-prompt-audit-components-event-detail-dialog__pre"
                            data-test="summary-prompt-full"
                          >
                            {ui.text($.displayPrompt(ctx.props.event))}
                          </pre>
                        }
                      </div>
                    }
                    {
                      <dl className="features-prompt-audit-components-event-detail-dialog__dl">
                        {
                          <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                            {ui.text($.t('admin.promptAudit.events.decision'))}
                          </dt>
                        }
                        {
                          <dd className="features-prompt-audit-components-event-detail-dialog__dd">
                            {ui.text(
                              $.formatDecisionAction(ctx.props.event.decision, ctx.props.event.action),
                            )}
                          </dd>
                        }
                        {
                          <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                            {ui.text($.t('admin.promptAudit.events.user'))}
                          </dt>
                        }
                        {<dd>{ui.text(ctx.props.event.snapshot.username || '—')}</dd>}
                        {
                          <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                            {ui.text($.t('admin.promptAudit.events.email'))}
                          </dt>
                        }
                        {<dd>{ui.text(ctx.props.event.snapshot.user_email || '—')}</dd>}
                        {
                          <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                            {ui.text($.t('admin.promptAudit.events.apiKey'))}
                          </dt>
                        }
                        {<dd>{ui.text(ctx.props.event.snapshot.api_key_name || '—')}</dd>}
                        {
                          <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                            {ui.text($.t('admin.promptAudit.events.group'))}
                          </dt>
                        }
                        {<dd>{ui.text(ctx.props.event.snapshot.group_name || '—')}</dd>}
                        {
                          <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                            {ui.text($.t('admin.promptAudit.events.model'))}
                          </dt>
                        }
                        {<dd>{ui.text(ctx.props.event.snapshot.model || '—')}</dd>}
                        {
                          <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                            {ui.text($.t('admin.promptAudit.events.categories'))}
                          </dt>
                        }
                        {<dd>{ui.text($.formatCategories(ctx.props.event.categories))}</dd>}
                      </dl>
                    }
                  </div>
                }
                {
                  <div
                    {...ui.dom({
                      hidden: !($.activeTab === 'risks'),
                      className: 'features-prompt-audit-components-event-detail-dialog__panel-6',
                      role: 'tabpanel',
                    })}
                  >
                    {
                      <div className="features-prompt-audit-components-event-detail-dialog__panel-7">
                        {
                          <section data-test="risk-prompt-preview">
                            {
                              <h4 className="features-prompt-audit-components-event-detail-dialog__heading">
                                {ui.text($.t('admin.promptAudit.events.promptFull'))}
                              </h4>
                            }
                            {
                              <p className="features-prompt-audit-components-event-detail-dialog__description">
                                {ui.text($.t('admin.promptAudit.events.promptFullHint'))}
                              </p>
                            }
                            {
                              <pre
                                className="features-prompt-audit-components-event-detail-dialog__pre-2"
                                data-test="risk-prompt-full"
                              >
                                {ui.text($.displayPrompt(ctx.props.event))}
                              </pre>
                            }
                          </section>
                        }
                        {
                          <section data-test="risk-guard-return">
                            {
                              <h4 className="features-prompt-audit-components-event-detail-dialog__heading">
                                {ui.text($.t('admin.promptAudit.events.guardReturn'))}
                              </h4>
                            }
                            {
                              <p className="features-prompt-audit-components-event-detail-dialog__description">
                                {ui.text($.t('admin.promptAudit.events.guardReturnHint'))}
                              </p>
                            }
                            {
                              <pre className="features-prompt-audit-components-event-detail-dialog__pre-3">
                                {ui.text($.formatGuardReturn(ctx.props.event))}
                              </pre>
                            }
                          </section>
                        }
                      </div>
                    }
                    {
                      <div className="features-prompt-audit-components-event-detail-dialog__panel-8">
                        {
                          <h4 className="features-prompt-audit-components-event-detail-dialog__heading">
                            {ui.text($.t('admin.promptAudit.events.riskSummaries'))}
                          </h4>
                        }
                        {ui.list(ctx.props.event.issue_summaries, (issue) => (
                          <article
                            key={`${issue.scanner_id}-${issue.code}`}
                            className="features-prompt-audit-components-event-detail-dialog__article"
                            data-test="risk-issue"
                          >
                            {
                              <div className="features-prompt-audit-components-event-detail-dialog__panel-9">
                                {
                                  <h5 className="features-prompt-audit-components-event-detail-dialog__dd">
                                    {ui.text($.issueTitle(issue))}
                                  </h5>
                                }
                                {
                                  <span className="features-prompt-audit-components-event-detail-dialog__text">
                                    {ui.text($.issueSeverity(issue))}
                                    {' · '}
                                    {ui.text($.issueAction(issue))}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <p className="features-prompt-audit-components-event-detail-dialog__description-2">
                                {ui.text($.issueDescription(issue))}
                              </p>
                            }
                            {
                              <dl className="features-prompt-audit-components-event-detail-dialog__dl-2">
                                {
                                  <div>
                                    {
                                      <dt className="features-prompt-audit-components-event-detail-dialog__dt-2">
                                        {ui.text($.t('admin.promptAudit.events.categories'))}
                                        {' · '}
                                      </dt>
                                    }
                                    {
                                      <dd className="features-prompt-audit-components-event-detail-dialog__dd-2">
                                        {ui.text($.translateCategory(issue.category || issue.scanner_id))}
                                      </dd>
                                    }
                                  </div>
                                }
                                {
                                  <div>
                                    {
                                      <dt className="features-prompt-audit-components-event-detail-dialog__dt-2">
                                        {ui.text($.t('admin.promptAudit.events.score'))}
                                        {' · '}
                                      </dt>
                                    }
                                    {
                                      <dd className="features-prompt-audit-components-event-detail-dialog__dd-2">
                                        {ui.text(issue.score)}
                                      </dd>
                                    }
                                  </div>
                                }
                                {
                                  <div className="features-prompt-audit-components-event-detail-dialog__panel-10">
                                    {
                                      <dt className="features-prompt-audit-components-event-detail-dialog__dt-2">
                                        {ui.text($.t('admin.promptAudit.events.evidence'))}
                                        {' · '}
                                      </dt>
                                    }
                                    {
                                      <dd className="features-prompt-audit-components-event-detail-dialog__dd-3">
                                        {ui.text(issue.evidence ? $.translateEvidence(issue.evidence) : '—')}
                                      </dd>
                                    }
                                  </div>
                                }
                              </dl>
                            }
                          </article>
                        ))}
                        {ctx.props.event.issue_summaries.length === 0 ? (
                          <p className="features-prompt-audit-components-event-detail-dialog__description-3">
                            {ui.text($.t('admin.promptAudit.events.noRisks'))}
                          </p>
                        ) : null}
                      </div>
                    }
                  </div>
                }
                {
                  <dl
                    {...ui.dom({
                      hidden: !($.activeTab === 'technical'),
                      className: 'features-prompt-audit-components-event-detail-dialog__dl-3',
                      role: 'tabpanel',
                    })}
                  >
                    {
                      <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                        {ui.text($.t('admin.promptAudit.events.requestId'))}
                      </dt>
                    }
                    {
                      <dd className="features-prompt-audit-components-event-detail-dialog__dd-4">
                        {ui.text(ctx.props.event.snapshot.request_id || '—')}
                      </dd>
                    }
                    {
                      <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                        {ui.text($.t('admin.promptAudit.events.promptHash'))}
                      </dt>
                    }
                    {
                      <dd className="features-prompt-audit-components-event-detail-dialog__dd-4">
                        {ui.text(ctx.props.event.snapshot.prompt_hash)}
                      </dd>
                    }
                    {
                      <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                        {ui.text($.t('admin.promptAudit.events.technical.scanner'))}
                      </dt>
                    }
                    {
                      <dd>
                        {ui.text(ctx.props.event.scanner_backend)}
                        {' · '}
                        {ui.text(ctx.props.event.scanner_version)}
                      </dd>
                    }
                    {
                      <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                        {ui.text($.t('admin.promptAudit.events.technical.policy'))}
                      </dt>
                    }
                    {
                      <dd>
                        {ui.text(ctx.props.event.policy_id)}
                        {' · v'}
                        {ui.text(ctx.props.event.policy_version)}
                      </dd>
                    }
                    {
                      <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                        {ui.text($.t('admin.promptAudit.events.technical.guardEndpoint'))}
                      </dt>
                    }
                    {<dd>{ui.text(ctx.props.event.guard_endpoint_id)}</dd>}
                    {
                      <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                        {ui.text($.t('admin.promptAudit.events.technical.config'))}
                      </dt>
                    }
                    {
                      <dd>
                        {'v'}
                        {ui.text(ctx.props.event.config_version)}
                      </dd>
                    }
                    {
                      <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                        {ui.text($.t('admin.promptAudit.events.technical.chunks'))}
                      </dt>
                    }
                    {<dd>{ui.text(ctx.props.event.chunk_total)}</dd>}
                    {
                      <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                        {ui.text($.t('admin.promptAudit.events.technical.latency'))}
                      </dt>
                    }
                    {
                      <dd>
                        {ui.text(ctx.props.event.latency_ms)}
                        {' ms'}
                      </dd>
                    }
                    {
                      <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                        {ui.text($.t('admin.promptAudit.events.stage'))}
                      </dt>
                    }
                    {<dd>{ui.text(ctx.props.event.snapshot.stage || 'http')}</dd>}
                    {
                      <dt className="features-prompt-audit-components-event-detail-dialog__dt">
                        {ui.text($.t('admin.promptAudit.events.technical.protocol'))}
                      </dt>
                    }
                    {
                      <dd>
                        {ui.text(ctx.props.event.snapshot.protocol)}
                        {' · '}
                        {ui.text(ctx.props.event.snapshot.endpoint)}
                      </dd>
                    }
                  </dl>
                }
              </div>
            }
          </div>
        ) : null}
      </BaseDialog>
    )
  },
)
