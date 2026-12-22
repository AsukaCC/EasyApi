import { LiquidButton, LiquidNativeSelect, LiquidNativeSelectOption, LiquidInput } from '@/components/liquid'
import { onUnmounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
import { formatDateTime } from '@/utils/format'
import { reviewReceipts, type Receipt, type ReceiptFilter } from '@/api/admin/receiptReview'
import './ReceiptReview.css'

import * as ui from '@/ui/view'

export default ui.view('ReceiptReview', [], [], [], (_ctx) => {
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
      applied = search.value.trim() ? { request_id: search.value.trim() } : { state: state.value }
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
    search.value = ''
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

  const $ = ui.bindings({
    open,
    t,
    shown,
    close,
    load,
    search,
    state,
    states,
    loading,
    error,
    rows,
    formatDateTime,
    fields,
    next,
  })
  return () => (
    <>
      {
        <LiquidButton
          {...ui.props({
            'data-s-f4ca38487': '',
            variant: 'outline',
            type: 'button',
            className: '',
            onClick: $.open,
          })}
        >
          {<Icon {...ui.props({ 'data-s-f4ca38487': '', name: 'clipboard', size: 'sm' })} />}
          {ui.text($.t('admin.receipts.title'))}
        </LiquidButton>
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-f4ca38487': '',
            show: $.shown,
            title: $.t('admin.receipts.title'),
            width: 'wide',
            onClose: $.close,
          })}
        >
          {
            <form
              {...ui.dom({
                'data-s-f4ca38487': '',
                className: 'receipt-filters',
                onSubmit: ui.event(['prevent'], () => {
                  $.load()
                }),
              })}
            >
              {
                <label data-s-f4ca38487="">
                  {ui.text($.t('admin.receipts.state'))}{' '}
                  {
                    <LiquidNativeSelect
                      {...ui.dom(
                        {
                          'data-s-f4ca38487': '',
                          className: 'input',
                          disabled: !!$.search.trim(),
                          onChange: () => {
                            $.load()
                          },
                        },
                        ui.control(
                          'select',
                          '',
                          $.state,
                          ($next: any) => {
                            $.state = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    >
                      {ui.list($.states, (s) => (
                        <LiquidNativeSelectOption key={s} {...ui.dom({ 'data-s-f4ca38487': '', value: s })}>
                          {ui.text($.t(`admin.receipts.${s}`))}
                        </LiquidNativeSelectOption>
                      ))}
                    </LiquidNativeSelect>
                  }
                </label>
              }
              {
                <label data-s-f4ca38487="">
                  {ui.text($.t('admin.receipts.request'))}
                  {
                    <LiquidInput
                      {...ui.dom(
                        { 'data-s-f4ca38487': '', className: 'input', maxLength: '36', placeholder: 'UUID' },
                        ui.control(
                          'input',
                          '',
                          $.search,
                          ($next: any) => {
                            $.search = $next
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
                <LiquidButton
                  {...ui.props({
                    'data-s-f4ca38487': '',
                    variant: 'outline',
                    type: 'submit',
                    className: '',
                  })}
                >
                  {<Icon {...ui.props({ 'data-s-f4ca38487': '', name: 'search', size: 'sm' })} />}
                  {ui.text($.t('admin.receipts.query'))}
                </LiquidButton>
              }
            </form>
          }
          {$.loading ? (
            <p data-s-f4ca38487="" role="status">
              {ui.text($.t('common.loading'))}
            </p>
          ) : $.error ? (
            <p data-s-f4ca38487="" role="alert">
              {ui.text($.t(`admin.receipts.${$.error}`))}
            </p>
          ) : !$.rows.length ? (
            <p data-s-f4ca38487="" role="status">
              {ui.text($.t('admin.receipts.empty'))}
            </p>
          ) : (
            <ul data-s-f4ca38487="" className="receipts">
              {ui.list($.rows, (row) => (
                <li key={row.request_id} data-s-f4ca38487="">
                  {
                    <details data-s-f4ca38487="">
                      {
                        <summary data-s-f4ca38487="">
                          {
                            <span data-s-f4ca38487="">
                              {ui.text($.t(`admin.receipts.${row.assessment}`))}
                            </span>
                          }{' '}
                          {<time data-s-f4ca38487="">{ui.text($.formatDateTime(row.created_at))}</time>}
                          {<code data-s-f4ca38487="">{ui.text(row.request_id)}</code>}
                        </summary>
                      }
                      {
                        <dl data-s-f4ca38487="">
                          {ui.list($.fields, (field) => (
                            <ui.Fragment key={field}>
                              {
                                <>
                                  {<dt data-s-f4ca38487="">{ui.text($.t(`admin.receipts.${field}`))}</dt>}
                                  {
                                    <dd data-s-f4ca38487="">
                                      {ui.text(
                                        field === 'state'
                                          ? $.t(`admin.receipts.${row.state}`)
                                          : field === 'measured_at' && row.measured_at
                                            ? $.formatDateTime(row.measured_at)
                                            : (row[field] ?? $.t('admin.receipts.absent')),
                                      )}
                                    </dd>
                                  }
                                </>
                              }
                            </ui.Fragment>
                          ))}
                        </dl>
                      }
                    </details>
                  }
                </li>
              ))}
            </ul>
          )}
          {$.next && !$.loading && !$.error ? (
            <LiquidButton
              {...ui.props({
                'data-s-f4ca38487': '',
                variant: 'outline',
                className: '',
                onClick: () => {
                  if ($.next) $.load($.next)
                },
              })}
            >
              {ui.text($.t('admin.receipts.more'))}
              {<Icon {...ui.props({ 'data-s-f4ca38487': '', name: 'chevronRight', size: 'sm' })} />}
            </LiquidButton>
          ) : null}
        </BaseDialog>
      }
    </>
  )
})
