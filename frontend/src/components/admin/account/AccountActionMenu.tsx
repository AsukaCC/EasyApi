import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch, onUnmounted } from '@/ui/state'
import { useResizeObserver, useWindowSize } from '@/ui/browser'
import { useI18n } from '@/i18n'
import { Icon } from '@/components/icons'
import type { Account } from '@/types'
import './AccountActionMenu.css'

import * as ui from '@/ui/view'

export default ui.view(
  'AccountActionMenu',
  ['show', 'account', 'anchorRect'],
  [
    'onClose',
    'onTest',
    'onFingerprint',
    'onStats',
    'onSchedule',
    'onDuplicate',
    'onReauth',
    'onRefreshToken',
    'onRecoverState',
    'onResetQuota',
    'onSetPrivacy',
    'onCreateSparkShadow',
  ],
  ['show'],
  (ctx) => {
    const props = ctx.inputs<{ show: boolean; account: Account | null; anchorRect: DOMRect | null }>()
    const emit = ctx.emit
    const { t } = useI18n()
    const menuRef = ref<HTMLElement | null>(null)
    const { width: viewportWidth, height: viewportHeight } = useWindowSize()
    const viewportPadding = 8
    const menuPosition = ref({ top: viewportPadding, left: viewportPadding })
    const menuStyle = computed(() => ({
      top: `${menuPosition.value.top}px`,
      left: `${menuPosition.value.left}px`,
      maxWidth: `${Math.max(0, viewportWidth.value - viewportPadding * 2)}px`,
      maxHeight: `${Math.max(0, viewportHeight.value - viewportPadding * 2)}px`,
    }))

    const updatePosition = () => {
      if (!menuRef.value || !props.anchorRect) return

      const { width, height } = menuRef.value.getBoundingClientRect()
      const anchor = props.anchorRect
      const gap = 4
      const maxTop = viewportHeight.value - height - viewportPadding
      const top = anchor.bottom + gap <= maxTop ? anchor.bottom + gap : anchor.top - height - gap
      const left =
        viewportWidth.value < 768 ? anchor.left + anchor.width / 2 - width / 2 : anchor.right - width

      menuPosition.value.top = Math.max(viewportPadding, Math.min(top, maxTop))
      menuPosition.value.left = Math.max(
        viewportPadding,
        Math.min(left, viewportWidth.value - width - viewportPadding),
      )
    }

    // Measure after rendering; menu items and translated labels can change its size.
    watch([menuRef, () => props.anchorRect, viewportWidth, viewportHeight], updatePosition, { flush: 'post' })
    useResizeObserver(menuRef, updatePosition)

    const canDuplicate = computed(() => {
      if (!props.account || props.account.parent_account_id != null) return false
      return ['apikey', 'upstream', 'bedrock', 'service_account'].includes(props.account.type)
    })
    const isRateLimited = computed(() => {
      if (props.account?.rate_limit_reset_at && new Date(props.account.rate_limit_reset_at) > new Date()) {
        return true
      }
      const modelLimits = (props.account?.extra as Record<string, unknown> | undefined)?.model_rate_limits as
        Record<string, { rate_limit_reset_at: string }> | undefined
      if (modelLimits) {
        const now = new Date()
        return Object.values(modelLimits).some((info) => new Date(info.rate_limit_reset_at) > now)
      }
      return false
    })
    const isOverloaded = computed(
      () => props.account?.overload_until && new Date(props.account.overload_until) > new Date(),
    )
    const isTempUnschedulable = computed(
      () =>
        props.account?.temp_unschedulable_until &&
        new Date(props.account.temp_unschedulable_until) > new Date(),
    )
    const hasRecoverableState = computed(() => {
      return (
        props.account?.status === 'error' ||
        Boolean(isRateLimited.value) ||
        Boolean(isOverloaded.value) ||
        Boolean(isTempUnschedulable.value)
      )
    })
    const isOpenAIOAuth = computed(
      () => props.account?.platform === 'openai' && props.account?.type === 'oauth',
    )
    // 影子账号(链接型,持 parent_account_id)不持凭据、type 不可变,凭据/隐私类操作对其无效。
    const isShadow = computed(() => props.account?.parent_account_id != null)
    // A "parent" OpenAI OAuth account is one that is NOT itself a shadow (parent_account_id == null)
    const isOpenAIOAuthParent = computed(() => isOpenAIOAuth.value && !isShadow.value)
    const supportsPrivacy = computed(() => isOpenAIOAuthParent.value)
    const hasQuotaLimit = computed(() => {
      return (
        (props.account?.type === 'apikey' || props.account?.type === 'bedrock') &&
        ((props.account?.quota_limit ?? 0) > 0 ||
          (props.account?.quota_daily_limit ?? 0) > 0 ||
          (props.account?.quota_weekly_limit ?? 0) > 0)
      )
    })

    const handleKeydown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') emit('close')
    }

    watch(
      () => props.show,
      (visible) => {
        if (visible) {
          window.addEventListener('keydown', handleKeydown)
        } else {
          window.removeEventListener('keydown', handleKeydown)
        }
      },
      { immediate: true },
    )

    onUnmounted(() => {
      window.removeEventListener('keydown', handleKeydown)
    })

    const $ = ui.bindings({
      emit,
      menuStyle,
      t,
      canDuplicate,
      isOpenAIOAuthParent,
      supportsPrivacy,
      hasRecoverableState,
      hasQuotaLimit,
    })
    return () => (
      <ui.Portal {...ui.props({ 'data-s-c72eb7ed8': '', to: 'body' })}>
        {ctx.props.show && ctx.props.anchorRect ? (
          <div data-s-c72eb7ed8="">
            {
              <div
                {...ui.dom({
                  'data-s-c72eb7ed8': '',
                  className: 'components-admin-account-account-action-menu__panel',
                  onClick: () => {
                    $.emit('close')
                  },
                })}
              />
            }
            {
              <div
                {...ui.dom({
                  'data-s-c72eb7ed8': '',
                  ref: ctx.attach('menuRef', menuRef),
                  className:
                    'components-admin-account-account-action-menu__panel-2 action-menu-content dropdown dropdown--portal',
                  style: $.menuStyle,
                  onClick: ui.event(['stop'], () => {}),
                })}
              >
                {
                  <div data-s-c72eb7ed8="" className="components-admin-account-account-action-menu__panel-3">
                    {ctx.props.account ? (
                      <>
                        {
                          <LiquidButton
                            {...ui.props({
                              'data-s-c72eb7ed8': '',
                              variant: 'ghost',
                              onClick: () => {
                                ctx.emit('test', ctx.props.account)
                                ctx.emit('close')
                              },
                              className: 'components-admin-account-account-action-menu__action',
                            })}
                          >
                            {
                              <Icon
                                {...ui.props({
                                  'data-s-c72eb7ed8': '',
                                  name: 'play',
                                  size: 'sm',
                                  className: 'components-admin-account-account-action-menu__icon',
                                  strokeWidth: 2,
                                })}
                              />
                            }{' '}
                            {ui.text($.t('admin.accounts.testConnection'))}
                          </LiquidButton>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              'data-s-c72eb7ed8': '',
                              variant: 'ghost',
                              onClick: () => {
                                ctx.emit('stats', ctx.props.account)
                                ctx.emit('close')
                              },
                              className: 'components-admin-account-account-action-menu__action',
                            })}
                          >
                            {
                              <Icon
                                {...ui.props({
                                  'data-s-c72eb7ed8': '',
                                  name: 'chart',
                                  size: 'sm',
                                  className: 'components-admin-account-account-action-menu__icon-2',
                                })}
                              />
                            }{' '}
                            {ui.text($.t('admin.accounts.viewStats'))}
                          </LiquidButton>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              'data-s-c72eb7ed8': '',
                              variant: 'ghost',
                              onClick: () => {
                                ctx.emit('fingerprint', ctx.props.account)
                                ctx.emit('close')
                              },
                              className: 'components-admin-account-account-action-menu__action',
                            })}
                          >
                            {
                              <Icon
                                {...ui.props({
                                  'data-s-c72eb7ed8': '',
                                  name: 'chart',
                                  size: 'sm',
                                  className: 'components-admin-account-account-action-menu__icon-2',
                                })}
                              />
                            }{' '}
                            {ui.text($.t('admin.accounts.fingerprint.title'))}
                          </LiquidButton>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              'data-s-c72eb7ed8': '',
                              variant: 'ghost',
                              onClick: () => {
                                ctx.emit('schedule', ctx.props.account)
                                ctx.emit('close')
                              },
                              className: 'components-admin-account-account-action-menu__action',
                            })}
                          >
                            {
                              <Icon
                                {...ui.props({
                                  'data-s-c72eb7ed8': '',
                                  name: 'clock',
                                  size: 'sm',
                                  className: 'components-admin-account-account-action-menu__icon-3',
                                })}
                              />
                            }{' '}
                            {ui.text($.t('admin.scheduledTests.schedule'))}
                          </LiquidButton>
                        }
                        {$.canDuplicate ? (
                          <LiquidButton
                            {...ui.props({
                              'data-s-c72eb7ed8': '',
                              variant: 'ghost',
                              onClick: () => {
                                ctx.emit('duplicate', ctx.props.account)
                                ctx.emit('close')
                              },
                              className: 'components-admin-account-account-action-menu__action',
                            })}
                          >
                            {
                              <Icon
                                {...ui.props({
                                  'data-s-c72eb7ed8': '',
                                  name: 'copy',
                                  size: 'sm',
                                  className: 'components-admin-account-account-action-menu__icon-4',
                                })}
                              />
                            }{' '}
                            {ui.text($.t('admin.accounts.duplicateAccount'))}
                          </LiquidButton>
                        ) : null}
                        {$.isOpenAIOAuthParent ? (
                          <>
                            {
                              <LiquidButton
                                {...ui.props({
                                  'data-s-c72eb7ed8': '',
                                  variant: 'ghost',
                                  onClick: () => {
                                    ctx.emit('reauth', ctx.props.account)
                                    ctx.emit('close')
                                  },
                                  className: 'components-admin-account-account-action-menu__action-2',
                                })}
                              >
                                {<Icon {...ui.props({ 'data-s-c72eb7ed8': '', name: 'link', size: 'sm' })} />}{' '}
                                {ui.text($.t('admin.accounts.reAuthorize'))}
                              </LiquidButton>
                            }
                            {
                              <LiquidButton
                                {...ui.props({
                                  'data-s-c72eb7ed8': '',
                                  variant: 'ghost',
                                  onClick: () => {
                                    ctx.emit('refresh-token', ctx.props.account)
                                    ctx.emit('close')
                                  },
                                  className: 'components-admin-account-account-action-menu__action-3',
                                })}
                              >
                                {
                                  <Icon
                                    {...ui.props({ 'data-s-c72eb7ed8': '', name: 'refresh', size: 'sm' })}
                                  />
                                }{' '}
                                {ui.text($.t('admin.accounts.refreshToken'))}
                              </LiquidButton>
                            }
                          </>
                        ) : null}
                        {$.isOpenAIOAuthParent ? (
                          <LiquidButton
                            {...ui.props({
                              'data-s-c72eb7ed8': '',
                              variant: 'ghost',
                              onClick: () => {
                                ctx.emit('create-spark-shadow', ctx.props.account)
                                ctx.emit('close')
                              },
                              className: 'components-admin-account-account-action-menu__action-4',
                            })}
                          >
                            {<Icon {...ui.props({ 'data-s-c72eb7ed8': '', name: 'sparkles', size: 'sm' })} />}{' '}
                            {ui.text($.t('admin.accounts.createSparkShadow'))}
                          </LiquidButton>
                        ) : null}
                        {$.supportsPrivacy ? (
                          <LiquidButton
                            {...ui.props({
                              'data-s-c72eb7ed8': '',
                              variant: 'ghost',
                              onClick: () => {
                                ctx.emit('set-privacy', ctx.props.account)
                                ctx.emit('close')
                              },
                              className: 'components-admin-account-account-action-menu__action-5',
                            })}
                          >
                            {<Icon {...ui.props({ 'data-s-c72eb7ed8': '', name: 'shield', size: 'sm' })} />}{' '}
                            {ui.text($.t('admin.accounts.setPrivacy'))}
                          </LiquidButton>
                        ) : null}
                        {$.hasRecoverableState ? (
                          <div
                            data-s-c72eb7ed8=""
                            className="components-admin-account-account-action-menu__panel-4"
                          />
                        ) : null}
                        {$.hasRecoverableState ? (
                          <LiquidButton
                            {...ui.props({
                              'data-s-c72eb7ed8': '',
                              variant: 'ghost',
                              onClick: () => {
                                ctx.emit('recover-state', ctx.props.account)
                                ctx.emit('close')
                              },
                              className: 'components-admin-account-account-action-menu__action-5',
                            })}
                          >
                            {<Icon {...ui.props({ 'data-s-c72eb7ed8': '', name: 'sync', size: 'sm' })} />}{' '}
                            {ui.text($.t('admin.accounts.recoverState'))}
                          </LiquidButton>
                        ) : null}
                        {$.hasQuotaLimit ? (
                          <LiquidButton
                            {...ui.props({
                              'data-s-c72eb7ed8': '',
                              variant: 'ghost',
                              onClick: () => {
                                ctx.emit('reset-quota', ctx.props.account)
                                ctx.emit('close')
                              },
                              className: 'components-admin-account-account-action-menu__action-6',
                            })}
                          >
                            {<Icon {...ui.props({ 'data-s-c72eb7ed8': '', name: 'refresh', size: 'sm' })} />}{' '}
                            {ui.text($.t('admin.accounts.resetQuota'))}
                          </LiquidButton>
                        ) : null}
                      </>
                    ) : null}
                  </div>
                }
              </div>
            }
          </div>
        ) : null}
      </ui.Portal>
    )
  },
)
