import { LiquidButton } from '@/components/liquid'
import { computed, onBeforeUnmount, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRoute, useRouter } from '@/router/navigation'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import Select from '@/components/common/Select'
import DateRangePicker from '@/components/common/DateRangePicker'
import Icon from '@/components/icons/Icon'
import { listPointChanges, type PointChange, type PointChangeQuery } from '@/api/admin/pointChanges'
import { formatDateTime } from '@/utils/format'
import { parsePickerValue } from '@/utils/datetime'
import './PointChangesView.css'

import * as ui from '@/ui/view'

export default ui.view('PointChangesView', [], [], [], (_ctx) => {
  const { t, locale } = useI18n()
  const route = useRoute()
  const router = useRouter()
  const key = 'admin.users.pointChanges'
  const fixedUser = computed(() => (typeof route.query.user_id === 'string' ? route.query.user_id : ''))
  const userLabel = computed(() => items.value[0]?.email || fixedUser.value)
  const filters = reactive({ keyword: '', point_type: '', direction: '' })
  const startDate = ref('')
  const endDate = ref('')
  const items = ref<PointChange[]>([])
  const total = ref(0)
  const page = ref(1)
  const pageSize = ref(20)
  const loading = ref(false)
  const error = ref('')
  let requestVersion = 0
  let applied: Omit<PointChangeQuery, 'page' | 'page_size'> = {}
  const pointTypes = computed(() => [
    { value: '', label: t('common.all') },
    { value: 'recharge', label: t('admin.users.rechargeBalance') },
    { value: 'bonus', label: t('admin.users.bonusBalance') },
  ])
  const directions = computed(() => [
    { value: '', label: t('common.all') },
    { value: 'increase', label: t(`${key}.increase`) },
    { value: 'decrease', label: t(`${key}.decrease`) },
  ])
  const columns = computed(() => [
    { key: 'created_at', label: t(`${key}.date`) },
    { key: 'user', label: t(`${key}.user`) },
    { key: 'point_type', label: t('admin.users.balanceType') },
    { key: 'amount', label: t(`${key}.amount`) },
    { key: 'balance', label: t(`${key}.balance`) },
    { key: 'reason', label: t(`${key}.reason`) },
    { key: 'source', label: t(`${key}.source`) },
  ])
  const points = (value: number) =>
    new Intl.NumberFormat(locale.value, { maximumFractionDigits: 8 }).format(value)
  const signed = (value: number) => `${value > 0 ? '+' : ''}${points(value)}`
  function reason(row: PointChange) {
    if (row.action === 'capture') return t('admin.users.walletActions.capture')
    if (row.source_type === 'payment_refund')
      return t(`${key}.${row.action === 'release' ? 'refundRestore' : 'refundRecovery'}`)
    if (row.source_type === 'affiliate_refund')
      return t(`${key}.${row.action === 'release' ? 'refundRestore' : 'affiliateRecovery'}`)
    if (row.source_type === 'admin_adjustment') return t('admin.users.walletActions.adjust')
    const sources: Record<string, string> = {
      payment_order: 'recharge',
      redeem_code: 'redeem',
      promo_code: 'promotion',
      affiliate_transfer: 'affiliate',
    }
    if (row.source_type === 'payment_order' && row.point_type === 'bonus' && row.action === 'credit')
      return t('admin.users.rechargeTierBonus')
    if ((row.action === 'credit' || row.action === 'bonus') && sources[row.source_type])
      return t(`${key}.${sources[row.source_type]}`)
    return t(`admin.users.walletActions.${row.action}`)
  }
  async function load() {
    const version = ++requestVersion
    loading.value = true
    error.value = ''
    try {
      const data = await listPointChanges({
        ...applied,
        user_id: fixedUser.value || undefined,
        page: page.value,
        page_size: pageSize.value,
      })
      if (version !== requestVersion) return
      items.value = data.items
      total.value = data.total
    } catch {
      if (version !== requestVersion) return
      items.value = []
      total.value = 0
      error.value = t(`${key}.loadFailed`)
    } finally {
      if (version === requestVersion) loading.value = false
    }
  }
  function search() {
    const start = startDate.value ? parsePickerValue(startDate.value, 'date') : null
    const end = endDate.value ? parsePickerValue(endDate.value, 'date') : null
    if ((startDate.value && !start) || (endDate.value && !end) || (start && end && end.isBefore(start))) {
      error.value = t(`${key}.invalidDate`)
      return
    }
    applied = {
      ...filters,
      start_time: start?.startOf('day').toISOString(),
      end_time: end?.add(1, 'day').startOf('day').toISOString(),
    }
    page.value = 1
    void load()
  }
  function reset() {
    Object.assign(filters, { keyword: '', point_type: '', direction: '' })
    startDate.value = ''
    endDate.value = ''
    search()
  }
  function changePage(value: number) {
    page.value = value
    void load()
  }
  function changeSize(value: number) {
    pageSize.value = Math.min(value, 100)
    page.value = 1
    void load()
  }
  watch(fixedUser, () => reset(), { immediate: true })
  onBeforeUnmount(() => {
    requestVersion++
  })

  const $ = ui.bindings({
    search,
    t,
    key,
    filters,
    pointTypes,
    directions,
    startDate,
    endDate,
    loading,
    reset,
    userLabel,
    router,
    route,
    fixedUser,
    error,
    columns,
    items,
    formatDateTime,
    signed,
    points,
    reason,
    total,
    page,
    pageSize,
    changePage,
    changeSize,
  })
  return () => (
    <AppLayout {...ui.props({ 'data-s-b2a465cc6': '' })}>
      {
        <TablePageLayout
          {...ui.props({
            'data-s-b2a465cc6': '',
            slots: {
              filters: () => (
                <>
                  {
                    <form
                      {...ui.dom({
                        'data-s-b2a465cc6': '',
                        className: 'point-changes__filters toolbar-surface',
                        onSubmit: ui.event(['prevent'], $.search),
                      })}
                    >
                      {
                        <label data-s-b2a465cc6="">
                          {
                            <span data-s-b2a465cc6="" className="input-label">
                              {ui.text($.t(`${$.key}.keyword`))}
                            </span>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-b2a465cc6': '',
                                  className: 'input',
                                  type: 'search',
                                  placeholder: $.t(`${$.key}.keyword`),
                                },
                                ui.control(
                                  'input',
                                  'search',
                                  $.filters.keyword,
                                  ($next: any) => {
                                    $.filters.keyword = $next
                                  },
                                  ['trim'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </label>
                      }
                      {
                        <label data-s-b2a465cc6="">
                          {
                            <span data-s-b2a465cc6="" className="input-label">
                              {ui.text($.t('admin.users.balanceType'))}
                            </span>
                          }
                          {
                            <Select
                              {...ui.props({
                                'data-s-b2a465cc6': '',
                                options: $.pointTypes,
                                'aria-label': $.t('admin.users.balanceType'),
                                modelValue: $.filters.point_type,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.point_type = $next
                                },
                              })}
                            />
                          }
                        </label>
                      }
                      {
                        <label data-s-b2a465cc6="">
                          {
                            <span data-s-b2a465cc6="" className="input-label">
                              {ui.text($.t(`${$.key}.direction`))}
                            </span>
                          }
                          {
                            <Select
                              {...ui.props({
                                'data-s-b2a465cc6': '',
                                options: $.directions,
                                'aria-label': $.t(`${$.key}.direction`),
                                modelValue: $.filters.direction,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.direction = $next
                                },
                              })}
                            />
                          }
                        </label>
                      }
                      {
                        <div data-s-b2a465cc6="">
                          {
                            <span data-s-b2a465cc6="" className="input-label">
                              {ui.text($.t(`${$.key}.date`))}
                            </span>
                          }
                          {
                            <DateRangePicker
                              {...ui.props({
                                'data-s-b2a465cc6': '',
                                startDate: $.startDate,
                                onUpdateStartDate: ($next: any) => {
                                  $.startDate = $next
                                },
                                endDate: $.endDate,
                                onUpdateEndDate: ($next: any) => {
                                  $.endDate = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div data-s-b2a465cc6="" className="point-changes__actions">
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-b2a465cc6': '',
                                className: 'btn btn-primary',
                                disabled: $.loading,
                                type: 'submit',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-b2a465cc6': '', name: 'search', size: 'sm' })} />}
                              {ui.text($.t('common.search'))}
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-b2a465cc6': '',
                                variant: 'outline',
                                className: 'btn btn-secondary',
                                type: 'button',
                                disabled: $.loading,
                                onClick: $.reset,
                              })}
                            >
                              {ui.text($.t('common.reset'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </form>
                  }
                  {$.fixedUser ? (
                    <div data-s-b2a465cc6="" className="point-changes__user">
                      {
                        <span data-s-b2a465cc6="">
                          {ui.text($.t(`${$.key}.selectedUser`))}
                          {': '}
                          {ui.text($.userLabel)}
                        </span>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-b2a465cc6': '',
                            variant: 'ghost',
                            size: 'sm',
                            className: 'btn btn-ghost btn-sm',
                            type: 'button',
                            onClick: () => {
                              $.router.replace({
                                path: $.route.path,
                              })
                            },
                          })}
                        >
                          {ui.text($.t(`${$.key}.allUsers`))}
                        </LiquidButton>
                      }
                    </div>
                  ) : null}
                  {$.error ? (
                    <p data-s-b2a465cc6="" className="point-changes__error" role="alert">
                      {ui.text($.error)}
                    </p>
                  ) : null}
                </>
              ),
              table: () => (
                <DataTable
                  {...ui.props({
                    'data-s-b2a465cc6': '',
                    columns: $.columns,
                    data: $.items,
                    loading: $.loading,
                    rowKey: 'id',
                    slots: {
                      'cell-created_at': ({ value }: any) => ui.text($.formatDateTime(value)),
                      'cell-user': ({ row }: any) => (
                        <div data-s-b2a465cc6="" className="point-changes__identity">
                          {<span data-s-b2a465cc6="">{ui.text(row.email)}</span>}
                          {<small data-s-b2a465cc6="">{ui.text(row.username || '-')}</small>}
                        </div>
                      ),
                      'cell-point_type': ({ value }: any) =>
                        ui.text(
                          $.t(value === 'bonus' ? 'admin.users.bonusBalance' : 'admin.users.rechargeBalance'),
                        ),
                      'cell-amount': ({ row }: any) => (
                        <span
                          {...ui.dom({
                            'data-s-b2a465cc6': '',
                            className: [
                              'point-changes__number',
                              {
                                'is-negative': row.amount < 0,
                                'is-positive': row.amount > 0,
                              },
                            ],
                          })}
                        >
                          {ui.text($.signed(row.amount))}
                        </span>
                      ),
                      'cell-balance': ({ row }: any) =>
                        row.balance_before !== null && row.balance_after !== null ? (
                          <span data-s-b2a465cc6="" className="point-changes__number">
                            {ui.text($.points(row.balance_before))}
                            {' → '}
                            {ui.text($.points(row.balance_after))}
                          </span>
                        ) : (
                          <span
                            {...ui.dom({
                              'data-s-b2a465cc6': '',
                              title: $.t(`${$.key}.snapshotUnavailable`),
                            })}
                          >
                            {'-'}
                          </span>
                        ),
                      'cell-reason': ({ row }: any) => (
                        <div data-s-b2a465cc6="" className="point-changes__identity">
                          {<span data-s-b2a465cc6="">{ui.text($.reason(row))}</span>}
                          {row.frozen_amount ? (
                            <small data-s-b2a465cc6="">
                              {ui.text($.t(`${$.key}.frozen`))} {ui.text($.signed(row.frozen_amount))}
                            </small>
                          ) : null}
                        </div>
                      ),
                      'cell-source': ({ row }: any) => (
                        <div data-s-b2a465cc6="" className="point-changes__source">
                          {
                            <span {...ui.dom({ 'data-s-b2a465cc6': '', title: row.source_id })}>
                              {ui.text(row.source_id || '-')}
                            </span>
                          }
                          {<small data-s-b2a465cc6="">{ui.text(row.notes)}</small>}
                        </div>
                      ),
                    },
                  })}
                />
              ),
              pagination: () => (
                <Pagination
                  {...ui.props({
                    'data-s-b2a465cc6': '',
                    total: $.total,
                    page: $.page,
                    pageSize: $.pageSize,
                    pageSizeOptions: [20, 50, 100],
                    onUpdatePage: $.changePage,
                    onUpdatePageSize: $.changeSize,
                  })}
                />
              ),
            },
          })}
        />
      }
    </AppLayout>
  )
})
