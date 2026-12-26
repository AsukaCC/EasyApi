import { LiquidButton } from '@/components/liquid'
import { ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { SortableList } from '@/ui/browser'
import LoadingState from '@/components/common/LoadingState'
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
      <section className="min-w-0 rounded-xl border border-border bg-card">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border px-4 py-3">
          <h2 className="text-base font-semibold">{$.t('admin.settings.payment.providerManagement')}</h2>
          <div className="ms-auto flex flex-wrap items-center justify-end gap-2">
            <LiquidButton variant="outline" size="icon-sm" type="button" disabled={props.loading}
              aria-label={$.t('common.refresh')} title={$.t('common.refresh')} onClick={() => $.emit('refresh')}>
              <Icon name="refresh" size="sm" className={props.loading ? 'animate-spin' : ''} />
            </LiquidButton>
            <LiquidButton variant={props.canCreate ? 'default' : 'outline'} size="sm" type="button"
              onClick={() => $.emit('create')} disabled={!props.canCreate}>
              {$.t('admin.settings.payment.createProvider')}
            </LiquidButton>
          </div>
        </div>
        <div className="p-3 sm:p-4">
          {props.providers.length ? (
            <SortableList
              {...ui.props({
                animation: 200,
                handle: '.drag-handle',
                className: 'space-y-3',
                onEnd: $.onDragEnd,
                modelValue: $.localProviders,
                onUpdateModelValue: (next: ProviderInstance[]) => {
                  $.localProviders = next
                },
              })}
            >
              {ui.list($.localProviders, (p) => (
                <div key={p.id} className="flex min-w-0 items-center gap-2">
                  <div className="drag-handle shrink-0 cursor-grab touch-none text-muted-foreground" aria-hidden="true">
                    <svg className="size-4" viewBox="0 0 20 20" fill="currentColor">
                      <path d="M7 2a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM13 2a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM7 8a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM13 8a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM7 14a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM13 14a2 2 0 1 0 0 4 2 2 0 0 0 0-4z" />
                    </svg>
                  </div>
                  <div className="min-w-0 flex-1">
                    <ProviderCard {...ui.props({
                      provider: p,
                      enabled: $.isEnabled(p.provider_key),
                      availableTypes: $.getTypes(p.provider_key),
                      onToggleField: (field: 'enabled' | 'refund_enabled' | 'allow_user_refund') => $.emit('toggleField', p, field),
                      onToggleType: (type: string) => $.emit('toggleType', p, type),
                      onEdit: () => $.emit('edit', p),
                      onDelete: () => $.emit('delete', p),
                    })} />
                  </div>
                </div>
              ))}
            </SortableList>
          ) : props.loading ? (
            <LoadingState variant="section" />
          ) : (
            <p className="py-4 text-center text-sm text-muted-foreground">
              {$.t(props.canCreate ? 'admin.settings.payment.noProviders' : 'admin.settings.payment.enableTypesFirst')}
            </p>
          )}
        </div>
      </section>
    )
  },
)
