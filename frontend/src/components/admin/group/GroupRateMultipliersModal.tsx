import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { ref, computed, watch, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import type { GroupRateMultiplierEntry } from '@/api/admin/groups'
import type { AdminGroup, AdminUser } from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import Pagination from '@/components/common/Pagination'
import Icon from '@/components/icons/Icon'
import PlatformIcon from '@/components/common/PlatformIcon'
import './GroupRateMultipliersModal.css'

import * as ui from '@/ui/view'

export default ui.view(
  'GroupRateMultipliersModal',
  ['show', 'group'],
  ['onClose', 'onSuccess'],
  ['show'],
  (ctx) => {
    interface LocalEntry extends GroupRateMultiplierEntry {}

    const props = ctx.inputs<{
      show: boolean
      group: AdminGroup | null
    }>()

    const emit = ctx.events<{
      close: []
      success: []
    }>()

    const { t } = useI18n()
    const appStore = useAppStore()

    const loading = ref(false)
    const saving = ref(false)
    const serverEntries = ref<GroupRateMultiplierEntry[]>([])
    const localEntries = ref<LocalEntry[]>([])
    const searchQuery = ref('')
    const searchResults = ref<AdminUser[]>([])
    const showDropdown = ref(false)
    const selectedUser = ref<AdminUser | null>(null)
    const newRate = ref<number | null>(null)
    const currentPage = ref(1)
    const pageSize = ref(10)
    const batchFactor = ref<number | null>(null)

    let searchTimeout: ReturnType<typeof setTimeout>

    const platformColorClass = computed(() => {
      switch (props.group?.platform) {
        case 'anthropic':
          return 'components-admin-group-group-rate-multipliers-modal__state'
        case 'openai':
          return 'components-admin-group-group-rate-multipliers-modal__state-2'
        default:
          return 'components-admin-group-group-rate-multipliers-modal__state-4'
      }
    })

    // 是否显示"最终倍率"预览列
    const showFinalRate = computed(() => {
      return batchFactor.value != null && batchFactor.value > 0 && batchFactor.value !== 1
    })

    // 计算最终倍率预览
    const computeFinalRate = (rate: number | null | undefined) => {
      const base = rate ?? props.group?.rate_multiplier ?? 1
      if (!batchFactor.value) return base
      return parseFloat((base * batchFactor.value).toFixed(6))
    }

    // 检测是否有未保存的修改
    const isDirty = computed(() => {
      if (localEntries.value.length !== serverEntries.value.length) return true
      const serverMap = new Map(serverEntries.value.map((e) => [e.user_id, e.rate_multiplier ?? null]))
      return localEntries.value.some((e) => serverMap.get(e.user_id) !== (e.rate_multiplier ?? null))
    })

    const paginatedLocalEntries = computed(() => {
      const start = (currentPage.value - 1) * pageSize.value
      return localEntries.value.slice(start, start + pageSize.value)
    })

    const cloneEntries = (entries: GroupRateMultiplierEntry[]): LocalEntry[] => {
      return entries.map((e) => ({ ...e }))
    }

    const loadEntries = async () => {
      if (!props.group) return
      const requestId = ++loadRequestId
      serverEntries.value = []
      localEntries.value = []
      const groupId = props.group.id
      const isCurrent = () => requestId === loadRequestId && props.show && props.group?.id === groupId
      loading.value = true
      try {
        const raw = await adminAPI.groups.getGroupRateMultipliers(groupId)
        if (!isCurrent()) return
        // 仅显示已设置 rate_multiplier 的条目；rpm_override 在另一个弹窗管理，保留不动
        serverEntries.value = raw.filter((e) => e.rate_multiplier != null)
        localEntries.value = cloneEntries(serverEntries.value)
        adjustPage()
      } catch (error) {
        if (!isCurrent()) return
        appStore.showError(t('admin.groups.failedToLoad'))
        console.error('Error loading group rate multipliers:', error)
      } finally {
        if (isCurrent()) loading.value = false
      }
    }

    const adjustPage = () => {
      const totalPages = Math.max(1, Math.ceil(localEntries.value.length / pageSize.value))
      if (currentPage.value > totalPages) {
        currentPage.value = totalPages
      }
    }

    let loadRequestId = 0
    watch(
      () => [props.show, props.group?.id] as const,
      ([val]) => {
        loadRequestId++
        if (val && props.group) {
          currentPage.value = 1
          batchFactor.value = null
          searchQuery.value = ''
          searchResults.value = []
          selectedUser.value = null
          newRate.value = null
          loadEntries()
        }
      },
    )

    const handlePageSizeChange = (newSize: number) => {
      pageSize.value = newSize
      currentPage.value = 1
    }

    const handleSearchUsers = () => {
      clearTimeout(searchTimeout)
      selectedUser.value = null
      if (!searchQuery.value.trim()) {
        searchResults.value = []
        showDropdown.value = false
        return
      }
      searchTimeout = setTimeout(async () => {
        try {
          const res = await adminAPI.users.list(1, 10, { search: searchQuery.value.trim() })
          searchResults.value = res.items
          showDropdown.value = true
        } catch {
          searchResults.value = []
        }
      }, 300)
    }

    const selectUser = (user: AdminUser) => {
      selectedUser.value = user
      searchQuery.value = user.email
      showDropdown.value = false
      searchResults.value = []
    }

    // 本地添加（或覆盖已有用户）
    const handleAddLocal = () => {
      if (!selectedUser.value || newRate.value == null || newRate.value <= 0) return
      const user = selectedUser.value
      const idx = localEntries.value.findIndex((e) => e.user_id === user.id)
      const entry: LocalEntry = {
        user_id: user.id,
        user_name: user.username || '',
        user_email: user.email,
        user_notes: user.notes || '',
        user_status: user.status || 'active',
        rate_multiplier: newRate.value,
        rpm_override: null,
      }
      if (idx >= 0) {
        localEntries.value[idx] = entry
      } else {
        localEntries.value.push(entry)
      }
      searchQuery.value = ''
      selectedUser.value = null
      newRate.value = null
      adjustPage()
    }

    // 本地修改倍率
    const updateLocalRate = (userId: string, value: string) => {
      const entry = localEntries.value.find((e) => e.user_id === userId)
      if (!entry) return
      if (value.trim() === '') {
        entry.rate_multiplier = null
        return
      }
      const num = parseFloat(value)
      if (!Number.isFinite(num) || num <= 0) return
      entry.rate_multiplier = num
    }

    // 本地删除
    const removeLocal = (userId: string) => {
      localEntries.value = localEntries.value.filter((e) => e.user_id !== userId)
      adjustPage()
    }

    // 批量乘数应用到本地
    const applyBatchFactor = () => {
      if (!batchFactor.value || batchFactor.value <= 0) return
      for (const entry of localEntries.value) {
        if (entry.rate_multiplier != null) {
          entry.rate_multiplier = parseFloat((entry.rate_multiplier * batchFactor.value).toFixed(6))
        }
      }
      batchFactor.value = null
    }

    // 本地清空
    const clearAllLocal = () => {
      localEntries.value = []
    }

    // 取消：恢复到服务器数据
    const handleCancel = () => {
      localEntries.value = cloneEntries(serverEntries.value)
      batchFactor.value = null
      adjustPage()
    }

    // 保存：一次性提交所有数据（只提交 rate_multiplier；rpm_override 由独立弹窗管理）
    const handleSave = async () => {
      if (!props.group) return
      saving.value = true
      try {
        const entries = localEntries.value
          .filter((e) => e.rate_multiplier != null)
          .map((e) => ({
            user_id: e.user_id,
            rate_multiplier: e.rate_multiplier as number,
          }))
        await adminAPI.groups.batchSetGroupRateMultipliers(props.group.id, entries)
        appStore.showSuccess(t('admin.groups.rateSaved'))
        emit('success')
        emit('close')
      } catch (error) {
        appStore.showError(t('admin.groups.failedToSave'))
        console.error('Error saving rate multipliers:', error)
      } finally {
        saving.value = false
      }
    }

    // 关闭时如果有未保存修改，先恢复
    const handleClose = () => {
      if (isDirty.value) {
        localEntries.value = cloneEntries(serverEntries.value)
      }
      emit('close')
    }

    // 点击外部关闭下拉
    const handleClickOutside = () => {
      showDropdown.value = false
    }

    if (typeof document !== 'undefined') {
      document.addEventListener('click', handleClickOutside)
    }
    onUnmounted(() => {
      loadRequestId++
      clearTimeout(searchTimeout)
      document.removeEventListener('click', handleClickOutside)
    })

    const $ = ui.bindings({
      t,
      handleClose,
      platformColorClass,
      handleSearchUsers,
      showDropdown,
      searchQuery,
      searchResults,
      selectUser,
      newRate,
      selectedUser,
      handleAddLocal,
      batchFactor,
      applyBatchFactor,
      clearAllLocal,
      localEntries,
      loading,
      showFinalRate,
      paginatedLocalEntries,
      props,
      updateLocalRate,
      computeFinalRate,
      removeLocal,
      currentPage,
      pageSize,
      handlePageSizeChange,
      handleCancel,
      isDirty,
      saving,
      handleSave,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          'data-s-e8cec68d6': '',
          show: ctx.props.show,
          title: $.t('admin.groups.rateMultipliersTitle'),
          width: 'wide',
          onClose: $.handleClose,
        })}
      >
        {ctx.props.group ? (
          <div data-s-e8cec68d6="" className="components-admin-group-group-rate-multipliers-modal__panel">
            {
              <div
                data-s-e8cec68d6=""
                className="components-admin-group-group-rate-multipliers-modal__panel-2"
              >
                {
                  <span
                    {...ui.dom({
                      'data-s-e8cec68d6': '',
                      className: [
                        'components-admin-group-group-rate-multipliers-modal__text',
                        $.platformColorClass,
                      ],
                    })}
                  >
                    {
                      <PlatformIcon
                        {...ui.props({
                          'data-s-e8cec68d6': '',
                          platform: ctx.props.group.platform,
                          size: 'sm',
                        })}
                      />
                    }{' '}
                    {ui.text($.t('admin.groups.platforms.' + ctx.props.group.platform))}
                  </span>
                }
                {
                  <span
                    data-s-e8cec68d6=""
                    className="components-admin-group-group-rate-multipliers-modal__text-2"
                  >
                    {'|'}
                  </span>
                }
                {
                  <span
                    data-s-e8cec68d6=""
                    className="components-admin-group-group-rate-multipliers-modal__text-3"
                  >
                    {ui.text(ctx.props.group.name)}
                  </span>
                }
                {
                  <span
                    data-s-e8cec68d6=""
                    className="components-admin-group-group-rate-multipliers-modal__text-2"
                  >
                    {'|'}
                  </span>
                }
                {
                  <span
                    data-s-e8cec68d6=""
                    className="components-admin-group-group-rate-multipliers-modal__text-4"
                  >
                    {ui.text($.t('admin.groups.columns.rateMultiplier'))}
                    {': '}
                    {ui.text(ctx.props.group.rate_multiplier)}
                    {'x '}
                  </span>
                }
              </div>
            }
            {
              <div
                data-s-e8cec68d6=""
                className="components-admin-group-group-rate-multipliers-modal__panel-3"
              >
                {
                  <h4
                    data-s-e8cec68d6=""
                    className="components-admin-group-group-rate-multipliers-modal__heading"
                  >
                    {ui.text($.t('admin.groups.addUserRate'))}
                  </h4>
                }
                {
                  <div
                    data-s-e8cec68d6=""
                    className="components-admin-group-group-rate-multipliers-modal__panel-4"
                  >
                    {
                      <div
                        data-s-e8cec68d6=""
                        className="components-admin-group-group-rate-multipliers-modal__panel-5"
                      >
                        {
                          <input
                            {...ui.dom(
                              {
                                'data-s-e8cec68d6': '',
                                type: 'text',
                                autoComplete: 'off',
                                className: 'components-admin-group-group-rate-multipliers-modal__field input',
                                placeholder: $.t('admin.groups.searchUserPlaceholder'),
                                onInput: $.handleSearchUsers,
                                onFocus: () => {
                                  $.showDropdown = true
                                },
                              },
                              ui.control(
                                'input',
                                'text',
                                $.searchQuery,
                                ($next: any) => {
                                  $.searchQuery = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                        {$.showDropdown && $.searchResults.length > 0 ? (
                          <div
                            data-s-e8cec68d6=""
                            className="components-admin-group-group-rate-multipliers-modal__panel-6"
                          >
                            {ui.list($.searchResults, (user) => (
                              <LiquidButton
                                key={user.id}
                                {...ui.props({
                                  'data-s-e8cec68d6': '',
                                  variant: 'ghost',
                                  type: 'button',
                                  className: 'components-admin-group-group-rate-multipliers-modal__action',
                                  onClick: () => {
                                    $.selectUser(user)
                                  },
                                })}
                              >
                                {
                                  <span
                                    data-s-e8cec68d6=""
                                    className="components-admin-group-group-rate-multipliers-modal__text-2"
                                  >
                                    {'#'}
                                    {ui.text(user.id)}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-e8cec68d6=""
                                    className="components-admin-group-group-rate-multipliers-modal__text-5"
                                  >
                                    {ui.text(user.username || user.email)}
                                  </span>
                                }
                                {user.username ? (
                                  <span
                                    data-s-e8cec68d6=""
                                    className="components-admin-group-group-rate-multipliers-modal__text-6"
                                  >
                                    {ui.text(user.email)}
                                  </span>
                                ) : null}
                              </LiquidButton>
                            ))}
                          </div>
                        ) : null}
                      </div>
                    }
                    {
                      <div
                        data-s-e8cec68d6=""
                        className="components-admin-group-group-rate-multipliers-modal__panel-7"
                      >
                        {
                          <input
                            {...ui.dom(
                              {
                                'data-s-e8cec68d6': '',
                                type: 'number',
                                step: '0.001',
                                min: '0',
                                autoComplete: 'off',
                                className:
                                  'components-admin-group-group-rate-multipliers-modal__field hide-spinner input',
                                placeholder: '1.0',
                              },
                              ui.control(
                                'input',
                                'number',
                                $.newRate,
                                ($next: any) => {
                                  $.newRate = $next
                                },
                                ['number'],
                                undefined,
                              ),
                            )}
                          />
                        }
                      </div>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-e8cec68d6': '',
                          type: 'button',
                          className:
                            'components-admin-group-group-rate-multipliers-modal__action-2 btn btn-primary',
                          disabled: !$.selectedUser || $.newRate == null || $.newRate <= 0,
                          onClick: $.handleAddLocal,
                        })}
                      >
                        {ui.text($.t('common.add'))}
                      </LiquidButton>
                    }
                  </div>
                }
                {$.localEntries.length > 0 ? (
                  <div
                    data-s-e8cec68d6=""
                    className="components-admin-group-group-rate-multipliers-modal__panel-8"
                  >
                    {
                      <span
                        data-s-e8cec68d6=""
                        className="components-admin-group-group-rate-multipliers-modal__text-7"
                      >
                        {ui.text($.t('admin.groups.batchAdjust'))}
                      </span>
                    }
                    {
                      <div
                        data-s-e8cec68d6=""
                        className="components-admin-group-group-rate-multipliers-modal__panel-9"
                      >
                        {
                          <span
                            data-s-e8cec68d6=""
                            className="components-admin-group-group-rate-multipliers-modal__text-6"
                          >
                            {'×'}
                          </span>
                        }
                        {
                          <input
                            {...ui.dom(
                              {
                                'data-s-e8cec68d6': '',
                                type: 'number',
                                step: '0.1',
                                min: '0',
                                autoComplete: 'off',
                                className:
                                  'components-admin-group-group-rate-multipliers-modal__field-2 hide-spinner',
                                placeholder: '0.5',
                              },
                              ui.control(
                                'input',
                                'number',
                                $.batchFactor,
                                ($next: any) => {
                                  $.batchFactor = $next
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
                              'data-s-e8cec68d6': '',
                              size: 'sm',
                              type: 'button',
                              className:
                                'components-admin-group-group-rate-multipliers-modal__action-3 btn btn-primary btn-sm',
                              disabled: !$.batchFactor || $.batchFactor <= 0,
                              onClick: $.applyBatchFactor,
                            })}
                          >
                            {ui.text($.t('admin.groups.applyMultiplier'))}
                          </LiquidButton>
                        }
                      </div>
                    }
                    {
                      <div
                        data-s-e8cec68d6=""
                        className="components-admin-group-group-rate-multipliers-modal__panel-10"
                      >
                        {
                          <LiquidButton
                            {...ui.props({
                              'data-s-e8cec68d6': '',
                              variant: 'ghost',
                              type: 'button',
                              className: 'components-admin-group-group-rate-multipliers-modal__action-4',
                              onClick: $.clearAllLocal,
                            })}
                          >
                            {ui.text($.t('admin.groups.clearAll'))}
                          </LiquidButton>
                        }
                      </div>
                    }
                  </div>
                ) : null}
              </div>
            }
            {$.loading ? (
              <LoadingState
                {...ui.props({
                  'data-s-e8cec68d6': '',
                  variant: 'section',
                  size: 'sm',
                  className: 'components-admin-group-group-rate-multipliers-modal__panel-11',
                })}
              />
            ) : (
              <div data-s-e8cec68d6="">
                {
                  <h4
                    data-s-e8cec68d6=""
                    className="components-admin-group-group-rate-multipliers-modal__heading"
                  >
                    {ui.text($.t('admin.groups.rateMultipliers'))}
                    {' ('}
                    {ui.text($.localEntries.length)}
                    {') '}
                  </h4>
                }
                {$.localEntries.length === 0 ? (
                  <div
                    data-s-e8cec68d6=""
                    className="components-admin-group-group-rate-multipliers-modal__panel-12"
                  >
                    {ui.text($.t('admin.groups.noRateMultipliers'))}
                  </div>
                ) : (
                  <div data-s-e8cec68d6="">
                    {
                      <div
                        data-s-e8cec68d6=""
                        className="components-admin-group-group-rate-multipliers-modal__panel-13"
                      >
                        {
                          <div
                            data-s-e8cec68d6=""
                            className="components-admin-group-group-rate-multipliers-modal__panel-14"
                          >
                            {
                              <table
                                data-s-e8cec68d6=""
                                className="components-admin-group-group-rate-multipliers-modal__table"
                              >
                                {
                                  <thead
                                    data-s-e8cec68d6=""
                                    className="components-admin-group-group-rate-multipliers-modal__header"
                                  >
                                    {
                                      <tr
                                        data-s-e8cec68d6=""
                                        className="components-admin-group-group-rate-multipliers-modal__row"
                                      >
                                        {
                                          <th
                                            data-s-e8cec68d6=""
                                            className="components-admin-group-group-rate-multipliers-modal__heading-2"
                                          >
                                            {ui.text($.t('admin.groups.columns.userEmail'))}
                                          </th>
                                        }
                                        {
                                          <th
                                            data-s-e8cec68d6=""
                                            className="components-admin-group-group-rate-multipliers-modal__heading-2"
                                          >
                                            {'ID'}
                                          </th>
                                        }
                                        {
                                          <th
                                            data-s-e8cec68d6=""
                                            className="components-admin-group-group-rate-multipliers-modal__heading-2"
                                          >
                                            {ui.text($.t('admin.groups.columns.userName'))}
                                          </th>
                                        }
                                        {
                                          <th
                                            data-s-e8cec68d6=""
                                            className="components-admin-group-group-rate-multipliers-modal__heading-2"
                                          >
                                            {ui.text($.t('admin.groups.columns.userNotes'))}
                                          </th>
                                        }
                                        {
                                          <th
                                            data-s-e8cec68d6=""
                                            className="components-admin-group-group-rate-multipliers-modal__heading-2"
                                          >
                                            {ui.text($.t('admin.groups.columns.userStatus'))}
                                          </th>
                                        }
                                        {
                                          <th
                                            data-s-e8cec68d6=""
                                            className="components-admin-group-group-rate-multipliers-modal__heading-2"
                                          >
                                            {ui.text($.t('admin.groups.columns.rateMultiplier'))}
                                          </th>
                                        }
                                        {$.showFinalRate ? (
                                          <th
                                            data-s-e8cec68d6=""
                                            className="components-admin-group-group-rate-multipliers-modal__heading-3"
                                          >
                                            {ui.text($.t('admin.groups.finalRate'))}
                                          </th>
                                        ) : null}
                                        {
                                          <th
                                            data-s-e8cec68d6=""
                                            className="components-admin-group-group-rate-multipliers-modal__heading-4"
                                          />
                                        }
                                      </tr>
                                    }
                                  </thead>
                                }
                                {
                                  <tbody
                                    data-s-e8cec68d6=""
                                    className="components-admin-group-group-rate-multipliers-modal__body"
                                  >
                                    {ui.list($.paginatedLocalEntries, (entry) => (
                                      <tr
                                        key={entry.user_id}
                                        data-s-e8cec68d6=""
                                        className="components-admin-group-group-rate-multipliers-modal__row-2"
                                      >
                                        {
                                          <td
                                            data-s-e8cec68d6=""
                                            className="components-admin-group-group-rate-multipliers-modal__cell"
                                          >
                                            {ui.text(entry.user_email)}
                                          </td>
                                        }
                                        {
                                          <td
                                            data-s-e8cec68d6=""
                                            className="components-admin-group-group-rate-multipliers-modal__cell-2"
                                          >
                                            {ui.text(entry.user_id)}
                                          </td>
                                        }
                                        {
                                          <td
                                            data-s-e8cec68d6=""
                                            className="components-admin-group-group-rate-multipliers-modal__cell-3"
                                          >
                                            {ui.text(entry.user_name || '-')}
                                          </td>
                                        }
                                        {
                                          <td
                                            {...ui.dom({
                                              'data-s-e8cec68d6': '',
                                              className:
                                                'components-admin-group-group-rate-multipliers-modal__cell-4',
                                              title: entry.user_notes,
                                            })}
                                          >
                                            {ui.text(entry.user_notes || '-')}
                                          </td>
                                        }
                                        {
                                          <td
                                            data-s-e8cec68d6=""
                                            className="components-admin-group-group-rate-multipliers-modal__cell-5"
                                          >
                                            {
                                              <span
                                                {...ui.dom({
                                                  'data-s-e8cec68d6': '',
                                                  className: [
                                                    'components-admin-group-group-rate-multipliers-modal__text-9',
                                                    entry.user_status === 'active'
                                                      ? 'components-admin-group-group-rate-multipliers-modal__text-11'
                                                      : 'components-admin-group-group-rate-multipliers-modal__text-12',
                                                  ],
                                                })}
                                              >
                                                {ui.text(entry.user_status)}
                                              </span>
                                            }
                                          </td>
                                        }
                                        {
                                          <td
                                            data-s-e8cec68d6=""
                                            className="components-admin-group-group-rate-multipliers-modal__cell-5"
                                          >
                                            {
                                              <input
                                                {...ui.dom({
                                                  'data-s-e8cec68d6': '',
                                                  type: 'number',
                                                  step: '0.001',
                                                  min: '0.001',
                                                  autoComplete: 'off',
                                                  value: entry.rate_multiplier ?? '',
                                                  placeholder: String($.props.group?.rate_multiplier ?? 1),
                                                  className:
                                                    'components-admin-group-group-rate-multipliers-modal__field-3 hide-spinner',
                                                  onNativeChange: ($event: any) => {
                                                    $.updateLocalRate(
                                                      entry.user_id,
                                                      ($event.target as HTMLInputElement).value,
                                                    )
                                                  },
                                                })}
                                              />
                                            }
                                          </td>
                                        }
                                        {$.showFinalRate ? (
                                          <td
                                            data-s-e8cec68d6=""
                                            className="components-admin-group-group-rate-multipliers-modal__cell-6"
                                          >
                                            {ui.text($.computeFinalRate(entry.rate_multiplier))}
                                          </td>
                                        ) : null}
                                        {
                                          <td
                                            data-s-e8cec68d6=""
                                            className="components-admin-group-group-rate-multipliers-modal__cell-7"
                                          >
                                            {
                                              <LiquidButton
                                                {...ui.props({
                                                  'data-s-e8cec68d6': '',
                                                  variant: 'ghost',
                                                  type: 'button',
                                                  className:
                                                    'components-admin-group-group-rate-multipliers-modal__action-5',
                                                  onClick: () => {
                                                    $.removeLocal(entry.user_id)
                                                  },
                                                })}
                                              >
                                                {
                                                  <Icon
                                                    {...ui.props({
                                                      'data-s-e8cec68d6': '',
                                                      name: 'trash',
                                                      size: 'sm',
                                                    })}
                                                  />
                                                }
                                              </LiquidButton>
                                            }
                                          </td>
                                        }
                                      </tr>
                                    ))}
                                  </tbody>
                                }
                              </table>
                            }
                          </div>
                        }
                      </div>
                    }
                    {
                      <Pagination
                        {...ui.props({
                          'data-s-e8cec68d6': '',
                          total: $.localEntries.length,
                          page: $.currentPage,
                          pageSize: $.pageSize,
                          onUpdatePage: ($event: any) => {
                            $.currentPage = $event
                          },
                          onUpdatePageSize: $.handlePageSizeChange,
                        })}
                      />
                    }
                  </div>
                )}
              </div>
            )}
            {
              <div
                data-s-e8cec68d6=""
                className="components-admin-group-group-rate-multipliers-modal__panel-15"
              >
                {$.isDirty ? (
                  <>
                    {
                      <span
                        data-s-e8cec68d6=""
                        className="components-admin-group-group-rate-multipliers-modal__text-8"
                      >
                        {ui.text($.t('admin.groups.unsavedChanges'))}
                      </span>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-e8cec68d6': '',
                          variant: 'ghost',
                          type: 'button',
                          className: 'components-admin-group-group-rate-multipliers-modal__action-6',
                          onClick: $.handleCancel,
                        })}
                      >
                        {ui.text($.t('admin.groups.revertChanges'))}
                      </LiquidButton>
                    }
                  </>
                ) : null}
                {
                  <div
                    data-s-e8cec68d6=""
                    className="components-admin-group-group-rate-multipliers-modal__panel-16"
                  >
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-e8cec68d6': '',
                          variant: 'ghost',
                          type: 'button',
                          className:
                            'components-admin-group-group-rate-multipliers-modal__action-7 btn btn-sm',
                          onClick: $.handleClose,
                        })}
                      >
                        {ui.text($.t('common.close'))}
                      </LiquidButton>
                    }
                    {$.isDirty ? (
                      <LiquidButton
                        {...ui.props({
                          'data-s-e8cec68d6': '',
                          size: 'sm',
                          type: 'button',
                          className:
                            'components-admin-group-group-rate-multipliers-modal__action-7 btn btn-primary btn-sm',
                          disabled: $.saving,
                          onClick: $.handleSave,
                        })}
                      >
                        {$.saving ? (
                          <Icon
                            {...ui.props({
                              'data-s-e8cec68d6': '',
                              name: 'refresh',
                              size: 'sm',
                              className: 'components-admin-group-group-rate-multipliers-modal__icon-2',
                            })}
                          />
                        ) : null}{' '}
                        {ui.text($.t('common.save'))}
                      </LiquidButton>
                    ) : null}
                  </div>
                }
              </div>
            }
          </div>
        ) : null}
      </BaseDialog>
    )
  },
)
