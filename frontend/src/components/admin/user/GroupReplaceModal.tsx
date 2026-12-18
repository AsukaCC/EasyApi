import { LiquidButton } from '@/components/liquid'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { ref, watch, computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import type { AdminUser, AdminGroup } from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'

import * as ui from '@/ui/view'

export default ui.view(
  'GroupReplaceModal',
  ['show', 'user', 'oldGroup', 'allGroups'],
  ['onClose', 'onSuccess'],
  ['show'],
  (ctx) => {
    interface Props {
      show: boolean
      user: AdminUser | null
      oldGroup: { id: string; name: string } | null
      allGroups: AdminGroup[]
    }

    const props = ctx.inputs<Props>()
    const emit = ctx.emit
    const { t } = useI18n()
    const appStore = useAppStore()

    const selectedGroupId = ref<string | null>(null)
    const submitting = ref(false)

    // 可选的专属标准分组（排除当前 oldGroup）
    const availableGroups = computed(() => {
      if (!props.oldGroup) return []
      return props.allGroups.filter(
        (g) =>
          g.status === 'active' &&
          g.is_exclusive &&
          g.subscription_type === 'standard' &&
          g.id !== props.oldGroup!.id,
      )
    })

    watch(
      () => props.show,
      (v) => {
        if (v) {
          selectedGroupId.value = null
        }
      },
    )

    const handleReplace = async () => {
      if (!props.user || !props.oldGroup || !selectedGroupId.value) return
      submitting.value = true

      try {
        const result = await adminAPI.users.replaceGroup(
          props.user.id,
          props.oldGroup.id,
          selectedGroupId.value,
        )
        appStore.showSuccess(t('admin.users.replaceGroupSuccess', { count: result.migrated_keys }))
        emit('success')
        emit('close')
      } catch (error) {
        console.error('Failed to replace group:', error)
      } finally {
        submitting.value = false
      }
    }

    const $ = ui.bindings({ t, submitting, handleReplace, selectedGroupId, availableGroups })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('admin.users.replaceGroupTitle'),
          width: 'narrow',
          onClose: () => {
            ctx.emit('close')
          },
          slots: {
            footer: () => (
              <div className="components-admin-user-group-replace-modal__panel-9">
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      onClick: () => {
                        ctx.emit('close')
                      },
                      className: 'components-admin-user-group-replace-modal__action btn btn-secondary',
                    })}
                  >
                    {ui.text($.t('common.cancel'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'aria-busy': $.submitting,
                      onClick: $.handleReplace,
                      disabled: !$.selectedGroupId || $.submitting,
                      className: 'components-admin-user-group-replace-modal__action-2 btn btn-primary',
                    })}
                  >
                    {
                      <LoadingButtonContent
                        {...ui.props({ loading: $.submitting, loadingText: $.t('common.saving') })}
                      >
                        {ui.text($.t('admin.users.replaceGroupConfirm'))}
                      </LoadingButtonContent>
                    }
                  </LiquidButton>
                }
              </div>
            ),
          },
        })}
      >
        {ctx.props.oldGroup ? (
          <div className="components-admin-user-group-replace-modal__panel">
            {
              <p className="components-admin-user-group-replace-modal__description">
                {ui.text(
                  $.t('admin.users.replaceGroupHint', {
                    old: ctx.props.oldGroup.name,
                  }),
                )}
              </p>
            }
            {
              <div className="components-admin-user-group-replace-modal__panel-2">
                {
                  <div className="components-admin-user-group-replace-modal__panel-3">
                    {
                      <Icon
                        {...ui.props({
                          name: 'shield',
                          size: 'sm',
                          className: 'components-admin-user-group-replace-modal__icon',
                        })}
                      />
                    }
                    {
                      <span className="components-admin-user-group-replace-modal__text">
                        {ui.text(ctx.props.oldGroup.name)}
                      </span>
                    }
                    {
                      <Icon
                        {...ui.props({
                          name: 'arrowRight',
                          size: 'sm',
                          className: 'components-admin-user-group-replace-modal__icon-2',
                        })}
                      />
                    }
                    {$.selectedGroupId ? (
                      <span className="components-admin-user-group-replace-modal__text-2">
                        {ui.text($.availableGroups.find((g) => g.id === $.selectedGroupId)?.name)}
                      </span>
                    ) : (
                      <span className="components-admin-user-group-replace-modal__text-3">{'?'}</span>
                    )}
                  </div>
                }
              </div>
            }
            {$.availableGroups.length > 0 ? (
              <div className="components-admin-user-group-replace-modal__panel-4">
                {ui.list($.availableGroups, (group) => (
                  <label
                    key={group.id}
                    {...ui.dom({
                      className: [
                        'components-admin-user-group-replace-modal__label',
                        $.selectedGroupId === group.id
                          ? 'components-admin-user-group-replace-modal__label-2'
                          : 'components-admin-user-group-replace-modal__label-3',
                      ],
                    })}
                  >
                    {
                      <input
                        {...ui.dom(
                          {
                            type: 'radio',
                            value: group.id,
                            className: 'components-admin-user-group-replace-modal__field',
                          },
                          ui.control(
                            'input',
                            'radio',
                            $.selectedGroupId,
                            ($next: any) => {
                              $.selectedGroupId = $next
                            },
                            [],
                            group.id,
                          ),
                        )}
                      />
                    }
                    {
                      <div
                        {...ui.dom({
                          className: [
                            'components-admin-user-group-replace-modal__panel-5',
                            $.selectedGroupId === group.id
                              ? 'components-admin-user-group-replace-modal__panel-10'
                              : 'components-admin-user-group-replace-modal__panel-11',
                          ],
                        })}
                      >
                        {$.selectedGroupId === group.id ? (
                          <div className="components-admin-user-group-replace-modal__panel-6" />
                        ) : null}
                      </div>
                    }
                    {
                      <div className="components-admin-user-group-replace-modal__panel-7">
                        {
                          <span className="components-admin-user-group-replace-modal__text">
                            {ui.text(group.name)}
                          </span>
                        }
                        {
                          <span className="components-admin-user-group-replace-modal__text-4">
                            {ui.text(group.platform)}
                          </span>
                        }
                      </div>
                    }
                  </label>
                ))}
              </div>
            ) : (
              <div className="components-admin-user-group-replace-modal__panel-8">
                {ui.text($.t('admin.users.noOtherGroups'))}
              </div>
            )}
          </div>
        ) : null}
      </BaseDialog>
    )
  },
)
