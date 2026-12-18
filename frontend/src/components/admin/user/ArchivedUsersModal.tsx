import { LiquidButton } from '@/components/liquid'
import { reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI } from '@/api/admin'
import type { AdminUser } from '@/types'
import { useAppStore } from '@/stores/app'
import { formatDateTime, formatPoints } from '@/utils/format'
import BaseDialog from '@/components/common/BaseDialog'
import Pagination from '@/components/common/Pagination'
import './ArchivedUsersModal.css'

import * as ui from '@/ui/view'

export default ui.view('ArchivedUsersModal', ['show'], ['onClose', 'onRestored'], ['show'], (ctx) => {
  const props = ctx.inputs<{ show: boolean }>()
  const emit = ctx.events<{ close: []; restored: [user: AdminUser] }>()
  const { t } = useI18n()
  const appStore = useAppStore()

  const users = ref<AdminUser[]>([])
  const search = ref('')
  const appliedSearch = ref('')
  const loading = ref(false)
  const restoringId = ref<string | null>(null)
  const pagination = reactive({ page: 1, pageSize: 20, total: 0 })

  const loadUsers = async () => {
    loading.value = true
    try {
      const response = await adminAPI.users.listArchived(
        pagination.page,
        pagination.pageSize,
        appliedSearch.value,
      )
      users.value = response.items
      pagination.total = response.total
      if (users.value.length === 0 && pagination.page > 1) {
        pagination.page--
        await loadUsers()
      }
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.users.archive.loadFailed'))
    } finally {
      loading.value = false
    }
  }

  const applySearch = () => {
    appliedSearch.value = search.value.trim()
    pagination.page = 1
    void loadUsers()
  }

  const changePage = (page: number) => {
    pagination.page = page
    void loadUsers()
  }

  const restoreUser = async (user: AdminUser) => {
    restoringId.value = user.id
    try {
      const restored = await adminAPI.users.restoreArchivedUser(user.id)
      emit('restored', restored)
      await loadUsers()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.users.archive.restoreFailed'))
    } finally {
      restoringId.value = null
    }
  }

  watch(
    () => props.show,
    (show) => {
      if (!show) return
      pagination.page = 1
      void loadUsers()
    },
  )

  const $ = ui.bindings({
    t,
    emit,
    applySearch,
    search,
    loading,
    loadUsers,
    users,
    formatPoints,
    formatDateTime,
    restoringId,
    restoreUser,
    pagination,
    changePage,
  })
  return () => (
    <BaseDialog
      {...ui.props({
        'data-s-b2e93b409': '',
        show: ctx.props.show,
        title: $.t('admin.users.archive.title'),
        width: 'wide',
        onClose: () => {
          $.emit('close')
        },
        slots: {
          footer: () => (
            <LiquidButton
              {...ui.props({
                'data-s-b2e93b409': '',
                variant: 'outline',
                className: 'btn btn-secondary',
                type: 'button',
                onClick: () => {
                  $.emit('close')
                },
              })}
            >
              {ui.text($.t('common.close'))}
            </LiquidButton>
          ),
        },
      })}
    >
      {
        <div data-s-b2e93b409="" className="archived-users">
          {
            <p data-s-b2e93b409="" className="archived-users__hint">
              {ui.text($.t('admin.users.archive.hint'))}
            </p>
          }
          {
            <div data-s-b2e93b409="" className="archived-users__toolbar">
              {
                <input
                  {...ui.dom(
                    {
                      'data-s-b2e93b409': '',
                      className: 'input archived-users__search',
                      type: 'text',
                      placeholder: $.t('admin.users.archive.search'),
                      onKeyUp: ui.event(['enter'], $.applySearch),
                    },
                    ui.control(
                      'input',
                      'text',
                      $.search,
                      ($next: any) => {
                        $.search = $next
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
                    'data-s-b2e93b409': '',
                    variant: 'outline',
                    className: 'btn btn-secondary',
                    type: 'button',
                    disabled: $.loading,
                    onClick: $.applySearch,
                  })}
                >
                  {ui.text($.t('common.search'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-b2e93b409': '',
                    variant: 'outline',
                    className: 'btn btn-secondary',
                    type: 'button',
                    disabled: $.loading,
                    onClick: $.loadUsers,
                  })}
                >
                  {ui.text($.t('common.refresh'))}
                </LiquidButton>
              }
            </div>
          }
          {$.loading ? (
            <div data-s-b2e93b409="" className="archived-users__state">
              {ui.text($.t('common.loading'))}
            </div>
          ) : $.users.length === 0 ? (
            <div data-s-b2e93b409="" className="archived-users__state">
              {ui.text($.t('admin.users.archive.empty'))}
            </div>
          ) : (
            <div data-s-b2e93b409="" className="archived-users__table-wrap">
              {
                <table data-s-b2e93b409="" className="archived-users__table">
                  {
                    <thead data-s-b2e93b409="">
                      {
                        <tr data-s-b2e93b409="">
                          {<th data-s-b2e93b409="">{ui.text($.t('admin.users.email'))}</th>}
                          {<th data-s-b2e93b409="">{ui.text($.t('admin.users.columns.balance'))}</th>}
                          {<th data-s-b2e93b409="">{ui.text($.t('admin.users.columns.lastUsed'))}</th>}
                          {<th data-s-b2e93b409="">{ui.text($.t('admin.users.archive.archivedAt'))}</th>}
                          {<th data-s-b2e93b409="">{ui.text($.t('admin.users.columns.actions'))}</th>}
                        </tr>
                      }
                    </thead>
                  }
                  {
                    <tbody data-s-b2e93b409="">
                      {ui.list($.users, (user) => (
                        <tr key={user.id} data-s-b2e93b409="">
                          {
                            <td data-s-b2e93b409="">
                              {<strong data-s-b2e93b409="">{ui.text(user.email)}</strong>}
                              {user.username ? (
                                <small data-s-b2e93b409="">{ui.text(user.username)}</small>
                              ) : null}
                            </td>
                          }
                          {
                            <td data-s-b2e93b409="">
                              {ui.text($.formatPoints(user.available_balance ?? 0))}
                            </td>
                          }
                          {
                            <td data-s-b2e93b409="">
                              {ui.text(user.last_used_at ? $.formatDateTime(user.last_used_at) : '-')}
                            </td>
                          }
                          {
                            <td data-s-b2e93b409="">
                              {ui.text(user.deleted_at ? $.formatDateTime(user.deleted_at) : '-')}
                            </td>
                          }
                          {
                            <td data-s-b2e93b409="">
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-b2e93b409': '',
                                    size: 'sm',
                                    className: 'btn btn-primary btn-sm',
                                    type: 'button',
                                    disabled: $.restoringId === user.id,
                                    onClick: () => {
                                      $.restoreUser(user)
                                    },
                                  })}
                                >
                                  {ui.text(
                                    $.restoringId === user.id
                                      ? $.t('admin.users.archive.restoring')
                                      : $.t('admin.users.archive.restore'),
                                  )}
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
          )}
          {$.pagination.total > 0 ? (
            <Pagination
              {...ui.props({
                'data-s-b2e93b409': '',
                page: $.pagination.page,
                total: $.pagination.total,
                pageSize: $.pagination.pageSize,
                showPageSizeSelector: false,
                onUpdatePage: $.changePage,
              })}
            />
          ) : null}
        </div>
      }
    </BaseDialog>
  )
})
