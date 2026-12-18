import { LiquidButton, LiquidEmpty } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import { computed, onMounted, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRoute, useRouter } from '@/router/navigation'
import { adminSupportTicketsAPI, supportTicketsAPI } from '@/api/supportTickets'
import { keysAPI } from '@/api/keys'
import { paymentAPI } from '@/api/payment'
import { useAppStore } from '@/stores'
import { extractI18nErrorMessage } from '@/utils/apiError'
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
  const loading = ref(false)
  const submitting = ref(false)
  const showCreate = ref(false)
  const reply = ref('')
  const refundAmount = ref<number | null>(null)
  const apiKeys = ref<ApiKey[]>([])
  const orders = ref<PaymentOrder[]>([])
  const filters = reactive<{
    category: SupportTicketCategory | ''
    status: SupportTicketStatus | ''
    search: string
    unread: boolean
  }>({ category: '', status: '', search: '', unread: false })
  const pagination = reactive({ page: 1, pageSize: 20, total: 0 })
  const draft = reactive<{
    category: SupportTicketCategory
    title: string
    message: string
    apiKeyId: string
    orderId: string
  }>({ category: 'ACCOUNT', title: '', message: '', apiKeyId: '', orderId: '' })

  const categoryOptions = computed(() => [
    { value: '', label: t('common.all') },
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
    { value: '', label: t('common.all') },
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
    return t(`tickets.statuses.${status.toLowerCase()}`, status)
  }
  function categoryLabel(category: string) {
    return t(`tickets.categories.${category.toLowerCase()}`, category)
  }
  function authorLabel(role: string) {
    return t(`tickets.authors.${role.toLowerCase()}`, role)
  }
  function eventLabel(event?: string) {
    return event ? t(`tickets.events.${event.toLowerCase()}`, event) : t('tickets.systemEvent')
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
  function notifyUpdated() {
    window.dispatchEvent(new CustomEvent('support-tickets:updated'))
  }
  function ticketOwner(ticket: SupportTicket) {
    return ticket.username || ticket.email || ticket.user_id.slice(0, 8)
  }
  function isMine(message: SupportTicketMessage) {
    if (message.kind === 'SYSTEM') return false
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

  async function reload() {
    loading.value = true
    try {
      const request = admin.value ? adminSupportTicketsAPI.list : supportTicketsAPI.list
      const response = await request({
        page: pagination.page,
        page_size: pagination.pageSize,
        category: filters.category,
        status: filters.status,
        search: filters.search || undefined,
        unread: filters.unread || undefined,
      })
      tickets.value = response.data.items || []
      pagination.total = response.data.total || 0
      await loadSummary()
    } catch (error) {
      appStore.showError(extractI18nErrorMessage(error, t, 'tickets.errors', t('common.error')))
    } finally {
      loading.value = false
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
    } catch (error) {
      if (id !== selectedId.value) return
      if (!detail.value) closeDetail()
      appStore.showError(extractI18nErrorMessage(error, t, 'tickets.errors', t('common.error')))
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

  async function loadCreateOptions() {
    const [keys, orderResponse] = await Promise.all([
      keysAPI.list(1, 100),
      paymentAPI.getMyOrders({ page: 1, page_size: 100 }),
    ])
    apiKeys.value = keys.items || []
    orders.value = (orderResponse.data.items || []).filter((order) =>
      ['COMPLETED', 'REFUND_FAILED', 'REFUND_REQUESTED'].includes(order.status),
    )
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
      appStore.showError(extractI18nErrorMessage(error, t, 'tickets.errors', t('common.error')))
    } finally {
      submitting.value = false
    }
  }

  async function sendReply() {
    if (!detail.value || !reply.value.trim()) return
    submitting.value = true
    try {
      const api = admin.value ? adminSupportTicketsAPI : supportTicketsAPI
      detail.value = (await api.reply(detail.value.ticket.id, reply.value.trim())).data
      reply.value = ''
      appStore.showSuccess(t('tickets.replied'))
      await reload()
      notifyUpdated()
    } catch (error) {
      appStore.showError(extractI18nErrorMessage(error, t, 'tickets.errors', t('common.error')))
    } finally {
      submitting.value = false
    }
  }

  async function userAction(action: 'cancel' | 'close' | 'reopen') {
    if (!detail.value) return
    submitting.value = true
    try {
      detail.value = (await supportTicketsAPI.action(detail.value.ticket.id, action)).data
      await reload()
      notifyUpdated()
    } catch (error) {
      appStore.showError(extractI18nErrorMessage(error, t, 'tickets.errors', t('common.error')))
    } finally {
      submitting.value = false
    }
  }

  async function setStatus(status: SupportTicketStatus) {
    if (!detail.value) return
    submitting.value = true
    try {
      detail.value = (await adminSupportTicketsAPI.setStatus(detail.value.ticket.id, status)).data
      await reload()
      notifyUpdated()
    } catch (error) {
      appStore.showError(extractI18nErrorMessage(error, t, 'tickets.errors', t('common.error')))
    } finally {
      submitting.value = false
    }
  }

  async function reviewRefund(decision: 'APPROVE' | 'REJECT' | 'RETRY') {
    if (!detail.value) return
    submitting.value = true
    try {
      await adminSupportTicketsAPI.reviewRefund(detail.value.ticket.id, {
        decision,
        approved_principal_amount: decision === 'APPROVE' ? refundAmount.value || undefined : undefined,
      })
      await selectTicket(detail.value.ticket.id)
      await reload()
      notifyUpdated()
    } catch (error) {
      appStore.showError(extractI18nErrorMessage(error, t, 'tickets.errors', t('common.error')))
    } finally {
      submitting.value = false
    }
  }

  watch(
    () => route.query.ticket,
    (value) => {
      if (typeof value === 'string' && value !== selectedId.value) void selectTicket(value)
    },
  )
  onMounted(async () => {
    await reload()
    const orderId = typeof route.query.order_id === 'string' ? route.query.order_id : ''
    if (!admin.value && route.query.new === 'refund' && orderId) void openCreate(orderId)
    const ticketId = typeof route.query.ticket === 'string' ? route.query.ticket : ''
    if (ticketId) void selectTicket(ticketId)
  })

  const $ = ui.bindings({
    t,
    admin,
    summary,
    loading,
    reload,
    openCreate,
    canCreate,
    selectedId,
    tickets,
    applyFilters,
    filters,
    categoryOptions,
    statusOptions,
    toggleUnread,
    hasFilters,
    clearFilters,
    selectTicket,
    categoryLabel,
    statusLabel,
    ticketOwner,
    formatDate,
    pagination,
    changePage,
    closeDetail,
    detail,
    isMine,
    authorLabel,
    eventLabel,
    refundAmount,
    submitting,
    validRefundAmount,
    reviewRefund,
    sendReply,
    reply,
    setStatus,
    isTerminal,
    userAction,
    showCreate,
    createValid,
    createTicket,
    createCategoryOptions,
    draft,
    keyOptions,
    orderOptions,
  })
  return () => (
    <div data-s-7553dd9d3="" className="page-stack ticket-workspace">
      {
        <header data-s-7553dd9d3="" className="ticket-workspace__toolbar">
          {
            <div data-s-7553dd9d3="">
              {<h1 data-s-7553dd9d3="">{ui.text($.t($.admin ? 'tickets.adminTitle' : 'tickets.title'))}</h1>}
              {$.summary ? (
                <p data-s-7553dd9d3="">
                  {ui.text($.t('tickets.count', $.summary.total))}
                  {$.summary.unread ? (
                    <span data-s-7553dd9d3="">
                      {' · '}
                      {ui.text(
                        $.t('tickets.unreadBadge', {
                          n: $.summary.unread,
                        }),
                      )}
                    </span>
                  ) : null}
                </p>
              ) : null}
            </div>
          }
          {
            <div data-s-7553dd9d3="" className="ticket-workspace__actions">
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-7553dd9d3': '',
                    variant: 'outline',
                    size: 'icon',
                    disabled: $.loading,
                    'aria-label': $.t('common.refresh'),
                    title: $.t('common.refresh'),
                    onClick: $.reload,
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-7553dd9d3': '',
                        name: 'refresh',
                        size: 'sm',
                        className: $.loading && 'ticket-workspace__spin',
                      })}
                    />
                  }
                </LiquidButton>
              }
              {!$.admin && $.canCreate ? (
                <LiquidButton
                  {...ui.props({
                    'data-s-7553dd9d3': '',
                    onClick: () => {
                      $.openCreate()
                    },
                  })}
                >
                  {<Icon {...ui.props({ 'data-s-7553dd9d3': '', name: 'plus', size: 'sm' })} />}
                  {ui.text($.t('tickets.create'))}
                </LiquidButton>
              ) : null}
            </div>
          }
        </header>
      }
      {!$.admin && $.summary && !$.summary.feature_enabled && $.summary.total === 0 ? (
        <div data-s-7553dd9d3="" className="ticket-workspace__notice card">
          {ui.text($.t('tickets.disabled'))}
        </div>
      ) : null}
      {
        <div
          {...ui.dom({
            'data-s-7553dd9d3': '',
            className: [
              'ticket-workspace__body',
              {
                'ticket-workspace__body--detail': $.selectedId,
                'ticket-workspace__body--empty': !$.tickets.length && !$.selectedId,
              },
            ],
          })}
        >
          {
            <section
              {...ui.dom({
                'data-s-7553dd9d3': '',
                className: 'ticket-workspace__list',
                'aria-label': $.t('tickets.list'),
              })}
            >
              {
                <div data-s-7553dd9d3="" className="ticket-workspace__filters">
                  {$.admin ? (
                    <SearchInput
                      {...ui.props({
                        'data-s-7553dd9d3': '',
                        className: 'ticket-workspace__search',
                        placeholder: $.t('tickets.searchPlaceholder'),
                        onSearch: $.applyFilters,
                        modelValue: $.filters.search,
                        onUpdateModelValue: ($next: any) => {
                          $.filters.search = $next
                        },
                      })}
                    />
                  ) : null}
                  {
                    <div data-s-7553dd9d3="" className="ticket-workspace__selects">
                      {
                        <label data-s-7553dd9d3="">
                          {<span data-s-7553dd9d3="">{ui.text($.t('tickets.category'))}</span>}
                          {
                            <Select
                              {...ui.props({
                                'data-s-7553dd9d3': '',
                                'aria-label': $.t('tickets.category'),
                                options: $.categoryOptions,
                                onChange: $.applyFilters,
                                modelValue: $.filters.category,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.category = $next
                                },
                              })}
                            />
                          }
                        </label>
                      }
                      {
                        <label data-s-7553dd9d3="">
                          {<span data-s-7553dd9d3="">{ui.text($.t('common.status'))}</span>}
                          {
                            <Select
                              {...ui.props({
                                'data-s-7553dd9d3': '',
                                'aria-label': $.t('common.status'),
                                options: $.statusOptions,
                                onChange: $.applyFilters,
                                modelValue: $.filters.status,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.status = $next
                                },
                              })}
                            />
                          }
                        </label>
                      }
                    </div>
                  }
                  {$.admin ? (
                    <LiquidButton
                      {...ui.props({
                        'data-s-7553dd9d3': '',
                        variant: 'outline',
                        glass: false,
                        'aria-pressed': $.filters.unread,
                        className: 'ticket-workspace__chip',
                        onClick: $.toggleUnread,
                      })}
                    >
                      {ui.text($.t('tickets.unreadOnly'))}
                    </LiquidButton>
                  ) : null}
                </div>
              }
              {$.loading && !$.tickets.length ? (
                <div data-s-7553dd9d3="" className="ticket-workspace__empty" role="status">
                  {ui.text($.t('common.loading'))}
                </div>
              ) : !$.tickets.length ? (
                <LiquidEmpty {...ui.props({ 'data-s-7553dd9d3': '', className: 'ticket-workspace__empty' })}>
                  {
                    <Icon
                      {...ui.props({
                        'data-s-7553dd9d3': '',
                        name: 'inbox',
                        size: 'xl',
                        'aria-hidden': 'true',
                      })}
                    />
                  }
                  {
                    <h2 data-s-7553dd9d3="">
                      {ui.text($.t($.hasFilters ? 'tickets.empty' : 'tickets.emptyTitle'))}
                    </h2>
                  }
                  {$.hasFilters ? (
                    <LiquidButton
                      {...ui.props({ 'data-s-7553dd9d3': '', variant: 'outline', onClick: $.clearFilters })}
                    >
                      {ui.text($.t('tickets.clearFilters'))}
                    </LiquidButton>
                  ) : null}
                </LiquidEmpty>
              ) : (
                ui.list($.tickets, (ticket) => (
                  <LiquidButton
                    key={ticket.id}
                    {...ui.props({
                      'data-s-7553dd9d3': '',
                      variant: 'ghost',
                      glass: false,
                      'aria-current': ticket.id === $.selectedId || undefined,
                      type: 'button',
                      className: [
                        'ticket-item',
                        {
                          'ticket-item--active': ticket.id === $.selectedId,
                          'ticket-item--unread': ticket.unread,
                        },
                      ],
                      onClick: () => {
                        $.selectTicket(ticket.id)
                      },
                    })}
                  >
                    {
                      <strong data-s-7553dd9d3="" className="ticket-item__title">
                        {ui.text(ticket.title)}
                      </strong>
                    }
                    {
                      <span data-s-7553dd9d3="" className="ticket-item__topline">
                        {
                          <span data-s-7553dd9d3="" className="ticket-item__category">
                            {ui.text($.categoryLabel(ticket.category))}
                          </span>
                        }
                        {
                          <span
                            {...ui.dom({
                              'data-s-7553dd9d3': '',
                              className: ['ticket-status', `ticket-status--${ticket.status.toLowerCase()}`],
                            })}
                          >
                            {ui.text($.statusLabel(ticket.status))}
                          </span>
                        }
                      </span>
                    }
                    {
                      <span data-s-7553dd9d3="" className="ticket-item__meta">
                        {
                          <span data-s-7553dd9d3="">
                            {'#'}
                            {ui.text(ticket.id.slice(0, 8))}
                          </span>
                        }
                        {$.admin ? <span data-s-7553dd9d3="">{ui.text($.ticketOwner(ticket))}</span> : null}
                        {<time data-s-7553dd9d3="">{ui.text($.formatDate(ticket.updated_at))}</time>}
                        {ticket.unread ? (
                          <span data-s-7553dd9d3="" className="ticket-item__dot">
                            {ui.text($.t('tickets.unread'))}
                          </span>
                        ) : null}
                      </span>
                    }
                  </LiquidButton>
                ))
              )}
              {$.pagination.total > $.pagination.pageSize ? (
                <Pagination
                  {...ui.props({
                    'data-s-7553dd9d3': '',
                    page: $.pagination.page,
                    pageSize: $.pagination.pageSize,
                    total: $.pagination.total,
                    onUpdatePage: $.changePage,
                  })}
                />
              ) : null}
            </section>
          }
          {$.detail ? (
            <section data-s-7553dd9d3="" className="ticket-detail">
              {
                <header data-s-7553dd9d3="" className="ticket-detail__header">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-7553dd9d3': '',
                        variant: 'ghost',
                        type: 'button',
                        className: 'ticket-detail__back',
                        title: $.t('common.back'),
                        onClick: $.closeDetail,
                      })}
                    >
                      {<Icon {...ui.props({ 'data-s-7553dd9d3': '', name: 'arrowLeft', size: 'sm' })} />}
                    </LiquidButton>
                  }
                  {
                    <div data-s-7553dd9d3="" className="ticket-detail__heading">
                      {<h2 data-s-7553dd9d3="">{ui.text($.detail.ticket.title)}</h2>}
                      {
                        <p data-s-7553dd9d3="">
                          {'#'}
                          {ui.text($.detail.ticket.id)}
                          {' · '}
                          {ui.text($.categoryLabel($.detail.ticket.category))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <span
                      {...ui.dom({
                        'data-s-7553dd9d3': '',
                        className: [
                          'ticket-status',
                          `ticket-status--${$.detail.ticket.status.toLowerCase()}`,
                        ],
                      })}
                    >
                      {ui.text($.statusLabel($.detail.ticket.status))}
                    </span>
                  }
                </header>
              }
              {
                <details data-s-7553dd9d3="" className="ticket-detail__info">
                  {<summary data-s-7553dd9d3="">{ui.text($.t('tickets.details'))}</summary>}
                  {
                    <dl data-s-7553dd9d3="" className="ticket-detail__facts">
                      {$.admin && $.detail.user ? (
                        <div data-s-7553dd9d3="">
                          {<dt data-s-7553dd9d3="">{ui.text($.t('tickets.user'))}</dt>}
                          {
                            <dd data-s-7553dd9d3="">
                              {ui.text($.detail.user.username || $.detail.user.email)}
                              {<br data-s-7553dd9d3="" />}
                              {ui.text($.detail.user.email)}
                            </dd>
                          }
                        </div>
                      ) : null}
                      {$.detail.ticket.api_key_id ? (
                        <div data-s-7553dd9d3="">
                          {<dt data-s-7553dd9d3="">{ui.text($.t('tickets.apiKey'))}</dt>}
                          {
                            <dd data-s-7553dd9d3="">
                              {ui.text($.detail.ticket.api_key_name_snapshot || $.detail.ticket.api_key_id)}
                            </dd>
                          }
                        </div>
                      ) : null}
                      {$.detail.ticket.group_id ? (
                        <div data-s-7553dd9d3="">
                          {<dt data-s-7553dd9d3="">{ui.text($.t('tickets.group'))}</dt>}
                          {
                            <dd data-s-7553dd9d3="">
                              {ui.text($.detail.ticket.group_name_snapshot || $.detail.ticket.group_id)}
                            </dd>
                          }
                        </div>
                      ) : null}
                      {$.detail.ticket.order_id ? (
                        <div data-s-7553dd9d3="">
                          {<dt data-s-7553dd9d3="">{ui.text($.t('tickets.order'))}</dt>}
                          {
                            <dd data-s-7553dd9d3="">
                              {'#'}
                              {ui.text($.detail.ticket.order_id)}
                            </dd>
                          }
                        </div>
                      ) : null}
                      {$.detail.ticket.approved_principal_amount != null ? (
                        <div data-s-7553dd9d3="">
                          {<dt data-s-7553dd9d3="">{ui.text($.t('tickets.approvedAmount'))}</dt>}
                          {
                            <dd data-s-7553dd9d3="">
                              {'RMB '}
                              {ui.text($.detail.ticket.approved_principal_amount.toFixed(2))}
                            </dd>
                          }
                        </div>
                      ) : null}
                      {
                        <div data-s-7553dd9d3="">
                          {<dt data-s-7553dd9d3="">{ui.text($.t('tickets.createdAt'))}</dt>}
                          {<dd data-s-7553dd9d3="">{ui.text($.formatDate($.detail.ticket.created_at))}</dd>}
                        </div>
                      }
                    </dl>
                  }
                </details>
              }
              {
                <div data-s-7553dd9d3="" className="ticket-timeline" aria-live="polite">
                  {ui.list($.detail.messages, (message) => (
                    <article
                      key={message.id}
                      {...ui.dom({
                        'data-s-7553dd9d3': '',
                        className: [
                          'ticket-message',
                          {
                            'ticket-message--mine': $.isMine(message),
                            'ticket-message--system': message.kind === 'SYSTEM',
                          },
                        ],
                      })}
                    >
                      {
                        <div data-s-7553dd9d3="" className="ticket-message__meta">
                          {<strong data-s-7553dd9d3="">{ui.text($.authorLabel(message.author_role))}</strong>}
                          {<time data-s-7553dd9d3="">{ui.text($.formatDate(message.created_at))}</time>}
                        </div>
                      }
                      {<p data-s-7553dd9d3="">{ui.text(message.body || $.eventLabel(message.event_type))}</p>}
                    </article>
                  ))}
                </div>
              }
              {$.admin &&
              ($.detail.permissions.can_review_refund || $.detail.permissions.can_retry_refund) ? (
                <div data-s-7553dd9d3="" className="ticket-refund">
                  {<h3 data-s-7553dd9d3="">{ui.text($.t('tickets.refundReview'))}</h3>}
                  {$.detail.permissions.can_review_refund ? (
                    <label data-s-7553dd9d3="">
                      {<span data-s-7553dd9d3="">{ui.text($.t('tickets.principalAmount'))}</span>}
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-7553dd9d3': '',
                              className: 'input',
                              type: 'number',
                              min: '0.01',
                              step: '0.01',
                            },
                            ui.control(
                              'input',
                              'number',
                              $.refundAmount,
                              ($next: any) => {
                                $.refundAmount = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </label>
                  ) : null}
                  {
                    <div data-s-7553dd9d3="" className="ticket-refund__actions">
                      {$.detail.permissions.can_review_refund ? (
                        <LiquidButton
                          {...ui.props({
                            'data-s-7553dd9d3': '',
                            className: 'btn btn-primary',
                            disabled: $.submitting || !$.validRefundAmount,
                            onClick: () => {
                              $.reviewRefund('APPROVE')
                            },
                          })}
                        >
                          {ui.text($.t('tickets.approve'))}
                        </LiquidButton>
                      ) : null}
                      {$.detail.permissions.can_review_refund ? (
                        <LiquidButton
                          {...ui.props({
                            'data-s-7553dd9d3': '',
                            variant: 'destructive',
                            className: 'btn btn-danger',
                            disabled: $.submitting,
                            onClick: () => {
                              $.reviewRefund('REJECT')
                            },
                          })}
                        >
                          {ui.text($.t('tickets.reject'))}
                        </LiquidButton>
                      ) : null}
                      {$.detail.permissions.can_retry_refund ? (
                        <LiquidButton
                          {...ui.props({
                            'data-s-7553dd9d3': '',
                            variant: 'outline',
                            className: 'btn btn-secondary',
                            disabled: $.submitting,
                            onClick: () => {
                              $.reviewRefund('RETRY')
                            },
                          })}
                        >
                          {ui.text($.t('tickets.retry'))}
                        </LiquidButton>
                      ) : null}
                    </div>
                  }
                </div>
              ) : null}
              {$.detail.permissions.can_reply ? (
                <form
                  {...ui.dom({
                    'data-s-7553dd9d3': '',
                    className: 'ticket-reply',
                    onSubmit: ui.event(['prevent'], $.sendReply),
                  })}
                >
                  {
                    <textarea
                      {...ui.dom(
                        {
                          'data-s-7553dd9d3': '',
                          'aria-label': $.t('tickets.send'),
                          className: 'input',
                          rows: '4',
                          maxLength: '4000',
                          placeholder: $.t('tickets.replyPlaceholder'),
                        },
                        ui.control(
                          'textarea',
                          '',
                          $.reply,
                          ($next: any) => {
                            $.reply = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <div data-s-7553dd9d3="" className="ticket-reply__aside">
                      {
                        <span data-s-7553dd9d3="" className="ticket-reply__count">
                          {ui.text($.reply.length)}
                          {'/4000'}
                        </span>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-7553dd9d3': '',
                            className: 'btn btn-primary',
                            disabled: $.submitting || !$.reply.trim(),
                            type: 'submit',
                          })}
                        >
                          {<Icon {...ui.props({ 'data-s-7553dd9d3': '', name: 'arrowUp', size: 'sm' })} />}{' '}
                          {ui.text($.t('tickets.send'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                </form>
              ) : null}
              {
                <footer data-s-7553dd9d3="" className="ticket-detail__actions">
                  {$.admin ? (
                    <>
                      {!$.isTerminal ? (
                        <LiquidButton
                          {...ui.props({
                            'data-s-7553dd9d3': '',
                            variant: 'outline',
                            className: 'btn btn-secondary',
                            disabled: $.submitting,
                            onClick: () => {
                              $.setStatus('IN_PROGRESS')
                            },
                          })}
                        >
                          {ui.text($.t('tickets.markInProgress'))}
                        </LiquidButton>
                      ) : null}
                      {!$.isTerminal ? (
                        <LiquidButton
                          {...ui.props({
                            'data-s-7553dd9d3': '',
                            variant: 'outline',
                            className: 'btn btn-secondary',
                            disabled: $.submitting,
                            onClick: () => {
                              $.setStatus('RESOLVED')
                            },
                          })}
                        >
                          {ui.text($.t('tickets.resolve'))}
                        </LiquidButton>
                      ) : null}
                      {$.detail.ticket.status !== 'CLOSED' ? (
                        <LiquidButton
                          {...ui.props({
                            'data-s-7553dd9d3': '',
                            variant: 'outline',
                            className: 'btn btn-secondary',
                            disabled: $.submitting,
                            onClick: () => {
                              $.setStatus('CLOSED')
                            },
                          })}
                        >
                          {ui.text($.t('tickets.close'))}
                        </LiquidButton>
                      ) : null}
                    </>
                  ) : (
                    <>
                      {$.detail.permissions.can_cancel ? (
                        <LiquidButton
                          {...ui.props({
                            'data-s-7553dd9d3': '',
                            variant: 'destructive',
                            className: 'btn btn-danger',
                            disabled: $.submitting,
                            onClick: () => {
                              $.userAction('cancel')
                            },
                          })}
                        >
                          {ui.text($.t('tickets.cancel'))}
                        </LiquidButton>
                      ) : null}
                      {$.detail.permissions.can_close ? (
                        <LiquidButton
                          {...ui.props({
                            'data-s-7553dd9d3': '',
                            variant: 'outline',
                            className: 'btn btn-secondary',
                            disabled: $.submitting,
                            onClick: () => {
                              $.userAction('close')
                            },
                          })}
                        >
                          {ui.text($.t('tickets.close'))}
                        </LiquidButton>
                      ) : null}
                      {$.detail.permissions.can_reopen ? (
                        <LiquidButton
                          {...ui.props({
                            'data-s-7553dd9d3': '',
                            className: 'btn btn-primary',
                            disabled: $.submitting,
                            onClick: () => {
                              $.userAction('reopen')
                            },
                          })}
                        >
                          {ui.text($.t('tickets.reopen'))}
                        </LiquidButton>
                      ) : null}
                    </>
                  )}
                </footer>
              }
            </section>
          ) : $.tickets.length || $.selectedId ? (
            <section data-s-7553dd9d3="" className="ticket-workspace__placeholder empty-state">
              {
                <Icon
                  {...ui.props({
                    'data-s-7553dd9d3': '',
                    name: 'clipboard',
                    size: 'xl',
                    className: 'empty-state-icon',
                  })}
                />
              }
              {
                <p data-s-7553dd9d3="" className="empty-state-title">
                  {ui.text($.t('tickets.selectHint'))}
                </p>
              }
            </section>
          ) : null}
        </div>
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-7553dd9d3': '',
            show: $.showCreate,
            title: $.t('tickets.create'),
            width: 'wide',
            onClose: () => {
              $.showCreate = false
            },
            slots: {
              footer: () => (
                <>
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-7553dd9d3': '',
                        variant: 'outline',
                        className: 'btn btn-secondary',
                        onClick: () => {
                          $.showCreate = false
                        },
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <button
                      {...ui.dom({
                        'data-s-7553dd9d3': '',
                        className: 'btn btn-primary',
                        form: 'ticket-create-form',
                        disabled: $.submitting || !$.createValid,
                      })}
                    >
                      {ui.text($.t('tickets.submit'))}
                    </button>
                  }
                </>
              ),
            },
          })}
        >
          {
            <form
              {...ui.dom({
                'data-s-7553dd9d3': '',
                id: 'ticket-create-form',
                className: 'ticket-create',
                onSubmit: ui.event(['prevent'], $.createTicket),
              })}
            >
              {
                <label data-s-7553dd9d3="">
                  {<span data-s-7553dd9d3="">{ui.text($.t('tickets.category'))}</span>}
                  {
                    <Select
                      {...ui.props({
                        'data-s-7553dd9d3': '',
                        options: $.createCategoryOptions,
                        modelValue: $.draft.category,
                        onUpdateModelValue: ($next: any) => {
                          $.draft.category = $next
                        },
                      })}
                    />
                  }
                </label>
              }
              {$.draft.category === 'ACCOUNT' ? (
                <label data-s-7553dd9d3="">
                  {<span data-s-7553dd9d3="">{ui.text($.t('tickets.subject'))}</span>}
                  {
                    <input
                      {...ui.dom(
                        { 'data-s-7553dd9d3': '', className: 'input', maxLength: '120', required: true },
                        ui.control(
                          'input',
                          '',
                          $.draft.title,
                          ($next: any) => {
                            $.draft.title = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                </label>
              ) : null}
              {$.draft.category === 'ACCOUNT' ? (
                <label data-s-7553dd9d3="">
                  {<span data-s-7553dd9d3="">{ui.text($.t('tickets.apiKeyOptional'))}</span>}
                  {
                    <Select
                      {...ui.props({
                        'data-s-7553dd9d3': '',
                        options: $.keyOptions,
                        searchable: true,
                        clearable: true,
                        modelValue: $.draft.apiKeyId,
                        onUpdateModelValue: ($next: any) => {
                          $.draft.apiKeyId = $next
                        },
                      })}
                    />
                  }
                </label>
              ) : (
                <label data-s-7553dd9d3="">
                  {<span data-s-7553dd9d3="">{ui.text($.t('tickets.order'))}</span>}
                  {
                    <Select
                      {...ui.props({
                        'data-s-7553dd9d3': '',
                        options: $.orderOptions,
                        searchable: true,
                        modelValue: $.draft.orderId,
                        onUpdateModelValue: ($next: any) => {
                          $.draft.orderId = $next
                        },
                      })}
                    />
                  }
                </label>
              )}
              {
                <label data-s-7553dd9d3="">
                  {
                    <span data-s-7553dd9d3="">
                      {ui.text(
                        $.draft.category === 'REFUND'
                          ? $.t('tickets.refundReason')
                          : $.t('tickets.descriptionLabel'),
                      )}
                    </span>
                  }
                  {
                    <textarea
                      {...ui.dom(
                        {
                          'data-s-7553dd9d3': '',
                          className: 'input',
                          rows: '6',
                          maxLength: '4000',
                          required: true,
                        },
                        ui.control(
                          'textarea',
                          '',
                          $.draft.message,
                          ($next: any) => {
                            $.draft.message = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                </label>
              }
            </form>
          }
        </BaseDialog>
      }
    </div>
  )
})
