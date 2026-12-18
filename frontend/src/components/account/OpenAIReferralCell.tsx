import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import BaseDialog from '@/components/common/BaseDialog'
import type { Account } from '@/types'
import type { OpenAIReferralEligibility } from '@/types/openaiReferrals'
import {
  refreshCodexCredits,
  refreshCodexReferrals,
  sendCodexReferral,
} from '@/api/admin/upstreamCapabilities'
import './OpenAIReferralCell.css'

import * as ui from '@/ui/view'

export default ui.view('OpenAIReferralCell', ['account'], ['onCreditsUpdated'], [], (ctx) => {
  const props = ctx.inputs<{ account: Account }>()
  type CreditsSnapshot = NonNullable<NonNullable<Account['extra']>['codex_credits_snapshot']>
  const emit = ctx.events<{ 'credits-updated': [snapshot: CreditsSnapshot] }>()
  const { t } = useI18n()
  const snapshot = ref<CreditsSnapshot>()
  const credits = computed(() => snapshot.value?.credits)
  const updatedAt = computed(() =>
    snapshot.value?.fetched_at
      ? `${t('upstreamUpdate.updated')}: ${new Date(snapshot.value.fetched_at * 1000).toLocaleString()}`
      : undefined,
  )
  const eligibility = ref<OpenAIReferralEligibility>()
  const busy = ref(false),
    open = ref(false),
    error = ref(''),
    email = ref(''),
    consent = ref(false),
    sent = ref(false),
    uncertain = ref(false)
  let epoch = 0
  watch(
    () => props.account.id,
    () => {
      epoch++
      snapshot.value = undefined
      eligibility.value = undefined
      busy.value = false
      open.value = false
      error.value = ''
      email.value = ''
      consent.value = false
      sent.value = false
      uncertain.value = false
    },
  )
  watch(
    () => [props.account.id, props.account.extra?.codex_credits_snapshot] as const,
    ([, cached]) => {
      if (cached && (!snapshot.value || cached.fetched_at >= snapshot.value.fetched_at))
        snapshot.value = cached
    },
    { immediate: true, deep: true },
  )
  async function queryCredits() {
    if (busy.value) return
    const current = ++epoch
    busy.value = true
    error.value = ''
    try {
      const value = await refreshCodexCredits(props.account.id)
      if (epoch === current) {
        snapshot.value = { credits: value.credits ?? null, fetched_at: value.fetched_at }
        emit('credits-updated', snapshot.value)
        if (value.credits_cache_persisted === false) error.value = t('upstreamUpdate.creditsCacheFailed')
      }
    } catch {
      if (epoch === current) error.value = t('upstreamUpdate.queryFailed')
    } finally {
      if (epoch === current) busy.value = false
    }
  }
  async function queryReferrals() {
    const current = ++epoch
    busy.value = true
    error.value = ''
    try {
      const value = await refreshCodexReferrals(props.account.id)
      if (epoch === current) eligibility.value = value.eligibility
    } catch {
      if (epoch === current) error.value = t('upstreamUpdate.queryFailed')
    } finally {
      if (epoch === current) busy.value = false
    }
  }
  async function send() {
    if (busy.value || uncertain.value || !consent.value || !eligibility.value) return
    const current = ++epoch
    busy.value = true
    error.value = ''
    sent.value = false
    try {
      const result = await sendCodexReferral(
        props.account.id,
        email.value.trim(),
        eligibility.value.program_id,
      )
      if (epoch === current) {
        sent.value = result.sent
        consent.value = false
        eligibility.value = result.eligibility
      }
    } catch {
      if (epoch === current) {
        uncertain.value = true
        error.value = t('upstreamUpdate.unknownSend')
      }
    } finally {
      if (epoch === current) busy.value = false
    }
  }

  const $ = ui.bindings({
    updatedAt,
    t,
    credits,
    busy,
    queryCredits,
    open,
    error,
    queryReferrals,
    eligibility,
    email,
    consent,
    sent,
    uncertain,
    send,
  })
  return () => (
    <div data-s-b61e61ed4="" className="codex-capabilities">
      {
        <div data-s-b61e61ed4="" className="codex-capabilities__row">
          {
            <span {...ui.dom({ 'data-s-b61e61ed4': '', title: $.updatedAt })}>
              {ui.text($.t('upstreamUpdate.credits'))}
              {': '}
              {ui.text(
                $.credits?.unlimited
                  ? $.t('upstreamUpdate.unlimited')
                  : ($.credits?.balance ?? $.t('upstreamUpdate.unknown')),
              )}
            </span>
          }
          {
            <LiquidButton
              {...ui.props({
                'data-s-b61e61ed4': '',
                variant: 'outline',
                type: 'button',
                className: 'btn btn-secondary btn-xs',
                disabled: $.busy,
                title: $.t('upstreamUpdate.refresh'),
                'aria-label': $.t('upstreamUpdate.refresh'),
                onClick: $.queryCredits,
              })}
            >
              {<Icon {...ui.props({ 'data-s-b61e61ed4': '', name: 'refresh', size: 'sm' })} />}
            </LiquidButton>
          }
          {!ctx.props.account.parent_account_id ? (
            <LiquidButton
              {...ui.props({
                'data-s-b61e61ed4': '',
                variant: 'outline',
                type: 'button',
                className: 'btn btn-secondary btn-xs',
                onClick: () => {
                  $.open = true
                },
              })}
            >
              {ui.text($.t('upstreamUpdate.invitations'))}
            </LiquidButton>
          ) : null}
        </div>
      }
      {$.error && !$.open ? (
        <p data-s-b61e61ed4="" role="alert">
          {ui.text($.error)}
        </p>
      ) : null}
      {
        <BaseDialog
          {...ui.props({
            'data-s-b61e61ed4': '',
            show: $.open,
            title: $.t('upstreamUpdate.invitations'),
            width: 'normal',
            onClose: () => {
              $.open = false
            },
          })}
        >
          {
            <div data-s-b61e61ed4="" className="codex-capabilities__dialog">
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-b61e61ed4': '',
                    variant: 'outline',
                    type: 'button',
                    className: 'btn btn-secondary',
                    disabled: $.busy,
                    onClick: $.queryReferrals,
                  })}
                >
                  {<Icon {...ui.props({ 'data-s-b61e61ed4': '', name: 'refresh', size: 'sm' })} />}
                  {ui.text($.t('upstreamUpdate.refresh'))}
                </LiquidButton>
              }
              {
                <p data-s-b61e61ed4="">
                  {ui.text($.t('upstreamUpdate.available'))}
                  {': '}
                  {ui.text($.eligibility?.available_invites ?? $.t('upstreamUpdate.unknown'))}
                </p>
              }
              {$.eligibility?.title ? <p data-s-b61e61ed4="">{ui.text($.eligibility.title)}</p> : null}
              {$.eligibility?.rules ? (
                <ul data-s-b61e61ed4="">
                  {ui.list($.eligibility.rules, (rule) => (
                    <li key={rule} data-s-b61e61ed4="">
                      {ui.text(rule)}
                    </li>
                  ))}
                </ul>
              ) : null}
              {
                <label data-s-b61e61ed4="">
                  {ui.text($.t('upstreamUpdate.recipient'))}
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-b61e61ed4': '',
                          className: 'input',
                          type: 'email',
                          autoComplete: 'off',
                          disabled: $.busy,
                        },
                        ui.control(
                          'input',
                          'email',
                          $.email,
                          ($next: any) => {
                            $.email = $next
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
                <label data-s-b61e61ed4="">
                  {
                    <input
                      {...ui.dom(
                        { 'data-s-b61e61ed4': '', type: 'checkbox', disabled: $.busy },
                        ui.control(
                          'input',
                          'checkbox',
                          $.consent,
                          ($next: any) => {
                            $.consent = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {ui.text($.t('upstreamUpdate.confirmConsent'))}
                </label>
              }
              {$.error ? (
                <p data-s-b61e61ed4="" role="alert">
                  {ui.text($.error)}
                </p>
              ) : null}
              {$.sent ? (
                <p data-s-b61e61ed4="" role="status">
                  {ui.text($.t('upstreamUpdate.sent'))}
                </p>
              ) : null}
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-b61e61ed4': '',
                    type: 'button',
                    className: 'btn btn-primary',
                    disabled:
                      $.busy ||
                      $.uncertain ||
                      !$.consent ||
                      !$.email.trim() ||
                      !$.eligibility?.should_show ||
                      !$.eligibility.available_invites,
                    onClick: $.send,
                  })}
                >
                  {ui.text($.t('upstreamUpdate.send'))}
                </LiquidButton>
              }
            </div>
          }
        </BaseDialog>
      }
    </div>
  )
})
