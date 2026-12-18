import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import LoadingSpinner from '@/components/common/LoadingSpinner'
import { ref, computed, watch, onMounted, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import { formatDateTime } from '@/utils/format'
import type { AdminUser, AdminGroup, ApiKey } from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import GroupBadge from '@/components/common/GroupBadge'
import GroupTransferPicker from '@/components/common/GroupTransferPicker'
import Icon from '@/components/icons/Icon'

import * as ui from '@/ui/view'

export default ui.view('UserApiKeysModal', ['show', 'user'], ['onClose'], ['show'], (ctx) => {
  const props = ctx.inputs<{ show: boolean; user: AdminUser | null }>()
  const emit = ctx.emit
  const { t } = useI18n()
  const appStore = useAppStore()

  const apiKeys = ref<ApiKey[]>([])
  const allGroups = ref<AdminGroup[]>([])
  const loading = ref(false)
  const updatingKeyIds = ref(new Set<string>())
  const groupSelectorKeyId = ref<string | null>(null)
  const showGroupManager = ref(false)
  const scrollContainerRef = ref<HTMLElement | null>(null)

  const selectedKeyForGroup = computed(() => {
    if (groupSelectorKeyId.value === null) return null
    return apiKeys.value.find((k) => k.id === groupSelectorKeyId.value) || null
  })
  const selectedGroupIds = ref<string[]>([])

  const keyGroupOptions = (key: ApiKey): AdminGroup[] => {
    const ids = key.group_ids?.length ? key.group_ids : key.group_id ? [key.group_id] : []
    return ids
      .map(
        (id) =>
          allGroups.value.find((group) => group.id === id) ||
          (key.group_id === id && key.group ? key.group : null),
      )
      .filter((group): group is AdminGroup => Boolean(group))
  }

  watch(
    () => (props.show ? props.user?.id : null),
    async (owner, _, onCleanup) => {
      let current = true
      onCleanup(() => {
        current = false
      })
      apiKeys.value = []
      allGroups.value = []
      closeGroupSelector()
      if (!owner) {
        loading.value = false
        return
      }
      loading.value = true
      void loadGroups(() => current)
      try {
        const res = await adminAPI.users.getUserApiKeys(owner)
        if (current) apiKeys.value = res.items || []
      } catch {
        if (current) apiKeys.value = []
      } finally {
        if (current) loading.value = false
      }
    },
    { immediate: true },
  )

  async function loadGroups(isCurrent: () => boolean) {
    try {
      const groups = await adminAPI.groups.getAll()
      if (isCurrent()) allGroups.value = groups ?? []
    } catch {
      if (isCurrent()) allGroups.value = []
    }
  }

  const openGroupSelector = (key: ApiKey) => {
    if (groupSelectorKeyId.value === key.id) {
      closeGroupSelector()
    } else {
      selectedGroupIds.value = key.group_ids?.length ? [...key.group_ids] : key.group_id ? [key.group_id] : []
      groupSelectorKeyId.value = key.id
      showGroupManager.value = true
    }
  }

  function closeGroupSelector() {
    groupSelectorKeyId.value = null
    showGroupManager.value = false
  }

  const applyGroups = async () => {
    const key = selectedKeyForGroup.value
    if (!key) return
    closeGroupSelector()
    const current = key.group_ids?.length ? key.group_ids : key.group_id ? [key.group_id] : []
    if (JSON.stringify(current) === JSON.stringify(selectedGroupIds.value)) return

    updatingKeyIds.value.add(key.id)
    try {
      const result = await adminAPI.apiKeys.updateApiKeyGroups(key.id, selectedGroupIds.value)
      // Update local data
      const idx = apiKeys.value.findIndex((k) => k.id === key.id)
      if (idx !== -1) {
        apiKeys.value[idx] = result.api_key
      }
      if (result.auto_granted_group_access && result.granted_group_name) {
        appStore.showSuccess(t('admin.users.groupChangedWithGrant', { group: result.granted_group_name }))
      } else {
        appStore.showSuccess(t('admin.users.groupChangedSuccess'))
      }
    } catch (error: any) {
      appStore.showError(error?.message || t('admin.users.groupChangeFailed'))
    } finally {
      updatingKeyIds.value.delete(key.id)
    }
  }

  const handleKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape' && groupSelectorKeyId.value !== null) {
      event.stopPropagation()
      closeGroupSelector()
    }
  }

  const handleClose = () => {
    closeGroupSelector()
    emit('close')
  }

  onMounted(() => {
    document.addEventListener('keydown', handleKeyDown, true)
  })

  onUnmounted(() => {
    document.removeEventListener('keydown', handleKeyDown, true)
  })

  const $ = ui.bindings({
    t,
    handleClose,
    loading,
    apiKeys,
    closeGroupSelector,
    updatingKeyIds,
    openGroupSelector,
    keyGroupOptions,
    formatDateTime,
    showGroupManager,
    selectedKeyForGroup,
    allGroups,
    selectedGroupIds,
    applyGroups,
  })
  return () => (
    <>
      {
        <BaseDialog
          {...ui.props({
            show: ctx.props.show,
            title: $.t('admin.users.userApiKeys'),
            width: 'wide',
            onClose: $.handleClose,
          })}
        >
          {ctx.props.user ? (
            <div className="components-admin-user-user-api-keys-modal__panel">
              {
                <div className="components-admin-user-user-api-keys-modal__panel-2">
                  {
                    <div className="components-admin-user-user-api-keys-modal__panel-3">
                      {
                        <span className="components-admin-user-user-api-keys-modal__text">
                          {ui.text(ctx.props.user.email.charAt(0).toUpperCase())}
                        </span>
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <p className="components-admin-user-user-api-keys-modal__description">
                          {ui.text(ctx.props.user.email)}
                        </p>
                      }
                      {
                        <p className="components-admin-user-user-api-keys-modal__description-2">
                          {ui.text(ctx.props.user.username)}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
              {$.loading ? (
                <LoadingState
                  {...ui.props({
                    variant: 'section',
                    size: 'sm',
                    className: 'components-admin-user-user-api-keys-modal__panel-4',
                  })}
                />
              ) : $.apiKeys.length === 0 ? (
                <div className="components-admin-user-user-api-keys-modal__panel-5">
                  {
                    <p className="components-admin-user-user-api-keys-modal__description-3">
                      {ui.text($.t('admin.users.noApiKeys'))}
                    </p>
                  }
                </div>
              ) : (
                <div
                  {...ui.dom({
                    ref: ctx.attach('scrollContainerRef', scrollContainerRef),
                    className: 'components-admin-user-user-api-keys-modal__panel-6',
                    onScroll: $.closeGroupSelector,
                  })}
                >
                  {ui.list($.apiKeys, (key) => (
                    <div key={key.id} className="components-admin-user-user-api-keys-modal__panel-7">
                      {
                        <div className="components-admin-user-user-api-keys-modal__panel-8">
                          {
                            <div className="components-admin-user-user-api-keys-modal__panel-9">
                              {
                                <div className="components-admin-user-user-api-keys-modal__panel-10">
                                  {
                                    <span className="components-admin-user-user-api-keys-modal__description">
                                      {ui.text(key.name)}
                                    </span>
                                  }
                                  {
                                    <span
                                      {...ui.dom({
                                        className: [
                                          'components-admin-user-user-api-keys-modal__text-5 badge',
                                          key.status === 'active' ? 'badge-success' : 'badge-danger',
                                        ],
                                      })}
                                    >
                                      {ui.text(key.status)}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <p className="components-admin-user-user-api-keys-modal__description-4">
                                  {ui.text(key.key.substring(0, 20))}
                                  {'...'}
                                  {ui.text(key.key.substring(key.key.length - 8))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <button
                              {...ui.dom({
                                'aria-busy': $.updatingKeyIds.has(key.id),
                                type: 'button',
                                className: 'components-admin-user-user-api-keys-modal__action',
                                disabled: $.updatingKeyIds.has(key.id),
                                title: $.t('admin.users.manageGroups'),
                                onClick: () => {
                                  $.openGroupSelector(key)
                                },
                              })}
                            >
                              {$.updatingKeyIds.has(key.id) ? (
                                <LoadingSpinner
                                  {...ui.props({ size: 'sm', color: 'inherit', decorative: true })}
                                />
                              ) : (
                                <Icon {...ui.props({ name: 'grid', size: 'xs' })} />
                              )}
                              {<span>{ui.text($.t('admin.users.manageGroups'))}</span>}
                            </button>
                          }
                        </div>
                      }
                      {
                        <div className="components-admin-user-user-api-keys-modal__panel-11">
                          {
                            <div className="components-admin-user-user-api-keys-modal__panel-12">
                              {
                                <span>
                                  {ui.text($.t('admin.users.group'))}
                                  {':'}
                                </span>
                              }
                              {
                                <div className="components-admin-user-user-api-keys-modal__panel-13">
                                  {$.keyGroupOptions(key).length > 0 ? (
                                    <>
                                      {ui.list($.keyGroupOptions(key).slice(0, 2), (group) => (
                                        <GroupBadge
                                          key={group.id}
                                          {...ui.props({
                                            name: group.name,
                                            platform: group.platform,
                                            subscriptionType: group.subscription_type,
                                            rateMultiplier: group.rate_multiplier,
                                            peakRateEnabled: group.peak_rate_enabled,
                                            peakStart: group.peak_start,
                                            peakEnd: group.peak_end,
                                            peakRateMultiplier: group.peak_rate_multiplier,
                                          })}
                                        />
                                      ))}
                                      {$.keyGroupOptions(key).length > 2 ? (
                                        <span className="components-admin-user-user-api-keys-modal__text-2">
                                          {'+'}
                                          {ui.text($.keyGroupOptions(key).length - 2)}
                                        </span>
                                      ) : null}
                                    </>
                                  ) : (
                                    <span className="components-admin-user-user-api-keys-modal__text-3">
                                      {ui.text($.t('admin.users.none'))}
                                    </span>
                                  )}
                                </div>
                              }
                            </div>
                          }
                          {
                            <div className="components-admin-user-user-api-keys-modal__panel-14">
                              {
                                <span>
                                  {ui.text($.t('admin.users.columns.created'))}
                                  {': '}
                                  {ui.text($.formatDateTime(key.created_at))}
                                </span>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  ))}
                </div>
              )}
            </div>
          ) : null}
        </BaseDialog>
      }
      {
        <BaseDialog
          {...ui.props({
            show: $.showGroupManager,
            title: $.t('admin.users.manageGroups'),
            width: 'normal',
            zIndex: 60,
            onClose: $.closeGroupSelector,
          })}
        >
          {
            <div className="components-admin-user-user-api-keys-modal__panel-15">
              {
                <p className="components-admin-user-user-api-keys-modal__description-5">
                  {ui.text($.selectedKeyForGroup?.name)}
                </p>
              }
              {
                <GroupTransferPicker
                  {...ui.props({
                    groups: $.allGroups,
                    availableLabel: $.t('admin.users.availableGroups'),
                    selectedLabel: $.t('admin.users.selectedGroups'),
                    searchPlaceholder: $.t('admin.users.searchGroups'),
                    emptyLabel: $.t('admin.users.noGroups'),
                    modelValue: $.selectedGroupIds,
                    onUpdateModelValue: ($next: any) => {
                      $.selectedGroupIds = $next
                    },
                  })}
                />
              }
              {
                <div className="components-admin-user-user-api-keys-modal__panel-16">
                  {
                    <span className="components-admin-user-user-api-keys-modal__text-4">
                      {ui.text($.selectedGroupIds.length)} {ui.text($.t('admin.users.group'))}
                    </span>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'ghost',
                        className: 'components-admin-user-user-api-keys-modal__action-2',
                        disabled: $.updatingKeyIds.has($.selectedKeyForGroup?.id || ''),
                        onClick: $.applyGroups,
                      })}
                    >
                      {ui.text($.t('common.save'))}
                    </LiquidButton>
                  }
                </div>
              }
            </div>
          }
        </BaseDialog>
      }
    </>
  )
})
