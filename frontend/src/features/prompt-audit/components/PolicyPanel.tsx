import { computed, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { PromptAuditDraft, PromptAuditGroup } from '../types'
import { cloneData, SCANNER_CATALOG } from '../viewModel'

import * as ui from '@/ui/view'

export default ui.view('PolicyPanel', ['draft', 'groups'], ['onUpdateDraft'], [], (ctx) => {
  const props = ctx.inputs<{ draft: PromptAuditDraft; groups: PromptAuditGroup[] }>()
  const emit = ctx.events<{ (event: 'update:draft', value: PromptAuditDraft): void }>()
  const { t } = useI18n()
  const groupSearch = ref('')

  const filteredGroups = computed(() => {
    const query = groupSearch.value.trim().toLowerCase()
    if (!query) return props.groups
    return props.groups.filter((group) =>
      `${group.name} ${group.id} ${group.platform}`.toLowerCase().includes(query),
    )
  })
  const knownGroupIds = computed(() => new Set(props.groups.map((group) => group.id)))
  const missingGroupIds = computed(() => props.draft.group_ids.filter((id) => !knownGroupIds.value.has(id)))

  function patch(value: Partial<PromptAuditDraft>) {
    emit('update:draft', { ...cloneData(props.draft), ...value })
  }
  function toggleGroup(id: string) {
    const selected = new Set(props.draft.group_ids)
    if (selected.has(id)) selected.delete(id)
    else selected.add(id)
    patch({ group_ids: [...selected].sort() })
  }
  function toggleScanner(id: string) {
    const selected = new Set(props.draft.scanners)
    if (selected.has(id)) selected.delete(id)
    else selected.add(id)
    patch({ scanners: SCANNER_CATALOG.map((item) => item.id).filter((item) => selected.has(item)) })
  }
  function scannerLabel(id: string): string {
    return t(`admin.promptAudit.scanners.${id}`)
  }

  const $ = ui.bindings({
    t,
    patch,
    groupSearch,
    filteredGroups,
    toggleGroup,
    missingGroupIds,
    SCANNER_CATALOG,
    scannerLabel,
    toggleScanner,
  })
  return () => (
    <section
      aria-labelledby="prompt-policy-title"
      className="features-prompt-audit-components-policy-panel__section"
    >
      {
        <div>
          {
            <h2 id="prompt-policy-title" className="features-prompt-audit-components-policy-panel__heading">
              {ui.text($.t('admin.promptAudit.policy.title'))}
            </h2>
          }
          {
            <p className="features-prompt-audit-components-policy-panel__description">
              {ui.text($.t('admin.promptAudit.policy.description'))}
            </p>
          }
        </div>
      }
      {
        <div className="features-prompt-audit-components-policy-panel__panel">
          {
            <div className="features-prompt-audit-components-policy-panel__panel-2">
              {
                <fieldset>
                  {
                    <legend className="features-prompt-audit-components-policy-panel__legend">
                      {ui.text($.t('admin.promptAudit.policy.scope'))}
                    </legend>
                  }
                  {
                    <div className="features-prompt-audit-components-policy-panel__panel-3">
                      {
                        <label className="features-prompt-audit-components-policy-panel__label">
                          {
                            <input
                              {...ui.dom({
                                type: 'radio',
                                name: 'prompt-audit-scope',
                                checked: ctx.props.draft.all_groups,
                                onNativeChange: () => {
                                  $.patch({
                                    all_groups: true,
                                    group_ids: [],
                                  })
                                },
                              })}
                            />
                          }{' '}
                          {ui.text($.t('admin.promptAudit.policy.allGroups'))}
                        </label>
                      }
                      {
                        <label className="features-prompt-audit-components-policy-panel__label">
                          {
                            <input
                              {...ui.dom({
                                type: 'radio',
                                name: 'prompt-audit-scope',
                                checked: !ctx.props.draft.all_groups,
                                onNativeChange: () => {
                                  $.patch({
                                    all_groups: false,
                                  })
                                },
                              })}
                            />
                          }{' '}
                          {ui.text($.t('admin.promptAudit.policy.selectedGroups'))}
                        </label>
                      }
                    </div>
                  }
                </fieldset>
              }
              {!ctx.props.draft.all_groups ? (
                <div className="features-prompt-audit-components-policy-panel__panel-4">
                  {
                    <label className="features-prompt-audit-components-policy-panel__label-2">
                      {<span>{ui.text($.t('admin.promptAudit.policy.searchGroups'))}</span>}
                      {
                        <input
                          {...ui.dom(
                            {
                              type: 'search',
                              className: 'features-prompt-audit-components-policy-panel__field input',
                              'aria-label': $.t('admin.promptAudit.policy.searchGroups'),
                            },
                            ui.control(
                              'input',
                              'search',
                              $.groupSearch,
                              ($next: any) => {
                                $.groupSearch = $next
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
                    <div className="features-prompt-audit-components-policy-panel__panel-5">
                      {ui.list($.filteredGroups, (group) => (
                        <label
                          key={group.id}
                          className="features-prompt-audit-components-policy-panel__label-3"
                        >
                          {
                            <span className="features-prompt-audit-components-policy-panel__text">
                              {
                                <input
                                  {...ui.dom({
                                    type: 'checkbox',
                                    checked: ctx.props.draft.group_ids.includes(group.id),
                                    onNativeChange: () => {
                                      $.toggleGroup(group.id)
                                    },
                                  })}
                                />
                              }{' '}
                              {ui.text(group.name)}
                            </span>
                          }
                          {
                            <span className="features-prompt-audit-components-policy-panel__text-2">
                              {ui.text(group.platform)}
                              {' · '}
                              {ui.text(group.status)}
                            </span>
                          }
                        </label>
                      ))}
                      {$.filteredGroups.length === 0 ? (
                        <p className="features-prompt-audit-components-policy-panel__description-2">
                          {ui.text($.t('admin.promptAudit.policy.noGroups'))}
                        </p>
                      ) : null}
                    </div>
                  }
                  {$.missingGroupIds.length ? (
                    <div className="features-prompt-audit-components-policy-panel__panel-6">
                      {ui.text($.t('admin.promptAudit.policy.missingGroups'))}
                      {': '}
                      {ui.text($.missingGroupIds.join(', '))}
                    </div>
                  ) : null}
                  {
                    <p className="features-prompt-audit-components-policy-panel__description-3">
                      {ui.text(
                        $.t('admin.promptAudit.policy.selectedCount', {
                          count: ctx.props.draft.group_ids.length,
                        }),
                      )}
                    </p>
                  }
                </div>
              ) : null}
              {
                <fieldset className="features-prompt-audit-components-policy-panel__fieldset">
                  {
                    <legend className="features-prompt-audit-components-policy-panel__legend">
                      {ui.text($.t('admin.promptAudit.policy.scanners'))}
                    </legend>
                  }
                  {
                    <div className="features-prompt-audit-components-policy-panel__panel-7">
                      {ui.list($.SCANNER_CATALOG, (scanner) => (
                        <label
                          key={scanner.id}
                          className="features-prompt-audit-components-policy-panel__label-4"
                        >
                          {
                            <input
                              {...ui.dom({
                                type: 'checkbox',
                                checked: ctx.props.draft.scanners.includes(scanner.id),
                                'aria-label': $.scannerLabel(scanner.id),
                                onNativeChange: () => {
                                  $.toggleScanner(scanner.id)
                                },
                              })}
                            />
                          }
                          {<span>{ui.text($.scannerLabel(scanner.id))}</span>}
                        </label>
                      ))}
                    </div>
                  }
                </fieldset>
              }
            </div>
          }
          {
            <div className="features-prompt-audit-components-policy-panel__panel-8">
              {
                <label className="features-prompt-audit-components-policy-panel__label-2">
                  {<span>{ui.text($.t('admin.promptAudit.policy.workerCount'))}</span>}
                  {
                    <input
                      {...ui.dom({
                        value: ctx.props.draft.worker_count,
                        type: 'number',
                        min: '1',
                        max: '32',
                        className: 'features-prompt-audit-components-policy-panel__field input',
                        'aria-label': $.t('admin.promptAudit.policy.workerCount'),
                        onInput: ($event: any) => {
                          $.patch({
                            worker_count: Number(($event.target as HTMLInputElement).value),
                          })
                        },
                      })}
                    />
                  }
                </label>
              }
              {
                <label className="features-prompt-audit-components-policy-panel__label-2">
                  {<span>{ui.text($.t('admin.promptAudit.policy.queueCapacity'))}</span>}
                  {
                    <input
                      {...ui.dom({
                        value: ctx.props.draft.queue_capacity,
                        type: 'number',
                        min: '1',
                        max: '100000',
                        className: 'features-prompt-audit-components-policy-panel__field input',
                        'aria-label': $.t('admin.promptAudit.policy.queueCapacity'),
                        onInput: ($event: any) => {
                          $.patch({
                            queue_capacity: Number(($event.target as HTMLInputElement).value),
                          })
                        },
                      })}
                    />
                  }
                </label>
              }
              {
                <div className="features-prompt-audit-components-policy-panel__panel-9">
                  {
                    <p className="features-prompt-audit-components-policy-panel__description-4">
                      {ui.text($.t('admin.promptAudit.policy.strategy'))}
                    </p>
                  }
                  {
                    <p className="features-prompt-audit-components-policy-panel__description-5">
                      {ui.text($.t('admin.promptAudit.policy.priorityStrategy'))}
                      {' · '}
                      {ui.text($.t('admin.promptAudit.policy.strategyHint'))}
                    </p>
                  }
                </div>
              }
            </div>
          }
        </div>
      }
    </section>
  )
})
