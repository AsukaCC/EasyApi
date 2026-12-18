import { LiquidButton } from '@/components/liquid'
import { ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import type { PromptAuditEndpointDraft, PromptProbeResult } from '../types'
import { cloneData, createDefaultEndpoint } from '../viewModel'

import * as ui from '@/ui/view'

export default ui.view(
  'EndpointPool',
  ['endpoints', 'probeResults', 'probingIds'],
  ['onUpdateEndpoints', 'onProbe'],
  [],
  (ctx) => {
    const props = ctx.inputs<{
      endpoints: PromptAuditEndpointDraft[]
      probeResults: Record<string, PromptProbeResult>
      probingIds: string[]
    }>()
    const emit = ctx.events<{
      (event: 'update:endpoints', value: PromptAuditEndpointDraft[]): void
      (event: 'probe', endpoint: PromptAuditEndpointDraft): void
    }>()
    const { t } = useI18n()
    const editing = ref<PromptAuditEndpointDraft | null>(null)
    const editingIndex = ref(-1)

    function openCreate() {
      editingIndex.value = -1
      editing.value = createDefaultEndpoint(props.endpoints.length + 1)
    }
    function openEdit(endpoint: PromptAuditEndpointDraft) {
      editingIndex.value = props.endpoints.findIndex((item) => item.id === endpoint.id)
      editing.value = cloneData(endpoint)
    }
    function closeEditor() {
      editing.value = null
      editingIndex.value = -1
    }
    function saveEditor() {
      if (!editing.value?.id.trim() || !editing.value.name.trim() || !editing.value.base_url.trim()) return
      const next = props.endpoints.map((item) => cloneData(item))
      const value = cloneData(editing.value)
      if (value.token.trim()) value.clear_token = false
      if (editingIndex.value < 0) next.push(value)
      else next.splice(editingIndex.value, 1, value)
      emit('update:endpoints', next)
      closeEditor()
    }
    function toggleEndpoint(id: string) {
      emit(
        'update:endpoints',
        props.endpoints.map((item) =>
          item.id === id ? { ...item, enabled: !item.enabled } : cloneData(item),
        ),
      )
    }
    function removeEndpoint(endpoint: PromptAuditEndpointDraft) {
      if (!window.confirm(t('admin.promptAudit.pool.deleteConfirm', { name: endpoint.name }))) return
      emit(
        'update:endpoints',
        props.endpoints.filter((item) => item.id !== endpoint.id).map((item) => cloneData(item)),
      )
    }
    function hasCredential(endpoint: PromptAuditEndpointDraft): boolean {
      return Boolean(endpoint.token.trim() || (endpoint.has_token && !endpoint.clear_token))
    }
    function credentialInvalid(endpoint: PromptAuditEndpointDraft): boolean {
      return endpoint.token_status === 'invalid' && !endpoint.token.trim() && !endpoint.clear_token
    }

    const $ = ui.bindings({
      t,
      openCreate,
      toggleEndpoint,
      credentialInvalid,
      hasCredential,
      openEdit,
      removeEndpoint,
      editing,
      editingIndex,
      closeEditor,
      saveEditor,
    })
    return () => (
      <section
        aria-labelledby="prompt-pool-title"
        className="features-prompt-audit-components-endpoint-pool__section"
      >
        {
          <div className="features-prompt-audit-components-endpoint-pool__panel">
            {
              <div>
                {
                  <h2
                    id="prompt-pool-title"
                    className="features-prompt-audit-components-endpoint-pool__heading"
                  >
                    {ui.text($.t('admin.promptAudit.pool.title'))}
                  </h2>
                }
                {
                  <p className="features-prompt-audit-components-endpoint-pool__description">
                    {ui.text($.t('admin.promptAudit.pool.description'))}
                  </p>
                }
              </div>
            }
            {
              <LiquidButton
                {...ui.props({
                  size: 'sm',
                  type: 'button',
                  className: 'btn btn-primary btn-sm',
                  'data-test': 'add-endpoint',
                  onClick: $.openCreate,
                })}
              >
                {ui.text($.t('admin.promptAudit.pool.add'))}
              </LiquidButton>
            }
          </div>
        }
        {ctx.props.endpoints.length === 0 ? (
          <div className="features-prompt-audit-components-endpoint-pool__panel-2">
            {ui.text($.t('admin.promptAudit.pool.empty'))}
          </div>
        ) : (
          <div className="features-prompt-audit-components-endpoint-pool__panel-3">
            {
              <div className="features-prompt-audit-components-endpoint-pool__panel-4">
                {<span>{ui.text($.t('admin.promptAudit.pool.node'))}</span>}
                {<span>{ui.text($.t('admin.promptAudit.pool.model'))}</span>}
                {<span>{ui.text($.t('admin.promptAudit.pool.limits'))}</span>}
                {<span>{ui.text($.t('admin.promptAudit.pool.credential'))}</span>}
                {
                  <span className="features-prompt-audit-components-endpoint-pool__text">
                    {ui.text($.t('admin.promptAudit.common.actions'))}
                  </span>
                }
              </div>
            }
            {
              <div className="features-prompt-audit-components-endpoint-pool__panel-5">
                {ui.list(ctx.props.endpoints, (endpoint) => (
                  <article
                    key={endpoint.id}
                    {...ui.dom({
                      'data-test': `endpoint-${endpoint.id}`,
                      className: 'features-prompt-audit-components-endpoint-pool__article',
                    })}
                  >
                    {
                      <div className="features-prompt-audit-components-endpoint-pool__panel-6">
                        {
                          <button
                            {...ui.dom({
                              type: 'button',
                              role: 'switch',
                              'aria-checked': endpoint.enabled,
                              'aria-label': $.t('admin.promptAudit.pool.toggleNode', {
                                name: endpoint.name,
                              }),
                              className: [
                                'features-prompt-audit-components-endpoint-pool__action',
                                endpoint.enabled
                                  ? 'features-prompt-audit-components-endpoint-pool__action-3'
                                  : 'features-prompt-audit-components-endpoint-pool__action-4',
                              ],
                              onClick: () => {
                                $.toggleEndpoint(endpoint.id)
                              },
                            })}
                          >
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'features-prompt-audit-components-endpoint-pool__text-2',
                                    endpoint.enabled
                                      ? 'toggle-thumb--on'
                                      : 'features-prompt-audit-components-endpoint-pool__text-7',
                                  ],
                                })}
                              />
                            }
                          </button>
                        }
                        {
                          <div className="features-prompt-audit-components-endpoint-pool__panel-7">
                            {
                              <div className="features-prompt-audit-components-endpoint-pool__panel-8">
                                {
                                  <p className="features-prompt-audit-components-endpoint-pool__description-2">
                                    {ui.text(endpoint.name)}
                                  </p>
                                }
                                {
                                  <span
                                    {...ui.dom({
                                      className: [
                                        'features-prompt-audit-components-endpoint-pool__text-3',
                                        endpoint.enabled
                                          ? 'features-prompt-audit-components-endpoint-pool__text-8'
                                          : 'features-prompt-audit-components-endpoint-pool__text-9',
                                      ],
                                      'aria-hidden': 'true',
                                    })}
                                  />
                                }
                              </div>
                            }
                            {
                              <p
                                {...ui.dom({
                                  className: 'features-prompt-audit-components-endpoint-pool__description-3',
                                  title: endpoint.base_url,
                                })}
                              >
                                {ui.text(endpoint.base_url)}
                              </p>
                            }
                          </div>
                        }
                      </div>
                    }
                    {
                      <div className="features-prompt-audit-components-endpoint-pool__panel-9">
                        {
                          <p className="features-prompt-audit-components-endpoint-pool__description-4">
                            {ui.text($.t('admin.promptAudit.pool.model'))}
                          </p>
                        }
                        {
                          <p
                            {...ui.dom({
                              className: 'features-prompt-audit-components-endpoint-pool__description-5',
                              title: endpoint.model,
                            })}
                          >
                            {ui.text(endpoint.model)}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div>
                        {
                          <p className="features-prompt-audit-components-endpoint-pool__description-4">
                            {ui.text($.t('admin.promptAudit.pool.limits'))}
                          </p>
                        }
                        {
                          <div className="features-prompt-audit-components-endpoint-pool__panel-10">
                            {
                              <span className="features-prompt-audit-components-endpoint-pool__text-4">
                                {ui.text(endpoint.timeout_ms)}
                                {' ms'}
                              </span>
                            }
                            {
                              <span className="features-prompt-audit-components-endpoint-pool__text-4">
                                {ui.text(
                                  $.t('common.characterCount', {
                                    count: endpoint.input_limit,
                                  }),
                                )}
                              </span>
                            }
                          </div>
                        }
                      </div>
                    }
                    {
                      <div className="features-prompt-audit-components-endpoint-pool__panel-7">
                        {
                          <p className="features-prompt-audit-components-endpoint-pool__description-4">
                            {ui.text($.t('admin.promptAudit.pool.credential'))}
                          </p>
                        }
                        {
                          <div
                            {...ui.dom({
                              className: [
                                'features-prompt-audit-components-endpoint-pool__panel-11',
                                $.credentialInvalid(endpoint)
                                  ? 'features-prompt-audit-components-endpoint-pool__panel-14'
                                  : $.hasCredential(endpoint)
                                    ? 'features-prompt-audit-components-endpoint-pool__panel-15'
                                    : 'features-prompt-audit-components-endpoint-pool__panel-16',
                              ],
                            })}
                          >
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'features-prompt-audit-components-endpoint-pool__text-5',
                                    $.credentialInvalid(endpoint)
                                      ? 'features-prompt-audit-components-endpoint-pool__text-10'
                                      : $.hasCredential(endpoint)
                                        ? 'features-prompt-audit-components-endpoint-pool__text-8'
                                        : 'features-prompt-audit-components-endpoint-pool__text-9',
                                  ],
                                  'aria-hidden': 'true',
                                })}
                              />
                            }{' '}
                            {ui.text(
                              $.credentialInvalid(endpoint)
                                ? $.t('admin.promptAudit.pool.invalid')
                                : $.hasCredential(endpoint)
                                  ? $.t('admin.promptAudit.pool.configured')
                                  : $.t('admin.promptAudit.pool.missing'),
                            )}
                          </div>
                        }
                        {ctx.props.probingIds.includes(endpoint.id) ? (
                          <p className="features-prompt-audit-components-endpoint-pool__description-6">
                            {ui.text($.t('admin.promptAudit.pool.probeProgress'))}
                          </p>
                        ) : null}
                        {ctx.props.probeResults[endpoint.id] ? (
                          <p
                            {...ui.dom({
                              className: [
                                'features-prompt-audit-components-endpoint-pool__description-7',
                                ctx.props.probeResults[endpoint.id].ok
                                  ? 'features-prompt-audit-components-endpoint-pool__description-8'
                                  : 'features-prompt-audit-components-endpoint-pool__panel-14',
                              ],
                            })}
                          >
                            {ui.text(
                              $.t('admin.promptAudit.pool.probeResult', {
                                status: ctx.props.probeResults[endpoint.id].status,
                                http: ctx.props.probeResults[endpoint.id].http_status || '—',
                                latency: ctx.props.probeResults[endpoint.id].latency_ms,
                              }),
                            )}
                            {' · '}
                            {ui.text(ctx.props.probeResults[endpoint.id].message)}
                          </p>
                        ) : null}
                      </div>
                    }
                    {
                      <div className="features-prompt-audit-components-endpoint-pool__panel-12">
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'outline',
                              size: 'sm',
                              type: 'button',
                              className: 'btn btn-secondary btn-sm',
                              disabled: ctx.props.probingIds.includes(endpoint.id),
                              onClick: () => {
                                ctx.emit('probe', endpoint)
                              },
                            })}
                          >
                            {ui.text(
                              ctx.props.probingIds.includes(endpoint.id)
                                ? $.t('admin.promptAudit.pool.probing')
                                : $.t('admin.promptAudit.pool.probe'),
                            )}
                          </LiquidButton>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              size: 'sm',
                              type: 'button',
                              className: 'btn btn-ghost btn-sm',
                              onClick: () => {
                                $.openEdit(endpoint)
                              },
                            })}
                          >
                            {ui.text($.t('common.edit'))}
                          </LiquidButton>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              size: 'sm',
                              type: 'button',
                              className:
                                'features-prompt-audit-components-endpoint-pool__action-2 btn btn-ghost btn-sm',
                              onClick: () => {
                                $.removeEndpoint(endpoint)
                              },
                            })}
                          >
                            {ui.text($.t('common.delete'))}
                          </LiquidButton>
                        }
                      </div>
                    }
                  </article>
                ))}
              </div>
            }
          </div>
        )}
        {
          <BaseDialog
            {...ui.props({
              show: Boolean($.editing),
              title:
                $.editingIndex < 0 ? $.t('admin.promptAudit.pool.add') : $.t('admin.promptAudit.pool.edit'),
              width: 'wide',
              onClose: $.closeEditor,
              slots: {
                footer: () => (
                  <div className="features-prompt-audit-components-endpoint-pool__panel-13">
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'outline',
                          type: 'button',
                          className: 'btn btn-secondary',
                          onClick: $.closeEditor,
                        })}
                      >
                        {ui.text($.t('common.cancel'))}
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          type: 'button',
                          className: 'btn btn-primary',
                          'data-test': 'save-endpoint',
                          onClick: $.saveEditor,
                        })}
                      >
                        {ui.text($.t('common.save'))}
                      </LiquidButton>
                    }
                  </div>
                ),
              },
            })}
          >
            {$.editing ? (
              <form
                {...ui.dom({
                  className: 'features-prompt-audit-components-endpoint-pool__form',
                  onSubmit: ui.event(['prevent'], $.saveEditor),
                })}
              >
                {
                  <label className="features-prompt-audit-components-endpoint-pool__label">
                    {<span>{ui.text($.t('admin.promptAudit.pool.name'))}</span>}
                    {
                      <input
                        {...ui.dom(
                          {
                            className: 'features-prompt-audit-components-endpoint-pool__field input',
                            required: true,
                            'aria-label': $.t('admin.promptAudit.pool.name'),
                          },
                          ui.control(
                            'input',
                            '',
                            $.editing.name,
                            ($next: any) => {
                              $.editing!.name = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                  </label>
                }
                {
                  <label className="features-prompt-audit-components-endpoint-pool__label">
                    {<span>{ui.text($.t('admin.promptAudit.pool.id'))}</span>}
                    {
                      <input
                        {...ui.dom(
                          {
                            className: 'features-prompt-audit-components-endpoint-pool__field input',
                            required: true,
                            disabled: $.editingIndex >= 0,
                            'aria-label': $.t('admin.promptAudit.pool.id'),
                          },
                          ui.control(
                            'input',
                            '',
                            $.editing.id,
                            ($next: any) => {
                              $.editing!.id = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                  </label>
                }
                {
                  <label className="features-prompt-audit-components-endpoint-pool__label-2">
                    {<span>{ui.text($.t('admin.promptAudit.pool.baseUrl'))}</span>}
                    {
                      <input
                        {...ui.dom(
                          {
                            className: 'features-prompt-audit-components-endpoint-pool__field input',
                            required: true,
                            inputMode: 'url',
                            'aria-label': $.t('admin.promptAudit.pool.baseUrl'),
                          },
                          ui.control(
                            'input',
                            '',
                            $.editing.base_url,
                            ($next: any) => {
                              $.editing!.base_url = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                  </label>
                }
                {
                  <label className="features-prompt-audit-components-endpoint-pool__label-2">
                    {<span>{ui.text($.t('admin.promptAudit.pool.apiKey'))}</span>}
                    {
                      <input
                        {...ui.dom(
                          {
                            className: 'features-prompt-audit-components-endpoint-pool__field input',
                            type: 'password',
                            autoComplete: 'new-password',
                            placeholder: $.editing.has_token
                              ? $.editing.token_status === 'invalid'
                                ? $.t('admin.promptAudit.pool.reenterSecret')
                                : $.t('admin.promptAudit.pool.keepSecret')
                              : '',
                            'aria-label': $.t('admin.promptAudit.pool.apiKey'),
                          },
                          ui.control(
                            'input',
                            'password',
                            $.editing.token,
                            ($next: any) => {
                              $.editing!.token = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {
                      <span className="features-prompt-audit-components-endpoint-pool__text-6">
                        {ui.text($.t('admin.promptAudit.pool.secretHint'))}
                      </span>
                    }
                  </label>
                }
                {$.editing.has_token ? (
                  <label className="features-prompt-audit-components-endpoint-pool__label-3">
                    {
                      <input
                        {...ui.dom(
                          { type: 'checkbox', 'aria-label': $.t('admin.promptAudit.pool.clearSecret') },
                          ui.control(
                            'input',
                            'checkbox',
                            $.editing.clear_token,
                            ($next: any) => {
                              $.editing!.clear_token = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }{' '}
                    {ui.text($.t('admin.promptAudit.pool.clearSecret'))}
                  </label>
                ) : null}
                {
                  <label className="features-prompt-audit-components-endpoint-pool__label-2">
                    {<span>{ui.text($.t('admin.promptAudit.pool.model'))}</span>}
                    {
                      <input
                        {...ui.dom(
                          {
                            className: 'features-prompt-audit-components-endpoint-pool__field input',
                            'aria-label': $.t('admin.promptAudit.pool.model'),
                          },
                          ui.control(
                            'input',
                            '',
                            $.editing.model,
                            ($next: any) => {
                              $.editing!.model = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                  </label>
                }
                {
                  <label className="features-prompt-audit-components-endpoint-pool__label">
                    {<span>{ui.text($.t('admin.promptAudit.pool.timeout'))}</span>}
                    {
                      <input
                        {...ui.dom(
                          {
                            className: 'features-prompt-audit-components-endpoint-pool__field input',
                            type: 'number',
                            min: '100',
                            max: '30000',
                            required: true,
                            'aria-label': $.t('admin.promptAudit.pool.timeout'),
                          },
                          ui.control(
                            'input',
                            'number',
                            $.editing.timeout_ms,
                            ($next: any) => {
                              $.editing!.timeout_ms = $next
                            },
                            ['number'],
                            undefined,
                          ),
                        )}
                      />
                    }
                  </label>
                }
                {
                  <label className="features-prompt-audit-components-endpoint-pool__label">
                    {<span>{ui.text($.t('admin.promptAudit.pool.inputLimit'))}</span>}
                    {
                      <input
                        {...ui.dom(
                          {
                            className: 'features-prompt-audit-components-endpoint-pool__field input',
                            type: 'number',
                            min: '128',
                            max: '100000',
                            required: true,
                            'aria-label': $.t('admin.promptAudit.pool.inputLimit'),
                          },
                          ui.control(
                            'input',
                            'number',
                            $.editing.input_limit,
                            ($next: any) => {
                              $.editing!.input_limit = $next
                            },
                            ['number'],
                            undefined,
                          ),
                        )}
                      />
                    }
                  </label>
                }
              </form>
            ) : null}
          </BaseDialog>
        }
      </section>
    )
  },
)
