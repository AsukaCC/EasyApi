import LoadingState from '@/components/common/LoadingState'
import { readListPage } from '@/composables/usePageRequest'
import { getPersistedPageSize } from '@/composables/usePersistedPageSize'
import { useListColumns } from '@/composables/useListColumns'
import Select from '@/components/common/Select'
import { computed, onMounted, onUnmounted, ref } from '@/ui/state'
import * as ui from '@/ui/view'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import type { AccountSubscriptionTierOption } from '@/api/admin/accounts'
import { isModelFingerprintPending, type ModelFingerprintSnapshot } from '@/api/admin/modelFingerprint'
import { getPoolStatus, inspectPool, logoutAccounts, setPoolInspection, type PoolStatus } from '@/api/admin/accountMonitor'
import type { Account, AdminGroup } from '@/types'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import { LiquidButton, LiquidCard, LiquidEmpty, LiquidSwitch } from '@/components/liquid'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { Alert, AlertDescription } from '@asukacc/liquid-sc/alert'
import { Checkbox } from '@asukacc/liquid-sc/checkbox'
import { Label } from '@asukacc/liquid-sc/label'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'
import { DropdownMenuItem } from '@asukacc/liquid-sc/dropdown-menu'
import {
  AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription,
  AlertDialogFooter, AlertDialogHeader, AlertDialogTitle,
} from '@asukacc/liquid-sc/alert-dialog'
import Icon from '@/components/icons/Icon'
import Pagination from '@/components/common/Pagination'
import RowActionMenu from '@/components/common/RowActionMenu'
import DataTable from '@/components/common/DataTable'
import AccountStatusIndicator from '@/components/account/AccountStatusIndicator'
import AccountPriorityCell from '@/components/account/AccountPriorityCell'
import TempUnschedStatusModal from '@/components/account/TempUnschedStatusModal'
import { AccountConcurrency, AccountDeadline, AccountIdentity, AccountLastUsed } from '@/components/admin/account/AccountTableCells'
import AccountTestModal from '@/components/admin/account/AccountTestModal'
import ReAuthAccountModal from '@/components/admin/account/ReAuthAccountModal'
import BulkFingerprintModal from '@/components/admin/account/BulkFingerprintModal'
import ModelFingerprintCell from '@/components/admin/account/ModelFingerprintCell'
import ModelFingerprintModal from '@/components/admin/account/ModelFingerprintModal'
import { formatDateValue } from '@/utils/datetime'
import './AccountsView.css'

export default ui.view('AccountMonitorView', [], [], [], () => {
  const { t } = useI18n()
  const app = useAppStore()
  const label = (key: string, values?: Record<string, string | number>) => t('admin.accounts.monitor.' + key, values)
  const summary = ref<PoolStatus | null>(null)
  const rows = ref<Account[]>([])
  const groups = ref<AdminGroup[]>([])
  const search = ref('')
  const query = ref('')
  const group = ref('')
  const status = ref('')
  const tier = ref('')
  const accountType = ref('')
  const tiers = ref<AccountSubscriptionTierOption[]>([])
  const tierOptions = computed(() => [
    { value: '', label: t('admin.accounts.allSubscriptionTiers') },
    ...tiers.value.map(item => ({
      value: item.value,
      label: item.value === '__unrecognized__' ? t('admin.accounts.subscriptionTierUnrecognized') : item.label,
    })),
  ])
  const page = ref(1)
  const size = ref(getPersistedPageSize())
  const total = ref(0)
  const ready = ref(false)
  const failed = ref(false)
  const loading = ref(false)
  const busy = ref(false)
  const selected = ref<Account[]>([])
  const selectedIds = computed(() => new Set(selected.value.map(account => account.id)))
  const testable = computed(() => selected.value.filter(account => !account.fingerprint_cooldown))
  const canManageSession = (row: Account) => row.type === 'oauth' && !row.parent_account_id
  const sessionSelection = computed(() => selected.value.length > 0 && selected.value.every(canManageSession))
  const fingerprint = ref<{ account: Account; mode: 'schedule' | 'run' | 'details' } | null>(null)
  const testingAccount = ref<Account | null>(null)
  const reauthAccount = ref<Account | null>(null)
  const pausedAccount = ref<Account | null>(null)
  const fingerprintBatch = ref<{
    action: 'schedule' | 'run'
    targets: Pick<Account, 'id' | 'name'>[]
  } | null>(null)
  const queue = ref<Account[]>([])
  const authorizing = ref(false)
  const logoutTarget = ref<{ ids: string[]; name?: string } | null>(null)
  let request: AbortController | undefined
  let disposed = false
  let timer: number
  let lastFetch = 0

  async function load(next = page.value, silent = false) {
    if (disposed || !group.value) return
    request?.abort()
    const controller = new AbortController()
    request = controller
    const { signal } = controller
    loading.value = !silent
    try {
      const [pool, result] = await Promise.all([
        getPoolStatus(signal),
        readListPage(next, target => adminAPI.accounts.list(target, size.value, {
          platform: 'openai', group: group.value, status: status.value, search: query.value,
          subscription_tier: tier.value || undefined,
          type: accountType.value || undefined,
          sort_by: 'created_at', sort_order: 'desc',
        }, { signal }), () => !signal.aborted),
      ])
      if (signal.aborted) return
      summary.value = pool
      rows.value = result.items
      const latest = new Map(result.items.map(row => [row.id, row]))
      selected.value = selected.value.map(row => latest.get(row.id) ?? row)
      if (fingerprint.value) {
        const updated = latest.get(fingerprint.value.account.id)
        if (updated) fingerprint.value.account = updated
      }
      page.value = result.page
      total.value = result.total
      lastFetch = Date.now()
      failed.value = false
    } catch {
      if (!signal.aborted) failed.value = true
    } finally {
      if (!signal.aborted) loading.value = false
    }
  }

  function changeGroup(value: string) {
    if (value === group.value) return
    request?.abort()
    group.value = value
    fingerprint.value = null
    testingAccount.value = null
    reauthAccount.value = null
    logoutTarget.value = null
    selected.value = []
    queue.value = []
    authorizing.value = false
    rows.value = []
    page.value = 1
    total.value = 0
    failed.value = false
    if (value) void load(1)
  }

  async function loadTiers() {
    try {
      const options = await adminAPI.accounts.listSubscriptionTiers('openai')
      if (!disposed) tiers.value = options
    } catch {
      if (!disposed) app.showError(label('loadFailed'))
    }
  }

  async function loadGroups() {
    void loadTiers()
    try {
      const options = await adminAPI.groups.getAll('openai')
      if (disposed) return
      groups.value = options
      ready.value = true
      failed.value = false
      if (options.some(item => String(item.id) === group.value)) {
        await load()
      } else {
        changeGroup(options.length ? String(options[0].id) : '')
      }
    } catch {
      if (!disposed) failed.value = true
    }
  }

  onMounted(() => {
    void loadGroups()
    timer = window.setInterval(() => {
      if (document.hidden || !group.value || loading.value || busy.value || authorizing.value) return
      if (pausedAccount.value || testingAccount.value || fingerprintBatch.value || fingerprint.value || reauthAccount.value || logoutTarget.value) return
      const retestDue = rows.value.some(row => row.fingerprint_cooldown && Date.parse(row.fingerprint_cooldown.until) <= Date.now())
      if (summary.value?.running || retestDue || Date.now() - lastFetch > 29000) void load(page.value, true)
    }, 5000)
  })
  onUnmounted(() => {
    disposed = true
    request?.abort()
    window.clearInterval(timer)
  })

  async function run(action: () => Promise<unknown>) {
    if (busy.value) return
    busy.value = true
    try {
      await action()
    } catch {
      app.showError(label('failed'))
    } finally {
      busy.value = false
      await load()
    }
  }

  const allSelected = computed(() => rows.value.length > 0 && rows.value.every(row => selectedIds.value.has(row.id)))
  const partiallySelected = computed(() => !allSelected.value && rows.value.some(row => selectedIds.value.has(row.id)))

  function updateFingerprint(id: string, snapshot: ModelFingerprintSnapshot | null) {
    const account = rows.value.find(row => row.id === id)
    if (!account) return
    const previous = account.extra?.model_fingerprint as ModelFingerprintSnapshot | undefined
    account.extra = { ...account.extra, model_fingerprint: snapshot }
    if (snapshot && !isModelFingerprintPending(snapshot) &&
      (previous?.id !== snapshot.id || previous.status !== snapshot.status)) {
      void load(page.value, true)
    }
  }

  function openFingerprintBatch(action: 'schedule' | 'run') {
    const targets = action === 'run' ? testable.value : selected.value
    if (!targets.length) return
    fingerprintBatch.value = {
      action,
      targets: targets.map(({ id, name }) => ({ id, name })),
    }
  }

  function finishBatch(ids: string[]) {
    const submitted = new Set(ids)
    selected.value = selected.value.filter(row => !submitted.has(row.id))
  }

  function select(accounts: Account[], checked: boolean) {
    const next = new Map(selected.value.map(row => [row.id, row]))
    for (const row of accounts) {
      if (checked) next.set(row.id, row)
      else next.delete(row.id)
    }
    if (next.size > 500) return app.showError(label('limit'))
    selected.value = [...next.values()]
  }

  function report(ok: number, failed: number) {
    const message = label('result', { ok, failed })
    if (failed) app.showWarning(message)
    else app.showSuccess(message)
  }

  function refreshSelected() {
    const ids = [...selectedIds.value]
    void run(async () => {
      const result = await adminAPI.accounts.batchRefresh(ids)
      report(result.success, result.failed)
      const failures = new Set(result.errors?.map(item => item.account_id))
      selected.value = selected.value.filter(row => failures.has(row.id))
    })
  }

  function logout() {
    const target = logoutTarget.value
    if (!target) return
    logoutTarget.value = null
    const { ids } = target
    void run(async () => {
      const result = await logoutAccounts(ids)
      report(result.success, result.failed_ids.length)
      if (target.name === undefined) finishBatch(ids.filter(id => !result.failed_ids.includes(id)))
    })
  }

  function startQueue(targets: Account[]) {
    queue.value = targets
    authorizing.value = true
  }

  function advance() {
    queue.value = queue.value.slice(1)
    authorizing.value = queue.value.length > 0
  }

  function authorized(account: Account) {
    select([account], false)
    advance()
    void load()
  }

  function rowActions({ row }: { row: Account }) {
    const session = canManageSession(row)
    const actions = [
      { icon: 'bolt', title: t('admin.accounts.testAccountConnection'), click: () => { testingAccount.value = row } },
      { icon: 'cog', title: label('settings'), click: () => { fingerprint.value = { account: row, mode: 'schedule' } } },
      { icon: 'play', title: label('start'), click: () => { fingerprint.value = { account: row, mode: 'run' } } },
      {
        icon: 'refresh', title: label('refresh'), session: true,
        click: () => run(async () => {
          updateAccount(await adminAPI.accounts.refreshCredentials(row.id))
          app.showSuccess(label('refreshed'))
        }),
      },
      { icon: 'login', title: label('reauthOne'), session: true, click: () => { reauthAccount.value = row } },
      {
        icon: 'power', title: label('logoutOne'), session: true,
        click: () => { logoutTarget.value = { ids: [row.id], name: row.name } },
      },
    ] as const
    const available = actions.filter(action => !('session' in action) || session)
    const moreActions = available.slice(3)
    const disabled = busy.value || authorizing.value
    const paused = (icon: string) => !!row.fingerprint_cooldown && (icon === 'bolt' || icon === 'play')
    return (
      <div className="flex items-center gap-0.5 whitespace-nowrap">
        {available.slice(0, 3).map(action => (
          <Tooltip key={action.icon}>
            <TooltipTrigger render={
              <LiquidButton type="button" variant="ghost" size="icon-sm"
                aria-label={action.title + ' ' + row.name} disabled={disabled || paused(action.icon)} onClick={action.click} />
            }>
              <Icon name={action.icon} size="sm" />
            </TooltipTrigger>
            <TooltipContent>{paused(action.icon) ? label('testsPaused') : action.title}</TooltipContent>
          </Tooltip>
        ))}
        {moreActions.length > 0 && (
          <RowActionMenu disabled={disabled} label={t('common.more') + ' ' + row.name}>
            {moreActions.map(action => (
              <DropdownMenuItem key={action.icon} disabled={disabled} onClick={action.click}
                variant={action.icon === 'power' ? 'destructive' : 'default'}>
                <Icon name={action.icon} size="sm" />
                {action.title}
              </DropdownMenuItem>
            ))}
          </RowActionMenu>
        )}
      </div>
    )
  }
  
  const allColumns = computed(() => [
    { key: 'select', label: '' },
    { key: 'name', label: t('admin.accounts.account') },
    { key: 'status', label: t('admin.accounts.columns.status') },
    { key: 'schedulable', label: t('admin.accounts.columns.schedulable') },
    { key: 'concurrency', label: t('admin.accounts.columns.concurrency') },
    { key: 'model_fingerprint', label: t('admin.accounts.fingerprint.attribution') },
    { key: 'last_used_at', label: t('admin.accounts.columns.lastUsed') },
    { key: 'priority', label: t('admin.accounts.columns.priority') },
    { key: 'expires_at', label: t('admin.accounts.expiresAt') },
    { key: 'actions', label: t('admin.accounts.columns.actions'), sortable: false },
  ])
  const columnSettings = useListColumns('monitor', () => allColumns.value)
  const { columns } = columnSettings

  function updateAccount(updated: Account) {
    rows.value = rows.value.map(row => row.id === updated.id ? { ...row, ...updated } : row)
  }

  function renderMonitor() {
    if (!group.value) {
      if (failed.value) return (
        <Alert variant="destructive">
          <AlertDescription>{label('loadFailed')}</AlertDescription>
          <LiquidButton variant="outline" onClick={loadGroups}>{t('common.refresh')}</LiquidButton>
        </Alert>
      )
      return ready.value ? <LiquidEmpty>{label('noGroups')}</LiquidEmpty> : <LoadingState variant="page" />
    }

    return (
      <>
        <AdminPageLayout slots={{
          filters: () => (
            <form id="pool-search" className="contents" onSubmit={event => {
              event.preventDefault()
              query.value = search.value.trim()
              void load(1)
            }}>
              <InputGroup className="w-full sm:w-auto sm:min-w-40 sm:flex-1">
                <InputGroupAddon align="inline-start"><Icon name="search" size="sm" /></InputGroupAddon>
                <InputGroupInput type="search" aria-label={label('search')} placeholder={label('search')}
                  value={search.value} onChange={event => {
                    search.value = event.currentTarget.value
                    if (!search.value) { query.value = ''; void load(1) }
                  }} />
              </InputGroup>
              <Select searchable={false} className="w-44" ariaLabel={label('group')} modelValue={group.value}
                onUpdateModelValue={changeGroup} options={groups.value.map(item => ({ value: String(item.id), label: item.name }))} />
              <Select searchable={false} className="w-44" ariaLabel={t('admin.accounts.columns.subscriptionTier')} modelValue={tier.value}
                options={tierOptions.value} onUpdateModelValue={(value: string) => { tier.value = value; void load(1) }} />
              <Select searchable={false} className="w-40" ariaLabel={t('admin.accounts.columns.type')} modelValue={accountType.value}
                onUpdateModelValue={(value: string) => { accountType.value = value; void load(1) }}
                options={[
                  { value: '', label: t('admin.accounts.allTypes') },
                  { value: 'oauth', label: t('admin.accounts.oauthType') },
                  { value: 'apikey', label: t('admin.accounts.apiKey') },
                ]} />
              <Select searchable={false} className="w-40" ariaLabel={label('status')} modelValue={status.value}
                onUpdateModelValue={(value: string) => { status.value = value; void load(1) }}
                options={[
                  { value: '', label: label('allStatus') },
                  ...['active', 'cooldown', 'error', 'inactive', 'unschedulable', 'rate_limited', 'temp_unschedulable']
                    .map(value => ({ value, label: label(value) })),
                ]} />
            </form>
          ),
          actions: () => (
            <>
              {columnSettings.picker()}
              <div className="admin-row justify-end">
                <LiquidButton type="submit" form="pool-search">{t('common.search')}</LiquidButton>
                <LiquidButton variant="outline" disabled={loading.value} onClick={loadGroups}>
                  <Icon name="refresh" size="sm" />{t('common.refresh')}
                </LiquidButton>
              </div>
            </>
          ),
          expanded: () => (
            <>
              <div className="admin-row justify-end text-sm">
                {selected.value.length > 0 && (
                  <div className="mr-auto flex items-center gap-2">
                    <span className="text-muted-foreground">{label('selected', { count: selected.value.length })}</span>
                    <LiquidButton variant="ghost" size="sm" disabled={busy.value} onClick={() => { selected.value = [] }}>{label('clear')}</LiquidButton>
                  </div>
                )}
                <LiquidButton variant="outline" size="sm" disabled={!selected.value.length || busy.value || loading.value}
                  onClick={() => openFingerprintBatch('schedule')}>
                  {t('admin.accounts.fingerprint.bulk.settings')}
                </LiquidButton>
                {selected.value.length > testable.value.length && (
                  <span className="text-xs text-muted-foreground">
                    {label('excluded', { count: selected.value.length - testable.value.length })}
                  </span>
                )}
                <LiquidButton size="sm" disabled={!testable.value.length || busy.value || loading.value}
                  onClick={() => openFingerprintBatch('run')}>
                  {t('admin.accounts.fingerprint.bulk.title')}
                </LiquidButton>
                {selected.value.length > 0 && !sessionSelection.value && (
                  <span className="text-xs text-muted-foreground">{label('sessionOnly')}</span>
                )}
                <LiquidButton variant="outline" size="sm" disabled={!sessionSelection.value || busy.value}
                  onClick={refreshSelected}>{label('refresh')}</LiquidButton>
                <LiquidButton variant="outline" size="sm" disabled={!sessionSelection.value || busy.value || !!queue.value.length}
                  onClick={() => startQueue([...selected.value])}>{label('reauth')}</LiquidButton>
                <LiquidButton variant="outline" size="sm" disabled={!sessionSelection.value || busy.value || !!queue.value.length}
                  onClick={() => { logoutTarget.value = { ids: [...selectedIds.value] } }}>{label('logout')}</LiquidButton>
              </div>
              <div className="admin-row border-t border-border pt-2 text-sm">
                <Label htmlFor="pool-auto-inspect" className="inline-flex items-center gap-2">
                  <LiquidSwitch id="pool-auto-inspect" checked={summary.value?.enabled ?? false} disabled={busy.value || !summary.value}
                    onCheckedChange={(enabled: boolean) => run(() => setPoolInspection(enabled))} />
                  {label('auto')}
                </Label>
                {summary.value?.finished_at && (
                  <span className="text-muted-foreground" aria-live="polite">
                    {label('report', {
                      time: formatDateValue(summary.value.finished_at * 1000, 'MM-DD HH:mm'),
                      inspected: summary.value.inspected, repaired: summary.value.repaired, failed: summary.value.failed,
                    })}
                  </span>
                )}
                <LiquidButton className="ml-auto" size="sm" variant="outline" disabled={busy.value || !summary.value || summary.value.running}
                  onClick={() => run(inspectPool)}>
                  {label(summary.value?.running ? 'running' : 'inspect')}
                </LiquidButton>
              </div>
              {queue.value.length > 0 && (
                <div className="admin-row">
                  <span className="mr-auto">{label('queue', { count: queue.value.length })} · {queue.value[0].name}</span>
                  <LiquidButton size="sm" onClick={() => { authorizing.value = true }}>{label('resume')}</LiquidButton>
                  <LiquidButton size="sm" variant="outline" onClick={advance}>{label('skip')}</LiquidButton>
                  <LiquidButton size="sm" variant="ghost" onClick={() => { queue.value = [] }}>{label('cancelQueue')}</LiquidButton>
                </div>
              )}
            </>
          ),
          summary: () => (
            <>
              <dl className="admin-metrics account-list__metrics">
                {(['total', 'available', 'cooldown', 'errors', 'inactive'] as const).map(key => (
                  <LiquidCard key={key} glass={false} className="gap-1 px-4">
                    <dt className="text-sm text-muted-foreground">{label(key)}</dt>
                    <dd className={'text-2xl font-semibold tabular-nums ' + (key === 'errors' && summary.value?.errors ? 'text-destructive' : key === 'cooldown' && summary.value?.cooldown ? 'text-warning' : '')}>
                      {summary.value?.[key] ?? '\u2014'}
                    </dd>
                  </LiquidCard>
                ))}
              </dl>
              {failed.value && (
                <Alert variant="destructive">
                  <AlertDescription>{label('loadFailed')}</AlertDescription>
                </Alert>
              )}
            </>
          ),
          default: () => (
            <div className="account-list account-list--monitor">
              <DataTable columns={columns.value} data={rows.value} loading={loading.value && !rows.value.length}
                rowKey="id" expandableActions={false} estimateRowHeight={68} virtualizeThreshold={50}
                slots={{
                  'header-select': () => (
                    <Checkbox aria-label={t('common.selectAll')} disabled={!rows.value.length || busy.value}
                      checked={allSelected.value} indeterminate={partiallySelected.value}
                      onCheckedChange={checked => select(rows.value, checked)} />
                  ),
                  'cell-select': ({ row }: { row: Account }) => (
                    <Checkbox aria-label={row.name} checked={selectedIds.value.has(row.id)}
                      disabled={busy.value} onCheckedChange={checked => select([row], checked)} />
                  ),
                  'cell-name': AccountIdentity,
                  'cell-status': ({ row }: { row: Account }) => (
                    <AccountStatusIndicator account={row} compact onShowTempUnsched={() => { pausedAccount.value = row }} />
                  ),
                  'cell-schedulable': ({ row }: { row: Account }) => (
                    <LiquidSwitch checked={!row.fingerprint_cooldown && row.schedulable} disabled={busy.value || !!row.fingerprint_cooldown || row.quota_exhausted}
                      aria-label={t('admin.accounts.columns.schedulable') + ' ' + row.name}
                      title={row.fingerprint_cooldown ? label('testsPaused') : row.quota_exhausted ? t('admin.accounts.quotaExhausted')
                        : t(row.schedulable ? 'admin.accounts.schedulableEnabled' : 'admin.accounts.schedulableDisabled')}
                      onCheckedChange={checked => run(() => adminAPI.accounts.setSchedulable(row.id, checked))} />
                  ),
                  'cell-concurrency': AccountConcurrency,
                  'cell-model_fingerprint': ({ row }: { row: Account }) => (
                    <ModelFingerprintCell key={row.id} account={row} onUpdate={updateFingerprint}
                      onOpen={() => { fingerprint.value = { account: row, mode: 'details' } }} />
                  ),
                  'cell-last_used_at': AccountLastUsed,
                  'cell-priority': ({ row }: { row: Account }) => (
                    <AccountPriorityCell account={row} onUpdated={updateAccount} onError={app.showError} />
                  ),
                  'cell-expires_at': AccountDeadline,
                  'cell-actions': rowActions,
                }} />
            </div>
          ),
          pagination: () => <Pagination page={page.value} pageSize={size.value} total={total.value}
            onUpdatePage={(value: number) => load(value)} onUpdatePageSize={(value: number) => { size.value = value; void load(1) }} />,
        }} />
        <TempUnschedStatusModal show={!!pausedAccount.value} account={pausedAccount.value}
          onClose={() => { pausedAccount.value = null }}
          onReset={(updated: Account) => { pausedAccount.value = null; updateAccount(updated) }} />
        <AccountTestModal show={!!testingAccount.value} account={testingAccount.value}
          onClose={() => { testingAccount.value = null }} />
        {fingerprint.value && (
          <ModelFingerprintModal show={true} account={fingerprint.value.account} mode={fingerprint.value.mode}
            onUpdate={updateFingerprint} onClose={() => { fingerprint.value = null; void load(page.value, true) }} />
        )}
        {reauthAccount.value && (
          <ReAuthAccountModal show={true} account={reauthAccount.value}
            onReauthorized={(updated: Account) => { updateAccount(updated); void load() }}
            onClose={() => { reauthAccount.value = null }} />
        )}
        {fingerprintBatch.value && (
          <BulkFingerprintModal action={fingerprintBatch.value.action} targets={fingerprintBatch.value.targets}
            onUpdate={updateFingerprint} onSaved={finishBatch} onClose={() => { fingerprintBatch.value = null }} />
        )}
        {authorizing.value && queue.value.length > 0 && (
          <ReAuthAccountModal queued={true} key={queue.value.length} show={true} account={queue.value[0]} onReauthorized={authorized}
            onClose={() => { authorizing.value = false }} />
        )}
        <AlertDialog open={!!logoutTarget.value} onOpenChange={open => { if (!open) logoutTarget.value = null }}>
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>{label(logoutTarget.value?.name === undefined ? 'logout' : 'logoutOne')}</AlertDialogTitle>
              <AlertDialogDescription>
                {logoutTarget.value?.name === undefined
                  ? label('logoutConfirm', { count: logoutTarget.value?.ids.length ?? 0 })
                  : label('logoutOneConfirm', { name: logoutTarget.value.name })}
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>{t('common.cancel')}</AlertDialogCancel>
              <AlertDialogAction variant="destructive" onClick={logout}>{label('logoutOne')}</AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </>
    )
  }

  return () => <AppLayout>{renderMonitor()}</AppLayout>
})
