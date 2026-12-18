import { LiquidButton } from '@/components/liquid'
import { ref, computed, onMounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminPaymentAPI } from '@/api/admin/payment'
import { extractI18nErrorMessage } from '@/utils/apiError'
import adminAPI from '@/api/admin'
import type { SubscriptionPlan } from '@/types/payment'
import type { AdminGroup } from '@/types'
import type { Column } from '@/components/common/types'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import DataTable from '@/components/common/DataTable'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Icon from '@/components/icons/Icon'
import GroupBadge from '@/components/common/GroupBadge'
import PlanEditDialog from './PlanEditDialog'
import { formatPoints } from '@/utils/format'
import { platformTextClass } from '@/utils/platformColors'

import * as ui from '@/ui/view'

export default ui.view('AdminPaymentPlansView', [], [], [], (_ctx) => {
  const { t, locale } = useI18n()
  const localeCode = computed(() => String(locale?.value || ''))
  const appStore = useAppStore()

  // ==================== Groups ====================

  const groups = ref<AdminGroup[]>([])

  async function loadGroups() {
    try {
      groups.value = await adminAPI.groups.getAll()
    } catch {
      /* ignore */
    }
  }

  function getGroup(id: string): AdminGroup | undefined {
    return groups.value.find((g) => g.id === id)
  }

  function isGroupMissing(id: string): boolean {
    return Boolean(id) && !groups.value.find((g) => g.id === id)
  }

  function getPlanNameClass(groupId: string): string {
    const group = getGroup(groupId)
    return group ? platformTextClass(group.platform) : 'views-admin-orders-admin-payment-plans-view__state'
  }

  // ==================== Plans ====================

  const plansLoading = ref(true)
  const plans = ref<SubscriptionPlan[]>([])
  const showPlanDialog = ref(false)
  const showDeletePlanDialog = ref(false)
  const editingPlan = ref<SubscriptionPlan | null>(null)
  const deletingPlanId = ref<string | null>(null)

  const planColumns = computed((): Column[] => [
    { key: 'id', label: 'ID' },
    { key: 'name', label: t('payment.admin.planName') },
    { key: 'group_id', label: t('payment.admin.group') },
    { key: 'price', label: t('payment.admin.price') },
    { key: 'validity_days', label: t('payment.admin.validity') },
    { key: 'stock_available', label: t('payment.admin.stockQuantity') },
    { key: 'for_sale', label: t('payment.admin.forSale') },
    { key: 'sort_order', label: t('payment.admin.sortOrder') },
    { key: 'actions', label: t('common.actions') },
  ])

  async function loadPlans() {
    plansLoading.value = true
    try {
      const res = await adminPaymentAPI.getPlans()
      // Backend returns features as newline-separated string; parse to array
      plans.value = (res.data || []).map(
        (p: Omit<SubscriptionPlan, 'features'> & { features: string | string[] }) => ({
          ...p,
          features:
            typeof p.features === 'string'
              ? p.features
                  .split('\n')
                  .map((f: string) => f.trim())
                  .filter(Boolean)
              : p.features || [],
        }),
      )
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    } finally {
      plansLoading.value = false
    }
  }

  function openPlanEdit(plan: SubscriptionPlan | null) {
    editingPlan.value = plan
    showPlanDialog.value = true
  }

  /** Quick toggle for_sale from the list */
  async function toggleForSale(plan: SubscriptionPlan) {
    try {
      await adminPaymentAPI.updatePlan(plan.id, { for_sale: !plan.for_sale })
      plan.for_sale = !plan.for_sale
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    }
  }

  function confirmDeletePlan(plan: SubscriptionPlan) {
    deletingPlanId.value = plan.id
    showDeletePlanDialog.value = true
  }
  async function handleDeletePlan() {
    if (!deletingPlanId.value) return
    try {
      await adminPaymentAPI.deletePlan(deletingPlanId.value)
      appStore.showSuccess(t('common.deleted'))
      showDeletePlanDialog.value = false
      loadPlans()
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    }
  }

  // ==================== Lifecycle ====================

  onMounted(() => {
    loadGroups()
    loadPlans()
  })

  const $ = ui.bindings({
    loadPlans,
    plansLoading,
    t,
    openPlanEdit,
    planColumns,
    plans,
    getPlanNameClass,
    isGroupMissing,
    getGroup,
    formatPoints,
    localeCode,
    toggleForSale,
    confirmDeletePlan,
    showPlanDialog,
    editingPlan,
    groups,
    showDeletePlanDialog,
    handleDeletePlan,
  })
  return () => (
    <AppLayout
      {...ui.props({
        slots: {
          'header-actions': () => (
            <>
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    onClick: $.loadPlans,
                    disabled: $.plansLoading,
                    className: 'btn btn-secondary',
                    title: $.t('common.refresh'),
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        name: 'refresh',
                        size: 'md',
                        className: $.plansLoading ? 'views-admin-orders-admin-payment-plans-view__icon' : '',
                      })}
                    />
                  }
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    onClick: () => {
                      $.openPlanEdit(null)
                    },
                    className: 'btn btn-primary',
                  })}
                >
                  {ui.text($.t('payment.admin.createPlan'))}
                </LiquidButton>
              }
            </>
          ),
        },
      })}
    >
      {
        <TablePageLayout
          {...ui.props({
            slots: {
              table: () => (
                <DataTable
                  {...ui.props({
                    columns: $.planColumns,
                    data: $.plans,
                    loading: $.plansLoading,
                    slots: {
                      'cell-name': ({ value, row }: any) => (
                        <span
                          {...ui.dom({
                            className: [
                              'views-admin-orders-admin-payment-plans-view__text',
                              $.getPlanNameClass(row.group_id),
                            ],
                          })}
                        >
                          {ui.text(value)}
                        </span>
                      ),
                      'cell-group_id': ({ value }: any) =>
                        $.isGroupMissing(value) ? (
                          <span className="views-admin-orders-admin-payment-plans-view__text-2">
                            {
                              <span className="views-admin-orders-admin-payment-plans-view__text-3">
                                {'#'}
                                {ui.text(value)}
                              </span>
                            }
                            {
                              <span className="views-admin-orders-admin-payment-plans-view__text-4 badge badge-danger">
                                {ui.text($.t('payment.admin.groupMissing'))}
                              </span>
                            }
                          </span>
                        ) : $.getGroup(value) ? (
                          <GroupBadge
                            {...ui.props({
                              name: $.getGroup(value)!.name,
                              platform: $.getGroup(value)!.platform,
                              rateMultiplier: $.getGroup(value)!.rate_multiplier,
                            })}
                          />
                        ) : (
                          <span className="views-admin-orders-admin-payment-plans-view__text-5">{'-'}</span>
                        ),
                      'cell-price': ({ value, row }: any) => (
                        <div className="views-admin-orders-admin-payment-plans-view__text-2">
                          {
                            <span className="views-admin-orders-admin-payment-plans-view__text-6">
                              {ui.text($.formatPoints(row.price_points ?? value ?? 0, $.localeCode))}
                            </span>
                          }
                          {(row.original_price_points ?? row.original_price ?? 0) > 0 ? (
                            <span className="views-admin-orders-admin-payment-plans-view__text-8">
                              {ui.text(
                                $.formatPoints(
                                  row.original_price_points ?? row.original_price ?? 0,
                                  $.localeCode,
                                ),
                              )}
                            </span>
                          ) : null}
                        </div>
                      ),
                      'cell-validity_days': ({ value, row }: any) => (
                        <span className="views-admin-orders-admin-payment-plans-view__text-2">
                          {ui.text(value)} {ui.text($.t('payment.admin.' + (row.validity_unit || 'days')))}
                        </span>
                      ),
                      'cell-stock_available': ({ row }: any) =>
                        !row.stock_enabled ? (
                          <span className="views-admin-orders-admin-payment-plans-view__text-5">
                            {ui.text($.t('payment.admin.unlimitedStock'))}
                          </span>
                        ) : (
                          <span className="views-admin-orders-admin-payment-plans-view__text-2">
                            {ui.text(
                              $.t('payment.admin.stockSummary', {
                                available: row.stock_available ?? 0,
                                frozen: row.stock_frozen ?? 0,
                                total: row.stock_quantity ?? 0,
                              }),
                            )}
                          </span>
                        ),
                      'cell-for_sale': ({ value, row }: any) => (
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            className: [
                              'views-admin-orders-admin-payment-plans-view__action-3',
                              value
                                ? 'views-admin-orders-admin-payment-plans-view__action-4'
                                : 'views-admin-orders-admin-payment-plans-view__action-5',
                            ],
                            onClick: () => {
                              $.toggleForSale(row)
                            },
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                className: [
                                  'views-admin-orders-admin-payment-plans-view__text-10',
                                  value
                                    ? 'toggle-thumb--on'
                                    : 'views-admin-orders-admin-payment-plans-view__text-11',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      ),
                      'cell-actions': ({ row }: any) => (
                        <div className="views-admin-orders-admin-payment-plans-view__panel-3">
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                onClick: () => {
                                  $.openPlanEdit(row)
                                },
                                className: 'views-admin-orders-admin-payment-plans-view__action',
                              })}
                            >
                              {<Icon {...ui.props({ name: 'edit', size: 'sm' })} />}
                              {
                                <span className="views-admin-orders-admin-payment-plans-view__text-9">
                                  {ui.text($.t('common.edit'))}
                                </span>
                              }
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                onClick: () => {
                                  $.confirmDeletePlan(row)
                                },
                                className: 'views-admin-orders-admin-payment-plans-view__action-2',
                              })}
                            >
                              {<Icon {...ui.props({ name: 'trash', size: 'sm' })} />}
                              {
                                <span className="views-admin-orders-admin-payment-plans-view__text-9">
                                  {ui.text($.t('common.delete'))}
                                </span>
                              }
                            </LiquidButton>
                          }
                        </div>
                      ),
                    },
                  })}
                />
              ),
            },
          })}
        />
      }
      {
        <PlanEditDialog
          {...ui.props({
            show: $.showPlanDialog,
            plan: $.editingPlan,
            groups: $.groups,
            onClose: () => {
              $.showPlanDialog = false
            },
            onSaved: $.loadPlans,
          })}
        />
      }
      {
        <ConfirmDialog
          {...ui.props({
            show: $.showDeletePlanDialog,
            title: $.t('payment.admin.deletePlan'),
            message: $.t('payment.admin.deletePlanConfirm'),
            confirmText: $.t('common.delete'),
            danger: true,
            onConfirm: $.handleDeletePlan,
            onCancel: () => {
              $.showDeletePlanDialog = false
            },
          })}
        />
      }
    </AppLayout>
  )
})
