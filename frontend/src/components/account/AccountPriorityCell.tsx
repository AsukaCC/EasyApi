import { LiquidButton, LiquidInput } from '@/components/liquid'
import Icon from '@/components/icons/Icon'
import { computed, nextTick, onBeforeUnmount, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { update as updateAccount } from '@/api/admin/accounts'
import { extractApiErrorMessage } from '@/utils/apiError'
import type { Account } from '@/types'
import './AccountPriorityCell.css'

import * as ui from '@/ui/view'

export default ui.view('AccountPriorityCell', ['account'], ['onUpdated', 'onError'], [], (ctx) => {
  const MIN_PRIORITY = 1
  const MAX_PRIORITY = 9999
  // 连续点击时合并为一次保存，避免每次 +/- 都打一次接口
  const SAVE_DEBOUNCE_MS = 450

  const props = ctx.inputs<{ account: Account }>()
  const emit = ctx.events<{
    (e: 'updated', account: Account): void
    (e: 'error', message: string): void
  }>()

  const { t } = useI18n()

  const draft = ref(props.account.priority)
  const saving = ref(false)
  const editing = ref(false)
  const inputValue = ref('')
  const inputRef = ref<HTMLInputElement | null>(null)
  let saveTimer: ReturnType<typeof setTimeout> | null = null

  const dirty = computed(() => draft.value !== props.account.priority)

  watch(
    () => props.account.priority,
    (next) => {
      if (!saving.value && !saveTimer && !editing.value) draft.value = next
    },
  )

  const clamp = (value: number) => Math.min(MAX_PRIORITY, Math.max(MIN_PRIORITY, Math.round(value)))

  const clearTimer = () => {
    if (saveTimer) {
      clearTimeout(saveTimer)
      saveTimer = null
    }
  }

  const save = async () => {
    clearTimer()
    const target = draft.value
    if (target === props.account.priority) return
    saving.value = true
    try {
      const updated = await updateAccount(props.account.id, { priority: target })
      emit('updated', updated)
    } catch (error) {
      draft.value = props.account.priority
      emit('error', extractApiErrorMessage(error, t('admin.accounts.priorityQuick.failed')))
    } finally {
      saving.value = false
    }
  }

  const scheduleSave = () => {
    clearTimer()
    saveTimer = setTimeout(() => void save(), SAVE_DEBOUNCE_MS)
  }

  const step = (delta: number) => {
    if (saving.value) return
    const next = clamp(draft.value + delta)
    if (next === draft.value) return
    draft.value = next
    scheduleSave()
  }

  const startEditing = async () => {
    if (saving.value) return
    clearTimer()
    inputValue.value = String(draft.value)
    editing.value = true
    await nextTick()
    inputRef.value?.focus()
    inputRef.value?.select()
  }

  const nudgeInput = (delta: number) => {
    const current = Number.parseInt(inputValue.value, 10)
    inputValue.value = String(clamp((Number.isFinite(current) ? current : draft.value) + delta))
  }

  const commitInput = () => {
    if (!editing.value) return
    editing.value = false
    const parsed = Number.parseInt(inputValue.value.trim(), 10)
    if (Number.isFinite(parsed)) draft.value = clamp(parsed)
    void save()
  }

  const cancelInput = () => {
    editing.value = false
    if (!saving.value) draft.value = props.account.priority
  }

  onBeforeUnmount(() => {
    // 卸载前把还没发出的改动落库，避免翻页/刷新时丢失
    if (saveTimer) void save()
  })

  const $ = ui.bindings({
    editing,
    dirty,
    saving,
    draft,
    MIN_PRIORITY,
    t,
    step,
    commitInput,
    cancelInput,
    nudgeInput,
    inputValue,
    startEditing,
    MAX_PRIORITY,
  })
  return () => (
    <div
      {...ui.dom({
        'data-s-868c48869': '',
        className: [
          'priority-cell',
          {
            'priority-cell--dirty': $.editing || $.dirty,
          },
        ],
        'data-testid': 'account-priority-cell',
        'aria-busy': $.saving,
      })}
    >
      {
        <LiquidButton
          {...ui.props({
            'data-s-868c48869': '',
            variant: 'ghost',
            type: 'button',
            disabled: $.saving || $.draft <= $.MIN_PRIORITY,
            title: $.t('admin.accounts.priorityQuick.raise'),
            'aria-label': $.t('admin.accounts.priorityQuick.raise'),
            'data-testid': 'account-priority-decrement',
            onClick: () => {
              $.step(-1)
            },
          })}
        >
          {<Icon {...ui.props({ 'data-s-868c48869': '', name: 'minus', size: 'xs' })} />}
        </LiquidButton>
      }
      {$.editing ? (
        <LiquidInput
          {...ui.dom(
            {
              'data-s-868c48869': '',
              ref: ctx.attach('inputRef', inputRef),
              inputMode: 'numeric',
              'aria-label': $.t('admin.accounts.columns.priority'),
              'data-testid': 'account-priority-input',
              onKeyDown: ui.chain(
                ui.chain(
                  ui.chain(
                    ui.event(['enter', 'prevent'], $.commitInput),
                    ui.event(['esc', 'prevent'], $.cancelInput),
                  ),
                  ui.event(['up', 'prevent'], () => {
                    $.nudgeInput(1)
                  }),
                ),
                ui.event(['down', 'prevent'], () => {
                  $.nudgeInput(-1)
                }),
              ),
              onBlur: $.commitInput,
            },
            ui.control(
              'input',
              '',
              $.inputValue,
              ($next: any) => {
                $.inputValue = $next
              },
              [],
              undefined,
            ),
          )}
        />
      ) : (
        <LiquidButton
          {...ui.props({
            'data-s-868c48869': '',
            variant: 'ghost',
            type: 'button',
            className: 'priority-cell__value',
            disabled: $.saving,
            title: $.t('admin.accounts.priorityQuick.editHint'),
            'data-testid': 'account-priority-value',
            onClick: $.startEditing,
          })}
        >
          {ui.text($.draft)}{' '}
          {$.saving ? (
            <Icon
              {...ui.props({
                'data-s-868c48869': '',
                name: 'refresh',
                size: 'xs',
                'data-testid': 'account-priority-saving',
              })}
            />
          ) : null}
        </LiquidButton>
      )}
      {
        <LiquidButton
          {...ui.props({
            'data-s-868c48869': '',
            variant: 'ghost',
            type: 'button',
            disabled: $.saving || $.draft >= $.MAX_PRIORITY,
            title: $.t('admin.accounts.priorityQuick.lower'),
            'aria-label': $.t('admin.accounts.priorityQuick.lower'),
            'data-testid': 'account-priority-increment',
            onClick: () => {
              $.step(1)
            },
          })}
        >
          {<Icon {...ui.props({ 'data-s-868c48869': '', name: 'plus', size: 'xs' })} />}
        </LiquidButton>
      }
    </div>
  )
})
