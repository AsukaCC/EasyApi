import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI } from '@/api/admin'
import type { UserLevelRule } from '@/api/admin/users'
import type { AdminUser } from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import Pagination from '@/components/common/Pagination'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import { extractApiErrorMessage } from '@/utils/apiError'
import './LevelRuleMembersDialog.css'

import * as ui from '@/ui/view'

export default ui.view('LevelRuleMembersDialog', ['rule', 'rules'], ['onClose', 'onChanged'], [], (ctx) => {
  const props = ctx.inputs<{ rule: UserLevelRule | null; rules: UserLevelRule[] }>()
  const emit = ctx.events<{ close: []; changed: [] }>()
  const { t } = useI18n()
  const mode = ref<'members' | 'add'>('members')
  const modes = computed(() => [
    { value: 'members' as const, label: t('admin.users.levels.members') },
    { value: 'add' as const, label: t('admin.users.levels.addMember') },
  ])
  const targetOptions = computed(() =>
    props.rules
      .filter((r) => r.enabled && r.id !== props.rule?.id)
      .map((item) => ({ value: item.id, label: item.name })),
  )
  const search = ref(''),
    target = ref(''),
    error = ref('')
  const page = ref(1),
    total = ref(0)
  const rows = ref<AdminUser[]>([]),
    selected = ref<string[]>([])
  const loading = ref(false),
    busy = ref(false)
  let loadVersion = 0

  async function load() {
    const id = props.rule?.id
    const version = ++loadVersion
    if (!id) return
    loading.value = true
    error.value = ''
    selected.value = []
    try {
      const data =
        mode.value === 'members'
          ? await adminAPI.users.getLevelRuleMembers(id, page.value, 20, search.value)
          : await adminAPI.users.list(page.value, 20, { search: search.value })
      if (version !== loadVersion) return
      rows.value = data.items
      total.value = data.total
    } catch (e) {
      if (version === loadVersion) {
        rows.value = []
        total.value = 0
        error.value = extractApiErrorMessage(e, t('admin.users.levels.loadFailed'))
      }
    } finally {
      if (version === loadVersion) loading.value = false
    }
  }
  function changePage(value: number) {
    if (!busy.value) {
      page.value = value
      void load()
    }
  }
  async function assign(ids: string[], ruleID: string) {
    const name = props.rules.find((r) => r.id === ruleID)?.name ?? t('admin.users.levels.defaultRule')
    if (!window.confirm(t('admin.users.levels.confirmTransfer', { count: ids.length, name }))) return
    busy.value = true
    try {
      await adminAPI.users.batchAssignLevelRules({
        user_ids: [...ids],
        rule_ids: ruleID ? [ruleID] : [],
        operation: 'replace',
      })
      emit('changed')
      await load()
    } catch (e) {
      error.value = extractApiErrorMessage(e, t('admin.users.levels.saveFailed'))
    } finally {
      busy.value = false
    }
  }
  watch(
    () => props.rule?.id,
    () => {
      mode.value = 'members'
      page.value = 1
      search.value = ''
      target.value = ''
      rows.value = []
      void load()
    },
    { immediate: true },
  )

  const $ = ui.bindings({
    t,
    busy,
    emit,
    modes,
    mode,
    page,
    load,
    search,
    loading,
    error,
    rows,
    selected,
    target,
    assign,
    total,
    changePage,
    targetOptions,
  })
  return () => (
    <BaseDialog
      {...ui.props({
        'data-s-79b5cf6db': '',
        show: !!ctx.props.rule,
        title: `${ctx.props.rule?.name ?? ''} · ${$.t('admin.users.levels.members')}`,
        width: 'extra-wide',
        onClose: () => {
          !$.busy && $.emit('close')
        },
      })}
    >
      {
        <div data-s-79b5cf6db="" className="level-members">
          {
            <div data-s-79b5cf6db="" className="level-members__toolbar" role="tablist">
              {ui.list($.modes, (tab) => (
                <button
                  key={tab.value}
                  {...ui.dom({
                    'data-s-79b5cf6db': '',
                    type: 'button',
                    role: 'tab',
                    'aria-selected': $.mode === tab.value,
                    disabled: $.busy,
                    className: ['btn', $.mode === tab.value ? 'btn-primary' : 'btn-ghost'],
                    onClick: () => {
                      $.mode = tab.value
                      $.page = 1
                      void $.load()
                    },
                  })}
                >
                  {ui.text(tab.label)}
                </button>
              ))}
            </div>
          }
          {
            <form
              {...ui.dom({
                'data-s-79b5cf6db': '',
                className: 'level-members__toolbar',
                onSubmit: ui.event(['prevent'], () => {
                  $.page = 1
                  $.load()
                }),
              })}
            >
              {
                <input
                  {...ui.dom(
                    {
                      'data-s-79b5cf6db': '',
                      className: 'input',
                      placeholder: $.t('admin.users.levels.memberSearch'),
                      'aria-label': $.t('admin.users.levels.memberSearch'),
                    },
                    ui.control(
                      'input',
                      '',
                      $.search,
                      ($next: any) => {
                        $.search = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-79b5cf6db': '',
                    variant: 'outline',
                    className: 'btn btn-secondary',
                    type: 'submit',
                    disabled: $.loading || $.busy,
                    title: $.t('common.search'),
                    'aria-label': $.t('common.search'),
                  })}
                >
                  {<Icon {...ui.props({ 'data-s-79b5cf6db': '', name: 'search', size: 'sm' })} />}
                </LiquidButton>
              }
            </form>
          }
          {$.error ? (
            <p data-s-79b5cf6db="" role="alert">
              {ui.text($.error)}
            </p>
          ) : null}
          {
            <div data-s-79b5cf6db="" className="level-members__table">
              {
                <table {...ui.dom({ 'data-s-79b5cf6db': '', 'aria-busy': $.loading })}>
                  {
                    <thead data-s-79b5cf6db="">
                      {
                        <tr data-s-79b5cf6db="">
                          {
                            <th data-s-79b5cf6db="">
                              {
                                <input
                                  {...ui.dom({
                                    'data-s-79b5cf6db': '',
                                    type: 'checkbox',
                                    checked: $.rows.length > 0 && $.selected.length === $.rows.length,
                                    disabled: $.loading || $.busy || $.rows.length === 0,
                                    'aria-label': $.t('common.selectAll'),
                                    onNativeChange: ($event: any) => {
                                      $.selected = ($event.target as HTMLInputElement).checked
                                        ? $.rows.map((u) => u.id)
                                        : []
                                    },
                                  })}
                                />
                              }
                            </th>
                          }
                          {<th data-s-79b5cf6db="">{ui.text($.t('admin.users.email'))}</th>}
                          {<th data-s-79b5cf6db="">{ui.text($.t('admin.users.username'))}</th>}
                          {<th data-s-79b5cf6db="">{ui.text($.t('common.actions'))}</th>}
                        </tr>
                      }
                    </thead>
                  }
                  {
                    <tbody data-s-79b5cf6db="">
                      {$.loading ? (
                        <tr data-s-79b5cf6db="">
                          {
                            <td {...ui.dom({ 'data-s-79b5cf6db': '', colSpan: '4' })}>
                              {ui.text($.t('common.loading'))}
                            </td>
                          }
                        </tr>
                      ) : !$.rows.length ? (
                        <tr data-s-79b5cf6db="">
                          {
                            <td {...ui.dom({ 'data-s-79b5cf6db': '', colSpan: '4' })}>
                              {ui.text($.t('admin.users.levels.noMembers'))}
                            </td>
                          }
                        </tr>
                      ) : null}
                      {ui.list($.loading ? [] : $.rows, (user) => (
                        <tr key={user.id} data-s-79b5cf6db="">
                          {
                            <td data-s-79b5cf6db="">
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      'data-s-79b5cf6db': '',
                                      type: 'checkbox',
                                      value: user.id,
                                      disabled: $.busy,
                                      'aria-label': user.email,
                                    },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.selected,
                                      ($next: any) => {
                                        $.selected = $next
                                      },
                                      [],
                                      user.id,
                                    ),
                                  )}
                                />
                              }
                            </td>
                          }
                          {<td data-s-79b5cf6db="">{ui.text(user.email)}</td>}
                          {<td data-s-79b5cf6db="">{ui.text(user.username || '-')}</td>}
                          {
                            <td data-s-79b5cf6db="">
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-79b5cf6db': '',
                                    variant: 'outline',
                                    size: 'sm',
                                    type: 'button',
                                    className: 'btn btn-secondary btn-sm',
                                    disabled: $.busy || ($.mode === 'members' && !$.target),
                                    onClick: () => {
                                      $.assign([user.id], $.mode === 'add' ? ctx.props.rule!.id : $.target)
                                    },
                                  })}
                                >
                                  {ui.text(
                                    $.t(
                                      $.mode === 'add'
                                        ? 'admin.users.levels.addMember'
                                        : 'admin.users.levels.transfer',
                                    ),
                                  )}
                                </LiquidButton>
                              }
                            </td>
                          }
                        </tr>
                      ))}
                    </tbody>
                  }
                </table>
              }
            </div>
          }
          {
            <Pagination
              {...ui.props({
                'data-s-79b5cf6db': '',
                page: $.page,
                pageSize: 20,
                total: $.total,
                showPageSizeSelector: false,
                onUpdatePage: $.changePage,
              })}
            />
          }
          {
            <div data-s-79b5cf6db="" className="level-members__toolbar">
              {$.mode === 'members' ? (
                <Select
                  {...ui.props({
                    'data-s-79b5cf6db': '',
                    className: 'level-members__target',
                    options: $.targetOptions,
                    placeholder: $.t('admin.users.levels.targetRule'),
                    disabled: $.busy,
                    searchable: false,
                    'aria-label': $.t('admin.users.levels.targetRule'),
                    modelValue: $.target,
                    onUpdateModelValue: ($next: any) => {
                      $.target = $next
                    },
                  })}
                />
              ) : null}
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-79b5cf6db': '',
                    type: 'button',
                    className: 'btn btn-primary',
                    disabled:
                      $.busy || $.loading || !$.selected.length || ($.mode === 'members' && !$.target),
                    onClick: () => {
                      $.assign($.selected, $.mode === 'add' ? ctx.props.rule!.id : $.target)
                    },
                  })}
                >
                  {<Icon {...ui.props({ 'data-s-79b5cf6db': '', name: 'users', size: 'sm' })} />}
                  {ui.text(
                    $.t('admin.users.levels.applyMembers', {
                      count: $.selected.length,
                    }),
                  )}
                </LiquidButton>
              }
              {$.mode === 'members' && !ctx.props.rule?.is_default ? (
                <LiquidButton
                  {...ui.props({
                    'data-s-79b5cf6db': '',
                    variant: 'outline',
                    type: 'button',
                    className: 'btn btn-secondary',
                    disabled: $.busy || $.loading || !$.selected.length,
                    onClick: () => {
                      $.assign($.selected, '')
                    },
                  })}
                >
                  {ui.text($.t('admin.users.levels.resetDefault'))}
                </LiquidButton>
              ) : null}
            </div>
          }
        </div>
      }
    </BaseDialog>
  )
})
