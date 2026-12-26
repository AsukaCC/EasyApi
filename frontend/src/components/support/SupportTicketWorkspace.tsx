import LoadingState from '@/components/common/LoadingState'
import { useInitialLoading, usePageLoading } from '@/composables/usePageLoading'
import { readListPage } from '@/composables/usePageRequest'
import { collectKeyOptions, collectPageOptions } from '@/utils/pageOptions'
import { Badge } from '@asukacc/liquid-sc/badge'
import { isSystemMessage, ticketLabel, ticketMessageText } from './ticketMessages'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import { getPageSizePreferences } from '@/composables/usePersistedPageSize'
import { LiquidButton, LiquidEmpty, LiquidInput, LiquidTextarea } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import { computed, onMounted, onUnmounted, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRoute, useRouter } from '@/router/navigation'
import { adminSupportTicketsAPI, supportTicketsAPI } from '@/api/supportTickets'
import { keysAPI } from '@/api/keys'
import { paymentAPI } from '@/api/payment'
import { useAppStore } from '@/stores'
import { extractApiErrorCode } from '@/utils/apiError'
import type { ApiKey } from '@/types'
import type { PaymentOrder } from '@/types/payment'
import type {
  SupportTicket,
  SupportTicketCategory,
  SupportTicketDetail,
  SupportTicketMessage,
  SupportTicketStatus,
  SupportTicketSummary,
} from '@/types/supportTicket'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
import Pagination from '@/components/common/Pagination'
import SearchInput from '@/components/common/SearchInput'
import Select from '@/components/common/Select'
import './SupportTicketWorkspace.css'

import * as ui from '@/ui/view'

export default ui.view('SupportTicketWorkspace', [], [], ['admin'], (ctx) => {
  const props = ctx.inputs<{ admin?: boolean }>()
  const { t, locale } = useI18n()
  const route = useRoute()
  const router = useRouter()
  const appStore = useAppStore()
  const admin = computed(() => props.admin === true)
  const tickets = ref<SupportTicket[]>([])
  const detail = ref<SupportTicketDetail | null>(null)
  const summary = ref<SupportTicketSummary | null>(null)
  const selectedId = ref('')
  const loading = ref(true)
  const initialLoading = useInitialLoading(() => loading.value)
  usePageLoading(loading)
  const submitting = ref(false)
  const showCreate = ref(false)
  const reply = ref('')
  const refundAmount = ref<number | null>(null)
  const apiKeys = ref<Pick<ApiKey, 'id' | 'name'>[]>([])
  const orders = ref<Pick<PaymentOrder, 'id' | 'out_trade_no' | 'pay_amount'>[]>([])
  const filters = reactive<{
    category: SupportTicketCategory | ''
    status: SupportTicketStatus | ''
    search: string
    unread: boolean
  }>({ category: '', status: '', search: '', unread: false })
  const { pageSize, pageSizes } = getPageSizePreferences(100)
  const pagination = reactive({ page: 1, pageSize, total: 0 })
  const draft = reactive<{
    category: SupportTicketCategory
    title: string
    message: string
    apiKeyId: string
    orderId: string
  }>({ category: 'ACCOUNT', title: '', message: '', apiKeyId: '', orderId: '' })

  const categoryOptions = computed(() => [
    { value: '', label: t('tickets.allCategories') },
    { value: 'ACCOUNT', label: t('tickets.categories.account') },
    { value: 'REFUND', label: t('tickets.categories.refund') },
  ])
  const createCategoryOptions = computed(() => [
    ...(summary.value?.can_create_account
      ? [{ value: 'ACCOUNT', label: t('tickets.categories.account') }]
      : []),
    ...(summary.value?.can_create_refund ? [{ value: 'REFUND', label: t('tickets.categories.refund') }] : []),
  ])
  const statusOptions = computed(() => [
    { value: '', label: t('tickets.allStatuses') },
    ...(
      [
        'PENDING_ADMIN',
        'PENDING_USER',
        'IN_PROGRESS',
        'RESOLVED',
        'CLOSED',
        'CANCELLED',
      ] as SupportTicketStatus[]
    ).map((value) => ({ value, label: statusLabel(value) })),
  ])
  const keyOptions = computed(() => [
    { value: '', label: t('tickets.noApiKey') },
    ...apiKeys.value.map((key) => ({ value: key.id, label: key.name })),
  ])
  const orderOptions = computed(() =>
    orders.value.map((order) => ({
      value: order.id,
      label: `#${order.id} · ${order.out_trade_no} · RMB ${Number(order.pay_amount || 0).toFixed(2)}`,
    })),
  )
  const canCreate = computed(() =>
    Boolean(summary.value?.can_create_account || summary.value?.can_create_refund),
  )
  const createValid = computed(
    () =>
      draft.message.trim().length > 0 &&
      (draft.category === 'ACCOUNT' ? draft.title.trim().length > 0 : draft.orderId.length > 0),
  )
  const validRefundAmount = computed(
    () =>
      refundAmount.value != null &&
      Number.isFinite(refundAmount.value) &&
      refundAmount.value > 0 &&
      Math.round(refundAmount.value * 100) === refundAmount.value * 100,
  )
  const isTerminal = computed(() =>
    ['RESOLVED', 'CLOSED', 'CANCELLED'].includes(detail.value?.ticket.status || ''),
  )

  function statusLabel(status: string) {
    return ticketLabel(t, 'statuses', status)
  }
  function categoryLabel(category: string) {
    return ticketLabel(t, 'categories', category)
  }
  function formatDate(value?: string) {
    return value
      ? formatDateWithOptions(
          new Date(value),
          { dateStyle: 'medium', timeStyle: 'short' },
          String(locale.value),
        )
      : '-'
  }
  function showTicketError(error: unknown) {
    appStore.showError(ticketLabel(t, 'errors', extractApiErrorCode(error), t('tickets.failed')))
  }
  function notifyUpdated() {
    window.dispatchEvent(new CustomEvent('support-tickets:updated'))
  }
  function ticketOwner(ticket: SupportTicket) {
    return ticket.username || ticket.email || t('tickets.user')
  }
  function isMine(message: SupportTicketMessage) {
    if (isSystemMessage(message)) return false
    return admin.value ? message.author_role === 'ADMIN' : message.author_role === 'USER'
  }
  const hasFilters = computed(() =>
    Boolean(filters.category || filters.status || filters.search || filters.unread),
  )
  function applyFilters() {
    changePage(1)
  }
  function clearFilters() {
    Object.assign(filters, { category: '', status: '', search: '', unread: false })
    applyFilters()
  }
  function toggleUnread() {
    filters.unread = !filters.unread
    applyFilters()
  }

  async function loadSummary() {
    const response = admin.value ? await adminSupportTicketsAPI.summary() : await supportTicketsAPI.summary()
    summary.value = response.data
  }

  let listVersion = 0
  async function reload() {
    const version = ++listVersion
    loading.value = true
    try {
      const request = admin.value ? adminSupportTicketsAPI.list : supportTicketsAPI.list
      const params = {
        page_size: pagination.pageSize,
        category: filters.category,
        status: filters.status,
        search: filters.search || undefined,
        unread: filters.unread || undefined,
      }
      const result = await readListPage(pagination.page, async page => {
        const { data } = await request({ ...params, page })
        return { ...data, page: data.page ?? page, page_size: data.page_size ?? params.page_size }
      }, () => version === listVersion)
      if (version !== listVersion) return
      tickets.value = result.items || []
      pagination.page = result.page
      pagination.total = result.total || 0
      await loadSummary()
    } catch (error) {
      if (version === listVersion) showTicketError(error)
    } finally {
      if (version === listVersion) loading.value = false
    }
  }

  async function selectTicket(id: string) {
    if (selectedId.value !== id) {
      detail.value = null
      reply.value = ''
    }
    selectedId.value = id
    if (route.query.ticket !== id) {
      await router.replace({ query: { ...route.query, ticket: id } })
    }
    try {
      const api = admin.value ? adminSupportTicketsAPI : supportTicketsAPI
      const response = await api.detail(id)
      if (id !== selectedId.value) return
      detail.value = response.data
      refundAmount.value = detail.value.ticket.approved_principal_amount ?? null
      await api.markRead(id)
      const item = tickets.value.find((ticket) => ticket.id === id)
      if (item) item.unread = false
      notifyUpdated()
      await loadSummary()
    } catch (error) {
      if (id !== selectedId.value) return
      if (!detail.value) closeDetail()
      showTicketError(error)
    }
  }

  function closeDetail() {
    selectedId.value = ''
    detail.value = null
    void router.replace({ query: { ...route.query, ticket: undefined } })
  }
  function changePage(page: number) {
    pagination.page = page
    void reload()
  }

  let optionVersion = 0
  onUnmounted(() => { ++optionVersion; ++listVersion })
  async function loadCreateOptions() {
    const version = ++optionVersion
    const current = () => version === optionVersion && showCreate.value
    orders.value = []
    apiKeys.value = []
    await Promise.all([
      collectKeyOptions(keysAPI.list, current).then(keys => {
        if (keys && current()) apiKeys.value = keys
      }),
      collectPageOptions(
        async page => (await paymentAPI.getMyOrders({ page, page_size: 100 })).data,
        ({ status, id, out_trade_no, pay_amount }) =>
          ['COMPLETED', 'REFUND_FAILED', 'REFUND_REQUESTED'].includes(status)
            ? { id, out_trade_no, pay_amount } : undefined,
        current,
      ).then(eligible => {
        if (eligible && current()) orders.value = eligible
      }),
    ])
  }

  async function openCreate(orderId = '') {
    draft.orderId = orderId
    if (orderId && summary.value?.can_create_refund) draft.category = 'REFUND'
    else draft.category = summary.value?.can_create_account ? 'ACCOUNT' : 'REFUND'
    showCreate.value = true
    try {
      await loadCreateOptions()
    } catch {
      /* selectors remain empty; submit still validates ownership server-side */
    }
  }

  async function createTicket() {
    if (!createValid.value) return
    submitting.value = true
    try {
      const response = await supportTicketsAPI.create({
        category: draft.category,
        title: draft.category === 'ACCOUNT' ? draft.title.trim() : undefined,
        message: draft.message.trim(),
        api_key_id: draft.apiKeyId || undefined,
        order_id: draft.orderId || undefined,
      })
      showCreate.value = false
      draft.title = ''
      draft.message = ''
      draft.apiKeyId = ''
      draft.orderId = ''
      appStore.showSuccess(t('tickets.created'))
      await reload()
      await selectTicket(response.data.ticket.id)
    } catch (error) {
      showTicketError(error)
    } finally {
      submitting.value = false
    }
  }

  async function sendReply() {
    if (!detail.value || !reply.value.trim()) return
    submitting.value = true
    try {
      const api = admin.value ? adminSupportTicketsAPI : supportTicketsAPI
      const updated = (await api.reply(detail.value.ticket.id, reply.value.trim())).data
      if (updated.ticket.id === selectedId.value) {
        detail.value = updated
        reply.value = ''
      }
      appStore.showSuccess(t('tickets.replied'))
      await reload()
      notifyUpdated()
    } catch (error) {
      showTicketError(error)
    } finally {
      submitting.value = false
    }
  }

  async function userAction(action: 'cancel' | 'close' | 'reopen') {
    if (!detail.value) return
    submitting.value = true
    try {
      const updated = (await supportTicketsAPI.action(detail.value.ticket.id, action)).data
      if (updated.ticket.id === selectedId.value) detail.value = updated
      await reload()
      notifyUpdated()
    } catch (error) {
      showTicketError(error)
    } finally {
      submitting.value = false
    }
  }

  async function setStatus(status: SupportTicketStatus) {
    if (!detail.value) return
    submitting.value = true
    try {
      const updated = (await adminSupportTicketsAPI.setStatus(detail.value.ticket.id, status)).data
      if (updated.ticket.id === selectedId.value) detail.value = updated
      await reload()
      notifyUpdated()
    } catch (error) {
      showTicketError(error)
    } finally {
      submitting.value = false
    }
  }

  async function reviewRefund(decision: 'APPROVE' | 'REJECT' | 'RETRY') {
    if (!detail.value) return
    submitting.value = true
    try {
      const id = detail.value.ticket.id
      await adminSupportTicketsAPI.reviewRefund(id, {
        decision,
        approved_principal_amount: decision === 'APPROVE' ? refundAmount.value || undefined : undefined,
      })
      if (selectedId.value === id) await selectTicket(id)
      await reload()
      notifyUpdated()
    } catch (error) {
      showTicketError(error)
    } finally {
      submitting.value = false
    }
  }

  watch(
    () => route.query.ticket,
    (value) => {
      if (typeof value === 'string' && value !== selectedId.value) void selectTicket(value)
      if (!value && selectedId.value) {
        selectedId.value = ''
        detail.value = null
      }
    },
  )
  onMounted(async () => {
    await reload()
    const orderId = typeof route.query.order_id === 'string' ? route.query.order_id : ''
    if (!admin.value && route.query.new === 'refund' && orderId) void openCreate(orderId)
    const ticketId = typeof route.query.ticket === 'string' ? route.query.ticket : ''
    if (ticketId) void selectTicket(ticketId)
  })

  function statusBadge(status: SupportTicketStatus) {
    const variant = status === 'RESOLVED' ? 'success' : status === 'PENDING_ADMIN' ? 'warning'
      : status === 'IN_PROGRESS' || status === 'PENDING_USER' ? 'info' : 'secondary'
    return <Badge variant={variant} size="sm">{statusLabel(status)}</Badge>
  }

  const renderFilters = () => (
    <div className={admin.value ? "ticket-filters ticket-filters--admin" : "ticket-filters"}>
      {admin.value && <SearchInput modelValue={filters.search} placeholder={t('tickets.searchPlaceholder')}
        onUpdateModelValue={value => { filters.search = value }} onSearch={applyFilters} />}
      <Select {...ui.props({
        'aria-label': t('tickets.category'), modelValue: filters.category,
        options: categoryOptions.value,
        onUpdateModelValue: (value: typeof filters.category) => { filters.category = value; applyFilters() },
      })} />
      <Select {...ui.props({
        'aria-label': t('common.status'), modelValue: filters.status,
        options: statusOptions.value,
        onUpdateModelValue: (value: typeof filters.status) => { filters.status = value; applyFilters() },
      })} />
    </div>
  )

  const renderActions = () => (
    <div className="flex flex-wrap items-center justify-end gap-2">
      {!!summary.value?.unread && <Badge variant="info" size="sm">{t('tickets.unreadBadge', { n: summary.value.unread })}</Badge>}
      {admin.value && <LiquidButton size="sm" variant={filters.unread ? 'default' : 'outline'}
        aria-pressed={filters.unread} onClick={toggleUnread}>{t('tickets.unreadOnly')}</LiquidButton>}
      {hasFilters.value && <LiquidButton variant="ghost" size="sm" onClick={clearFilters}>{t('tickets.clearFilters')}</LiquidButton>}
      <LiquidButton variant="ghost" size="icon-sm" disabled={loading.value || submitting.value}
        aria-label={t('common.refresh')} title={t('common.refresh')}
        onClick={() => { void reload(); if (selectedId.value) void selectTicket(selectedId.value) }}>
        <Icon name="refresh" size="sm" className={loading.value ? 'animate-spin' : ''} />
      </LiquidButton>
      {!admin.value && canCreate.value && <LiquidButton size="sm" onClick={() => openCreate()}>{t('tickets.create')}</LiquidButton>}
    </div>
  )

  const renderList = () => (
    <section className="ticket-list" aria-label={t('tickets.list')}>
      <div className="ticket-list__rows" key={pagination.page}>
        {initialLoading.value ? <LoadingState variant="section" /> : !tickets.value.length && (
          <LiquidEmpty className="p-6" role="status">
            {t(hasFilters.value ? 'tickets.empty' : 'tickets.emptyTitle')}
          </LiquidEmpty>
        )}
        {tickets.value.map(ticket => (
          <LiquidButton key={ticket.id} variant="ghost" className="ticket-row"
            aria-current={ticket.id === selectedId.value || undefined} onClick={() => selectTicket(ticket.id)}>
            <span className="flex min-w-0 items-center gap-2">
              {ticket.unread && <span className="ticket-row__dot" role="img" aria-label={t('tickets.unread')} />}
              <strong className="min-w-0 flex-1 truncate font-semibold" title={ticket.title}>{ticket.title}</strong>
              {statusBadge(ticket.status)}
            </span>
            <span className="flex min-w-0 items-center gap-2 text-xs text-muted-foreground">
              <span className="flex-1 truncate">{admin.value ? ticketOwner(ticket) + ' · ' : ''}{categoryLabel(ticket.category)}</span>
              <time className="tabular-nums" dateTime={ticket.updated_at}>{formatDate(ticket.updated_at)}</time>
            </span>
          </LiquidButton>
        ))}
      </div>
    </section>
  )

  function renderMessage(message: SupportTicketMessage) {
    const time = <time className="text-xs tabular-nums text-muted-foreground" dateTime={message.created_at}>
      {formatDate(message.created_at)}
    </time>
    if (isSystemMessage(message)) {
      return <div key={message.id} className="ticket-event">
        <span>{ticketMessageText(message, t)}</span>{time}
      </div>
    }
    return (
      <article key={message.id} className={isMine(message) ? 'ticket-chat ticket-chat--mine' : 'ticket-chat'}>
        <header className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
          <strong className="font-medium">{ticketLabel(t, 'authors', message.author_role, t('tickets.user'))}</strong>
          {time}
        </header>
        <p className="ticket-chat__body">{message.body}</p>
      </article>
    )
  }

  function renderDetail({ ticket, messages, user, permissions }: SupportTicketDetail) {
    const busy = submitting.value
    const actions = admin.value ? (
      <>
        {!isTerminal.value && ticket.status !== 'IN_PROGRESS' && (
          <LiquidButton size="sm" variant="ghost" disabled={busy} onClick={() => setStatus('IN_PROGRESS')}>{t('tickets.markInProgress')}</LiquidButton>
        )}
        {!isTerminal.value && (
          <LiquidButton size="sm" variant="outline" disabled={busy} onClick={() => setStatus('RESOLVED')}>{t('tickets.resolve')}</LiquidButton>
        )}
        {ticket.status !== 'CLOSED' && (
          <LiquidButton size="sm" variant="ghost" disabled={busy} onClick={() => setStatus('CLOSED')}>{t('tickets.close')}</LiquidButton>
        )}
      </>
    ) : (
      <>
        {permissions.can_cancel && <LiquidButton size="sm" variant="outline" disabled={busy} onClick={() => userAction('cancel')}>{t('tickets.cancel')}</LiquidButton>}
        {permissions.can_close && <LiquidButton size="sm" variant="outline" disabled={busy} onClick={() => userAction('close')}>{t('tickets.close')}</LiquidButton>}
        {permissions.can_reopen && <LiquidButton size="sm" variant="outline" disabled={busy} onClick={() => userAction('reopen')}>{t('tickets.reopen')}</LiquidButton>}
      </>
    )
    const facts = [
      [t('tickets.number'), ticket.id],
      [t('tickets.createdAt'), formatDate(ticket.created_at)],
      [t('tickets.user'), admin.value && user && [user.username, user.email].filter(Boolean).join(' · ')],
      [t('tickets.apiKey'), ticket.api_key_name_snapshot || ticket.api_key_id],
      [t('tickets.group'), ticket.group_name_snapshot || ticket.group_id],
      [t('tickets.order'), ticket.order_id],
      [t('tickets.approvedAmount'), ticket.approved_principal_amount?.toFixed(2)],
    ]
    return (
      <section className="ticket-thread" key={ticket.id}>
        <header className="ticket-thread__head">
          <div className="flex items-center gap-2">
            <LiquidButton className="ticket-back" size="icon-sm" variant="ghost" aria-label={t('common.back')} onClick={closeDetail}>
              <Icon name="arrowLeft" size="sm" />
            </LiquidButton>
            <h2 className="min-w-0 flex-1 wrap-anywhere text-base font-semibold">{ticket.title}</h2>
            {statusBadge(ticket.status)}
          </div>
          <div className="flex min-w-0 flex-wrap items-center gap-2 text-sm text-muted-foreground">
            {admin.value && <span className="max-w-full truncate">{user?.username || user?.email || ticketOwner(ticket)}</span>}
            <span>{categoryLabel(ticket.category)}</span>
            <span className="ml-auto flex flex-wrap items-center gap-1">{actions}</span>
          </div>
          <details className="ticket-facts">
            <summary>{t('tickets.details')}</summary>
            <dl>{facts.map(([label, value]) => value && (
              <div key={String(label)}><dt className="text-muted-foreground">{label}</dt><dd>{value}</dd></div>
            ))}</dl>
          </details>
        </header>
        <div className="ticket-thread__timeline" aria-live="polite" key={messages[messages.length - 1]?.id}
          ref={scrollToLatest}>
          {messages.map(renderMessage)}
        </div>
        {admin.value && (permissions.can_review_refund || permissions.can_retry_refund) && (
          <section className="ticket-refund">
            <strong className="text-sm font-medium">{t('tickets.refundReview')}</strong>
            {permissions.can_review_refund && <>
              <label className="grid gap-1 text-xs">{t('tickets.principalAmount')}
                <LiquidInput type="number" step="0.01" min="0.01" value={refundAmount.value ?? ''}
                  onChange={e => { refundAmount.value = e.currentTarget.value ? e.currentTarget.valueAsNumber : null }} />
              </label>
              <LiquidButton size="sm" disabled={busy || !validRefundAmount.value} onClick={() => reviewRefund('APPROVE')}>{t('tickets.approve')}</LiquidButton>
              <LiquidButton size="sm" variant="destructive" disabled={busy} onClick={() => reviewRefund('REJECT')}>{t('tickets.reject')}</LiquidButton>
            </>}
            {permissions.can_retry_refund && <LiquidButton variant="outline" size="sm" disabled={busy} onClick={() => reviewRefund('RETRY')}>{t('tickets.retry')}</LiquidButton>}
          </section>
        )}
        {permissions.can_reply && (
          <form className="ticket-reply" onSubmit={e => { e.preventDefault(); void sendReply() }}>
            <LiquidTextarea aria-label={t('tickets.send')} rows={3} maxLength={4000} disabled={busy}
              placeholder={t('tickets.replyPlaceholder')} value={reply.value} onChange={e => { reply.value = e.currentTarget.value }} />
            <div className="flex items-center justify-between gap-2">
              <span className="text-xs tabular-nums text-muted-foreground">{reply.value.length} / 4000</span>
              <LiquidButton type="submit" size="sm" disabled={busy || !reply.value.trim()}>
                <Icon name="arrowUp" size="sm" />{t('tickets.send')}
              </LiquidButton>
            </div>
          </form>
        )}
      </section>
    )
  }

  function scrollToLatest(element: HTMLDivElement | null) {
    if (element) element.scrollTop = element.scrollHeight
  }

  const renderWorkspace = () => (
    <div className="ticket-panels">
      {renderList()}
      {detail.value ? renderDetail(detail.value) : (
        <div className="ticket-placeholder">
          {selectedId.value ? <LoadingState variant="section" /> : (
            <><Icon name="chat" size="xl" />{t('tickets.selectHint')}</>
          )}
        </div>
      )}
    </div>
  )

  const renderCreate = () => (
    <BaseDialog show={showCreate.value} title={t('tickets.create')} width="wide"
      onClose={() => { showCreate.value = false }}
      slots={{ footer: () => <>
        <LiquidButton variant="outline" onClick={() => { showCreate.value = false }}>{t('common.cancel')}</LiquidButton>
        <LiquidButton form="ticket-create-form" type="submit" disabled={submitting.value || !createValid.value}>{t('tickets.submit')}</LiquidButton>
      </> }}>
      <form id="ticket-create-form" className="grid gap-4" onSubmit={e => { e.preventDefault(); void createTicket() }}>
        <label className="grid gap-2">{t('tickets.category')}
          <Select options={createCategoryOptions.value} modelValue={draft.category}
            onUpdateModelValue={(value: SupportTicketCategory) => { draft.category = value }} />
        </label>
        {draft.category === 'ACCOUNT' ? <>
          <label className="grid gap-2">{t('tickets.subject')}
            <LiquidInput maxLength={120} required value={draft.title} onChange={e => { draft.title = e.currentTarget.value }} />
          </label>
          <label className="grid gap-2">{t('tickets.apiKeyOptional')}
            <Select options={keyOptions.value} searchable modelValue={draft.apiKeyId} onUpdateModelValue={(value: string) => { draft.apiKeyId = value }} />
          </label>
        </> : (
          <label className="grid gap-2">{t('tickets.order')}
            <Select options={orderOptions.value} searchable modelValue={draft.orderId} onUpdateModelValue={(value: string) => { draft.orderId = value }} />
          </label>
        )}
        <label className="grid gap-2">{t(draft.category === 'REFUND' ? 'tickets.refundReason' : 'tickets.descriptionLabel')}
          <LiquidTextarea rows={6} maxLength={4000} required value={draft.message} onChange={e => { draft.message = e.currentTarget.value }} />
        </label>
      </form>
    </BaseDialog>
  )

  const renderPagination = () => (
    <Pagination page={pagination.page} total={pagination.total} pageSize={pagination.pageSize} pageSizeOptions={pageSizes}
      onUpdatePage={changePage} onUpdatePageSize={(size: number) => {
        pagination.pageSize = size
        changePage(1)
      }} />
  )

  const listSlots = { filters: renderFilters, actions: renderActions, pagination: renderPagination }
  return () => (
    <div className={selectedId.value ? 'ticket-desk ticket-desk--open' : 'ticket-desk'}>
      {admin.value ? (
        <AdminPageLayout slots={{ ...listSlots, default: renderWorkspace }} />
      ) : <>
        <TablePageLayout slots={{ ...listSlots, table: renderWorkspace,
          summary: () => summary.value && !summary.value.feature_enabled && !summary.value.total
            ? <p>{t('tickets.disabled')}</p> : null,
        }} />
        {showCreate.value && renderCreate()}
      </>}
    </div>
  )
})
