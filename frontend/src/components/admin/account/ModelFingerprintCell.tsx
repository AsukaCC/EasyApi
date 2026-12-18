import { LiquidButton } from '@/components/liquid'
import { computed, ref, watchEffect } from '@/ui/state'
import { useI18n } from '@/i18n'
import { Icon } from '@/components/icons'
import type { Account } from '@/types'
import { isModelFingerprintPending, type ModelFingerprintSnapshot } from '@/api/admin/modelFingerprint'
import { useModelFingerprint, useModelFingerprintExpiry } from '@/composables/useModelFingerprint'
import ModelFingerprintResult from './ModelFingerprintResult'
import './ModelFingerprintCell.css'

import * as ui from '@/ui/view'

export default ui.view('ModelFingerprintCell', ['account'], ['onOpen', 'onUpdate'], [], (ctx) => {
  const props = ctx.inputs<{ account: Account }>()
  const emit = ctx.events<{
    open: [account: Account]
    update: [accountId: string, snapshot: ModelFingerprintSnapshot | null]
  }>()
  const { t } = useI18n()
  const saved = computed(() => props.account.extra?.model_fingerprint as ModelFingerprintSnapshot | undefined)
  const activeId = computed(() => (isModelFingerprintPending(saved.value) ? props.account.id : null))
  const { snapshot } = useModelFingerprint(activeId, (value) => emit('update', props.account.id, value))
  const displaySnapshot = useModelFingerprintExpiry(
    computed(() => snapshot.value || saved.value || null),
    () => emit('update', props.account.id, null),
  )

  // The last score may have failed before the account ran out of quota. Show
  // the current pause in the list without rewriting the test or its history.
  const quotaPaused = ref(false)
  watchEffect((onCleanup) => {
    const last = displaySnapshot.value
    const extra = props.account.extra
    quotaPaused.value = false
    if (
      props.account.platform !== 'openai' ||
      !extra ||
      last?.status !== 'failed' ||
      !['analysis_failed', 'analysis_timeout'].includes(last.error || '')
    )
      return
    const now = Date.now()
    let until = 0
    for (const window of ['5h', '7d'] as const) {
      if (!(Number(extra[`codex_${window}_used_percent`]) >= 100)) continue
      const reset = Date.parse(String(extra[`codex_${window}_reset_at`]))
      const seconds = Number(extra[`codex_${window}_reset_after_seconds`])
      const relative = Date.parse(String(extra.codex_usage_updated_at)) + seconds * 1000
      const end = Number.isFinite(reset)
        ? reset
        : seconds > 0 && Number.isFinite(relative)
          ? relative
          : Infinity
      until = Math.max(until, end)
    }
    if (until <= now) return
    quotaPaused.value = true
    if (Number.isFinite(until) && until - now <= 2147483647) {
      const timer = setTimeout(() => {
        quotaPaused.value = false
      }, until - now)
      onCleanup(() => clearTimeout(timer))
    }
  })

  const $ = ui.bindings({ t, emit, quotaPaused, displaySnapshot })
  return () => (
    <LiquidButton
      {...ui.props({
        'data-s-7461dee08': '',
        variant: 'ghost',
        type: 'button',
        className: 'fingerprint-cell',
        title: $.t('admin.accounts.fingerprint.title'),
        onClick: () => {
          $.emit('open', ctx.props.account)
        },
      })}
    >
      {$.quotaPaused ? (
        <span data-s-7461dee08="" className="fingerprint-empty" role="status">
          {ui.text($.t('admin.accounts.fingerprint.quotaPaused'))}
        </span>
      ) : $.displaySnapshot ? (
        <ModelFingerprintResult
          {...ui.props({ 'data-s-7461dee08': '', snapshot: $.displaySnapshot, compact: true })}
        />
      ) : (
        <span data-s-7461dee08="" className="fingerprint-empty">
          {<Icon {...ui.props({ 'data-s-7461dee08': '', name: 'chart', size: 'sm' })} />}
          {ui.text($.t('admin.accounts.fingerprint.notTested'))}
        </span>
      )}
    </LiquidButton>
  )
})
