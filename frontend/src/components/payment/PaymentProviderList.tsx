import { LiquidButton } from '@/components/liquid'
import { ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { SortableList } from '@/ui/browser'
import Icon from '@/components/icons/Icon'
import ProviderCard from './ProviderCard'
import type { ProviderInstance } from '@/types/payment'
import type { TypeOption } from './providerConfig'
import { getAvailableTypes } from './providerConfig'

import * as ui from '@/ui/view'

export default ui.view(
  'PaymentProviderList',
  ['providers', 'loading', 'canCreate', 'enabledPaymentTypes', 'allPaymentTypes', 'redirectLabel'],
  ['onRefresh', 'onCreate', 'onEdit', 'onDelete', 'onToggleField', 'onToggleType', 'onReorder'],
  ['loading', 'canCreate'],
  (ctx) => {
    const props = ctx.inputs<{
      providers: ProviderInstance[]
      loading: boolean
      canCreate: boolean
      enabledPaymentTypes: string[]
      allPaymentTypes: TypeOption[]
      redirectLabel: string
    }>()

    const emit = ctx.events<{
      refresh: []
      create: []
      edit: [provider: ProviderInstance]
      delete: [provider: ProviderInstance]
      toggleField: [provider: ProviderInstance, field: 'enabled' | 'refund_enabled' | 'allow_user_refund']
      toggleType: [provider: ProviderInstance, type: string]
      reorder: [providers: { id: string; sort_order: number }[]]
    }>()

    const { t } = useI18n()

    const localProviders = ref<ProviderInstance[]>([])

    watch(
      () => props.providers,
      (val) => {
        localProviders.value = [...val]
      },
      { immediate: true },
    )

    function onDragEnd() {
      const updates = localProviders.value.map((p, idx) => ({
        id: p.id,
        sort_order: idx,
      }))
      emit('reorder', updates)
    }

    function isEnabled(providerKey: string): boolean {
      return props.enabledPaymentTypes.includes(providerKey)
    }

    function getTypes(providerKey: string): TypeOption[] {
      return getAvailableTypes(providerKey, props.allPaymentTypes, props.redirectLabel).map((opt) =>
        opt.label === opt.value ? { ...opt, label: t(`payment.methods.${opt.value}`, opt.value) } : opt,
      )
    }

    const $ = ui.bindings({ t, emit, onDragEnd, localProviders, isEnabled, getTypes })
    return () => (
      <div className="card">
        {
          <div className="components-payment-payment-provider-list__panel">
            {
              <div className="components-payment-payment-provider-list__panel-2">
                {
                  <div>
                    {
                      <h2 className="components-payment-payment-provider-list__heading">
                        {ui.text($.t('admin.settings.payment.providerManagement'))}
                      </h2>
                    }
                    {
                      <p className="components-payment-payment-provider-list__description">
                        {ui.text($.t('admin.settings.payment.providerManagementDesc'))}
                      </p>
                    }
                  </div>
                }
                {
                  <div className="components-payment-payment-provider-list__panel-3">
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'outline',
                          size: 'sm',
                          type: 'button',
                          onClick: () => {
                            $.emit('refresh')
                          },
                          disabled: ctx.props.loading,
                          className: 'btn btn-secondary btn-sm',
                          title: $.t('common.refresh'),
                        })}
                      >
                        {
                          <Icon
                            {...ui.props({
                              name: 'refresh',
                              size: 'sm',
                              className: ctx.props.loading
                                ? 'components-payment-payment-provider-list__icon-2'
                                : '',
                            })}
                          />
                        }
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          onClick: () => {
                            $.emit('create')
                          },
                          disabled: !ctx.props.canCreate,
                          className: ctx.props.canCreate
                            ? 'btn btn-primary btn-sm'
                            : 'components-payment-payment-provider-list__action-2 btn btn-secondary btn-sm',
                        })}
                      >
                        {ui.text($.t('admin.settings.payment.createProvider'))}
                      </LiquidButton>
                    }
                  </div>
                }
              </div>
            }
          </div>
        }
        {
          <div className="components-payment-payment-provider-list__panel-4">
            {ctx.props.loading && !ctx.props.providers.length ? (
              <div className="components-payment-payment-provider-list__panel-5">
                {<div className="components-payment-payment-provider-list__panel-6" />}
              </div>
            ) : null}
            {ctx.props.providers.length ? (
              <SortableList
                {...ui.props({
                  animation: 200,
                  handle: '.drag-handle',
                  className: 'components-payment-payment-provider-list__sortable',
                  onEnd: $.onDragEnd,
                  modelValue: $.localProviders,
                  onUpdateModelValue: ($next: any) => {
                    $.localProviders = $next
                  },
                })}
              >
                {ui.list($.localProviders, (p) => (
                  <div key={p.id} className="components-payment-payment-provider-list__panel-7">
                    {
                      <div className="components-payment-payment-provider-list__panel-8 drag-handle">
                        {
                          <svg
                            className="components-payment-payment-provider-list__icon"
                            viewBox="0 0 20 20"
                            fill="currentColor"
                          >
                            {
                              <path d="M7 2a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM13 2a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM7 8a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM13 8a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM7 14a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM13 14a2 2 0 1 0 0 4 2 2 0 0 0 0-4z" />
                            }
                          </svg>
                        }
                      </div>
                    }
                    {
                      <div className="components-payment-payment-provider-list__panel-9">
                        {
                          <ProviderCard
                            {...ui.props({
                              provider: p,
                              enabled: $.isEnabled(p.provider_key),
                              availableTypes: $.getTypes(p.provider_key),
                              onToggleField: (field: any) => $.emit('toggleField', p, field),
                              onToggleType: (type: any) => $.emit('toggleType', p, type),
                              onEdit: () => {
                                $.emit('edit', p)
                              },
                              onDelete: () => {
                                $.emit('delete', p)
                              },
                            })}
                          />
                        }
                      </div>
                    }
                  </div>
                ))}
              </SortableList>
            ) : !ctx.props.loading ? (
              <div className="components-payment-payment-provider-list__panel-10">
                {
                  <p className="components-payment-payment-provider-list__description-2">
                    {ui.text(
                      ctx.props.canCreate
                        ? $.t('admin.settings.payment.noProviders')
                        : $.t('admin.settings.payment.enableTypesFirst'),
                    )}
                  </p>
                }
                {ctx.props.canCreate ? (
                  <LiquidButton
                    {...ui.props({
                      size: 'sm',
                      type: 'button',
                      onClick: () => {
                        $.emit('create')
                      },
                      className: 'components-payment-payment-provider-list__action btn btn-primary btn-sm',
                    })}
                  >
                    {ui.text($.t('admin.settings.payment.createProvider'))}
                  </LiquidButton>
                ) : null}
              </div>
            ) : null}
          </div>
        }
      </div>
    )
  },
)
