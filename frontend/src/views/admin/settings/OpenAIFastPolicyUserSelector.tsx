import { LiquidButton, LiquidInput } from '@/components/liquid'
import { computed, onMounted, onUnmounted, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI } from '@/api/admin'
import type { SimpleUser } from '@/api/admin/usage'
import Icon from '@/components/icons/Icon'

import * as ui from '@/ui/view'

export default ui.view('OpenAIFastPolicyUserSelector', ['modelValue'], ['onUpdateModelValue'], [], (ctx) => {
  const props = ctx.inputs<{
    modelValue: string[]
  }>()

  const emit = ctx.events<{
    'update:modelValue': [value: string[]]
  }>()

  const { t } = useI18n()
  const containerRef = ref<HTMLElement | null>(null)
  const searchQuery = ref('')
  const searchResults = ref<SimpleUser[]>([])
  const searchLoading = ref(false)
  const showDropdown = ref(false)
  const selectedUsers = ref<Record<string, SimpleUser>>({})
  let searchTimer: ReturnType<typeof setTimeout> | null = null
  let searchSequence = 0

  const selectedUserIds = computed(() => Array.from(new Set(props.modelValue.filter(Boolean))))

  const availableResults = computed(() => {
    const selected = new Set(selectedUserIds.value)
    return searchResults.value
      .filter((user) => !selected.has(user.id))
      .sort((a, b) => Number(a.deleted) - Number(b.deleted))
  })

  function selectedUserLabel(userId: string): string {
    return (
      selectedUsers.value[userId]?.email ||
      t('admin.settings.openaiFastPolicy.userIdFallback', { id: userId })
    )
  }

  function clearPendingSearch(): void {
    if (searchTimer) {
      clearTimeout(searchTimer)
      searchTimer = null
    }
    searchSequence += 1
  }

  function debounceSearch(): void {
    clearPendingSearch()
    const query = searchQuery.value.trim()
    showDropdown.value = true
    if (!query) {
      searchResults.value = []
      searchLoading.value = false
      return
    }

    const sequence = searchSequence
    searchTimer = setTimeout(async () => {
      searchLoading.value = true
      try {
        const results = await adminAPI.usage.searchUsers(query)
        if (sequence === searchSequence) {
          searchResults.value = results
        }
      } catch {
        if (sequence === searchSequence) {
          searchResults.value = []
        }
      } finally {
        if (sequence === searchSequence) {
          searchLoading.value = false
        }
      }
    }, 300)
  }

  function selectUser(user: SimpleUser): void {
    selectedUsers.value = { ...selectedUsers.value, [user.id]: user }
    emit('update:modelValue', [...selectedUserIds.value, user.id])
    clearPendingSearch()
    searchQuery.value = ''
    searchResults.value = []
    searchLoading.value = false
    showDropdown.value = false
  }

  function removeUser(userId: string): void {
    emit(
      'update:modelValue',
      selectedUserIds.value.filter((id) => id !== userId),
    )
  }

  async function hydrateSelectedUsers(userIds: string[]): Promise<void> {
    const missing = userIds.filter((id) => !selectedUsers.value[id])
    if (missing.length === 0) return

    const users = await Promise.all(
      missing.map(async (id) => {
        try {
          const user = await adminAPI.users.getById(id, true)
          return {
            id: user.id,
            email: user.email,
            deleted: Boolean(user.deleted_at),
          } satisfies SimpleUser
        } catch {
          return null
        }
      }),
    )

    const next = { ...selectedUsers.value }
    for (const user of users) {
      if (user && props.modelValue.includes(user.id)) {
        next[user.id] = user
      }
    }
    selectedUsers.value = next
  }

  function handleDocumentClick(event: MouseEvent): void {
    const target = event.target as Node | null
    if (target && !containerRef.value?.contains(target)) {
      showDropdown.value = false
    }
  }

  watch(
    selectedUserIds,
    (userIds) => {
      void hydrateSelectedUsers(userIds)
    },
    { immediate: true },
  )

  onMounted(() => {
    document.addEventListener('click', handleDocumentClick)
  })

  onUnmounted(() => {
    clearPendingSearch()
    document.removeEventListener('click', handleDocumentClick)
  })

  const $ = ui.bindings({
    selectedUserIds,
    selectedUserLabel,
    t,
    selectedUsers,
    removeUser,
    debounceSearch,
    showDropdown,
    searchQuery,
    searchLoading,
    availableResults,
    selectUser,
  })
  return () => (
    <div
      {...ui.dom({
        ref: ctx.attach('containerRef', containerRef),
        className: 'views-admin-settings-open-aifast-policy-user-selector__panel',
      })}
    >
      {$.selectedUserIds.length > 0 ? (
        <div className="views-admin-settings-open-aifast-policy-user-selector__panel-2">
          {ui.list($.selectedUserIds, (userId) => (
            <span key={userId} className="views-admin-settings-open-aifast-policy-user-selector__text">
              {
                <span
                  {...ui.dom({
                    className: 'views-admin-settings-open-aifast-policy-user-selector__text-2',
                    title: $.selectedUserLabel(userId),
                  })}
                >
                  {ui.text($.selectedUserLabel(userId))}
                </span>
              }
              {
                <span className="views-admin-settings-open-aifast-policy-user-selector__text-3">
                  {'#'}
                  {ui.text(userId)}
                </span>
              }
              {$.selectedUsers[userId]?.deleted ? (
                <span className="views-admin-settings-open-aifast-policy-user-selector__text-3">
                  {ui.text($.t('admin.settings.openaiFastPolicy.userDeleted'))}
                </span>
              ) : null}
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'ghost',
                    type: 'button',
                    className: 'views-admin-settings-open-aifast-policy-user-selector__action',
                    'aria-label': $.t('admin.settings.openaiFastPolicy.removeUser'),
                    title: $.t('admin.settings.openaiFastPolicy.removeUser'),
                    onClick: () => {
                      $.removeUser(userId)
                    },
                  })}
                >
                  {<Icon {...ui.props({ name: 'x', size: 'xs', strokeWidth: 2 })} />}
                </LiquidButton>
              }
            </span>
          ))}
        </div>
      ) : null}
      {
        <div className="views-admin-settings-open-aifast-policy-user-selector__panel">
          {
            <Icon
              {...ui.props({
                name: 'search',
                size: 'sm',
                className: 'views-admin-settings-open-aifast-policy-user-selector__icon',
              })}
            />
          }
          {
            <LiquidInput
              {...ui.dom(
                {
                  type: 'text',
                  autoComplete: 'off',
                  className: 'views-admin-settings-open-aifast-policy-user-selector__field input input-sm',
                  placeholder: $.t('admin.settings.openaiFastPolicy.userSearchPlaceholder'),
                  onInput: $.debounceSearch,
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
        </div>
      }
      {$.showDropdown && $.searchQuery.trim() ? (
        <div className="views-admin-settings-open-aifast-policy-user-selector__panel-3 dropdown dropdown--menu">
          {$.searchLoading ? (
            <div className="views-admin-settings-open-aifast-policy-user-selector__panel-4">
              {ui.text($.t('common.loading'))}
            </div>
          ) : $.availableResults.length === 0 ? (
            <div className="views-admin-settings-open-aifast-policy-user-selector__panel-4">
              {ui.text($.t('admin.settings.openaiFastPolicy.userSearchEmpty'))}
            </div>
          ) : (
            ui.list($.availableResults, (user) => (
              <LiquidButton
                key={user.id}
                {...ui.props({
                  variant: 'ghost',
                  type: 'button',
                  className: 'views-admin-settings-open-aifast-policy-user-selector__action-2 dropdown-item',
                  onClick: () => {
                    $.selectUser(user)
                  },
                })}
              >
                {
                  <span className="views-admin-settings-open-aifast-policy-user-selector__text-4">
                    {ui.text(user.email)}{' '}
                    {user.deleted ? (
                      <span className="views-admin-settings-open-aifast-policy-user-selector__text-5">
                        {ui.text($.t('admin.settings.openaiFastPolicy.userDeleted'))}
                      </span>
                    ) : null}
                  </span>
                }
                {
                  <span className="views-admin-settings-open-aifast-policy-user-selector__text-6">
                    {'#'}
                    {ui.text(user.id)}
                  </span>
                }
              </LiquidButton>
            ))
          )}
        </div>
      ) : null}
    </div>
  )
})
