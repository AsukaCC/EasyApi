import { LiquidButton } from '@/components/liquid'
import { computed, onMounted, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import type {
  AdminGroup,
  AnnouncementTargeting,
  AnnouncementCondition,
  AnnouncementConditionGroup,
  AnnouncementConditionType,
  AnnouncementOperator,
} from '@/types'
import Select from '@/components/common/Select'
import GroupSelector from '@/components/common/GroupSelector'
import Icon from '@/components/icons/Icon'
import OpenAIFastPolicyUserSelector from '@/views/admin/settings/OpenAIFastPolicyUserSelector'
import { adminAPI } from '@/api'
import type { UserLevelRule } from '@/api/admin/users'
import './AnnouncementTargetingEditor.css'

import * as ui from '@/ui/view'

export default ui.view(
  'AnnouncementTargetingEditor',
  ['modelValue', 'groups'],
  ['onUpdateModelValue'],
  [],
  (ctx) => {
    const { t } = useI18n()

    const props = ctx.inputs<{
      modelValue: AnnouncementTargeting
      groups: AdminGroup[]
    }>()

    const emit = ctx.events<{
      (e: 'update:modelValue', value: AnnouncementTargeting): void
    }>()

    const anyOf = computed(() => props.modelValue?.any_of ?? [])

    type Mode = 'all' | 'custom'
    const mode = computed<Mode>(() => (anyOf.value.length === 0 ? 'all' : 'custom'))

    const conditionTypeOptions = computed(() => [
      { value: 'subscription', label: t('admin.announcements.form.conditionSubscription') },
      { value: 'balance', label: t('admin.announcements.form.conditionBalance') },
      { value: 'user', label: t('admin.announcements.form.conditionUser') },
      { value: 'level', label: t('admin.announcements.form.conditionLevel') },
    ])

    const levelRules = ref<UserLevelRule[]>([])
    const userLevelOptions = computed(() =>
      levelRules.value.flatMap((rule) =>
        (rule.tiers || [])
          .slice()
          .sort((a, b) => a.sort_order - b.sort_order)
          .map((tier) => ({ value: tier.id, label: `${rule.name} / ${tier.name}` })),
      ),
    )

    async function loadLevelRules() {
      try {
        levelRules.value = await adminAPI.users.listLevelRules()
      } catch {
        levelRules.value = []
      }
    }

    onMounted(() => {
      void loadLevelRules()
    })

    const balanceOperatorOptions = computed(() => [
      { value: 'gt', label: t('admin.announcements.operators.gt') },
      { value: 'gte', label: t('admin.announcements.operators.gte') },
      { value: 'lt', label: t('admin.announcements.operators.lt') },
      { value: 'lte', label: t('admin.announcements.operators.lte') },
      { value: 'eq', label: t('admin.announcements.operators.eq') },
    ])

    function setMode(next: Mode) {
      if (next === 'all') {
        emit('update:modelValue', { any_of: [] })
        return
      }
      if (anyOf.value.length === 0) {
        emit('update:modelValue', { any_of: [{ all_of: [defaultSubscriptionCondition()] }] })
      }
    }

    function defaultSubscriptionCondition(): AnnouncementCondition {
      return {
        type: 'subscription' as AnnouncementConditionType,
        operator: 'in' as AnnouncementOperator,
        group_ids: [],
      }
    }

    function defaultBalanceCondition(): AnnouncementCondition {
      return {
        type: 'balance' as AnnouncementConditionType,
        operator: 'gte' as AnnouncementOperator,
        value: 0,
      }
    }

    function defaultUserCondition(): AnnouncementCondition {
      return {
        type: 'user' as AnnouncementConditionType,
        operator: 'in' as AnnouncementOperator,
        user_ids: [],
      }
    }

    function defaultLevelCondition(): AnnouncementCondition {
      return {
        type: 'level' as AnnouncementConditionType,
        operator: 'in' as AnnouncementOperator,
        level_tier_ids: [],
      }
    }

    type TargetingDraft = {
      any_of: AnnouncementConditionGroup[]
    }

    function updateTargeting(mutator: (draft: TargetingDraft) => void) {
      const draft: TargetingDraft = JSON.parse(JSON.stringify(props.modelValue ?? { any_of: [] }))
      if (!draft.any_of) draft.any_of = []
      mutator(draft)
      emit('update:modelValue', draft)
    }

    function addOrGroup() {
      updateTargeting((draft) => {
        if (draft.any_of.length >= 50) return
        draft.any_of.push({ all_of: [defaultSubscriptionCondition()] })
      })
    }

    function removeOrGroup(groupIndex: number) {
      updateTargeting((draft) => {
        draft.any_of.splice(groupIndex, 1)
      })
    }

    function addAndCondition(groupIndex: number) {
      updateTargeting((draft) => {
        const group = draft.any_of[groupIndex]
        if (!group.all_of) group.all_of = []
        if (group.all_of.length >= 50) return
        group.all_of.push(defaultSubscriptionCondition())
      })
    }

    function removeAndCondition(groupIndex: number, condIndex: number) {
      updateTargeting((draft) => {
        const group = draft.any_of[groupIndex]
        if (!group?.all_of) return
        group.all_of.splice(condIndex, 1)
      })
    }

    function setConditionType(groupIndex: number, condIndex: number, nextType: AnnouncementConditionType) {
      updateTargeting((draft) => {
        const group = draft.any_of[groupIndex]
        if (!group?.all_of) return

        if (nextType === 'subscription') {
          group.all_of[condIndex] = defaultSubscriptionCondition()
        } else if (nextType === 'balance') {
          group.all_of[condIndex] = defaultBalanceCondition()
        } else if (nextType === 'user') {
          group.all_of[condIndex] = defaultUserCondition()
        } else {
          group.all_of[condIndex] = defaultLevelCondition()
        }
      })
    }

    function setUserIDs(groupIndex: number, condIndex: number, userIDs: string[]) {
      updateTargeting((draft) => {
        const condition = draft.any_of[groupIndex]?.all_of?.[condIndex]
        if (!condition) return
        condition.user_ids = [...new Set(userIDs.filter(Boolean))]
        condition.operator = 'in'
      })
    }

    function setLevelTierID(groupIndex: number, condIndex: number, tierID: string, checked: boolean) {
      updateTargeting((draft) => {
        const condition = draft.any_of[groupIndex]?.all_of?.[condIndex]
        if (!condition) return
        const tierIDs = new Set(condition.level_tier_ids ?? [])
        if (checked) tierIDs.add(tierID)
        else tierIDs.delete(tierID)
        condition.level_tier_ids = Array.from(tierIDs).sort()
        delete condition.levels
        condition.operator = 'in'
      })
    }

    function setOperator(groupIndex: number, condIndex: number, op: AnnouncementOperator) {
      updateTargeting((draft) => {
        const group = draft.any_of[groupIndex]
        if (!group?.all_of) return

        const cond = group.all_of[condIndex]
        if (!cond) return

        cond.operator = op
      })
    }

    function setBalanceValue(groupIndex: number, condIndex: number, raw: string) {
      const n = raw === '' ? 0 : Number(raw)
      updateTargeting((draft) => {
        const group = draft.any_of[groupIndex]
        if (!group?.all_of) return

        const cond = group.all_of[condIndex]
        if (!cond) return

        cond.value = Number.isFinite(n) ? n : 0
      })
    }

    // Keep group_ids selection in a parallel reactive map for each condition editor.
    // Then we mirror it back to targeting.group_ids via a watcher.
    const subscriptionSelections = reactive<Record<number, Record<number, string[]>>>({})

    function ensureSelectionPath(groupIndex: number, condIndex: number) {
      if (!subscriptionSelections[groupIndex]) subscriptionSelections[groupIndex] = {}
      if (!subscriptionSelections[groupIndex][condIndex]) subscriptionSelections[groupIndex][condIndex] = []
    }

    // Sync from modelValue to subscriptionSelections (one-way: model -> local state)
    watch(
      () => props.modelValue,
      (v) => {
        const groups = v?.any_of ?? []
        for (let gi = 0; gi < groups.length; gi++) {
          const allOf = groups[gi]?.all_of ?? []
          for (let ci = 0; ci < allOf.length; ci++) {
            const c = allOf[ci]
            if (c?.type === 'subscription') {
              ensureSelectionPath(gi, ci)
              // Only update if different to avoid triggering unnecessary updates
              const newIds = (c.group_ids ?? []).slice()
              const currentIds = subscriptionSelections[gi]?.[ci] ?? []
              if (JSON.stringify(newIds.sort()) !== JSON.stringify(currentIds.sort())) {
                subscriptionSelections[gi][ci] = newIds
              }
            }
          }
        }
      },
      { immediate: true },
    )

    // Sync from subscriptionSelections to modelValue (one-way: local state -> model)
    // Use a debounced approach to avoid infinite loops
    let syncTimeout: ReturnType<typeof setTimeout> | null = null
    watch(
      () => subscriptionSelections,
      () => {
        // Debounce the sync to avoid rapid fire updates
        if (syncTimeout) clearTimeout(syncTimeout)

        syncTimeout = setTimeout(() => {
          // Build the new targeting state
          const newTargeting: TargetingDraft = JSON.parse(JSON.stringify(props.modelValue ?? { any_of: [] }))
          if (!newTargeting.any_of) newTargeting.any_of = []

          const groups = newTargeting.any_of ?? []
          for (let gi = 0; gi < groups.length; gi++) {
            const allOf = groups[gi]?.all_of ?? []
            for (let ci = 0; ci < allOf.length; ci++) {
              const c = allOf[ci]
              if (c?.type === 'subscription') {
                ensureSelectionPath(gi, ci)
                c.operator = 'in' as AnnouncementOperator
                c.group_ids = (subscriptionSelections[gi]?.[ci] ?? []).slice()
              }
            }
          }

          // Only emit if there's an actual change (deep comparison)
          if (JSON.stringify(props.modelValue) !== JSON.stringify(newTargeting)) {
            emit('update:modelValue', newTargeting)
          }
        }, 0)
      },
      { deep: true },
    )

    const validationError = computed(() => {
      if (mode.value !== 'custom') return ''

      const groups = anyOf.value
      if (groups.length === 0) return t('admin.announcements.form.addOrGroup')

      if (groups.length > 50) return 'any_of > 50'

      for (const g of groups) {
        const allOf = g?.all_of ?? []
        if (allOf.length === 0) return t('admin.announcements.form.addAndCondition')
        if (allOf.length > 50) return 'all_of > 50'

        for (const c of allOf) {
          if (c.type === 'subscription') {
            if (!c.group_ids || c.group_ids.length === 0) return t('admin.announcements.form.selectPackages')
          }
          if (c.type === 'user') {
            if (!c.user_ids || c.user_ids.length === 0) return t('admin.announcements.form.selectUsers')
          }
          if (c.type === 'level') {
            if (!c.level_tier_ids || c.level_tier_ids.length === 0)
              return t('admin.announcements.form.selectLevels')
          }
        }
      }

      return ''
    })

    const $ = ui.bindings({
      t,
      mode,
      setMode,
      anyOf,
      addOrGroup,
      removeOrGroup,
      conditionTypeOptions,
      setConditionType,
      subscriptionSelections,
      setUserIDs,
      userLevelOptions,
      setLevelTierID,
      balanceOperatorOptions,
      setOperator,
      setBalanceValue,
      removeAndCondition,
      addAndCondition,
      validationError,
    })
    return () => (
      <div
        data-s-be63728d2=""
        className="components-admin-announcements-announcement-targeting-editor__panel"
      >
        {
          <div
            data-s-be63728d2=""
            className="components-admin-announcements-announcement-targeting-editor__panel-2"
          >
            {
              <div data-s-be63728d2="">
                {
                  <div
                    data-s-be63728d2=""
                    className="components-admin-announcements-announcement-targeting-editor__panel-3"
                  >
                    {ui.text($.t('admin.announcements.form.targetingMode'))}
                  </div>
                }
                {
                  <div
                    data-s-be63728d2=""
                    className="components-admin-announcements-announcement-targeting-editor__panel-4"
                  >
                    {ui.text(
                      $.mode === 'all'
                        ? $.t('admin.announcements.form.targetingAll')
                        : $.t('admin.announcements.form.targetingCustom'),
                    )}
                  </div>
                }
              </div>
            }
            {
              <div
                data-s-be63728d2=""
                className="components-admin-announcements-announcement-targeting-editor__panel-5"
              >
                {
                  <label
                    data-s-be63728d2=""
                    className="components-admin-announcements-announcement-targeting-editor__label"
                  >
                    {
                      <input
                        {...ui.dom({
                          'data-s-be63728d2': '',
                          type: 'radio',
                          name: 'announcement-targeting-mode',
                          value: 'all',
                          checked: $.mode === 'all',
                          onNativeChange: () => {
                            $.setMode('all')
                          },
                          className: 'components-admin-announcements-announcement-targeting-editor__field',
                        })}
                      />
                    }{' '}
                    {ui.text($.t('admin.announcements.form.targetingAll'))}
                  </label>
                }
                {
                  <label
                    data-s-be63728d2=""
                    className="components-admin-announcements-announcement-targeting-editor__label"
                  >
                    {
                      <input
                        {...ui.dom({
                          'data-s-be63728d2': '',
                          type: 'radio',
                          name: 'announcement-targeting-mode',
                          value: 'custom',
                          checked: $.mode === 'custom',
                          onNativeChange: () => {
                            $.setMode('custom')
                          },
                          className: 'components-admin-announcements-announcement-targeting-editor__field',
                        })}
                      />
                    }{' '}
                    {ui.text($.t('admin.announcements.form.targetingCustom'))}
                  </label>
                }
              </div>
            }
          </div>
        }
        {$.mode === 'custom' ? (
          <div
            data-s-be63728d2=""
            className="components-admin-announcements-announcement-targeting-editor__panel-6"
          >
            {
              <div
                data-s-be63728d2=""
                className="components-admin-announcements-announcement-targeting-editor__panel-7"
              >
                {
                  <div
                    data-s-be63728d2=""
                    className="components-admin-announcements-announcement-targeting-editor__panel-3"
                  >
                    {' OR '}
                    {
                      <span
                        data-s-be63728d2=""
                        className="components-admin-announcements-announcement-targeting-editor__text"
                      >
                        {' ('}
                        {ui.text($.anyOf.length)}
                        {'/50) '}
                      </span>
                    }
                  </div>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-be63728d2': '',
                      variant: 'outline',
                      type: 'button',
                      className: 'btn btn-secondary',
                      disabled: $.anyOf.length >= 50,
                      onClick: $.addOrGroup,
                    })}
                  >
                    {
                      <Icon
                        {...ui.props({
                          'data-s-be63728d2': '',
                          name: 'plus',
                          size: 'sm',
                          className: 'components-admin-announcements-announcement-targeting-editor__icon',
                        })}
                      />
                    }{' '}
                    {ui.text($.t('admin.announcements.form.addOrGroup'))}
                  </LiquidButton>
                }
              </div>
            }
            {$.anyOf.length === 0 ? (
              <div
                data-s-be63728d2=""
                className="components-admin-announcements-announcement-targeting-editor__panel-8"
              >
                {ui.text($.t('admin.announcements.form.targetingCustom'))}
                {': '}
                {ui.text($.t('admin.announcements.form.addOrGroup'))}
              </div>
            ) : null}
            {ui.list($.anyOf, (group, groupIndex) => (
              <div
                key={groupIndex}
                data-s-be63728d2=""
                className="components-admin-announcements-announcement-targeting-editor__panel-9"
              >
                {
                  <div
                    data-s-be63728d2=""
                    className="components-admin-announcements-announcement-targeting-editor__panel-10"
                  >
                    {
                      <div
                        data-s-be63728d2=""
                        className="components-admin-announcements-announcement-targeting-editor__panel-11"
                      >
                        {
                          <div
                            data-s-be63728d2=""
                            className="components-admin-announcements-announcement-targeting-editor__panel-3"
                          >
                            {ui.text($.t('admin.announcements.form.targetingCustom'))}
                            {' #'}
                            {ui.text(groupIndex + 1)}{' '}
                            {
                              <span
                                data-s-be63728d2=""
                                className="components-admin-announcements-announcement-targeting-editor__text-2"
                              >
                                {'AND ('}
                                {ui.text(group.all_of?.length || 0)}
                                {'/50)'}
                              </span>
                            }
                          </div>
                        }
                        {
                          <div
                            data-s-be63728d2=""
                            className="components-admin-announcements-announcement-targeting-editor__panel-4"
                          >
                            {ui.text($.t('admin.announcements.form.addAndCondition'))}
                          </div>
                        }
                      </div>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-be63728d2': '',
                          variant: 'outline',
                          type: 'button',
                          className: 'btn btn-secondary',
                          onClick: () => {
                            $.removeOrGroup(groupIndex)
                          },
                        })}
                      >
                        {
                          <Icon
                            {...ui.props({
                              'data-s-be63728d2': '',
                              name: 'trash',
                              size: 'sm',
                              className: 'components-admin-announcements-announcement-targeting-editor__icon',
                            })}
                          />
                        }{' '}
                        {ui.text($.t('common.delete'))}
                      </LiquidButton>
                    }
                  </div>
                }
                {
                  <div
                    data-s-be63728d2=""
                    className="components-admin-announcements-announcement-targeting-editor__panel-12"
                  >
                    {ui.list(group.all_of || [], (cond, condIndex) => (
                      <div
                        key={condIndex}
                        data-s-be63728d2=""
                        className="components-admin-announcements-announcement-targeting-editor__panel-13"
                      >
                        {
                          <div
                            data-s-be63728d2=""
                            className="components-admin-announcements-announcement-targeting-editor__panel-14"
                          >
                            {
                              <div
                                data-s-be63728d2=""
                                className="components-admin-announcements-announcement-targeting-editor__panel-15"
                              >
                                {
                                  <label data-s-be63728d2="" className="input-label">
                                    {ui.text($.t('admin.announcements.form.conditionType'))}
                                  </label>
                                }
                                {
                                  <Select
                                    {...ui.props({
                                      'data-s-be63728d2': '',
                                      modelValue: cond.type,
                                      options: $.conditionTypeOptions,
                                      onUpdateModelValue: (v: any) =>
                                        $.setConditionType(groupIndex, condIndex, v as any),
                                    })}
                                  />
                                }
                              </div>
                            }
                            {cond.type === 'subscription' ? (
                              <div
                                data-s-be63728d2=""
                                className="components-admin-announcements-announcement-targeting-editor__panel-16"
                              >
                                {
                                  <label data-s-be63728d2="" className="input-label">
                                    {ui.text($.t('admin.announcements.form.selectPackages'))}
                                  </label>
                                }
                                {
                                  <GroupSelector
                                    {...ui.props({
                                      'data-s-be63728d2': '',
                                      groups: ctx.props.groups,
                                      modelValue: $.subscriptionSelections[groupIndex][condIndex],
                                      onUpdateModelValue: ($next: any) => {
                                        $.subscriptionSelections[groupIndex][condIndex] = $next
                                      },
                                    })}
                                  />
                                }
                              </div>
                            ) : cond.type === 'user' ? (
                              <div
                                data-s-be63728d2=""
                                className="components-admin-announcements-announcement-targeting-editor__panel-16"
                              >
                                {
                                  <label data-s-be63728d2="" className="input-label">
                                    {ui.text($.t('admin.announcements.form.selectUsers'))}
                                  </label>
                                }
                                {
                                  <OpenAIFastPolicyUserSelector
                                    {...ui.props({
                                      'data-s-be63728d2': '',
                                      modelValue: cond.user_ids ?? [],
                                      onUpdateModelValue: (ids: string[]) =>
                                        $.setUserIDs(groupIndex, condIndex, ids),
                                    })}
                                  />
                                }
                              </div>
                            ) : cond.type === 'level' ? (
                              <div
                                data-s-be63728d2=""
                                className="components-admin-announcements-announcement-targeting-editor__panel-16"
                              >
                                {
                                  <label data-s-be63728d2="" className="input-label">
                                    {ui.text($.t('admin.announcements.form.selectLevels'))}
                                  </label>
                                }
                                {
                                  <div
                                    data-s-be63728d2=""
                                    className="components-admin-announcements-announcement-targeting-editor__levels"
                                  >
                                    {ui.list($.userLevelOptions, (tier) => (
                                      <label
                                        key={tier.value}
                                        data-s-be63728d2=""
                                        className="components-admin-announcements-announcement-targeting-editor__level"
                                      >
                                        {
                                          <input
                                            {...ui.dom({
                                              'data-s-be63728d2': '',
                                              type: 'checkbox',
                                              checked: cond.level_tier_ids?.includes(tier.value),
                                              onNativeChange: ($event: any) => {
                                                $.setLevelTierID(
                                                  groupIndex,
                                                  condIndex,
                                                  tier.value,
                                                  ($event.target as HTMLInputElement).checked,
                                                )
                                              },
                                            })}
                                          />
                                        }{' '}
                                        {ui.text(tier.label)}
                                      </label>
                                    ))}
                                  </div>
                                }
                              </div>
                            ) : (
                              <div
                                data-s-be63728d2=""
                                className="components-admin-announcements-announcement-targeting-editor__panel-17"
                              >
                                {
                                  <div
                                    data-s-be63728d2=""
                                    className="components-admin-announcements-announcement-targeting-editor__panel-18"
                                  >
                                    {
                                      <label data-s-be63728d2="" className="input-label">
                                        {ui.text($.t('admin.announcements.form.operator'))}
                                      </label>
                                    }
                                    {
                                      <Select
                                        {...ui.props({
                                          'data-s-be63728d2': '',
                                          modelValue: cond.operator,
                                          options: $.balanceOperatorOptions,
                                          onUpdateModelValue: (v: any) =>
                                            $.setOperator(groupIndex, condIndex, v as any),
                                        })}
                                      />
                                    }
                                  </div>
                                }
                                {
                                  <div
                                    data-s-be63728d2=""
                                    className="components-admin-announcements-announcement-targeting-editor__panel-19"
                                  >
                                    {
                                      <label data-s-be63728d2="" className="input-label">
                                        {ui.text($.t('admin.announcements.form.balanceValue'))}
                                      </label>
                                    }
                                    {
                                      <input
                                        {...ui.dom({
                                          'data-s-be63728d2': '',
                                          value: String(cond.value ?? ''),
                                          type: 'number',
                                          step: 'any',
                                          className: 'input',
                                          onInput: (e: React.ChangeEvent<HTMLInputElement>) =>
                                            $.setBalanceValue(
                                              groupIndex,
                                              condIndex,
                                              (e.target as HTMLInputElement).value,
                                            ),
                                        })}
                                      />
                                    }
                                  </div>
                                }
                              </div>
                            )}
                            {
                              <div
                                data-s-be63728d2=""
                                className="components-admin-announcements-announcement-targeting-editor__panel-20"
                              >
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      'data-s-be63728d2': '',
                                      variant: 'outline',
                                      type: 'button',
                                      className: 'btn btn-secondary',
                                      onClick: () => {
                                        $.removeAndCondition(groupIndex, condIndex)
                                      },
                                    })}
                                  >
                                    {
                                      <Icon
                                        {...ui.props({
                                          'data-s-be63728d2': '',
                                          name: 'trash',
                                          size: 'sm',
                                          className:
                                            'components-admin-announcements-announcement-targeting-editor__icon',
                                        })}
                                      />
                                    }{' '}
                                    {ui.text($.t('common.delete'))}
                                  </LiquidButton>
                                }
                              </div>
                            }
                          </div>
                        }
                      </div>
                    ))}
                    {
                      <div
                        data-s-be63728d2=""
                        className="components-admin-announcements-announcement-targeting-editor__panel-20"
                      >
                        {
                          <LiquidButton
                            {...ui.props({
                              'data-s-be63728d2': '',
                              variant: 'outline',
                              type: 'button',
                              className: 'btn btn-secondary',
                              disabled: (group.all_of?.length || 0) >= 50,
                              onClick: () => {
                                $.addAndCondition(groupIndex)
                              },
                            })}
                          >
                            {
                              <Icon
                                {...ui.props({
                                  'data-s-be63728d2': '',
                                  name: 'plus',
                                  size: 'sm',
                                  className:
                                    'components-admin-announcements-announcement-targeting-editor__icon',
                                })}
                              />
                            }{' '}
                            {ui.text($.t('admin.announcements.form.addAndCondition'))}
                          </LiquidButton>
                        }
                      </div>
                    }
                  </div>
                }
              </div>
            ))}
            {$.validationError ? (
              <div
                data-s-be63728d2=""
                className="components-admin-announcements-announcement-targeting-editor__panel-21"
              >
                {ui.text($.validationError)}
              </div>
            ) : null}
          </div>
        ) : null}
      </div>
    )
  },
)
