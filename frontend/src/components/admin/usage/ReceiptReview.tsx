import LoadingState from '@/components/common/LoadingState'
import { Fragment } from 'react'
import { LiquidButton } from '@/components/liquid'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import Select from '@/components/common/Select'
import { onUnmounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
import { formatDateTime } from '@/utils/format'
import { reviewReceipts, type Receipt, type ReceiptFilter } from '@/api/admin/receiptReview'

import * as ui from '@/ui/view'

export default ui.view('ReceiptReview', ['requestId'], [], [], (ctx) => {
  const props = ctx.inputs<{ requestId?: string }>()
  const { t } = useI18n()
  const states: ReceiptFilter[] = ['pending', 'sending', 'metered', 'settled']
  const fields = [
    'state',
    'requested_model',
    'estimate',
    'actual_cost',
    'event_cost',
    'wallet_debit',
    'input_tokens',
    'output_tokens',
    'measured_at',
    'user_id',
    'key_id',
    'account_id',
  ] as const
  const shown = ref(false),
    loading = ref(false),
    error = ref(''),
    state = ref<ReceiptFilter>('pending'),
    search = ref('')
  const rows = ref<Receipt[]>([]),
    next = ref<string | null>(null)
  let active: AbortController | undefined
  let applied: { state?: ReceiptFilter; request_id?: string } = {}
  async function load(before?: string) {
    active?.abort()
    const controller = new AbortController()
    active = controller
    if (!before) {
      rows.value = []
      next.value = null
      const requestId = search.value.trim().replace(/^client:/, '')
      applied = requestId ? { request_id: requestId } : { state: state.value }
    }
    loading.value = true
    error.value = ''
    try {
      const data = await reviewReceipts({ ...applied, before }, controller.signal)
      if (!controller.signal.aborted) {
        rows.value = before ? [...rows.value, ...data.items] : data.items
        next.value = data.next_cursor
      }
    } catch (e) {
      if (!controller.signal.aborted) {
        const problem = e as { status?: number; reason?: string }
        error.value =
          problem.reason === 'NATIVE_RECEIPTS_UNAVAILABLE'
            ? 'legacy'
            : problem.status === 400
              ? 'badFilter'
              : 'failed'
      }
    } finally {
      if (!controller.signal.aborted) loading.value = false
    }
  }
  function open() {
    shown.value = true
    search.value = props.requestId || ''
    state.value = 'pending'
    void load()
  }
  function close() {
    active?.abort()
    shown.value = false
    rows.value = []
    next.value = null
  }
  onUnmounted(() => active?.abort())


  return () => (
    <>
      <LiquidButton variant="outline" type="button" onClick={open}>
        <Icon name="clipboard" size="sm" />
        {t('admin.receipts.title')}
      </LiquidButton>
      <BaseDialog show={shown.value} title={t('admin.receipts.title')} width="wide" onClose={close}>
        {!props.requestId && (
          <form className="mb-4 flex flex-wrap items-end gap-2" onSubmit={event => {
            event.preventDefault()
            void load()
          }}>
            <div className="grid min-w-0 grow gap-1">
              <span className="text-sm text-muted-foreground">{t('admin.receipts.request')}</span>
              <InputGroup>
                <InputGroupAddon align="inline-start"><Icon name="search" size="sm" /></InputGroupAddon>
                <InputGroupInput value={search.value} autoComplete="off" aria-label={t('admin.receipts.request')}
                  onChange={event => { search.value = event.currentTarget.value }} />
              </InputGroup>
            </div>
            <Select modelValue={state.value} ariaLabel={t('admin.receipts.state')}
              options={states.map(value => ({ value, label: t('admin.receipts.' + value) }))}
              onUpdateModelValue={(value: ReceiptFilter) => {
                state.value = value
                search.value = ''
                void load()
              }} />
            <LiquidButton type="submit" disabled={loading.value}>{t('admin.receipts.query')}</LiquidButton>
          </form>
        )}
        {loading.value ? <LoadingState variant="section" />
          : error.value ? <p role="alert" className="text-sm text-destructive">{t('admin.receipts.' + error.value)}</p>
            : !rows.value.length ? <p role="status">{t('admin.receipts.empty')}</p> : (
              <ul className="divide-y divide-border">
                {rows.value.map(row => (
                  <li key={row.request_id} className="py-3">
                    <details open={!!props.requestId || !!applied.request_id}>
                      <summary className="cursor-pointer text-sm font-medium">
                        {t('admin.receipts.' + row.assessment)}
                        <time className="ml-2 text-xs tabular-nums text-muted-foreground">{formatDateTime(row.created_at)}</time>
                        <code className="ml-4 mt-1 block break-all text-xs font-normal">{row.request_id}</code>
                      </summary>
                      <dl className="mt-3 grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-2 text-sm tabular-nums">
                        {fields.map(field => <Fragment key={field}>
                          <dt className="text-muted-foreground">{t('admin.receipts.' + field)}</dt>
                          <dd className="[overflow-wrap:anywhere]">
                            {field === 'state' ? t('admin.receipts.' + row.state)
                              : field === 'measured_at' && row.measured_at ? formatDateTime(row.measured_at)
                                : row[field] ?? t('admin.receipts.absent')}
                          </dd>
                        </Fragment>)}
                      </dl>
                    </details>
                  </li>
                ))}
              </ul>
            )}
        {!!next.value && !loading.value && !error.value && (
          <LiquidButton type="button" variant="outline" onClick={() => void load(next.value!)}>
            {t('admin.receipts.more')}
          </LiquidButton>
        )}
      </BaseDialog>
    </>
  )
})
