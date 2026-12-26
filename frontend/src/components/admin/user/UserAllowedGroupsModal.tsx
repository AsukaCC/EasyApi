import { LiquidButton, LiquidCheckboxField } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { ref, watch, computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import type { AdminUser, Group, GroupPlatform } from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import PlatformIcon from '@/components/common/PlatformIcon'
import './UserAllowedGroupsModal.css'

import * as ui from '@/ui/view'

export default ui.view(
  'UserAllowedGroupsModal',
  ['show', 'user'],
  ['onClose', 'onSuccess'],
  ['show'],
  (ctx) => {
    interface GroupRateConfig {
      groupId: string
      groupName: string
      platform: GroupPlatform
      isExclusive: boolean
      defaultRate: number
      isSelected: boolean
    }

    const props = ctx.inputs<{ show: boolean; user: AdminUser | null }>()
    const emit = ctx.emit
    const { t } = useI18n()
    const appStore = useAppStore()

    const groups = ref<Group[]>([])
    const groupConfigs = ref<GroupRateConfig[]>([])
    const loading = ref(false)
    const loaded = ref(false)
    const submitting = ref(false)

    // 分离专属分组和公开分组
    const exclusiveGroups = computed(() => groups.value.filter((g) => g.is_exclusive))
    const publicGroups = computed(() => groups.value.filter((g) => !g.is_exclusive))

    const exclusiveGroupConfigs = computed(() => groupConfigs.value.filter((c) => c.isExclusive))
    const publicGroupConfigs = computed(() => groupConfigs.value.filter((c) => !c.isExclusive))

    watch(
      [() => props.show, () => props.user?.id],
      async ([show, userId], _, onCleanup) => {
        let current = true
        onCleanup(() => {
          current = false
        })
        loaded.value = false
        groups.value = []
        groupConfigs.value = []
        if (!show || !userId) return
        loading.value = true
        try {
          const activeGroups = await adminAPI.groups.getAll()
          if (!current) return
          // 只显示标准类型且活跃的分组
          groups.value = activeGroups.filter((g) => g.subscription_type === 'standard' && g.status === 'active')

          // 初始化配置
          const userAllowedGroups = props.user?.allowed_groups || []

          groupConfigs.value = groups.value.map((g) => ({
            groupId: g.id,
            groupName: g.name,
            platform: g.platform,
            isExclusive: g.is_exclusive,
            defaultRate: g.rate_multiplier,
            // 专属分组：检查是否在 allowed_groups 中
            // 公开分组：始终选中
            isSelected: g.is_exclusive ? userAllowedGroups.includes(g.id) : true,
          }))
          loaded.value = true
        } catch (error) {
          if (current) console.error('Failed to load groups:', error)
        } finally {
          if (current) loading.value = false
        }
      },
      { immediate: true },
    )

    const toggleExclusiveGroup = (groupId: string) => {
      const config = groupConfigs.value.find((c) => c.groupId === groupId)
      if (config && config.isExclusive) {
        config.isSelected = !config.isSelected
      }
    }

    const handleSave = async () => {
      if (!props.user || !loaded.value || submitting.value) return
      submitting.value = true

      try {
        // 构建 allowed_groups（仅包含专属分组中被勾选的）
        const allowedGroups = groupConfigs.value
          .filter((c) => c.isExclusive && c.isSelected)
          .map((c) => c.groupId)

        await adminAPI.users.update(props.user.id, {
          allowed_groups: allowedGroups,
        })

        appStore.showSuccess(t('admin.users.groupConfigUpdated'))
        emit('success')
        emit('close')
      } catch (error) {
        console.error('Failed to update user group config:', error)
      } finally {
        submitting.value = false
      }
    }

    const $ = ui.bindings({
      t,
      submitting,
      handleSave,
      loaded,
      loading,
      exclusiveGroupConfigs,
      toggleExclusiveGroup,
      exclusiveGroups,
      publicGroupConfigs,
      publicGroups,
      groups,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          'data-s-c70830aa6': '',
          show: ctx.props.show,
          title: $.t('admin.users.groupConfig'),
          width: 'wide',
          onClose: () => {
            ctx.emit('close')
          },
          slots: {
            footer: () => (
              <div data-s-c70830aa6="" className="components-admin-user-user-allowed-groups-modal__panel-22">
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-c70830aa6': '',
                      variant: 'outline',
                      onClick: () => {
                        ctx.emit('close')
                      },
                      className: 'components-admin-user-user-allowed-groups-modal__action',
                    })}
                  >
                    {ui.text($.t('common.cancel'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-c70830aa6': '',
                      'aria-busy': $.submitting,
                      onClick: $.handleSave,
                      disabled: !$.loaded || $.submitting,
                      className: 'components-admin-user-user-allowed-groups-modal__action-2',
                    })}
                  >
                    {
                      <LoadingButtonContent
                        {...ui.props({
                          'data-s-c70830aa6': '',
                          loading: $.submitting,
                          loadingText: $.t('common.saving'),
                        })}
                      >
                        {ui.text($.t('common.save'))}
                      </LoadingButtonContent>
                    }
                  </LiquidButton>
                }
              </div>
            ),
          },
        })}
      >
        {ctx.props.user ? (
          <div data-s-c70830aa6="" className="components-admin-user-user-allowed-groups-modal__panel">
            {
              <div data-s-c70830aa6="" className="components-admin-user-user-allowed-groups-modal__panel-2">
                {
                  <div
                    data-s-c70830aa6=""
                    className="components-admin-user-user-allowed-groups-modal__panel-3"
                  >
                    {
                      <span
                        data-s-c70830aa6=""
                        className="components-admin-user-user-allowed-groups-modal__text"
                      >
                        {ui.text(ctx.props.user.email.charAt(0).toUpperCase())}
                      </span>
                    }
                  </div>
                }
                {
                  <div
                    data-s-c70830aa6=""
                    className="components-admin-user-user-allowed-groups-modal__panel-4"
                  >
                    {
                      <p
                        data-s-c70830aa6=""
                        className="components-admin-user-user-allowed-groups-modal__description"
                      >
                        {ui.text(ctx.props.user.email)}
                      </p>
                    }
                    {
                      <p
                        data-s-c70830aa6=""
                        className="components-admin-user-user-allowed-groups-modal__description-2"
                      >
                        {ui.text(
                          $.t('admin.users.groupConfigHint', {
                            email: ctx.props.user.email,
                          }),
                        )}
                      </p>
                    }
                  </div>
                }
              </div>
            }
            {$.loading ? (
              <LoadingState
                {...ui.props({
                  'data-s-c70830aa6': '',
                  variant: 'section',
                  size: 'sm',
                  className: 'components-admin-user-user-allowed-groups-modal__panel-5',
                })}
              />
            ) : (
              <div data-s-c70830aa6="" className="components-admin-user-user-allowed-groups-modal__panel">
                {$.exclusiveGroups.length > 0 ? (
                  <div data-s-c70830aa6="">
                    {
                      <div
                        data-s-c70830aa6=""
                        className="components-admin-user-user-allowed-groups-modal__panel-6"
                      >
                        {
                          <div
                            data-s-c70830aa6=""
                            className="components-admin-user-user-allowed-groups-modal__panel-7"
                          />
                        }
                        {
                          <h4
                            data-s-c70830aa6=""
                            className="components-admin-user-user-allowed-groups-modal__heading"
                          >
                            {ui.text($.t('admin.users.exclusiveGroups'))}
                          </h4>
                        }
                        {
                          <span
                            data-s-c70830aa6=""
                            className="components-admin-user-user-allowed-groups-modal__text-2"
                          >
                            {'('}
                            {ui.text($.exclusiveGroupConfigs.filter((c) => c.isSelected).length)}
                            {'/'}
                            {ui.text($.exclusiveGroupConfigs.length)}
                            {')'}
                          </span>
                        }
                      </div>
                    }
                    {
                      <div
                        data-s-c70830aa6=""
                        className="components-admin-user-user-allowed-groups-modal__panel-8"
                      >
                        {ui.list($.exclusiveGroupConfigs, (config) => (
                          <div
                            key={config.groupId}
                            {...ui.dom({
                              'data-s-c70830aa6': '',
                              className: [
                                'components-admin-user-user-allowed-groups-modal__panel-9',
                                config.isSelected
                                  ? 'components-admin-user-user-allowed-groups-modal__panel-23'
                                  : 'components-admin-user-user-allowed-groups-modal__panel-24',
                              ],
                            })}
                          >
                            {
                              <div
                                data-s-c70830aa6=""
                                className="components-admin-user-user-allowed-groups-modal__panel-10"
                              >
                                {
                                  <div
                                    data-s-c70830aa6=""
                                    className="components-admin-user-user-allowed-groups-modal__panel-11"
                                  >
                                    {
                                      <label
                                        data-s-c70830aa6=""
                                        className="components-admin-user-user-allowed-groups-modal__label"
                                      >
                                        {
                                          <LiquidCheckboxField
                                            {...ui.props({
                                              'data-s-c70830aa6': '',
                                              type: 'checkbox',
                                              checked: config.isSelected,
                                              onNativeChange: () => {
                                                $.toggleExclusiveGroup(config.groupId)
                                              },
                                              className:
                                                'components-admin-user-user-allowed-groups-modal__field',
                                            })}
                                          />
                                        }
                                        {
                                          <div
                                            data-s-c70830aa6=""
                                            className="components-admin-user-user-allowed-groups-modal__panel-12"
                                          >
                                            {config.isSelected ? (
                                              <svg
                                                {...ui.dom({
                                                  'data-s-c70830aa6': '',
                                                  className:
                                                    'components-admin-user-user-allowed-groups-modal__icon-2',
                                                  fill: 'none',
                                                  viewBox: '0 0 24 24',
                                                  stroke: 'currentColor',
                                                  strokeWidth: '3',
                                                })}
                                              >
                                                {
                                                  <path
                                                    data-s-c70830aa6=""
                                                    strokeLinecap="round"
                                                    strokeLinejoin="round"
                                                    d="M5 13l4 4L19 7"
                                                  />
                                                }
                                              </svg>
                                            ) : null}
                                          </div>
                                        }
                                      </label>
                                    }
                                  </div>
                                }
                                {
                                  <div
                                    data-s-c70830aa6=""
                                    className="components-admin-user-user-allowed-groups-modal__panel-13"
                                  >
                                    {
                                      <div
                                        data-s-c70830aa6=""
                                        className="components-admin-user-user-allowed-groups-modal__panel-14"
                                      >
                                        {
                                          <span
                                            data-s-c70830aa6=""
                                            className="components-admin-user-user-allowed-groups-modal__text-3"
                                          >
                                            {ui.text(config.groupName)}
                                          </span>
                                        }
                                        {
                                          <span
                                            data-s-c70830aa6=""
                                            className="components-admin-user-user-allowed-groups-modal__text-4"
                                          >
                                            {ui.text($.t('admin.groups.exclusive'))}
                                          </span>
                                        }
                                      </div>
                                    }
                                    {
                                      <div
                                        data-s-c70830aa6=""
                                        className="components-admin-user-user-allowed-groups-modal__panel-15"
                                      >
                                        {
                                          <span
                                            data-s-c70830aa6=""
                                            className="components-admin-user-user-allowed-groups-modal__text-5"
                                          >
                                            {
                                              <PlatformIcon
                                                {...ui.props({
                                                  'data-s-c70830aa6': '',
                                                  platform: config.platform,
                                                  size: 'xs',
                                                })}
                                              />
                                            }
                                            {<span data-s-c70830aa6="">{ui.text(config.platform)}</span>}
                                          </span>
                                        }
                                        {
                                          <span
                                            data-s-c70830aa6=""
                                            className="components-admin-user-user-allowed-groups-modal__text-6"
                                          >
                                            {'•'}
                                          </span>
                                        }
                                        {
                                          <span
                                            data-s-c70830aa6=""
                                            className="components-admin-user-user-allowed-groups-modal__text-7"
                                          >
                                            {ui.text($.t('admin.users.defaultRate'))}
                                            {': '}
                                            {
                                              <span
                                                data-s-c70830aa6=""
                                                className="components-admin-user-user-allowed-groups-modal__text-8"
                                              >
                                                {ui.text(config.defaultRate)}
                                                {'x'}
                                              </span>
                                            }
                                          </span>
                                        }
                                      </div>
                                    }
                                  </div>
                                }
                              </div>
                            }
                          </div>
                        ))}
                      </div>
                    }
                  </div>
                ) : null}
                {$.publicGroups.length > 0 ? (
                  <div data-s-c70830aa6="">
                    {
                      <div
                        data-s-c70830aa6=""
                        className="components-admin-user-user-allowed-groups-modal__panel-6"
                      >
                        {
                          <div
                            data-s-c70830aa6=""
                            className="components-admin-user-user-allowed-groups-modal__panel-17"
                          />
                        }
                        {
                          <h4
                            data-s-c70830aa6=""
                            className="components-admin-user-user-allowed-groups-modal__heading"
                          >
                            {ui.text($.t('admin.users.publicGroups'))}
                          </h4>
                        }
                        {
                          <span
                            data-s-c70830aa6=""
                            className="components-admin-user-user-allowed-groups-modal__text-2"
                          >
                            {'('}
                            {ui.text($.publicGroupConfigs.length)}
                            {')'}
                          </span>
                        }
                      </div>
                    }
                    {
                      <div
                        data-s-c70830aa6=""
                        className="components-admin-user-user-allowed-groups-modal__panel-8"
                      >
                        {ui.list($.publicGroupConfigs, (config) => (
                          <div
                            key={config.groupId}
                            data-s-c70830aa6=""
                            className="components-admin-user-user-allowed-groups-modal__panel-18"
                          >
                            {
                              <div
                                data-s-c70830aa6=""
                                className="components-admin-user-user-allowed-groups-modal__panel-10"
                              >
                                {
                                  <div
                                    data-s-c70830aa6=""
                                    className="components-admin-user-user-allowed-groups-modal__panel-11"
                                  >
                                    {
                                      <div
                                        data-s-c70830aa6=""
                                        className="components-admin-user-user-allowed-groups-modal__panel-19"
                                      >
                                        {
                                          <svg
                                            {...ui.dom({
                                              'data-s-c70830aa6': '',
                                              className:
                                                'components-admin-user-user-allowed-groups-modal__icon-2',
                                              fill: 'none',
                                              viewBox: '0 0 24 24',
                                              stroke: 'currentColor',
                                              strokeWidth: '3',
                                            })}
                                          >
                                            {
                                              <path
                                                data-s-c70830aa6=""
                                                strokeLinecap="round"
                                                strokeLinejoin="round"
                                                d="M5 13l4 4L19 7"
                                              />
                                            }
                                          </svg>
                                        }
                                      </div>
                                    }
                                  </div>
                                }
                                {
                                  <div
                                    data-s-c70830aa6=""
                                    className="components-admin-user-user-allowed-groups-modal__panel-13"
                                  >
                                    {
                                      <div
                                        data-s-c70830aa6=""
                                        className="components-admin-user-user-allowed-groups-modal__panel-14"
                                      >
                                        {
                                          <span
                                            data-s-c70830aa6=""
                                            className="components-admin-user-user-allowed-groups-modal__text-3"
                                          >
                                            {ui.text(config.groupName)}
                                          </span>
                                        }
                                      </div>
                                    }
                                    {
                                      <div
                                        data-s-c70830aa6=""
                                        className="components-admin-user-user-allowed-groups-modal__panel-15"
                                      >
                                        {
                                          <span
                                            data-s-c70830aa6=""
                                            className="components-admin-user-user-allowed-groups-modal__text-5"
                                          >
                                            {
                                              <PlatformIcon
                                                {...ui.props({
                                                  'data-s-c70830aa6': '',
                                                  platform: config.platform,
                                                  size: 'xs',
                                                })}
                                              />
                                            }
                                            {<span data-s-c70830aa6="">{ui.text(config.platform)}</span>}
                                          </span>
                                        }
                                        {
                                          <span
                                            data-s-c70830aa6=""
                                            className="components-admin-user-user-allowed-groups-modal__text-6"
                                          >
                                            {'•'}
                                          </span>
                                        }
                                        {
                                          <span
                                            data-s-c70830aa6=""
                                            className="components-admin-user-user-allowed-groups-modal__text-7"
                                          >
                                            {ui.text($.t('admin.users.defaultRate'))}
                                            {': '}
                                            {
                                              <span
                                                data-s-c70830aa6=""
                                                className="components-admin-user-user-allowed-groups-modal__text-8"
                                              >
                                                {ui.text(config.defaultRate)}
                                                {'x'}
                                              </span>
                                            }
                                          </span>
                                        }
                                      </div>
                                    }
                                  </div>
                                }
                              </div>
                            }
                          </div>
                        ))}
                      </div>
                    }
                  </div>
                ) : null}
                {$.groups.length === 0 ? (
                  <div
                    data-s-c70830aa6=""
                    className="components-admin-user-user-allowed-groups-modal__panel-20"
                  >
                    {
                      <div
                        data-s-c70830aa6=""
                        className="components-admin-user-user-allowed-groups-modal__panel-21"
                      >
                        {
                          <svg
                            data-s-c70830aa6=""
                            className="components-admin-user-user-allowed-groups-modal__icon-3"
                            fill="none"
                            viewBox="0 0 24 24"
                            stroke="currentColor"
                          >
                            {
                              <path
                                {...ui.dom({
                                  'data-s-c70830aa6': '',
                                  strokeLinecap: 'round',
                                  strokeLinejoin: 'round',
                                  strokeWidth: '2',
                                  d: 'M19 11H5m14 0a2 2 0 012 2v6a2 2 0 01-2 2H5a2 2 0 01-2-2v-6a2 2 0 012-2m14 0V9a2 2 0 00-2-2M5 11V9a2 2 0 012-2m0 0V5a2 2 0 012-2h6a2 2 0 012 2v2M7 7h10',
                                })}
                              />
                            }
                          </svg>
                        }
                      </div>
                    }
                    {
                      <p
                        data-s-c70830aa6=""
                        className="components-admin-user-user-allowed-groups-modal__text-7"
                      >
                        {ui.text($.t('common.noGroupsAvailable'))}
                      </p>
                    }
                  </div>
                ) : null}
              </div>
            )}
          </div>
        ) : null}
      </BaseDialog>
    )
  },
)
