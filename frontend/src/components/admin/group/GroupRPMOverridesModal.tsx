import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { ref, computed, watch, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import type { GroupRPMOverrideEntry } from '@/api/admin/groups'
import type { AdminGroup, AdminUser } from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import Pagination from '@/components/common/Pagination'
import Icon from '@/components/icons/Icon'
import PlatformIcon from '@/components/common/PlatformIcon'
import './GroupRPMOverridesModal.css'

import * as ui from '@/ui/view'

export default ui.view(
  'GroupRPMOverridesModal',
  ['show', 'group'],
  ['onClose', 'onSuccess'],
  ['show'],
  (ctx) => {
    interface LocalEntry extends GroupRPMOverrideEntry {}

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
    const serverEntries = ref<GroupRPMOverrideEntry[]>([])
    const localEntries = ref<LocalEntry[]>([])
    const searchQuery = ref('')
    const searchResults = ref<AdminUser[]>([])
    const showDropdown = ref(false)
    const selectedUser = ref<AdminUser | null>(null)
    const newRpm = ref<number | null>(null)
    const currentPage = ref(1)
    const pageSize = ref(10)

    let searchTimeout: ReturnType<typeof setTimeout>

    const platformColorClass = computed(() => {
      switch (props.group?.platform) {
        case 'anthropic':
          return 'components-admin-group-group-rpmoverrides-modal__state'
        case 'openai':
          return 'components-admin-group-group-rpmoverrides-modal__state-2'
        default:
          return 'components-admin-group-group-rpmoverrides-modal__state-4'
      }
    })

    const isDirty = computed(() => {
      if (localEntries.value.length !== serverEntries.value.length) return true
      const serverMap = new Map(serverEntries.value.map((e) => [e.user_id, e.rpm_override]))
      return localEntries.value.some((e) => serverMap.get(e.user_id) !== e.rpm_override)
    })

    const paginatedLocalEntries = computed(() => {
      const start = (currentPage.value - 1) * pageSize.value
      return localEntries.value.slice(start, start + pageSize.value)
    })

    const cloneEntries = (entries: GroupRPMOverrideEntry[]): LocalEntry[] => {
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
        const entries = await adminAPI.groups.getGroupRPMOverrides(groupId)
        if (!isCurrent()) return
        serverEntries.value = entries
        localEntries.value = cloneEntries(serverEntries.value)
        adjustPage()
      } catch (error) {
        if (!isCurrent()) return
        appStore.showError(t('admin.groups.failedToLoad'))
        console.error('Error loading RPM overrides:', error)
      } finally {
        if (isCurrent()) loading.value = false
      }
    }

    const adjustPage = () => {
      const totalPages = Math.max(1, Math.ceil(localEntries.value.length / pageSize.value))
      if (currentPage.value > totalPages) currentPage.value = totalPages
    }

    let loadRequestId = 0
    watch(
      () => [props.show, props.group?.id] as const,
      ([val]) => {
        loadRequestId++
        if (val && props.group) {
          currentPage.value = 1
          searchQuery.value = ''
          searchResults.value = []
          selectedUser.value = null
          newRpm.value = null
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

    const handleAddLocal = () => {
      if (!selectedUser.value || newRpm.value == null || !Number.isInteger(newRpm.value) || newRpm.value < 0)
        return
      const user = selectedUser.value
      const idx = localEntries.value.findIndex((e) => e.user_id === user.id)
      const entry: LocalEntry = {
        user_id: user.id,
        user_name: user.username || '',
        user_email: user.email,
        user_notes: user.notes || '',
        user_status: user.status || 'active',
        rpm_override: newRpm.value,
      }
      if (idx >= 0) {
        localEntries.value[idx] = entry
      } else {
        localEntries.value.push(entry)
      }
      searchQuery.value = ''
      selectedUser.value = null
      newRpm.value = null
      adjustPage()
    }

    const updateLocalRpm = (userId: string, value: string | number) => {
      const num = typeof value === 'number' ? value : parseInt(value, 10)
      if (isNaN(num) || num < 0) return
      const entry = localEntries.value.find((e) => e.user_id === userId)
      if (entry) entry.rpm_override = num
    }

    const removeLocal = (userId: string) => {
      localEntries.value = localEntries.value.filter((e) => e.user_id !== userId)
      adjustPage()
    }

    const clearing = ref(false)
    const clearAllLocal = async () => {
      if (!props.group || clearing.value) return
      clearing.value = true
      try {
        await adminAPI.groups.clearGroupRPMOverrides(props.group.id)
        localEntries.value = []
        serverEntries.value = []
        appStore.showSuccess(t('admin.groups.rpmSaved'))
      } catch (error) {
        appStore.showError(t('admin.groups.failedToSave'))
        console.error('Error clearing RPM overrides:', error)
      } finally {
        clearing.value = false
      }
    }

    const handleCancel = () => {
      localEntries.value = cloneEntries(serverEntries.value)
      adjustPage()
    }

    const handleSave = async () => {
      if (!props.group) return
      saving.value = true
      try {
        const entries = localEntries.value.map((e) => ({
          user_id: e.user_id,
          rpm_override: e.rpm_override,
        }))
        await adminAPI.groups.batchSetGroupRPMOverrides(props.group.id, entries)
        appStore.showSuccess(t('admin.groups.rpmSaved'))
        emit('success')
        emit('close')
      } catch (error) {
        appStore.showError(t('admin.groups.failedToSave'))
        console.error('Error saving RPM overrides:', error)
      } finally {
        saving.value = false
      }
    }

    const handleClose = () => {
      if (isDirty.value) {
        localEntries.value = cloneEntries(serverEntries.value)
      }
      emit('close')
    }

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
      newRpm,
      selectedUser,
      handleAddLocal,
      clearing,
      clearAllLocal,
      localEntries,
      loading,
      paginatedLocalEntries,
      updateLocalRpm,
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
          'data-s-e695ee9e7': '',
          show: ctx.props.show,
          title: $.t('admin.groups.rpmOverridesTitle'),
          width: 'wide',
          onClose: $.handleClose,
        })}
      >
        {ctx.props.group ? (
          <div data-s-e695ee9e7="" className="components-admin-group-group-rpmoverrides-modal__panel">
            {
              <div data-s-e695ee9e7="" className="components-admin-group-group-rpmoverrides-modal__panel-2">
                {
                  <span
                    {...ui.dom({
                      'data-s-e695ee9e7': '',
                      className: [
                        'components-admin-group-group-rpmoverrides-modal__text',
                        $.platformColorClass,
                      ],
                    })}
                  >
                    {
                      <PlatformIcon
                        {...ui.props({
                          'data-s-e695ee9e7': '',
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
                    data-s-e695ee9e7=""
                    className="components-admin-group-group-rpmoverrides-modal__text-2"
                  >
                    {'|'}
                  </span>
                }
                {
                  <span
                    data-s-e695ee9e7=""
                    className="components-admin-group-group-rpmoverrides-modal__text-3"
                  >
                    {ui.text(ctx.props.group.name)}
                  </span>
                }
                {
                  <span
                    data-s-e695ee9e7=""
                    className="components-admin-group-group-rpmoverrides-modal__text-2"
                  >
                    {'|'}
                  </span>
                }
                {
                  <span
                    data-s-e695ee9e7=""
                    className="components-admin-group-group-rpmoverrides-modal__text-4"
                  >
                    {ui.text($.t('admin.groups.groupRpmDefault'))}
                    {': '}
                    {ui.text(ctx.props.group.rpm_limit || 0)}
                  </span>
                }
              </div>
            }
            {
              <div data-s-e695ee9e7="" className="components-admin-group-group-rpmoverrides-modal__panel-3">
                {
                  <h4
                    data-s-e695ee9e7=""
                    className="components-admin-group-group-rpmoverrides-modal__heading"
                  >
                    {ui.text($.t('admin.groups.addUserRpm'))}
                  </h4>
                }
                {
                  <div
                    data-s-e695ee9e7=""
                    className="components-admin-group-group-rpmoverrides-modal__panel-4"
                  >
                    {
                      <div
                        data-s-e695ee9e7=""
                        className="components-admin-group-group-rpmoverrides-modal__panel-5"
                      >
                        {
                          <input
                            {...ui.dom(
                              {
                                'data-s-e695ee9e7': '',
                                type: 'text',
                                autoComplete: 'off',
                                className: 'components-admin-group-group-rpmoverrides-modal__field input',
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
                            data-s-e695ee9e7=""
                            className="components-admin-group-group-rpmoverrides-modal__panel-6"
                          >
                            {ui.list($.searchResults, (user) => (
                              <LiquidButton
                                key={user.id}
                                {...ui.props({
                                  'data-s-e695ee9e7': '',
                                  variant: 'ghost',
                                  type: 'button',
                                  className: 'components-admin-group-group-rpmoverrides-modal__action',
                                  onClick: () => {
                                    $.selectUser(user)
                                  },
                                })}
                              >
                                {
                                  <span
                                    data-s-e695ee9e7=""
                                    className="components-admin-group-group-rpmoverrides-modal__text-2"
                                  >
                                    {'#'}
                                    {ui.text(user.id)}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-e695ee9e7=""
                                    className="components-admin-group-group-rpmoverrides-modal__text-5"
                                  >
                                    {ui.text(user.username || user.email)}
                                  </span>
                                }
                                {user.username ? (
                                  <span
                                    data-s-e695ee9e7=""
                                    className="components-admin-group-group-rpmoverrides-modal__text-6"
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
                        data-s-e695ee9e7=""
                        className="components-admin-group-group-rpmoverrides-modal__panel-7"
                      >
                        {
                          <input
                            {...ui.dom(
                              {
                                'data-s-e695ee9e7': '',
                                type: 'number',
                                step: '1',
                                min: '0',
                                autoComplete: 'off',
                                className:
                                  'components-admin-group-group-rpmoverrides-modal__field hide-spinner input',
                                placeholder: '100',
                              },
                              ui.control(
                                'input',
                                'number',
                                $.newRpm,
                                ($next: any) => {
                                  $.newRpm = $next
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
                          'data-s-e695ee9e7': '',
                          type: 'button',
                          className:
                            'components-admin-group-group-rpmoverrides-modal__action-2 btn btn-primary',
                          disabled:
                            !$.selectedUser ||
                            $.newRpm == null ||
                            !Number.isInteger($.newRpm) ||
                            $.newRpm < 0,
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
                    data-s-e695ee9e7=""
                    className="components-admin-group-group-rpmoverrides-modal__panel-8"
                  >
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-e695ee9e7': '',
                          variant: 'ghost',
                          type: 'button',
                          disabled: $.clearing,
                          className: 'components-admin-group-group-rpmoverrides-modal__action-3',
                          onClick: $.clearAllLocal,
                        })}
                      >
                        {$.clearing ? (
                          <Icon
                            {...ui.props({
                              'data-s-e695ee9e7': '',
                              name: 'refresh',
                              size: 'sm',
                              className: 'components-admin-group-group-rpmoverrides-modal__icon',
                            })}
                          />
                        ) : null}{' '}
                        {ui.text($.t('admin.groups.clearAll'))}
                      </LiquidButton>
                    }
                  </div>
                ) : null}
              </div>
            }
            {$.loading ? (
              <LoadingState
                {...ui.props({
                  'data-s-e695ee9e7': '',
                  variant: 'section',
                  size: 'sm',
                  className: 'components-admin-group-group-rpmoverrides-modal__panel-9',
                })}
              />
            ) : (
              <div data-s-e695ee9e7="">
                {
                  <h4
                    data-s-e695ee9e7=""
                    className="components-admin-group-group-rpmoverrides-modal__heading"
                  >
                    {ui.text($.t('admin.groups.rpmOverrides'))}
                    {' ('}
                    {ui.text($.localEntries.length)}
                    {') '}
                  </h4>
                }
                {$.localEntries.length === 0 ? (
                  <div
                    data-s-e695ee9e7=""
                    className="components-admin-group-group-rpmoverrides-modal__panel-10"
                  >
                    {ui.text($.t('admin.groups.noRpmOverrides'))}
                  </div>
                ) : (
                  <div data-s-e695ee9e7="">
                    {
                      <div
                        data-s-e695ee9e7=""
                        className="components-admin-group-group-rpmoverrides-modal__panel-11"
                      >
                        {
                          <div
                            data-s-e695ee9e7=""
                            className="components-admin-group-group-rpmoverrides-modal__panel-12"
                          >
                            {
                              <table
                                data-s-e695ee9e7=""
                                className="components-admin-group-group-rpmoverrides-modal__table"
                              >
                                {
                                  <thead
                                    data-s-e695ee9e7=""
                                    className="components-admin-group-group-rpmoverrides-modal__header"
                                  >
                                    {
                                      <tr
                                        data-s-e695ee9e7=""
                                        className="components-admin-group-group-rpmoverrides-modal__row"
                                      >
                                        {
                                          <th
                                            data-s-e695ee9e7=""
                                            className="components-admin-group-group-rpmoverrides-modal__heading-2"
                                          >
                                            {ui.text($.t('admin.groups.columns.userEmail'))}
                                          </th>
                                        }
                                        {
                                          <th
                                            data-s-e695ee9e7=""
                                            className="components-admin-group-group-rpmoverrides-modal__heading-2"
                                          >
                                            {'ID'}
                                          </th>
                                        }
                                        {
                                          <th
                                            data-s-e695ee9e7=""
                                            className="components-admin-group-group-rpmoverrides-modal__heading-2"
                                          >
                                            {ui.text($.t('admin.groups.columns.userName'))}
                                          </th>
                                        }
                                        {
                                          <th
                                            data-s-e695ee9e7=""
                                            className="components-admin-group-group-rpmoverrides-modal__heading-2"
                                          >
                                            {ui.text($.t('admin.groups.columns.userNotes'))}
                                          </th>
                                        }
                                        {
                                          <th
                                            data-s-e695ee9e7=""
                                            className="components-admin-group-group-rpmoverrides-modal__heading-2"
                                          >
                                            {ui.text($.t('admin.groups.columns.userStatus'))}
                                          </th>
                                        }
                                        {
                                          <th
                                            {...ui.dom({
                                              'data-s-e695ee9e7': '',
                                              className:
                                                'components-admin-group-group-rpmoverrides-modal__heading-2',
                                              title: $.t('admin.groups.columns.rpmOverrideHint'),
                                            })}
                                          >
                                            {ui.text($.t('admin.groups.columns.rpmOverride'))}
                                          </th>
                                        }
                                        {
                                          <th
                                            data-s-e695ee9e7=""
                                            className="components-admin-group-group-rpmoverrides-modal__heading-3"
                                          />
                                        }
                                      </tr>
                                    }
                                  </thead>
                                }
                                {
                                  <tbody
                                    data-s-e695ee9e7=""
                                    className="components-admin-group-group-rpmoverrides-modal__body"
                                  >
                                    {ui.list($.paginatedLocalEntries, (entry) => (
                                      <tr
                                        key={entry.user_id}
                                        data-s-e695ee9e7=""
                                        className="components-admin-group-group-rpmoverrides-modal__row-2"
                                      >
                                        {
                                          <td
                                            data-s-e695ee9e7=""
                                            className="components-admin-group-group-rpmoverrides-modal__cell"
                                          >
                                            {ui.text(entry.user_email)}
                                          </td>
                                        }
                                        {
                                          <td
                                            data-s-e695ee9e7=""
                                            className="components-admin-group-group-rpmoverrides-modal__cell-2"
                                          >
                                            {ui.text(entry.user_id)}
                                          </td>
                                        }
                                        {
                                          <td
                                            data-s-e695ee9e7=""
                                            className="components-admin-group-group-rpmoverrides-modal__cell-3"
                                          >
                                            {ui.text(entry.user_name || '-')}
                                          </td>
                                        }
                                        {
                                          <td
                                            {...ui.dom({
                                              'data-s-e695ee9e7': '',
                                              className:
                                                'components-admin-group-group-rpmoverrides-modal__cell-4',
                                              title: entry.user_notes,
                                            })}
                                          >
                                            {ui.text(entry.user_notes || '-')}
                                          </td>
                                        }
                                        {
                                          <td
                                            data-s-e695ee9e7=""
                                            className="components-admin-group-group-rpmoverrides-modal__cell-5"
                                          >
                                            {
                                              <span
                                                {...ui.dom({
                                                  'data-s-e695ee9e7': '',
                                                  className: [
                                                    'components-admin-group-group-rpmoverrides-modal__text-8',
                                                    entry.user_status === 'active'
                                                      ? 'components-admin-group-group-rpmoverrides-modal__text-10'
                                                      : 'components-admin-group-group-rpmoverrides-modal__text-11',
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
                                            data-s-e695ee9e7=""
                                            className="components-admin-group-group-rpmoverrides-modal__cell-5"
                                          >
                                            {
                                              <input
                                                {...ui.dom({
                                                  'data-s-e695ee9e7': '',
                                                  type: 'number',
                                                  step: '1',
                                                  min: '0',
                                                  autoComplete: 'off',
                                                  value: entry.rpm_override,
                                                  className:
                                                    'components-admin-group-group-rpmoverrides-modal__field-2 hide-spinner',
                                                  onNativeChange: ($event: any) => {
                                                    $.updateLocalRpm(
                                                      entry.user_id,
                                                      ($event.target as HTMLInputElement).value,
                                                    )
                                                  },
                                                })}
                                              />
                                            }
                                          </td>
                                        }
                                        {
                                          <td
                                            data-s-e695ee9e7=""
                                            className="components-admin-group-group-rpmoverrides-modal__cell-6"
                                          >
                                            {
                                              <LiquidButton
                                                {...ui.props({
                                                  'data-s-e695ee9e7': '',
                                                  variant: 'ghost',
                                                  type: 'button',
                                                  className:
                                                    'components-admin-group-group-rpmoverrides-modal__action-4',
                                                  onClick: () => {
                                                    $.removeLocal(entry.user_id)
                                                  },
                                                })}
                                              >
                                                {
                                                  <Icon
                                                    {...ui.props({
                                                      'data-s-e695ee9e7': '',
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
                          'data-s-e695ee9e7': '',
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
              <div data-s-e695ee9e7="" className="components-admin-group-group-rpmoverrides-modal__panel-13">
                {$.isDirty ? (
                  <>
                    {
                      <span
                        data-s-e695ee9e7=""
                        className="components-admin-group-group-rpmoverrides-modal__text-7"
                      >
                        {ui.text($.t('admin.groups.unsavedChanges'))}
                      </span>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-e695ee9e7': '',
                          variant: 'ghost',
                          type: 'button',
                          className: 'components-admin-group-group-rpmoverrides-modal__action-5',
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
                    data-s-e695ee9e7=""
                    className="components-admin-group-group-rpmoverrides-modal__panel-14"
                  >
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-e695ee9e7': '',
                          variant: 'ghost',
                          type: 'button',
                          className: 'components-admin-group-group-rpmoverrides-modal__action-6 btn btn-sm',
                          onClick: $.handleClose,
                        })}
                      >
                        {ui.text($.t('common.close'))}
                      </LiquidButton>
                    }
                    {$.isDirty ? (
                      <LiquidButton
                        {...ui.props({
                          'data-s-e695ee9e7': '',
                          size: 'sm',
                          type: 'button',
                          className:
                            'components-admin-group-group-rpmoverrides-modal__action-6 btn btn-primary btn-sm',
                          disabled: $.saving,
                          onClick: $.handleSave,
                        })}
                      >
                        {$.saving ? (
                          <Icon
                            {...ui.props({
                              'data-s-e695ee9e7': '',
                              name: 'refresh',
                              size: 'sm',
                              className: 'components-admin-group-group-rpmoverrides-modal__icon-3',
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
