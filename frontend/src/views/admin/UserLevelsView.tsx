import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, onMounted, reactive, ref } from '@/ui/state'
import LevelRuleMembersDialog from '@/components/admin/user/LevelRuleMembersDialog'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
import Select from '@/components/common/Select'
import { adminAPI } from '@/api'
import type { UserLevelRule, UserLevelRuleTierInput } from '@/api/admin/users'
import { useAppStore } from '@/stores/app'
import { extractApiErrorMessage } from '@/utils/apiError'
import './UserLevelsView.css'

import * as ui from '@/ui/view'

export default ui.view('UserLevelsView', [], [], [], (_ctx) => {
  interface TierDraft {
    id?: string
    name: string
    sort_order: number
    min_spend: number
    default_multiplier?: number | string | null
  }

  const { t } = useI18n()
  const appStore = useAppStore()
  const windowDayOptions = [
    { value: 7, label: '7d' },
    { value: 14, label: '14d' },
    { value: 30, label: '30d' },
  ]
  const rules = ref<UserLevelRule[]>([])
  const loading = ref(false)
  const saving = ref(false)
  const errorMessage = ref('')
  const editorError = ref('')
  const editorOpen = ref(false)
  const editingID = ref('')
  const membersRule = ref<UserLevelRule | null>(null)
  const editingProtected = computed(() =>
    rules.value.some(
      (rule) => rule.id === editingID.value && (rule.is_default || rule.assigned_user_count > 0),
    ),
  )
  async function makeDefault(rule: UserLevelRule) {
    saving.value = true
    try {
      await adminAPI.users.setDefaultLevelRule(rule.id)
      await load()
    } catch (e) {
      appStore.showError(extractApiErrorMessage(e, t('admin.users.levels.saveFailed')))
    } finally {
      saving.value = false
    }
  }
  const draft = reactive<{ name: string; window_days: 7 | 14 | 30; enabled: boolean; tiers: TierDraft[] }>({
    name: '',
    window_days: 7,
    enabled: true,
    tiers: [],
  })

  async function load() {
    loading.value = true
    errorMessage.value = ''
    try {
      rules.value = await adminAPI.users.listLevelRules()
      if (membersRule.value)
        membersRule.value = rules.value.find((r) => r.id === membersRule.value?.id) ?? null
    } catch {
      errorMessage.value = t('admin.users.levels.loadFailed')
    } finally {
      loading.value = false
    }
  }

  function resetDraft() {
    draft.name = ''
    draft.window_days = 7
    draft.enabled = true
    draft.tiers = [
      { id: '', name: t('admin.users.levels.baseTier'), sort_order: 0, min_spend: 0, default_multiplier: 1 },
    ]
    editorError.value = ''
  }

  function beginCreate() {
    editingID.value = ''
    resetDraft()
    editorOpen.value = true
  }

  function beginEdit(rule: UserLevelRule) {
    editingID.value = rule.id
    draft.name = rule.name
    draft.window_days = rule.window_days
    draft.enabled = rule.enabled
    const existingTiers = rule.tiers
      .slice()
      .sort((a, b) => a.sort_order - b.sort_order)
      .map((tier) => ({
        id: tier.id,
        name: tier.name,
        sort_order: tier.sort_order,
        min_spend: tier.min_spend,
        default_multiplier: tier.default_multiplier ?? 1,
      }))
    draft.tiers =
      existingTiers.length > 0
        ? existingTiers
        : [
            {
              id: '',
              name: t('admin.users.levels.baseTier'),
              sort_order: 0,
              min_spend: 0,
              default_multiplier: 1,
            },
          ]
    editorError.value = ''
    editorOpen.value = true
  }

  function closeEditor() {
    if (saving.value) return
    editorOpen.value = false
  }

  function addTier() {
    const previous = draft.tiers[draft.tiers.length - 1]
    draft.tiers.push({
      id: '',
      name: `${t('admin.users.levels.tier')} ${draft.tiers.length + 1}`,
      sort_order: draft.tiers.length,
      min_spend: Number(previous?.min_spend || 0) + 1,
      default_multiplier: 1,
    })
  }

  function removeTier(index: number) {
    if (index === 0) return
    draft.tiers.splice(index, 1)
    syncTierOrder()
  }

  function moveTier(index: number, direction: -1 | 1) {
    const target = index + direction
    if (index <= 0 || target <= 0 || target >= draft.tiers.length) return
    const [tier] = draft.tiers.splice(index, 1)
    draft.tiers.splice(target, 0, tier)
    syncTierOrder()
  }

  function syncTierOrder() {
    draft.tiers.forEach((tier, index) => {
      tier.sort_order = index
      if (index === 0) tier.min_spend = 0
    })
  }

  function normalizedTiers(): UserLevelRuleTierInput[] {
    syncTierOrder()
    return draft.tiers.map((tier) => ({
      id: tier.id || undefined,
      name: tier.name.trim(),
      sort_order: tier.sort_order,
      min_spend: Number(tier.min_spend || 0),
      default_multiplier:
        tier.default_multiplier === '' || tier.default_multiplier == null
          ? 1
          : Number(tier.default_multiplier),
    }))
  }

  async function saveRule() {
    editorError.value = ''
    const tiers = normalizedTiers()
    if (!draft.name.trim() || tiers.some((tier) => !tier.name)) {
      editorError.value = t('admin.users.levels.saveFailed')
      return
    }
    if (tiers.some((tier) => !Number.isFinite(tier.min_spend) || tier.min_spend < 0)) {
      editorError.value = t('admin.users.levels.invalidThresholds')
      return
    }
    if (
      tiers.some(
        (tier) =>
          tier.default_multiplier != null &&
          (!Number.isFinite(tier.default_multiplier) ||
            tier.default_multiplier < 0.01 ||
            tier.default_multiplier > 100),
      )
    ) {
      editorError.value = t('admin.users.levels.saveFailed')
      return
    }
    for (let index = 1; index < tiers.length; index += 1) {
      if (tiers[index].min_spend <= tiers[index - 1].min_spend) {
        editorError.value = t('admin.users.levels.invalidThresholds')
        return
      }
    }
    saving.value = true
    try {
      if (editingID.value) {
        await adminAPI.users.updateLevelRule(editingID.value, {
          name: draft.name,
          window_days: draft.window_days,
          enabled: draft.enabled,
          tiers,
        })
      } else {
        const created = await adminAPI.users.createLevelRule({
          name: draft.name,
          window_days: draft.window_days,
        })
        const createdBaseID =
          created.tiers?.find((tier) => tier.sort_order === 0)?.id || created.tiers?.[0]?.id
        if (createdBaseID && tiers[0] && !tiers[0].id) {
          tiers[0].id = createdBaseID
        }
        const needsFollowUpUpdate =
          created.enabled !== draft.enabled ||
          tiers.length !== 1 ||
          tiers[0]?.name !== t('admin.users.levels.baseTier') ||
          tiers[0]?.default_multiplier != null
        if (needsFollowUpUpdate) {
          await adminAPI.users.updateLevelRule(created.id, {
            name: draft.name,
            window_days: draft.window_days,
            enabled: draft.enabled,
            tiers,
          })
        }
      }
      editorOpen.value = false
      await load()
    } catch (error: unknown) {
      const message = extractApiErrorMessage(error, t('admin.users.levels.saveFailed'))
      editorError.value = message
      appStore.showError(message)
    } finally {
      saving.value = false
    }
  }

  async function removeRule(rule: UserLevelRule) {
    if (rule.reference_count > 0 || rule.assigned_user_count > 0) {
      appStore.showError(t('admin.users.levels.deleteReferenced'))
      return
    }
    if (!window.confirm(t('admin.users.levels.confirmDelete', { name: rule.name }))) return
    try {
      await adminAPI.users.deleteLevelRule(rule.id)
      await load()
    } catch {
      appStore.showError(t('admin.users.levels.deleteFailed'))
    }
  }

  onMounted(load)

  const $ = ui.bindings({
    rules,
    loading,
    t,
    load,
    beginCreate,
    errorMessage,
    membersRule,
    saving,
    makeDefault,
    beginEdit,
    removeRule,
    editorOpen,
    editingID,
    closeEditor,
    saveRule,
    draft,
    windowDayOptions,
    editingProtected,
    addTier,
    moveTier,
    removeTier,
    editorError,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-864ba83a2': '',
        slots: {
          'header-actions': () => (
            <>
              {
                <span data-s-864ba83a2="" className="user-level-rules-view__count">
                  {ui.text($.rules.length)}
                </span>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-864ba83a2': '',
                    variant: 'outline',
                    className: 'btn btn-secondary',
                    type: 'button',
                    disabled: $.loading,
                    'aria-label': $.t('common.refresh'),
                    onClick: $.load,
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-864ba83a2': '',
                        name: 'refresh',
                        size: 'sm',
                        className: {
                          'is-spinning': $.loading,
                        },
                      })}
                    />
                  }
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-864ba83a2': '',
                    className: 'btn btn-primary',
                    type: 'button',
                    onClick: $.beginCreate,
                  })}
                >
                  {<Icon {...ui.props({ 'data-s-864ba83a2': '', name: 'plus', size: 'sm' })} />}{' '}
                  {ui.text($.t('admin.users.levels.create'))}
                </LiquidButton>
              }
            </>
          ),
        },
      })}
    >
      {
        <section data-s-864ba83a2="" className="user-level-rules-view page-stack">
          {$.errorMessage ? (
            <div data-s-864ba83a2="" className="user-level-rules-view__error">
              {ui.text($.errorMessage)}
            </div>
          ) : null}
          {$.loading && $.rules.length === 0 ? (
            <LoadingState {...ui.props({ 'data-s-864ba83a2': '', variant: 'page' })} />
          ) : $.rules.length === 0 ? (
            <div data-s-864ba83a2="" className="user-level-rules-view__state">
              {ui.text($.t('admin.users.levels.empty'))}
            </div>
          ) : (
            <div data-s-864ba83a2="" className="user-level-rules-view__table-wrap">
              {
                <table data-s-864ba83a2="" className="user-level-rules-view__table">
                  {
                    <thead data-s-864ba83a2="">
                      {
                        <tr data-s-864ba83a2="">
                          {<th data-s-864ba83a2="">{ui.text($.t('admin.users.levels.name'))}</th>}
                          {<th data-s-864ba83a2="">{ui.text($.t('admin.users.levels.window'))}</th>}
                          {<th data-s-864ba83a2="">{ui.text($.t('admin.users.levels.status'))}</th>}
                          {<th data-s-864ba83a2="">{ui.text($.t('admin.users.levels.tiers'))}</th>}
                          {<th data-s-864ba83a2="">{ui.text($.t('admin.users.levels.members'))}</th>}
                          {<th data-s-864ba83a2="">{ui.text($.t('admin.users.levels.references'))}</th>}
                          {
                            <th data-s-864ba83a2="" className="user-level-rules-view__actions-head">
                              {ui.text($.t('common.actions'))}
                            </th>
                          }
                        </tr>
                      }
                    </thead>
                  }
                  {
                    <tbody data-s-864ba83a2="">
                      {ui.list($.rules, (rule) => (
                        <tr key={rule.id} data-s-864ba83a2="">
                          {
                            <td data-s-864ba83a2="">
                              {<strong data-s-864ba83a2="">{ui.text(rule.name)}</strong>}
                              {rule.is_default ? (
                                <span data-s-864ba83a2="">
                                  {' · '}
                                  {ui.text($.t('admin.users.levels.defaultRule'))}
                                </span>
                              ) : null}
                              {<small data-s-864ba83a2="">{ui.text(rule.id)}</small>}
                            </td>
                          }
                          {
                            <td data-s-864ba83a2="">
                              {
                                <span data-s-864ba83a2="" className="user-level-rules-view__window">
                                  {ui.text(rule.window_days)}
                                  {'d'}
                                </span>
                              }
                            </td>
                          }
                          {
                            <td data-s-864ba83a2="">
                              {
                                <span
                                  {...ui.dom({
                                    'data-s-864ba83a2': '',
                                    className: [
                                      'user-level-rules-view__status',
                                      rule.enabled ? 'is-enabled' : 'is-disabled',
                                    ],
                                  })}
                                >
                                  {ui.text(
                                    rule.enabled
                                      ? $.t('admin.users.levels.enabled')
                                      : $.t('admin.users.levels.disabled'),
                                  )}
                                </span>
                              }
                            </td>
                          }
                          {<td data-s-864ba83a2="">{ui.text(rule.tiers.length)}</td>}
                          {<td data-s-864ba83a2="">{ui.text(rule.assigned_user_count)}</td>}
                          {<td data-s-864ba83a2="">{ui.text(rule.reference_count)}</td>}
                          {
                            <td data-s-864ba83a2="" className="user-level-rules-view__row-actions">
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-864ba83a2': '',
                                    variant: 'ghost',
                                    size: 'sm',
                                    className: 'btn btn-ghost btn-sm',
                                    type: 'button',
                                    title: $.t('admin.users.levels.members'),
                                    'aria-label': $.t('admin.users.levels.members'),
                                    onClick: () => {
                                      $.membersRule = rule
                                    },
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-864ba83a2': '', name: 'users', size: 'sm' })}
                                    />
                                  }
                                </LiquidButton>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-864ba83a2': '',
                                    variant: 'ghost',
                                    size: 'sm',
                                    className: 'btn btn-ghost btn-sm',
                                    type: 'button',
                                    disabled: rule.is_default || !rule.enabled || $.saving,
                                    title: $.t('admin.users.levels.setDefault'),
                                    'aria-label': $.t('admin.users.levels.setDefault'),
                                    onClick: () => {
                                      $.makeDefault(rule)
                                    },
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({
                                        'data-s-864ba83a2': '',
                                        name: 'checkCircle',
                                        size: 'sm',
                                      })}
                                    />
                                  }
                                </LiquidButton>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-864ba83a2': '',
                                    variant: 'ghost',
                                    size: 'sm',
                                    className: 'btn btn-ghost btn-sm',
                                    type: 'button',
                                    'aria-label': $.t('common.edit'),
                                    onClick: () => {
                                      $.beginEdit(rule)
                                    },
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-864ba83a2': '', name: 'edit', size: 'sm' })}
                                    />
                                  }
                                </LiquidButton>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-864ba83a2': '',
                                    variant: 'ghost',
                                    size: 'sm',
                                    className: 'btn btn-ghost btn-sm user-level-rules-view__delete',
                                    type: 'button',
                                    disabled:
                                      rule.is_default ||
                                      rule.assigned_user_count > 0 ||
                                      rule.reference_count > 0,
                                    title: $.t(
                                      rule.is_default
                                        ? 'admin.users.levels.defaultProtected'
                                        : rule.assigned_user_count > 0 || rule.reference_count > 0
                                          ? 'admin.users.levels.deleteReferenced'
                                          : 'common.delete',
                                    ),
                                    'aria-label': $.t('common.delete'),
                                    onClick: () => {
                                      $.removeRule(rule)
                                    },
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-864ba83a2': '', name: 'trash', size: 'sm' })}
                                    />
                                  }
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
          )}
        </section>
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-864ba83a2': '',
            show: $.editorOpen,
            title: $.editingID ? $.t('admin.users.levels.edit') : $.t('admin.users.levels.create'),
            width: 'extra-wide',
            onClose: $.closeEditor,
          })}
        >
          {
            <form
              {...ui.dom({
                'data-s-864ba83a2': '',
                className: 'user-level-rule-editor',
                onSubmit: ui.event(['prevent'], $.saveRule),
              })}
            >
              {
                <div data-s-864ba83a2="" className="user-level-rule-editor__meta">
                  {
                    <label data-s-864ba83a2="">
                      {<span data-s-864ba83a2="">{ui.text($.t('admin.users.levels.name'))}</span>}
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-864ba83a2': '',
                              className: 'input',
                              type: 'text',
                              maxLength: '100',
                              required: true,
                            },
                            ui.control(
                              'input',
                              'text',
                              $.draft.name,
                              ($next: any) => {
                                $.draft.name = $next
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
                    <label data-s-864ba83a2="">
                      {<span data-s-864ba83a2="">{ui.text($.t('admin.users.levels.window'))}</span>}
                      {
                        <Select
                          {...ui.props({
                            'data-s-864ba83a2': '',
                            options: $.windowDayOptions,
                            searchable: false,
                            modelValue: $.draft.window_days,
                            onUpdateModelValue: ($next: any) => {
                              $.draft.window_days = $next
                            },
                          })}
                        />
                      }
                    </label>
                  }
                  {
                    <label data-s-864ba83a2="" className="user-level-rule-editor__toggle">
                      {<span data-s-864ba83a2="">{ui.text($.t('admin.users.levels.status'))}</span>}
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-864ba83a2': '',
                              type: 'checkbox',
                              disabled: $.editingProtected,
                              title: $.editingProtected
                                ? $.t('admin.users.levels.inUseProtected')
                                : undefined,
                            },
                            ui.control(
                              'input',
                              'checkbox',
                              $.draft.enabled,
                              ($next: any) => {
                                $.draft.enabled = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }{' '}
                      {ui.text(
                        $.draft.enabled
                          ? $.t('admin.users.levels.enabled')
                          : $.t('admin.users.levels.disabled'),
                      )}
                    </label>
                  }
                </div>
              }
              {
                <div data-s-864ba83a2="" className="user-level-rule-editor__tiers-header">
                  {
                    <div data-s-864ba83a2="">
                      {<h4 data-s-864ba83a2="">{ui.text($.t('admin.users.levels.tiers'))}</h4>}
                      {<span data-s-864ba83a2="">{ui.text($.t('admin.users.levels.tierHint'))}</span>}
                    </div>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-864ba83a2': '',
                        variant: 'outline',
                        size: 'sm',
                        className: 'btn btn-secondary btn-sm',
                        type: 'button',
                        onClick: $.addTier,
                      })}
                    >
                      {<Icon {...ui.props({ 'data-s-864ba83a2': '', name: 'plus', size: 'sm' })} />}{' '}
                      {ui.text($.t('admin.users.levels.addTier'))}
                    </LiquidButton>
                  }
                </div>
              }
              {
                <div data-s-864ba83a2="" className="user-level-rule-editor__tiers">
                  {ui.list($.draft.tiers, (tier, index) => (
                    <article
                      key={tier.id || `new-${index}`}
                      data-s-864ba83a2=""
                      className="user-level-rule-editor__tier"
                    >
                      {
                        <div data-s-864ba83a2="" className="user-level-rule-editor__tier-order">
                          {ui.text(index + 1)}
                        </div>
                      }
                      {
                        <label data-s-864ba83a2="">
                          {<span data-s-864ba83a2="">{ui.text($.t('admin.users.levels.tierName'))}</span>}
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-864ba83a2': '',
                                  className: 'input',
                                  type: 'text',
                                  maxLength: '100',
                                  required: true,
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  tier.name,
                                  ($next: any) => {
                                    tier.name = $next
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
                        <label data-s-864ba83a2="">
                          {<span data-s-864ba83a2="">{ui.text($.t('admin.users.levels.minSpend'))}</span>}
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-864ba83a2': '',
                                  className: 'input',
                                  type: 'number',
                                  min: '0',
                                  step: '0.01',
                                  disabled: index === 0,
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  tier.min_spend,
                                  ($next: any) => {
                                    tier.min_spend = $next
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
                        <label data-s-864ba83a2="">
                          {<span data-s-864ba83a2="">{ui.text($.t('admin.users.levels.multiplier'))}</span>}
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-864ba83a2': '',
                                  className: 'input',
                                  type: 'number',
                                  min: '0.01',
                                  max: '100',
                                  step: '0.0001',
                                  placeholder: '-',
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  tier.default_multiplier,
                                  ($next: any) => {
                                    tier.default_multiplier = $next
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
                        <div data-s-864ba83a2="" className="user-level-rule-editor__tier-actions">
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-864ba83a2': '',
                                variant: 'ghost',
                                size: 'sm',
                                className: 'btn btn-ghost btn-sm',
                                type: 'button',
                                disabled: index === 0,
                                'aria-label': $.t('common.moveUp'),
                                onClick: () => {
                                  $.moveTier(index, -1)
                                },
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({ 'data-s-864ba83a2': '', name: 'chevronUp', size: 'sm' })}
                                />
                              }
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-864ba83a2': '',
                                variant: 'ghost',
                                size: 'sm',
                                className: 'btn btn-ghost btn-sm',
                                type: 'button',
                                disabled: index === $.draft.tiers.length - 1,
                                'aria-label': $.t('common.moveDown'),
                                onClick: () => {
                                  $.moveTier(index, 1)
                                },
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({ 'data-s-864ba83a2': '', name: 'chevronDown', size: 'sm' })}
                                />
                              }
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-864ba83a2': '',
                                variant: 'ghost',
                                size: 'sm',
                                className: 'btn btn-ghost btn-sm user-level-rules-view__delete',
                                type: 'button',
                                disabled: index === 0,
                                'aria-label': $.t('common.delete'),
                                onClick: () => {
                                  $.removeTier(index)
                                },
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-864ba83a2': '', name: 'trash', size: 'sm' })} />}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </article>
                  ))}
                </div>
              }
              {
                <div data-s-864ba83a2="" className="user-level-rule-editor__footer">
                  {$.editorError ? (
                    <span data-s-864ba83a2="" className="user-level-rule-editor__error">
                      {ui.text($.editorError)}
                    </span>
                  ) : null}
                  {
                    <div data-s-864ba83a2="">
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-864ba83a2': '',
                            variant: 'ghost',
                            className: 'btn btn-ghost',
                            type: 'button',
                            onClick: $.closeEditor,
                          })}
                        >
                          {ui.text($.t('common.cancel'))}
                        </LiquidButton>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-864ba83a2': '',
                            className: 'btn btn-primary',
                            type: 'submit',
                            disabled: $.saving,
                          })}
                        >
                          {$.saving ? (
                            <Icon
                              {...ui.props({
                                'data-s-864ba83a2': '',
                                name: 'refresh',
                                size: 'sm',
                                className: 'is-spinning',
                              })}
                            />
                          ) : null}{' '}
                          {ui.text($.saving ? $.t('common.saving') : $.t('common.save'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                </div>
              }
            </form>
          }
        </BaseDialog>
      }
      {
        <LevelRuleMembersDialog
          {...ui.props({
            'data-s-864ba83a2': '',
            rule: $.membersRule,
            rules: $.rules,
            onClose: () => {
              $.membersRule = null
            },
            onChanged: $.load,
          })}
        />
      }
    </AppLayout>
  )
})
