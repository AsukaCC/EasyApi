import { createRef } from 'react'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { ListToolbar } from '@/components/layout/ListPage'
import Icon from '@/components/icons/Icon'
import Pagination from '@/components/common/Pagination'
import { useLocalPagination } from '@/composables/useLocalPagination'
import { LiquidButton, LiquidInput, LiquidTextarea, LiquidNativeSelect, LiquidNativeSelectOption, LiquidCheckboxField } from '@/components/liquid'
import { useAdminAccessKeyPermissions } from '@/composables/useAdminAccessKeyPermissions'
import { computed, onMounted, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import * as api from '@/api/admin/adminAccessKeys'
import type { AccessRule, AdminKey, AdminKeyInput, Permission } from '@/api/admin/adminAccessKeys'
import { getAllIncludingInactive } from '@/api/admin/groups'
import { accountPlatformOptions } from '@/utils/accountPlatforms'
import BaseDialog from '@/components/common/BaseDialog'
import TotpStepUpDialog from '@/components/auth/TotpStepUpDialog'
import { isStepUpCancelled, useStepUp } from '@/composables/useStepUp'

import * as ui from '@/ui/view'

export default ui.view('AdminAccessKeysSettings', [], [], [], (_ctx) => {
  const { t, locale } = useI18n()
  const { permissionLabel, permissionCategory } = useAdminAccessKeyPermissions()
  const CONCRETE_PLATFORM_OPTIONS = computed(() => accountPlatformOptions(t))
  const stepUp = useStepUp()
  const items = ref<AdminKey[]>([])
  const search = ref('')
  const listStart = createRef<HTMLDivElement>()
  const editor = createRef<HTMLDivElement>()
  const resultPanel = createRef<HTMLDivElement>()
  const paging = useLocalPagination(() => {
    const term = search.value.trim().toLowerCase()
    return term
      ? items.value.filter(item => [item.name, item.description, item.key_prefix]
          .some(value => value?.toLowerCase().includes(term)))
      : items.value
  })
  function showList() {
    listStart.current?.scrollIntoView?.({ block: 'start', behavior: 'instant' })
  }
  const permissions = ref<Permission[]>([])
  const groups = ref<{ id: string; name: string }[]>([])
  const loading = ref(false)
  const loaded = ref(false)
  const busy = ref(false)
  const error = ref('')
  const notice = ref('')
  const secret = ref('')
  const draft = ref<AdminKeyInput | null>(null)
  const editingID = ref('')
  const expiration = ref('')
  const initialExpiration = ref('')
  const ips = ref('')
  const fullAccessPrompt = ref(false)
  const fullAccessPhrase = ref('')
  const fullAccessConfirmed = ref(false)
  // 切换语言后重新阅读当前语言的风险说明，不能复用尚未保存的扩权确认。
  watch(locale, () => {
    if (fullAccessConfirmed.value && draft.value) draft.value.policy.full_access = false
    fullAccessConfirmed.value = false
    cancelFullAccess()
  })
  const accountTypes = ['oauth', 'setup-token', 'apikey', 'upstream', 'bedrock', 'service_account']
  const accountPermissions = computed(() => permissions.value.filter((p) => p.scope === 'account'))
  const groupPermissions = computed(() => permissions.value.filter((p) => p.scope === 'group'))
  const globalCategories = computed(() => {
    const categories = new Map<string, Permission[]>()
    for (const permission of permissions.value.filter((p) => p.scope === 'global')) {
      const name = permissionCategory(permission)
      categories.set(name, [...(categories.get(name) || []), permission])
    }
    return Array.from(categories, ([name, permissions]) => ({ name, permissions }))
  })
  // Go 的空切片可能序列化为 null；统一为空数组且不增加任何授权。
  function normalizeItem(item: AdminKey): AdminKey {
    return {
      ...item,
      allowed_ips: item.allowed_ips ?? [],
      policy: {
        full_access: item.policy?.full_access ?? false,
        global_permissions: item.policy?.global_permissions ?? [],
        rules: (item.policy?.rules ?? []).map((rule) => ({
          ...rule,
          permissions: rule.permissions ?? [],
          group_ids: rule.group_ids ?? [],
          account_types: rule.account_types ?? [],
          platforms: rule.platforms ?? [],
        })),
      },
    }
  }
  function ruleSummary(rule: AccessRule): string {
    const selectedGroups = rule.all_groups
      ? t('adminAccessKeys.allGroupsSummary')
      : rule.group_ids
          .map(
            (id) =>
              groups.value.find((group) => group.id === id)?.name ||
              t('adminAccessKeys.groupFallback', { id }),
          )
          .join(t('adminAccessKeys.listSeparator')) || t('adminAccessKeys.noGroups')
    const groupLabel = selectedGroups + (rule.include_ungrouped ? t('adminAccessKeys.ungroupedSummary') : '')
    const types =
      rule.account_types.join(t('adminAccessKeys.listSeparator')) || t('adminAccessKeys.noAccountTypes')
    const platforms =
      rule.platforms.join(t('adminAccessKeys.listSeparator')) || t('adminAccessKeys.anyPlatform')
    return t('adminAccessKeys.ruleSummary', {
      groups: groupLabel,
      types,
      platforms,
      count: rule.permissions.length,
    })
  }
  function emptyRule(): AccessRule {
    return {
      permissions: [],
      group_ids: [],
      all_groups: false,
      include_ungrouped: false,
      account_types: [],
      platforms: [],
    }
  }
  function report(e: unknown) {
    if (!isStepUpCancelled(e))
      error.value = (e as { message?: string })?.message || t('adminAccessKeys.operationFailed')
  }
  async function load() {
    loading.value = true
    error.value = ''
    try {
      const [result, allGroups] = await Promise.all([api.list(), getAllIncludingInactive()])
      items.value = (result.items ?? []).map(normalizeItem)
      permissions.value = result.permissions ?? []
      groups.value = allGroups ?? []
      loaded.value = true
    } catch (e) {
      report(e)
    } finally {
      loading.value = false
    }
  }
  function edit(item?: AdminKey) {
    error.value = ''
    notice.value = ''
    secret.value = ''
    cancelFullAccess()
    fullAccessConfirmed.value = false
    editingID.value = item?.id || ''
    draft.value = item
      ? JSON.parse(
          JSON.stringify({
            name: item.name,
            description: item.description,
            enabled: item.enabled,
            expires_at: item.expires_at,
            allowed_ips: item.allowed_ips,
            policy: item.policy,
          }),
        )
      : {
          name: '',
          description: '',
          enabled: true,
          expires_at: null,
          allowed_ips: [],
          policy: { rules: [emptyRule()], global_permissions: [] },
        }
    const date = item?.expires_at ? new Date(item.expires_at) : null
    expiration.value = date
      ? new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString().slice(0, 16)
      : ''
    initialExpiration.value = expiration.value
    ips.value = item?.allowed_ips.join('\n') || ''
    requestAnimationFrame(() => editor.current?.scrollIntoView?.({ block: 'start', behavior: 'instant' }))
  }
  function changeFullAccess(event: Event) {
    if (!draft.value || busy.value) return
    if ((event.target as HTMLInputElement).checked) {
      fullAccessPhrase.value = ''
      fullAccessPrompt.value = true
    } else {
      draft.value.policy.full_access = false
      fullAccessConfirmed.value = false
    }
  }
  function cancelFullAccess() {
    fullAccessPrompt.value = false
    fullAccessPhrase.value = ''
  }
  function confirmFullAccess() {
    if (!draft.value || fullAccessPhrase.value !== t('adminAccessKeys.fullAccessPhrase')) return
    draft.value.policy.full_access = true
    fullAccessConfirmed.value = true
    cancelFullAccess()
  }
  async function mutate(action: () => Promise<void>) {
    busy.value = true
    error.value = ''
    notice.value = ''
    secret.value = ''
    try {
      await stepUp.run(action)
      if (secret.value) {
        requestAnimationFrame(() => resultPanel.current?.scrollIntoView?.({ block: 'center', behavior: 'instant' }))
      }
    } catch (e) {
      report(e)
    } finally {
      busy.value = false
    }
  }
  function replace(item: AdminKey) {
    items.value = [normalizeItem(item), ...items.value.filter((key) => key.id !== item.id)]
  }
  async function save() {
    if (!draft.value || busy.value || fullAccessPrompt.value) return
    if (!draft.value.name.trim()) {
      error.value = t('adminAccessKeys.nameRequired')
      return
    }
    const date = expiration.value ? new Date(expiration.value) : null
    if (date && !Number.isFinite(date.getTime())) {
      error.value = t('adminAccessKeys.expirationInvalid')
      return
    }
    const input: AdminKeyInput = JSON.parse(JSON.stringify(draft.value))
    input.confirm_full_access = !!input.policy.full_access && fullAccessConfirmed.value
    input.name = input.name.trim()
    // 未修改日期时保留服务端原值，避免丢失秒数、微秒或时区精度。
    if (expiration.value !== initialExpiration.value) input.expires_at = date?.toISOString() || null
    input.allowed_ips = ips.value
      .split(/[\n,]/)
      .map((ip) => ip.trim())
      .filter(Boolean)
    await mutate(async () => {
      if (editingID.value) replace(await api.update(editingID.value, input))
      else {
        const result = await api.create(input)
        replace(result.item)
        search.value = ''
        paging.reset()
        secret.value = result.key
      }
      draft.value = null
      notice.value = t('adminAccessKeys.saved')
    })
  }
  async function toggle(item: AdminKey) {
    await mutate(async () => {
      replace(
        await api.update(item.id, {
          name: item.name,
          description: item.description,
          enabled: !item.enabled,
          expires_at: item.expires_at,
          allowed_ips: item.allowed_ips,
          policy: item.policy,
        }),
      )
      notice.value = t('adminAccessKeys.statusUpdated')
    })
  }
  async function rotateKey(item: AdminKey) {
    if (!confirm(t('adminAccessKeys.rotateConfirm', { name: item.name }))) return
    await mutate(async () => {
      const result = await api.rotate(item.id)
      replace(result.item)
      secret.value = result.key
      notice.value = t('adminAccessKeys.rotated')
    })
  }
  async function revokeKey(item: AdminKey) {
    if (!confirm(t('adminAccessKeys.revokeConfirm', { name: item.name }))) return
    await mutate(async () => {
      await api.revoke(item.id)
      replace({ ...item, enabled: false, revoked_at: new Date().toISOString() })
      if (editingID.value === item.id) draft.value = null
      notice.value = t('adminAccessKeys.revoked')
    })
  }
  async function deleteRecord(item: AdminKey) {
    if (busy.value || !item.revoked_at) return
    if (!confirm(t('adminAccessKeys.deleteConfirm', { name: item.name }))) return
    await mutate(async () => {
      await api.deleteRecord(item.id)
      items.value = items.value.filter((key) => key.id !== item.id)
      if (editingID.value === item.id) draft.value = null
      notice.value = t('adminAccessKeys.removed')
    })
  }
  async function copySecret() {
    try {
      await navigator.clipboard.writeText(secret.value)
      notice.value = t('adminAccessKeys.copied')
    } catch {
      error.value = t('adminAccessKeys.copyFailed')
    }
  }
  function status(item: AdminKey) {
    return item.revoked_at
      ? t('adminAccessKeys.statusRevoked')
      : !item.enabled
        ? t('adminAccessKeys.statusDisabled')
        : item.expires_at && new Date(item.expires_at).getTime() <= Date.now()
          ? t('adminAccessKeys.statusExpired')
          : t('adminAccessKeys.statusEnabled')
  }
  onMounted(load)

  const $ = ui.bindings({
    t,
    error,
    notice,
    secret,
    copySecret,
    busy,
    loading,
    loaded,
    edit,
    load,
    status,
    ruleSummary,
    toggle,
    rotateKey,
    revokeKey,
    deleteRecord,
    editingID,
    draft,
    expiration,
    ips,
    fullAccessPrompt,
    changeFullAccess,
    groups,
    accountTypes,
    CONCRETE_PLATFORM_OPTIONS,
    accountPermissions,
    permissionLabel,
    groupPermissions,
    emptyRule,
    globalCategories,
    save,
    cancelFullAccess,
    fullAccessPhrase,
    confirmFullAccess,
    stepUp,
  })
  return () => (
    <section {...ui.dom({ className: 'card min-w-0 space-y-4 p-4 sm:p-6', 'aria-label': $.t('adminAccessKeys.title') })}>
      {<h2 className="text-lg font-semibold">{ui.text($.t('adminAccessKeys.title'))}</h2>}
      {<p className="text-sm text-gray-500">{ui.text($.t('adminAccessKeys.authorizationHint'))}</p>}
      {
        <p className="rounded-lg bg-amber-50 p-3 text-sm text-amber-800 dark:bg-amber-900/20 dark:text-amber-200">
          {ui.text($.t('adminAccessKeys.sharedAccountWarning'))}
        </p>
      }
      {$.error ? (
        <p role="alert" className="text-sm text-red-600">
          {ui.text($.error)}
        </p>
      ) : null}
      {$.notice ? (
        <p role="status" className="text-sm text-green-600">
          {ui.text($.notice)}
        </p>
      ) : null}
      {$.secret ? (
        <div ref={resultPanel} className="space-y-2 rounded-lg border border-amber-300 p-4">
          {<p>{ui.text($.t('adminAccessKeys.secretWarning'))}</p>}
          {<code className="block select-all break-all">{ui.text($.secret)}</code>}
          {
            <LiquidButton
              {...ui.props({
                variant: 'outline',
                size: 'sm',
                type: 'button',
                className: '',
                onClick: $.copySecret,
              })}
            >
              {ui.text($.t('adminAccessKeys.copySecret'))}
            </LiquidButton>
          }
          {
            <LiquidButton
              {...ui.props({
                variant: 'outline',
                size: 'sm',
                type: 'button',
                'data-test': 'dismiss-secret',
                className: '',
                onClick: () => {
                  $.secret = ''
                },
              })}
            >
              {ui.text($.t('adminAccessKeys.dismissSecret'))}
            </LiquidButton>
          }
        </div>
      ) : null}
      <div ref={listStart} className="scroll-mt-4">
        <ListToolbar
          filters={Boolean(items.value.length || search.value) && (
            <InputGroup className="w-full sm:max-w-sm">
              <InputGroupAddon align="inline-start"><Icon name="search" size="sm" /></InputGroupAddon>
              <InputGroupInput type="search" value={search.value}
                aria-label={$.t('adminAccessKeys.search')} placeholder={$.t('adminAccessKeys.search')}
                onKeyDown={event => { if (event.key === 'Enter') event.preventDefault() }}
                onChange={event => { search.value = event.currentTarget.value; paging.reset() }} />
            </InputGroup>
          )}
          actions={<>
            <LiquidButton type="button" variant="outline" size="icon-sm" disabled={$.busy || $.loading}
              title={$.t('adminAccessKeys.refresh')} aria-label={$.t('adminAccessKeys.refresh')} onClick={$.load}>
              <Icon name="refresh" size="sm" />
            </LiquidButton>
            <LiquidButton type="button" data-test="create" size="sm" disabled={$.busy || $.loading || !$.loaded}
              onClick={() => $.edit()}>
              {$.t('adminAccessKeys.create')}
            </LiquidButton>
          </>}
        />
      </div>
      {$.loading ? <p role="status">{$.t('adminAccessKeys.loading')}</p> : null}
      {!$.loading && search.value && !paging.total.value && (
        <p className="py-4 text-center text-sm text-muted-foreground" role="status">{$.t('common.noData')}</p>
      )}
      {ui.list(paging.rows.value, (item) => (
        <div key={item.id} className="space-y-2 rounded-lg border border-border p-4 [overflow-wrap:anywhere]">
          {
            <p className="font-medium">
              {ui.text(item.name)}{' '}
              {
                <code>
                  {ui.text(item.key_prefix)}
                  {'…'}
                </code>
              }
              {' · '}
              {ui.text($.status(item))}
            </p>
          }
          {
            <p className="text-sm text-gray-500">
              {ui.text(item.description || $.t('adminAccessKeys.noDescription'))}
              {' · '}
              {ui.text(
                $.t('adminAccessKeys.expires', {
                  value: item.expires_at || $.t('adminAccessKeys.never'),
                }),
              )}
            </p>
          }
          {
            <p className="text-sm text-gray-500">
              {ui.text(
                $.t('adminAccessKeys.lastUsed', {
                  value: item.last_used_at || $.t('adminAccessKeys.neverUsed'),
                }),
              )}{' '}
              {ui.text(item.last_used_ip)}
            </p>
          }
          {
            <div
              {...ui.dom({
                className: 'space-y-1 text-sm text-gray-500',
                'aria-label': $.t('adminAccessKeys.summaryLabel'),
              })}
            >
              {item.policy.full_access ? (
                <p className="font-semibold text-red-600">
                  {ui.text($.t('adminAccessKeys.fullAccessLabel'))}
                </p>
              ) : null}
              {
                <p>
                  {ui.text(
                    $.t('adminAccessKeys.summary', {
                      globals: item.policy.global_permissions.length,
                      rules: item.policy.rules.length,
                    }),
                  )}
                </p>
              }
              {ui.list(item.policy.rules, (rule, index) => (
                <p key={index}>
                  {ui.text(
                    $.t('adminAccessKeys.ruleLine', {
                      index: index + 1,
                      summary: $.ruleSummary(rule),
                    }),
                  )}
                </p>
              ))}
            </div>
          }
          {!item.revoked_at ? (
            <div className="flex flex-wrap gap-2">
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    size: 'sm',
                    type: 'button',
                    className: '',
                    disabled: $.busy,
                    onClick: () => {
                      $.edit(item)
                    },
                  })}
                >
                  {ui.text($.t('adminAccessKeys.editPermissions'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    size: 'sm',
                    type: 'button',
                    className: '',
                    disabled: $.busy,
                    onClick: () => {
                      $.toggle(item)
                    },
                  })}
                >
                  {ui.text(item.enabled ? $.t('adminAccessKeys.disable') : $.t('adminAccessKeys.enable'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    size: 'sm',
                    type: 'button',
                    className: '',
                    disabled: $.busy,
                    onClick: () => {
                      $.rotateKey(item)
                    },
                  })}
                >
                  {ui.text($.t('adminAccessKeys.rotate'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    size: 'sm',
                    type: 'button',
                    className: 'text-red-600',
                    disabled: $.busy,
                    onClick: () => {
                      $.revokeKey(item)
                    },
                  })}
                >
                  {ui.text($.t('adminAccessKeys.revoke'))}
                </LiquidButton>
              }
            </div>
          ) : (
            <div>
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    size: 'sm',
                    type: 'button',
                    className: 'text-red-600',
                    disabled: $.busy,
                    onClick: () => {
                      $.deleteRecord(item)
                    },
                  })}
                >
                  {ui.text($.t('adminAccessKeys.deleteRecord'))}
                </LiquidButton>
              }
            </div>
          )}
        </div>
      ))}
      {paging.total.value > 0 && (
        <Pagination page={paging.page.value} pageSize={paging.pageSize.value} total={paging.total.value}
          onUpdatePage={(next: number) => { paging.updatePage(next); showList() }}
          onUpdatePageSize={(size: number) => { paging.updateSize(size); showList() }} />
      )}
      {$.draft ? (
        <div ref={editor} className="scroll-mt-4 space-y-4 rounded-lg border border-border p-4 [overflow-wrap:anywhere]">
          {
            <h3 className="font-semibold">
              {ui.text($.editingID ? $.t('adminAccessKeys.editTitle') : $.t('adminAccessKeys.createTitle'))}
            </h3>
          }
          {
            <label className="block">
              {ui.text($.t('adminAccessKeys.name'))}
              {
                <LiquidInput
                  {...ui.dom(
                    { 'data-test': 'name', className: 'input mt-1', maxLength: '100' },
                    ui.control(
                      'input',
                      '',
                      $.draft.name,
                      ($next: any) => {
                        $.draft!.name = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label className="block">
              {ui.text($.t('adminAccessKeys.description'))}
              {
                <LiquidTextarea
                  {...ui.dom(
                    { className: 'input mt-1', maxLength: '1000' },
                    ui.control(
                      'textarea',
                      '',
                      $.draft.description,
                      ($next: any) => {
                        $.draft!.description = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label className="block">
              {ui.text($.t('adminAccessKeys.expiration'))}
              {
                <LiquidInput
                  {...ui.dom(
                    { type: 'datetime-local', className: 'input mt-1' },
                    ui.control(
                      'input',
                      'datetime-local',
                      $.expiration,
                      ($next: any) => {
                        $.expiration = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label className="block">
              {ui.text($.t('adminAccessKeys.allowedIps'))}
              {
                <LiquidTextarea
                  {...ui.dom(
                    { className: 'input mt-1', placeholder: '192.0.2.1\n2001:db8::/32' },
                    ui.control(
                      'textarea',
                      '',
                      $.ips,
                      ($next: any) => {
                        $.ips = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label className="flex gap-2">
              {
                <LiquidCheckboxField
                  {...ui.props(
                    { type: 'checkbox' },
                    ui.control(
                      'input',
                      'checkbox',
                      $.draft.enabled,
                      ($next: any) => {
                        $.draft!.enabled = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
              {ui.text($.t('adminAccessKeys.enabled'))}
            </label>
          }
          {
            <div className="space-y-2 rounded-lg border border-red-300 p-3">
              {
                <label className="flex gap-2">
                  {
                    <LiquidCheckboxField
                      {...ui.props({
                        'data-test': 'full-access',
                        type: 'checkbox',
                        checked: $.draft.policy.full_access || $.fullAccessPrompt,
                        disabled: $.busy,
                        onNativeChange: $.changeFullAccess,
                      })}
                    />
                  }
                  {ui.text($.t('adminAccessKeys.fullAccessLabel'))}
                </label>
              }
              {
                <p className="text-sm text-red-700 dark:text-red-300">
                  {ui.text($.t('adminAccessKeys.fullAccessWarning'))}
                </p>
              }
              {$.draft.policy.full_access ? (
                <p className="text-sm">{ui.text($.t('adminAccessKeys.rulesSuspended'))}</p>
              ) : null}
            </div>
          }
          {
            <fieldset
              {...ui.dom({ disabled: $.busy || !!$.draft.policy.full_access, className: 'space-y-4' })}
            >
              {ui.list($.draft.policy.rules, (rule, index) => (
                <fieldset
                  key={index}
                  className="space-y-3 rounded-lg border border-gray-200 p-3 dark:border-dark-700"
                >
                  {
                    <legend>
                      {ui.text(
                        $.t('adminAccessKeys.ruleLegend', {
                          index: index + 1,
                        }),
                      )}
                    </legend>
                  }
                  {
                    <label className="flex gap-2">
                      {
                        <LiquidCheckboxField
                          {...ui.props(
                            { type: 'checkbox' },
                            ui.control(
                              'input',
                              'checkbox',
                              rule.all_groups,
                              ($next: any) => {
                                rule.all_groups = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {ui.text($.t('adminAccessKeys.allGroups'))}
                    </label>
                  }
                  {
                    <label className="block">
                      {ui.text($.t('adminAccessKeys.groups'))}
                      {
                        <LiquidNativeSelect
                          {...ui.dom(
                            {
                              'data-test': `groups-${index}`,
                              multiple: true,
                              className: 'input mt-1',
                              disabled: rule.all_groups,
                            },
                            ui.control(
                              'select',
                              '',
                              rule.group_ids,
                              ($next: any) => {
                                rule.group_ids = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        >
                          {ui.list($.groups, (group) => (
                            <LiquidNativeSelectOption key={group.id} {...ui.dom({ value: group.id })}>
                              {ui.text(group.name)}
                            </LiquidNativeSelectOption>
                          ))}
                        </LiquidNativeSelect>
                      }
                    </label>
                  }
                  {
                    <label className="flex gap-2">
                      {
                        <LiquidCheckboxField
                          {...ui.props(
                            { type: 'checkbox' },
                            ui.control(
                              'input',
                              'checkbox',
                              rule.include_ungrouped,
                              ($next: any) => {
                                rule.include_ungrouped = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {ui.text($.t('adminAccessKeys.includeUngrouped'))}
                    </label>
                  }
                  {
                    <div>
                      {ui.text($.t('adminAccessKeys.accountTypes'))}
                      {
                        <div className="flex flex-wrap gap-4">
                          {ui.list($.accountTypes, (type) => (
                            <label key={type} className="flex gap-2">
                              {
                                <LiquidCheckboxField
                                  {...ui.props(
                                    { type: 'checkbox', value: type },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      rule.account_types,
                                      ($next: any) => {
                                        rule.account_types = $next
                                      },
                                      [],
                                      type,
                                    ),
                                  )}
                                />
                              }
                              {ui.text(type)}
                            </label>
                          ))}
                        </div>
                      }
                    </div>
                  }
                  {
                    <label className="block">
                      {ui.text($.t('adminAccessKeys.platforms'))}
                      {
                        <LiquidNativeSelect
                          {...ui.dom(
                            { multiple: true, className: 'input mt-1' },
                            ui.control(
                              'select',
                              '',
                              rule.platforms,
                              ($next: any) => {
                                rule.platforms = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        >
                          {ui.list($.CONCRETE_PLATFORM_OPTIONS, (platform) => (
                            <LiquidNativeSelectOption key={platform.value} {...ui.dom({ value: platform.value })}>
                              {ui.text(platform.label)}
                            </LiquidNativeSelectOption>
                          ))}
                        </LiquidNativeSelect>
                      }
                    </label>
                  }
                  {
                    <div>
                      {ui.text($.t('adminAccessKeys.accountOperations'))}
                      {
                        <div className="grid gap-2 sm:grid-cols-2">
                          {ui.list($.accountPermissions, (permission) => (
                            <label key={permission.id} className="flex gap-2">
                              {
                                <LiquidCheckboxField
                                  {...ui.props(
                                    { type: 'checkbox', value: permission.id },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      rule.permissions,
                                      ($next: any) => {
                                        rule.permissions = $next
                                      },
                                      [],
                                      permission.id,
                                    ),
                                  )}
                                />
                              }
                              {ui.text($.permissionLabel(permission))}{' '}
                              {<span className="text-xs text-gray-500">{ui.text(permission.id)}</span>}
                            </label>
                          ))}
                        </div>
                      }
                    </div>
                  }
                  {$.groupPermissions.length ? (
                    <div className="space-y-2 rounded border border-amber-300 p-3">
                      {<p>{ui.text($.t('adminAccessKeys.groupOperations'))}</p>}
                      {
                        <p className="text-sm text-amber-700 dark:text-amber-300">
                          {ui.text($.t('adminAccessKeys.modelAllowlistHint'))}
                        </p>
                      }
                      {
                        <div className="grid gap-2 sm:grid-cols-2">
                          {ui.list($.groupPermissions, (permission) => (
                            <label key={permission.id} className="flex gap-2">
                              {
                                <LiquidCheckboxField
                                  {...ui.props(
                                    { type: 'checkbox', value: permission.id },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      rule.permissions,
                                      ($next: any) => {
                                        rule.permissions = $next
                                      },
                                      [],
                                      permission.id,
                                    ),
                                  )}
                                />
                              }
                              {ui.text($.permissionLabel(permission))}{' '}
                              {<span className="text-xs text-gray-500">{ui.text(permission.id)}</span>}
                            </label>
                          ))}
                        </div>
                      }
                    </div>
                  ) : null}
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        size: 'sm',
                        type: 'button',
                        className: '',
                        onClick: () => {
                          $.draft!.policy.rules.splice(index, 1)
                        },
                      })}
                    >
                      {ui.text($.t('adminAccessKeys.removeRule'))}
                    </LiquidButton>
                  }
                </fieldset>
              ))}
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    size: 'sm',
                    type: 'button',
                    'data-test': 'add-rule',
                    className: '',
                    onClick: () => {
                      $.draft!.policy.rules.push($.emptyRule())
                    },
                  })}
                >
                  {ui.text($.t('adminAccessKeys.addRule'))}
                </LiquidButton>
              }
              {
                <fieldset className="space-y-3 rounded-lg border border-amber-300 p-3">
                  {<legend>{ui.text($.t('adminAccessKeys.globalPermissions'))}</legend>}
                  {ui.list($.globalCategories, (category) => (
                    <fieldset
                      key={category.name}
                      className="space-y-2 rounded border border-gray-200 p-3 dark:border-dark-700"
                    >
                      {<legend className="text-sm font-medium">{ui.text(category.name)}</legend>}
                      {ui.list(category.permissions, (permission) => (
                        <label key={permission.id} className="flex gap-2">
                          {
                            <LiquidCheckboxField
                              {...ui.props(
                                { type: 'checkbox', value: permission.id },
                                ui.control(
                                  'input',
                                  'checkbox',
                                  $.draft!.policy.global_permissions,
                                  ($next: any) => {
                                    $.draft!.policy.global_permissions = $next
                                  },
                                  [],
                                  permission.id,
                                ),
                              )}
                            />
                          }
                          {ui.text($.permissionLabel(permission))}{' '}
                          {<span className="text-xs text-gray-500">{ui.text(permission.id)}</span>}
                        </label>
                      ))}
                    </fieldset>
                  ))}
                </fieldset>
              }
            </fieldset>
          }
          {
            <div className="flex flex-wrap gap-2">
              {
                <LiquidButton
                  {...ui.props({
                    type: 'button',
                    'data-test': 'save',
                    className: '',
                    disabled: $.busy || $.fullAccessPrompt,
                    onClick: $.save,
                  })}
                >
                  {ui.text($.busy ? $.t('adminAccessKeys.processing') : $.t('adminAccessKeys.save'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    type: 'button',
                    className: '',
                    disabled: $.busy,
                    onClick: () => {
                      $.draft = null
                    },
                  })}
                >
                  {ui.text($.t('adminAccessKeys.cancel'))}
                </LiquidButton>
              }
            </div>
          }
        </div>
      ) : null}
      {
        <BaseDialog
          {...ui.props({
            show: $.fullAccessPrompt,
            title: $.t('adminAccessKeys.fullAccessConfirmTitle'),
            width: 'normal',
            onClose: $.cancelFullAccess,
            slots: {
              footer: () => (
                <>
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        'data-test': 'full-access-cancel',
                        className: '',
                        onClick: $.cancelFullAccess,
                      })}
                    >
                      {ui.text($.t('adminAccessKeys.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'destructive',
                        type: 'button',
                        'data-test': 'full-access-confirm',
                        className: '',
                        disabled: $.fullAccessPhrase !== $.t('adminAccessKeys.fullAccessPhrase'),
                        onClick: $.confirmFullAccess,
                      })}
                    >
                      {ui.text($.t('adminAccessKeys.fullAccessConfirmTitle'))}
                    </LiquidButton>
                  }
                </>
              ),
            },
          })}
        >
          {
            <p className="text-red-700 dark:text-red-300">
              {ui.text($.t('adminAccessKeys.fullAccessWarning'))}
            </p>
          }
          {
            <label className="mt-4 block">
              {ui.text(
                $.t('adminAccessKeys.fullAccessPhraseHint', {
                  phrase: $.t('adminAccessKeys.fullAccessPhrase'),
                }),
              )}
              {
                <LiquidInput
                  {...ui.dom(
                    { 'data-test': 'full-access-phrase', className: 'input mt-1', autoComplete: 'off' },
                    ui.control(
                      'input',
                      '',
                      $.fullAccessPhrase,
                      ($next: any) => {
                        $.fullAccessPhrase = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
        </BaseDialog>
      }
      {<TotpStepUpDialog {...ui.props({ controller: $.stepUp })} />}
    </section>
  )
})
