import { LiquidButton, LiquidInput } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import type { IntervalFormEntry } from './types'
import type { BillingMode } from '@/api/admin/channels'

import * as ui from '@/ui/view'

export default ui.view('IntervalRow', ['interval', 'mode'], ['onUpdate', 'onRemove'], [], (ctx) => {
  const { t } = useI18n()

  const props = ctx.inputs<{
    interval: IntervalFormEntry
    mode: BillingMode
  }>()

  const emit = ctx.events<{
    update: [interval: IntervalFormEntry]
    remove: []
  }>()

  // 检测所有价格字段是否都为空
  const isEmpty = computed(() => {
    const iv = props.interval
    return (
      (iv.input_price == null || iv.input_price === '') &&
      (iv.output_price == null || iv.output_price === '') &&
      (iv.cache_write_price == null || iv.cache_write_price === '') &&
      (iv.cache_write_1h_price == null || iv.cache_write_1h_price === '') &&
      (iv.cache_write_12h_price == null || iv.cache_write_12h_price === '') &&
      (iv.cache_write_12h_price == null || iv.cache_write_12h_price === '') &&
      (iv.cache_read_price == null || iv.cache_read_price === '') &&
      (iv.per_request_price == null || iv.per_request_price === '')
    )
  })

  function emitField(field: keyof IntervalFormEntry, value: string | number | null) {
    emit('update', { ...props.interval, [field]: value === '' ? null : value })
  }

  function toInt(val: string): number {
    const n = Math.trunc(Number(val))
    return isNaN(n) ? 0 : n
  }

  function toIntOrNull(val: string): number | null {
    if (val === '') return null
    const n = Math.trunc(Number(val))
    return isNaN(n) ? null : n
  }

  const $ = ui.bindings({ isEmpty, t, emitField, toInt, toIntOrNull, emit })
  return () => (
    <div
      {...ui.dom({
        className: [
          'components-admin-channel-interval-row__panel',
          $.isEmpty
            ? 'components-admin-channel-interval-row__panel-5'
            : 'components-admin-channel-interval-row__panel-6',
        ],
      })}
    >
      {ctx.props.mode === 'token' ? (
        <>
          {
            <div className="components-admin-channel-interval-row__panel-2">
              {
                <label className="components-admin-channel-interval-row__label">
                  {ui.text($.t('admin.channels.form.minTokens'))}
                </label>
              }
              {
                <LiquidInput
                  {...ui.dom({
                    value: ctx.props.interval.min_tokens,
                    onInput: ($event: any) => {
                      $.emitField('min_tokens', $.toInt(($event.target as HTMLInputElement).value))
                    },
                    type: 'number',
                    min: '0',
                    className: 'components-admin-channel-interval-row__field input',
                  })}
                />
              }
            </div>
          }
          {
            <div className="components-admin-channel-interval-row__panel-2">
              {
                <label className="components-admin-channel-interval-row__label">
                  {ui.text($.t('admin.channels.form.maxTokens'))}{' '}
                  {
                    <span className="components-admin-channel-interval-row__text">
                      {ui.text($.t('admin.channels.form.inclusive'))}
                    </span>
                  }
                </label>
              }
              {
                <LiquidInput
                  {...ui.dom({
                    value: ctx.props.interval.max_tokens ?? '',
                    onInput: ($event: any) => {
                      $.emitField('max_tokens', $.toIntOrNull(($event.target as HTMLInputElement).value))
                    },
                    type: 'number',
                    min: '0',
                    className: 'components-admin-channel-interval-row__field input',
                    placeholder: '∞',
                  })}
                />
              }
            </div>
          }
          {
            <div className="components-admin-channel-interval-row__panel-3">
              {
                <label className="components-admin-channel-interval-row__label">
                  {ui.text($.t('admin.channels.form.inputPrice'))}{' '}
                  {$.isEmpty ? (
                    <span className="components-admin-channel-interval-row__text-2">{'*'}</span>
                  ) : null}{' '}
                  {<span className="components-admin-channel-interval-row__text">{'$/M'}</span>}
                </label>
              }
              {
                <LiquidInput
                  {...ui.dom({
                    value: ctx.props.interval.input_price,
                    onInput: ($event: any) => {
                      $.emitField('input_price', ($event.target as HTMLInputElement).value)
                    },
                    type: 'number',
                    step: 'any',
                    min: '0',
                    className: 'components-admin-channel-interval-row__field input',
                  })}
                />
              }
            </div>
          }
          {
            <div className="components-admin-channel-interval-row__panel-3">
              {
                <label className="components-admin-channel-interval-row__label">
                  {ui.text($.t('admin.channels.form.outputPrice'))}{' '}
                  {$.isEmpty ? (
                    <span className="components-admin-channel-interval-row__text-2">{'*'}</span>
                  ) : null}{' '}
                  {<span className="components-admin-channel-interval-row__text">{'$/M'}</span>}
                </label>
              }
              {
                <LiquidInput
                  {...ui.dom({
                    value: ctx.props.interval.output_price,
                    onInput: ($event: any) => {
                      $.emitField('output_price', ($event.target as HTMLInputElement).value)
                    },
                    type: 'number',
                    step: 'any',
                    min: '0',
                    className: 'components-admin-channel-interval-row__field input',
                  })}
                />
              }
            </div>
          }
          {
            <div className="components-admin-channel-interval-row__panel-3">
              {
                <label className="components-admin-channel-interval-row__label">
                  {ui.text($.t('admin.channels.form.cacheWrite5mPriceShort'))}{' '}
                  {<span className="components-admin-channel-interval-row__text">{'$/M'}</span>}
                </label>
              }
              {
                <LiquidInput
                  {...ui.dom({
                    value: ctx.props.interval.cache_write_price,
                    onInput: ($event: any) => {
                      $.emitField('cache_write_price', ($event.target as HTMLInputElement).value)
                    },
                    type: 'number',
                    step: 'any',
                    min: '0',
                    className: 'components-admin-channel-interval-row__field input',
                  })}
                />
              }
            </div>
          }
          {
            <div className="components-admin-channel-interval-row__panel-3">
              {
                <label className="components-admin-channel-interval-row__label">
                  {ui.text($.t('admin.channels.form.cacheWrite1hPriceShort'))}{' '}
                  {<span className="components-admin-channel-interval-row__text">{'$/M'}</span>}
                </label>
              }
              {
                <LiquidInput
                  {...ui.dom({
                    value: ctx.props.interval.cache_write_1h_price,
                    onInput: ($event: any) => {
                      $.emitField('cache_write_1h_price', ($event.target as HTMLInputElement).value)
                    },
                    type: 'number',
                    step: 'any',
                    min: '0',
                    className: 'components-admin-channel-interval-row__field input',
                  })}
                />
              }
            </div>
          }
          {
            <div className="components-admin-channel-interval-row__panel-3">
              {
                <label className="components-admin-channel-interval-row__label">
                  {ui.text($.t('admin.channels.form.cacheWrite12hPriceShort'))}{' '}
                  {<span className="components-admin-channel-interval-row__text">{'$/M'}</span>}
                </label>
              }
              {
                <LiquidInput
                  {...ui.dom({
                    value: ctx.props.interval.cache_write_12h_price,
                    onInput: ($event: any) => {
                      $.emitField('cache_write_12h_price', ($event.target as HTMLInputElement).value)
                    },
                    type: 'number',
                    step: 'any',
                    min: '0',
                    className: 'components-admin-channel-interval-row__field input',
                  })}
                />
              }
            </div>
          }
          {
            <div className="components-admin-channel-interval-row__panel-3">
              {
                <label className="components-admin-channel-interval-row__label">
                  {ui.text($.t('admin.channels.form.cacheReadPriceShort'))}{' '}
                  {<span className="components-admin-channel-interval-row__text">{'$/M'}</span>}
                </label>
              }
              {
                <LiquidInput
                  {...ui.dom({
                    value: ctx.props.interval.cache_read_price,
                    onInput: ($event: any) => {
                      $.emitField('cache_read_price', ($event.target as HTMLInputElement).value)
                    },
                    type: 'number',
                    step: 'any',
                    min: '0',
                    className: 'components-admin-channel-interval-row__field input',
                  })}
                />
              }
            </div>
          }
        </>
      ) : (
        <>
          {
            <div className="components-admin-channel-interval-row__panel-4">
              {
                <label className="components-admin-channel-interval-row__label">
                  {ui.text(
                    ctx.props.mode === 'image'
                      ? $.t('admin.channels.form.resolution')
                      : $.t('admin.channels.form.tierLabel'),
                  )}
                </label>
              }
              {
                <LiquidInput
                  {...ui.dom({
                    value: ctx.props.interval.tier_label,
                    onInput: ($event: any) => {
                      $.emitField('tier_label', ($event.target as HTMLInputElement).value)
                    },
                    type: 'text',
                    className: 'components-admin-channel-interval-row__field input',
                    placeholder: ctx.props.mode === 'image' ? '1K / 2K / 4K' : '',
                  })}
                />
              }
            </div>
          }
          {
            <div className="components-admin-channel-interval-row__panel-2">
              {
                <label className="components-admin-channel-interval-row__label">
                  {ui.text($.t('admin.channels.form.minTokens'))}
                </label>
              }
              {
                <LiquidInput
                  {...ui.dom({
                    value: ctx.props.interval.min_tokens,
                    onInput: ($event: any) => {
                      $.emitField('min_tokens', $.toInt(($event.target as HTMLInputElement).value))
                    },
                    type: 'number',
                    min: '0',
                    className: 'components-admin-channel-interval-row__field input',
                  })}
                />
              }
            </div>
          }
          {
            <div className="components-admin-channel-interval-row__panel-2">
              {
                <label className="components-admin-channel-interval-row__label">
                  {ui.text($.t('admin.channels.form.maxTokens'))}{' '}
                  {
                    <span className="components-admin-channel-interval-row__text">
                      {ui.text($.t('admin.channels.form.inclusive'))}
                    </span>
                  }
                </label>
              }
              {
                <LiquidInput
                  {...ui.dom({
                    value: ctx.props.interval.max_tokens ?? '',
                    onInput: ($event: any) => {
                      $.emitField('max_tokens', $.toIntOrNull(($event.target as HTMLInputElement).value))
                    },
                    type: 'number',
                    min: '0',
                    className: 'components-admin-channel-interval-row__field input',
                    placeholder: '∞',
                  })}
                />
              }
            </div>
          }
          {
            <div className="components-admin-channel-interval-row__panel-3">
              {
                <label className="components-admin-channel-interval-row__label">
                  {ui.text($.t('admin.channels.form.perRequestPrice'))}{' '}
                  {$.isEmpty ? (
                    <span className="components-admin-channel-interval-row__text-2">{'*'}</span>
                  ) : null}{' '}
                  {<span className="components-admin-channel-interval-row__text">{'$'}</span>}
                </label>
              }
              {
                <LiquidInput
                  {...ui.dom({
                    value: ctx.props.interval.per_request_price,
                    onInput: ($event: any) => {
                      $.emitField('per_request_price', ($event.target as HTMLInputElement).value)
                    },
                    type: 'number',
                    step: 'any',
                    min: '0',
                    className: 'components-admin-channel-interval-row__field input',
                  })}
                />
              }
            </div>
          }
        </>
      )}
      {
        <LiquidButton
          {...ui.props({
            variant: 'ghost',
            type: 'button',
            onClick: () => {
              $.emit('remove')
            },
            className: 'components-admin-channel-interval-row__action',
          })}
        >
          {<Icon {...ui.props({ name: 'x', size: 'sm' })} />}
        </LiquidButton>
      }
    </div>
  )
})
