import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { Account } from '@/types'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import { queryClaudeResetCredits, redeemClaudeResetCredit } from '@/api/admin/accounts'
import './ClaudeResetCreditsCell.css'

import * as ui from '@/ui/view'

export default ui.view('ClaudeResetCreditsCell', ['account'], [], [], (ctx) => {
  const props = ctx.inputs<{ account: Account }>()
  const { t } = useI18n()
  const data = ref<Awaited<ReturnType<typeof queryClaudeResetCredits>> | null>(null)
  const loading = ref(false)
  const redeeming = ref(false)
  const error = ref(false)
  const confirming = ref(false)
  const outcome = ref('')
  let confirmationKey = ''
  let generation = 0
  const visible = computed(() => props.account.platform === 'anthropic' && props.account.type === 'oauth')

  watch(
    () => props.account.id,
    () => {
      generation++
      data.value = null
      error.value = false
      outcome.value = ''
      confirming.value = false
      loading.value = false
      redeeming.value = false
      confirmationKey = ''
    },
  )

  async function load() {
    if (!visible.value || loading.value) return
    const current = generation
    loading.value = true
    error.value = false
    try {
      const result = await queryClaudeResetCredits(props.account.id)
      if (current === generation) data.value = result
    } catch {
      if (current === generation) error.value = true
    } finally {
      if (current === generation) loading.value = false
    }
  }

  async function redeem() {
    confirming.value = false
    if (!data.value || redeeming.value) return
    const current = generation
    redeeming.value = true
    error.value = false
    // Reuse the confirmation after transport failures to avoid consuming another grant.
    confirmationKey ||= crypto.randomUUID()
    try {
      const result = await redeemClaudeResetCredit(props.account.id, confirmationKey)
      if (current !== generation) return
      const outcomes = ['reset', 'already_used', 'not_limited', 'cooldown', 'ineligible', 'unknown']
      outcome.value = outcomes.includes(result.outcome) ? result.outcome : 'unknown'
      if (result.outcome !== 'unknown') confirmationKey = ''
      if (result.credits) data.value = result.credits
      await load()
    } catch {
      if (current === generation) error.value = true
    } finally {
      if (current === generation) redeeming.value = false
    }
  }

  const $ = ui.bindings({ loading, redeeming, load, t, data, confirming, error, outcome, redeem, visible })
  return () =>
    $.visible ? (
      <div data-s-7302c4321="" className="claude-reset">
        {
          <LiquidButton
            {...ui.props({
              'data-s-7302c4321': '',
              variant: 'outline',
              type: 'button',
              className: 'btn btn-secondary',
              disabled: $.loading || $.redeeming,
              onClick: $.load,
            })}
          >
            {ui.text(
              $.loading ? $.t('admin.accounts.claudeReset.loading') : $.t('admin.accounts.claudeReset.query'),
            )}
          </LiquidButton>
        }
        {$.data ? (
          <span data-s-7302c4321="">
            {ui.text(
              $.t('admin.accounts.claudeReset.count', {
                count: $.data.available_count,
              }),
            )}
          </span>
        ) : null}
        {$.data?.credits.some((credit) => credit.redeemable) ? (
          <LiquidButton
            {...ui.props({
              'data-s-7302c4321': '',
              variant: 'outline',
              type: 'button',
              className: 'btn btn-secondary',
              disabled: $.redeeming || $.loading,
              onClick: () => {
                $.confirming = true
              },
            })}
          >
            {ui.text(
              $.redeeming
                ? $.t('admin.accounts.claudeReset.redeeming')
                : $.t('admin.accounts.claudeReset.reset'),
            )}
          </LiquidButton>
        ) : null}
        {$.error ? (
          <span data-s-7302c4321="" role="alert">
            {ui.text($.t('admin.accounts.claudeReset.unavailable'))}
          </span>
        ) : null}
        {$.outcome ? (
          <span data-s-7302c4321="" role="status">
            {ui.text($.t(`admin.accounts.claudeReset.outcomes.${$.outcome}`))}
          </span>
        ) : null}
        {
          <ConfirmDialog
            {...ui.props({
              'data-s-7302c4321': '',
              show: $.confirming,
              title: $.t('admin.accounts.claudeReset.reset'),
              message: $.t('admin.accounts.claudeReset.confirm'),
              onConfirm: $.redeem,
              onCancel: () => {
                $.confirming = false
              },
            })}
          />
        }
      </div>
    ) : null
})
