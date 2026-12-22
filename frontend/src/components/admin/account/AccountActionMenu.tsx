import { LiquidButton } from '@/components/liquid'
import OpenAIQuotaResetCell from '@/components/account/OpenAIQuotaResetCell'
import { computed, ref, watch, onUnmounted } from '@/ui/state'
import { useResizeObserver, useWindowSize } from '@/ui/browser'
import { useI18n } from '@/i18n'
import { Icon } from '@/components/icons'
import type { Account } from '@/types'
import './AccountActionMenu.css'

import * as ui from '@/ui/view'

function isOAuthAccount(account: Account) {
  return account.platform === 'openai' && account.type === 'oauth'
}

function canRecover(account: Account) {
  if (account.status === 'error') return true

  const now = Date.now()
  const isActive = (until?: string | null) => Boolean(until && Date.parse(until) > now)
  if (isActive(account.rate_limit_reset_at) || isActive(account.overload_until) || isActive(account.temp_unschedulable_until)) {
    return true
  }

  const modelLimits = account.extra?.model_rate_limits as Record<string, { rate_limit_reset_at?: string }> | undefined
  return Object.values(modelLimits ?? {}).some(limit => isActive(limit?.rate_limit_reset_at))
}

function canResetQuota(account: Account) {
  return (
    (account.type === 'apikey' || account.type === 'bedrock') &&
    ((account.quota_limit ?? 0) > 0 ||
      (account.quota_daily_limit ?? 0) > 0 ||
      (account.quota_weekly_limit ?? 0) > 0)
  )
}

export function hasAccountActions(account: Account) {
  return isOAuthAccount(account) || canRecover(account) || canResetQuota(account)
}

export default ui.view(
  'AccountActionMenu',
  ['show', 'account', 'anchorRect', 'queryingUsage'],
  [
    'onClose',
    'onQueryUsage',
    'onAccountUpdated',
    'onReauth',
    'onRefreshToken',
    'onRecoverState',
    'onResetQuota',
    'onSetPrivacy',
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

    const hasRecoverableState = computed(() => props.account && canRecover(props.account))
    const hasQuotaLimit = computed(() => props.account && canResetQuota(props.account))
    const isOpenAIOAuth = computed(() => props.account && isOAuthAccount(props.account))
    // 影子账号(链接型,持 parent_account_id)不持凭据、type 不可变,凭据/隐私类操作对其无效。
    const isShadow = computed(() => props.account?.parent_account_id != null)
    // A "parent" OpenAI OAuth account is one that is NOT itself a shadow (parent_account_id == null)
    const isOpenAIOAuthParent = computed(() => isOpenAIOAuth.value && !isShadow.value)
    const supportsPrivacy = computed(() => isOpenAIOAuthParent.value)

    const handleKeydown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !document.querySelector('[role="dialog"], [role="alertdialog"]')) emit('close')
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
      isOpenAIOAuthParent,
      supportsPrivacy,
      hasRecoverableState,
      hasQuotaLimit,
    })
    return () => (
      <ui.Portal {...ui.props({ 'data-s-c72eb7ed8': '', to: 'body' })}>
        {ctx.props.show && ctx.props.anchorRect && ctx.props.account && hasAccountActions(ctx.props.account) ? (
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
                        {isOpenAIOAuth.value && (
                          <OpenAIQuotaResetCell
                            key={ctx.props.account.id}
                            account={ctx.props.account}
                            onAccountUpdated={(account: Account) => emit('account-updated', account)}
                            slots={{
                              'pre-actions': () => (
                                <LiquidButton type="button" variant="ghost" disabled={ctx.props.queryingUsage}
                                  className="w-full justify-start" onClick={() => emit('query-usage', ctx.props.account)}>
                                  <Icon name="refresh" size="sm" className={ctx.props.queryingUsage ? 'animate-spin' : ''} />
                                  {t('admin.accounts.usageWindow.activeQuery')}
                                </LiquidButton>
                              ),
                            }}
                          />
                        )}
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
                        {isOpenAIOAuth.value && $.hasRecoverableState ? (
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
