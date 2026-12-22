import { LiquidButton, LiquidInput, LiquidCheckboxField } from '@/components/liquid'
import { ref, computed, watch, onMounted, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAuthStore } from '@/stores/auth'
import { useAppStore } from '@/stores/app'
import { userAPI } from '@/api'
import { extractApiErrorMessage } from '@/utils/apiError'
import type { NotifyEmailEntry } from '@/types'
import { formatPoints } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view(
  'ProfileBalanceNotifyCard',
  ['enabled', 'threshold', 'extraEmails', 'systemDefaultThreshold', 'userEmail'],
  [],
  ['enabled'],
  (ctx) => {
    const maxTotalEmails = 3

    interface PendingEmail {
      email: string
      codeSent: boolean
      code: string
      sending: boolean
      verifying: boolean
      countdown: number
      timer: ReturnType<typeof setInterval> | null
    }

    const props = ctx.inputs<{
      enabled: boolean
      threshold: number | null
      extraEmails: NotifyEmailEntry[]
      systemDefaultThreshold: number
      userEmail: string
    }>()

    const { t } = useI18n()
    const authStore = useAuthStore()
    const appStore = useAppStore()

    const notifyEnabled = ref(props.enabled)
    const customThreshold = ref<number | null>(props.threshold)
    const emailEntries = ref<NotifyEmailEntry[]>([...props.extraEmails])
    const pendingEmails = ref<PendingEmail[]>([])
    const newEmail = ref('')
    const savingThreshold = ref(false)

    // State for verifying saved unverified emails
    const verifyingEmail = ref('')
    const verifyCode = ref('')
    const verifyingSaved = ref(false)
    const sendingSavedCode = ref(false)
    const verifyCountdown = ref(0)
    let verifyTimer: ReturnType<typeof setInterval> | null = null
    let disposed = false

    const canAddMore = computed(() => {
      return emailEntries.value.length + pendingEmails.value.length < maxTotalEmails
    })

    watch(
      () => props.enabled,
      (val) => {
        notifyEnabled.value = val
      },
    )
    watch(
      () => props.threshold,
      (val) => {
        customThreshold.value = val
      },
    )
    watch(
      () => props.extraEmails,
      (val) => {
        emailEntries.value = [...val]
      },
    )

    // When list is empty on mount, pre-fill the add input with user's email
    onMounted(() => {
      if (emailEntries.value.length === 0 && props.userEmail) {
        newEmail.value = props.userEmail
      }
    })

    onUnmounted(() => {
      disposed = true
      for (const pe of pendingEmails.value) {
        if (pe.timer) clearInterval(pe.timer)
      }
      if (verifyTimer) clearInterval(verifyTimer)
    })

    const handleToggle = async () => {
      try {
        const updated = await userAPI.updateProfile({ balance_notify_enabled: notifyEnabled.value })
        authStore.user = updated
      } catch (err: unknown) {
        appStore.showError(extractApiErrorMessage(err, t('common.error')))
        notifyEnabled.value = !notifyEnabled.value
      }
    }

    const handleThresholdUpdate = async () => {
      savingThreshold.value = true
      try {
        const threshold = customThreshold.value && customThreshold.value > 0 ? customThreshold.value : 0
        const updated = await userAPI.updateProfile({ balance_notify_threshold: threshold })
        authStore.user = updated
        appStore.showSuccess(t('common.saved'))
      } catch (err: unknown) {
        appStore.showError(extractApiErrorMessage(err, t('common.error')))
      } finally {
        savingThreshold.value = false
      }
    }

    async function handleEmailToggle(entry: NotifyEmailEntry) {
      const newDisabled = !entry.disabled
      try {
        const updated = await userAPI.toggleNotifyEmail(entry.email, newDisabled)
        authStore.user = updated
        emailEntries.value = [...updated.balance_notify_extra_emails]
      } catch (err: unknown) {
        appStore.showError(extractApiErrorMessage(err, t('common.error')))
      }
    }

    function addPendingEmail() {
      const email = newEmail.value.trim()
      if (!email) return
      // Check duplicates
      const isDuplicate =
        emailEntries.value.some((e) => e.email.toLowerCase() === email.toLowerCase()) ||
        pendingEmails.value.some((p) => p.email.toLowerCase() === email.toLowerCase())
      if (isDuplicate) {
        appStore.showError(t('profile.balanceNotify.emailDuplicate'))
        return
      }
      pendingEmails.value.push({
        email,
        codeSent: false,
        code: '',
        sending: false,
        verifying: false,
        countdown: 0,
        timer: null,
      })
      newEmail.value = ''
    }

    async function sendCodeFor(idx: number) {
      const pe = pendingEmails.value[idx]
      if (!pe) return
      pe.sending = true
      try {
        await userAPI.sendNotifyEmailCode(pe.email)
        if (disposed || !pendingEmails.value.includes(pe)) return
        pe.codeSent = true
        pe.countdown = 60
        pe.timer = setInterval(() => {
          pe.countdown--
          if (pe.countdown <= 0 && pe.timer) {
            clearInterval(pe.timer)
            pe.timer = null
          }
        }, 1000)
        appStore.showSuccess(t('profile.balanceNotify.codeSent'))
      } catch (err: unknown) {
        appStore.showError(extractApiErrorMessage(err, t('common.error')))
      } finally {
        pe.sending = false
      }
    }

    async function verifyPending(idx: number) {
      const pe = pendingEmails.value[idx]
      if (!pe || !pe.code || pe.code.length !== 6) return
      pe.verifying = true
      try {
        await userAPI.verifyNotifyEmail(pe.email, pe.code)
        if (pe.timer) clearInterval(pe.timer)
        pendingEmails.value.splice(idx, 1)
        appStore.showSuccess(t('profile.balanceNotify.verifySuccess'))
        const updated = await userAPI.getProfile()
        authStore.user = updated
        emailEntries.value = [...updated.balance_notify_extra_emails]
      } catch (err: unknown) {
        appStore.showError(extractApiErrorMessage(err, t('common.error')))
      } finally {
        pe.verifying = false
      }
    }

    const handleRemoveEmail = async (email: string) => {
      try {
        await userAPI.removeNotifyEmail(email)
        appStore.showSuccess(t('profile.balanceNotify.removeSuccess'))
        const updated = await userAPI.getProfile()
        authStore.user = updated
        emailEntries.value = [...(updated.balance_notify_extra_emails ?? [])]
      } catch (err: unknown) {
        appStore.showError(extractApiErrorMessage(err, t('common.error')))
      }
    }

    // Verify saved unverified emails
    async function sendCodeForSaved(email: string) {
      sendingSavedCode.value = true
      try {
        await userAPI.sendNotifyEmailCode(email)
        if (disposed) return
        verifyingEmail.value = email
        verifyCode.value = ''
        verifyCountdown.value = 60
        if (verifyTimer) clearInterval(verifyTimer)
        verifyTimer = setInterval(() => {
          verifyCountdown.value--
          if (verifyCountdown.value <= 0 && verifyTimer) {
            clearInterval(verifyTimer)
            verifyTimer = null
          }
        }, 1000)
        appStore.showSuccess(t('profile.balanceNotify.codeSent'))
      } catch (err: unknown) {
        appStore.showError(extractApiErrorMessage(err, t('common.error')))
      } finally {
        sendingSavedCode.value = false
      }
    }

    async function verifySavedEmail(email: string) {
      if (!verifyCode.value || verifyCode.value.length !== 6) return
      verifyingSaved.value = true
      try {
        await userAPI.verifyNotifyEmail(email, verifyCode.value)
        verifyingEmail.value = ''
        verifyCode.value = ''
        if (verifyTimer) {
          clearInterval(verifyTimer)
          verifyTimer = null
        }
        appStore.showSuccess(t('profile.balanceNotify.verifySuccess'))
        const updated = await userAPI.getProfile()
        authStore.user = updated
        emailEntries.value = [...updated.balance_notify_extra_emails]
      } catch (err: unknown) {
        appStore.showError(extractApiErrorMessage(err, t('common.error')))
      } finally {
        verifyingSaved.value = false
      }
    }

    const $ = ui.bindings({
      t,
      handleToggle,
      notifyEnabled,
      formatPoints,
      customThreshold,
      handleThresholdUpdate,
      savingThreshold,
      emailEntries,
      handleEmailToggle,
      verifyCode,
      verifySavedEmail,
      verifyingSaved,
      verifyCountdown,
      sendCodeForSaved,
      sendingSavedCode,
      verifyingEmail,
      handleRemoveEmail,
      pendingEmails,
      sendCodeFor,
      verifyPending,
      addPendingEmail,
      newEmail,
      canAddMore,
    })
    return () => (
      <div className="card">
        {
          <div className="components-user-profile-profile-balance-notify-card__panel">
            {
              <h2 className="components-user-profile-profile-balance-notify-card__heading">
                {ui.text($.t('profile.balanceNotify.title'))}
              </h2>
            }
            {
              <p className="components-user-profile-profile-balance-notify-card__description">
                {ui.text($.t('profile.balanceNotify.description'))}
              </p>
            }
          </div>
        }
        {
          <div className="components-user-profile-profile-balance-notify-card__panel-2">
            {
              <div className="components-user-profile-profile-balance-notify-card__panel-3">
                {
                  <label className="components-user-profile-profile-balance-notify-card__label input-label">
                    {ui.text($.t('profile.balanceNotify.enabled'))}
                  </label>
                }
                {
                  <label className="components-user-profile-profile-balance-notify-card__label-2">
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            type: 'checkbox',
                            onNativeChange: $.handleToggle,
                            className: 'components-user-profile-profile-balance-notify-card__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.notifyEnabled,
                            ($next: any) => {
                              $.notifyEnabled = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {
                      <div className="components-user-profile-profile-balance-notify-card__panel-4 has-pseudo-indicator" />
                    }
                  </label>
                }
              </div>
            }
            {$.notifyEnabled ? (
              <>
                {
                  <div>
                    {
                      <label className="input-label">
                        {ui.text($.t('profile.balanceNotify.threshold'))}{' '}
                        {
                          <span className="components-user-profile-profile-balance-notify-card__text">
                            {ui.text($.t('profile.balanceNotify.thresholdHint'))}
                          </span>
                        }
                      </label>
                    }
                    {
                      <div className="components-user-profile-profile-balance-notify-card__panel-5">
                        {
                          <span className="components-user-profile-profile-balance-notify-card__text-2">
                            {ui.text($.t('common.points'))}
                          </span>
                        }
                        {
                          <LiquidInput
                            {...ui.dom(
                              {
                                type: 'number',
                                min: '0',
                                step: '0.01',
                                className:
                                  'components-user-profile-profile-balance-notify-card__field-2 input',
                                placeholder:
                                  ctx.props.systemDefaultThreshold > 0
                                    ? `${$.t('profile.balanceNotify.systemDefault')} ${$.formatPoints(ctx.props.systemDefaultThreshold)}`
                                    : $.t('profile.balanceNotify.thresholdPlaceholder'),
                              },
                              ui.control(
                                'input',
                                'number',
                                $.customThreshold,
                                ($next: any) => {
                                  $.customThreshold = $next
                                },
                                ['number'],
                                undefined,
                              ),
                            )}
                          />
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              size: 'sm',
                              onClick: $.handleThresholdUpdate,
                              disabled: $.savingThreshold,
                              className:
                                'components-user-profile-profile-balance-notify-card__action',
                            })}
                          >
                            {ui.text($.savingThreshold ? $.t('common.saving') : $.t('common.save'))}
                          </LiquidButton>
                        }
                      </div>
                    }
                  </div>
                }
                {
                  <div>
                    {
                      <label className="input-label">
                        {ui.text($.t('profile.balanceNotify.extraEmails'))}
                      </label>
                    }
                    {
                      <p className="components-user-profile-profile-balance-notify-card__description-2">
                        {ui.text($.t('profile.balanceNotify.extraEmailsHint'))}
                      </p>
                    }
                    {$.emailEntries.length > 0 ? (
                      <div className="components-user-profile-profile-balance-notify-card__panel-6">
                        {ui.list($.emailEntries, (entry, idx) => (
                          <div
                            key={idx}
                            className="components-user-profile-profile-balance-notify-card__panel-7"
                          >
                            {
                              <div className="components-user-profile-profile-balance-notify-card__panel-8">
                                {
                                  <label className="components-user-profile-profile-balance-notify-card__label-3">
                                    {
                                      <LiquidCheckboxField
                                        {...ui.props({
                                          type: 'checkbox',
                                          checked: !entry.disabled,
                                          onNativeChange: () => {
                                            $.handleEmailToggle(entry)
                                          },
                                          className:
                                            'components-user-profile-profile-balance-notify-card__field',
                                        })}
                                      />
                                    }
                                    {
                                      <div className="components-user-profile-profile-balance-notify-card__panel-9 has-pseudo-indicator" />
                                    }
                                  </label>
                                }
                                {
                                  <span className="components-user-profile-profile-balance-notify-card__text-3">
                                    {ui.text(entry.email)}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div className="components-user-profile-profile-balance-notify-card__panel-10">
                                {!entry.verified ? (
                                  $.verifyingEmail === entry.email ? (
                                    <>
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              type: 'text',
                                              maxLength: '6',
                                              className:
                                                'components-user-profile-profile-balance-notify-card__field-3',
                                              placeholder: $.t('profile.balanceNotify.codePlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.verifyCode,
                                              ($next: any) => {
                                                $.verifyCode = $next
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
                                            variant: 'ghost',
                                            onClick: () => {
                                              $.verifySavedEmail(entry.email)
                                            },
                                            disabled:
                                              !$.verifyCode || $.verifyCode.length !== 6 || $.verifyingSaved,
                                            className:
                                              'components-user-profile-profile-balance-notify-card__action-2',
                                          })}
                                        >
                                          {ui.text($.t('profile.balanceNotify.verify'))}
                                        </LiquidButton>
                                      }
                                      {$.verifyCountdown > 0 ? (
                                        <span className="components-user-profile-profile-balance-notify-card__text-4">
                                          {ui.text($.verifyCountdown)}
                                          {'s'}
                                        </span>
                                      ) : (
                                        <LiquidButton
                                          {...ui.props({
                                            variant: 'ghost',
                                            onClick: () => {
                                              $.sendCodeForSaved(entry.email)
                                            },
                                            disabled: $.sendingSavedCode,
                                            className:
                                              'components-user-profile-profile-balance-notify-card__action-3',
                                          })}
                                        >
                                          {ui.text($.t('profile.balanceNotify.resend'))}
                                        </LiquidButton>
                                      )}
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            variant: 'ghost',
                                            onClick: () => {
                                              $.verifyingEmail = ''
                                            },
                                            className:
                                              'components-user-profile-profile-balance-notify-card__action-4',
                                          })}
                                        >
                                          {ui.text($.t('common.cancel'))}
                                        </LiquidButton>
                                      }
                                    </>
                                  ) : (
                                    <>
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            variant: 'ghost',
                                            onClick: () => {
                                              $.sendCodeForSaved(entry.email)
                                            },
                                            disabled: $.sendingSavedCode,
                                            className:
                                              'components-user-profile-profile-balance-notify-card__action-2',
                                          })}
                                        >
                                          {ui.text($.t('profile.balanceNotify.verify'))}
                                        </LiquidButton>
                                      }
                                      {
                                        <span className="components-user-profile-profile-balance-notify-card__text-5">
                                          {ui.text($.t('profile.balanceNotify.unverified'))}
                                        </span>
                                      }
                                    </>
                                  )
                                ) : (
                                  <span className="components-user-profile-profile-balance-notify-card__text-6">
                                    {ui.text($.t('profile.balanceNotify.verified'))}
                                  </span>
                                )}
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      variant: 'ghost',
                                      onClick: () => {
                                        $.handleRemoveEmail(entry.email)
                                      },
                                      className:
                                        'components-user-profile-profile-balance-notify-card__action-5',
                                    })}
                                  >
                                    {ui.text($.t('profile.balanceNotify.removeEmail'))}
                                  </LiquidButton>
                                }
                              </div>
                            }
                          </div>
                        ))}
                      </div>
                    ) : null}
                    {$.pendingEmails.length > 0 ? (
                      <div className="components-user-profile-profile-balance-notify-card__panel-6">
                        {ui.list($.pendingEmails, (pe, idx) => (
                          <div
                            key={pe.email}
                            className="components-user-profile-profile-balance-notify-card__panel-11"
                          >
                            {
                              <span className="components-user-profile-profile-balance-notify-card__text-7">
                                {ui.text(pe.email)}
                              </span>
                            }
                            {!pe.codeSent ? (
                              <div className="components-user-profile-profile-balance-notify-card__panel-12">
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      variant: 'ghost',
                                      onClick: () => {
                                        $.sendCodeFor(idx)
                                      },
                                      disabled: pe.sending,
                                      className:
                                        'components-user-profile-profile-balance-notify-card__action-2',
                                    })}
                                  >
                                    {ui.text($.t('profile.balanceNotify.sendCode'))}
                                  </LiquidButton>
                                }
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      variant: 'ghost',
                                      onClick: () => {
                                        $.pendingEmails.splice(idx, 1)
                                      },
                                      className:
                                        'components-user-profile-profile-balance-notify-card__action-6',
                                    })}
                                  >
                                    {ui.text($.t('profile.balanceNotify.removeEmail'))}
                                  </LiquidButton>
                                }
                              </div>
                            ) : (
                              <div className="components-user-profile-profile-balance-notify-card__panel-12">
                                {
                                  <LiquidInput
                                    {...ui.dom(
                                      {
                                        type: 'text',
                                        maxLength: '6',
                                        className:
                                          'components-user-profile-profile-balance-notify-card__field-3',
                                        placeholder: $.t('profile.balanceNotify.codePlaceholder'),
                                      },
                                      ui.control(
                                        'input',
                                        'text',
                                        pe.code,
                                        ($next: any) => {
                                          pe.code = $next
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
                                      variant: 'ghost',
                                      onClick: () => {
                                        $.verifyPending(idx)
                                      },
                                      disabled: !pe.code || pe.code.length !== 6 || pe.verifying,
                                      className:
                                        'components-user-profile-profile-balance-notify-card__action-2',
                                    })}
                                  >
                                    {ui.text($.t('profile.balanceNotify.verify'))}
                                  </LiquidButton>
                                }
                                {pe.countdown > 0 ? (
                                  <span className="components-user-profile-profile-balance-notify-card__text-4">
                                    {ui.text(pe.countdown)}
                                    {'s'}
                                  </span>
                                ) : (
                                  <LiquidButton
                                    {...ui.props({
                                      variant: 'ghost',
                                      onClick: () => {
                                        $.sendCodeFor(idx)
                                      },
                                      disabled: pe.sending,
                                      className:
                                        'components-user-profile-profile-balance-notify-card__action-3',
                                    })}
                                  >
                                    {ui.text($.t('profile.balanceNotify.resend'))}
                                  </LiquidButton>
                                )}
                              </div>
                            )}
                          </div>
                        ))}
                      </div>
                    ) : null}
                    {$.canAddMore ? (
                      <div className="components-user-profile-profile-balance-notify-card__panel-13">
                        {
                          <LiquidInput
                            {...ui.dom(
                              {
                                type: 'email',
                                className:
                                  'components-user-profile-profile-balance-notify-card__field-2 input',
                                placeholder: $.t('profile.balanceNotify.emailPlaceholder'),
                                onKeyUp: ui.event(['enter'], $.addPendingEmail),
                              },
                              ui.control(
                                'input',
                                'email',
                                $.newEmail,
                                ($next: any) => {
                                  $.newEmail = $next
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
                              variant: 'outline',
                              onClick: $.addPendingEmail,
                              disabled: !$.newEmail,
                              className:
                                'components-user-profile-profile-balance-notify-card__action',
                            })}
                          >
                            {ui.text($.t('common.add'))}
                          </LiquidButton>
                        }
                      </div>
                    ) : (
                      <p className="components-user-profile-profile-balance-notify-card__text-4">
                        {ui.text($.t('profile.balanceNotify.maxEmailsReached'))}
                      </p>
                    )}
                  </div>
                }
              </>
            ) : null}
          </div>
        }
      </div>
    )
  },
)
