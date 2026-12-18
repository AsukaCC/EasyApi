import { computed, nextTick, onBeforeUnmount, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import PricingRow from './PricingRow'
import { formatScaled } from '@/utils/pricing'
import {
  BILLING_MODE_TOKEN,
  BILLING_MODE_PER_REQUEST,
  BILLING_MODE_IMAGE,
  type BillingMode,
} from '@/constants/channel'
import type { UserPricingInterval, UserSupportedModel } from '@/api/channels'
import PlatformIcon from '@/components/common/PlatformIcon'
import type { GroupPlatform } from '@/types'
import { platformBadgeClass, platformBorderClass, platformBadgeLightClass } from '@/utils/platformColors'

import * as ui from '@/ui/view'

export default ui.view(
  'SupportedModelChip',
  ['model', 'pricingKeyPrefix', 'noPricingLabel', 'showPlatform', 'platformHint'],
  [],
  [],
  (ctx) => {
    // 复用 api/channels.ts 的用户侧最小形态 DTO。
    // admin 侧 ChannelModelPricing 字段更多，但结构上是用户 DTO 的超集，admin 视图传入可直接通过结构化子类型检查。

    const props = ctx.defaults<{
      model: UserSupportedModel
      /** i18n 前缀：管理端传 `admin.availableChannels.pricing`，用户端传 `availableChannels.pricing`。 */
      pricingKeyPrefix?: string
      noPricingLabel?: string
      showPlatform?: boolean
      /**
       * 当 model.platform 缺失（如 admin 聚合场景）时，用父行的平台作为兜底着色。
       * 仅用于视觉，不影响业务逻辑。
       */
      platformHint?: string
    }>({
      pricingKeyPrefix: 'availableChannels.pricing',
      noPricingLabel: '',
      showPlatform: true,
      platformHint: '',
    })

    const effectivePlatform = computed<string>(() => props.model.platform || props.platformHint || '')

    const { t } = useI18n()

    /** 按 token 定价展示时的换算单位：每百万 token。 */
    const perMillionScale = 1_000_000

    // Popover border + header classes echo the platform theme so each card reads
    // at a glance which model family it belongs to.
    const popoverBorderClass = computed(() =>
      effectivePlatform.value
        ? platformBorderClass(effectivePlatform.value)
        : 'components-channels-supported-model-chip__state',
    )
    const popoverHeaderClass = computed(() =>
      effectivePlatform.value
        ? platformBadgeLightClass(effectivePlatform.value)
        : 'components-channels-supported-model-chip__state-2',
    )

    function prefixKey(k: string): string {
      return `${props.pricingKeyPrefix}.${k}`
    }

    const billingModeLabel = computed(() => {
      const mode = props.model.pricing?.billing_mode
      switch (mode) {
        case BILLING_MODE_TOKEN:
          return t(prefixKey('billingModeToken'))
        case BILLING_MODE_PER_REQUEST:
          return t(prefixKey('billingModePerRequest'))
        case BILLING_MODE_IMAGE:
          return t(prefixKey('billingModeImage'))
        default:
          return '-'
      }
    })

    function formatRange(min: number, max: number | null): string {
      const maxLabel = max == null ? '∞' : String(max)
      return `(${min}, ${maxLabel}]`
    }

    function formatInterval(iv: UserPricingInterval, mode: BillingMode): string {
      if (mode === BILLING_MODE_PER_REQUEST || mode === BILLING_MODE_IMAGE) {
        return formatScaled(iv.per_request_price, 1)
      }
      const input = formatScaled(iv.input_price, perMillionScale)
      const output = formatScaled(iv.output_price, perMillionScale)
      return `${input} / ${output}`
    }

    // ── Popover positioning ─────────────────────────────────────────────
    // Teleport-to-body + fixed positioning avoids being clipped by
    // overflow-hidden ancestors (the parent table card). We re-measure on
    // hover enter, scroll, and resize. Pinning to the trigger's top-center
    // with a flip when the viewport edge is near keeps it aligned without a
    // full-blown positioning lib.
    const show = ref(false)
    const triggerEl = ref<HTMLElement | null>(null)
    const popoverEl = ref<HTMLElement | null>(null)
    const popoverStyle = ref<Record<string, string>>({ top: '0px', left: '0px' })

    function updatePosition() {
      const trigger = triggerEl.value
      if (!trigger) return
      const rect = trigger.getBoundingClientRect()
      const margin = 8
      const popover = popoverEl.value
      const popWidth = popover?.offsetWidth ?? 320
      const popHeight = popover?.offsetHeight ?? 240
      const vw = window.innerWidth
      const vh = window.innerHeight

      let top = rect.bottom + margin
      // Flip upward if it would overflow below.
      if (top + popHeight > vh - margin) {
        top = Math.max(margin, rect.top - popHeight - margin)
      }

      let left = rect.left + rect.width / 2 - popWidth / 2
      if (left < margin) left = margin
      if (left + popWidth > vw - margin) left = vw - margin - popWidth

      popoverStyle.value = {
        top: `${Math.round(top)}px`,
        left: `${Math.round(left)}px`,
        zIndex: trigger.closest('.modal-overlay, [role="dialog"]') ? 'var(--z-tooltip)' : 'var(--z-dropdown)',
      }
    }

    function onEnter() {
      show.value = true
      nextTick(() => {
        updatePosition()
        window.addEventListener('scroll', updatePosition, true)
        window.addEventListener('resize', updatePosition)
      })
    }

    function onLeave() {
      show.value = false
      window.removeEventListener('scroll', updatePosition, true)
      window.removeEventListener('resize', updatePosition)
    }

    onBeforeUnmount(() => {
      window.removeEventListener('scroll', updatePosition, true)
      window.removeEventListener('resize', updatePosition)
    })

    const $ = ui.bindings({
      effectivePlatform,
      platformBadgeClass,
      onEnter,
      onLeave,
      show,
      popoverBorderClass,
      popoverStyle,
      popoverHeaderClass,
      t,
      prefixKey,
      billingModeLabel,
      perMillionScale,
      BILLING_MODE_TOKEN,
      BILLING_MODE_PER_REQUEST,
      BILLING_MODE_IMAGE,
      formatRange,
      formatInterval,
    })
    return () => (
      <div className="components-channels-supported-model-chip__panel">
        {
          <span
            {...ui.dom({
              ref: ctx.attach('triggerEl', triggerEl),
              className: [
                'components-channels-supported-model-chip__text-4',
                $.effectivePlatform
                  ? $.platformBadgeClass($.effectivePlatform)
                  : 'components-channels-supported-model-chip__text-5',
              ],
              onMouseEnter: $.onEnter,
              onMouseLeave: $.onLeave,
              onFocus: $.onEnter,
              onBlur: $.onLeave,
              tabIndex: '0',
            })}
          >
            {$.effectivePlatform ? (
              <PlatformIcon {...ui.props({ platform: $.effectivePlatform as GroupPlatform, size: 'xs' })} />
            ) : null}
            {ctx.props.showPlatform && ctx.props.model.platform ? (
              <span className="components-channels-supported-model-chip__text">
                {ui.text(ctx.props.model.platform)}
              </span>
            ) : null}{' '}
            {ui.text(ctx.props.model.name)}
          </span>
        }
        {
          <ui.Portal {...ui.props({ to: 'body' })}>
            {
              <div
                {...ui.dom({
                  hidden: !$.show,
                  ref: ctx.attach('popoverEl', popoverEl),
                  role: 'tooltip',
                  className: [
                    'components-channels-supported-model-chip__panel-2 model-chip-popover',
                    [$.popoverBorderClass],
                  ],
                  style: $.popoverStyle,
                })}
              >
                {
                  <div
                    {...ui.dom({
                      className: [
                        'components-channels-supported-model-chip__panel-3',
                        [$.popoverHeaderClass, $.popoverBorderClass],
                      ],
                    })}
                  >
                    {
                      <span className="components-channels-supported-model-chip__text-2">
                        {ui.text(ctx.props.model.name)}
                      </span>
                    }
                    {ctx.props.model.platform ? (
                      <span className="components-channels-supported-model-chip__text-3">
                        {ui.text(ctx.props.model.platform)}
                      </span>
                    ) : null}
                  </div>
                }
                {
                  <div className="components-channels-supported-model-chip__panel-4">
                    {!ctx.props.model.pricing ? (
                      <div className="components-channels-supported-model-chip__panel-5">
                        {ui.text(ctx.props.noPricingLabel)}
                      </div>
                    ) : (
                      <div className="components-channels-supported-model-chip__panel-6">
                        {
                          <div className="components-channels-supported-model-chip__panel-7">
                            {
                              <span className="components-channels-supported-model-chip__panel-5">
                                {ui.text($.t($.prefixKey('billingMode')))}
                              </span>
                            }
                            {<span>{ui.text($.billingModeLabel)}</span>}
                          </div>
                        }
                        {ctx.props.model.pricing.billing_mode === $.BILLING_MODE_TOKEN ? (
                          <>
                            {
                              <PricingRow
                                {...ui.props({
                                  label: $.t($.prefixKey('inputPrice')),
                                  value: ctx.props.model.pricing.input_price,
                                  unit: $.t($.prefixKey('unitPerMillion')),
                                  scale: $.perMillionScale,
                                })}
                              />
                            }
                            {
                              <PricingRow
                                {...ui.props({
                                  label: $.t($.prefixKey('outputPrice')),
                                  value: ctx.props.model.pricing.output_price,
                                  unit: $.t($.prefixKey('unitPerMillion')),
                                  scale: $.perMillionScale,
                                })}
                              />
                            }
                            {
                              <PricingRow
                                {...ui.props({
                                  label: $.t($.prefixKey('cacheWrite5mPrice')),
                                  value: ctx.props.model.pricing.cache_write_price,
                                  unit: $.t($.prefixKey('unitPerMillion')),
                                  scale: $.perMillionScale,
                                })}
                              />
                            }
                            {ctx.props.model.pricing.cache_write_1h_price != null ? (
                              <PricingRow
                                {...ui.props({
                                  label: $.t($.prefixKey('cacheWrite1hPrice')),
                                  value: ctx.props.model.pricing.cache_write_1h_price,
                                  unit: $.t($.prefixKey('unitPerMillion')),
                                  scale: $.perMillionScale,
                                })}
                              />
                            ) : null}
                            {ctx.props.model.pricing.cache_write_12h_price != null ? (
                              <PricingRow
                                {...ui.props({
                                  label: $.t($.prefixKey('cacheWrite12hPrice')),
                                  value: ctx.props.model.pricing.cache_write_12h_price,
                                  unit: $.t($.prefixKey('unitPerMillion')),
                                  scale: $.perMillionScale,
                                })}
                              />
                            ) : null}
                            {
                              <PricingRow
                                {...ui.props({
                                  label: $.t($.prefixKey('cacheReadPrice')),
                                  value: ctx.props.model.pricing.cache_read_price,
                                  unit: $.t($.prefixKey('unitPerMillion')),
                                  scale: $.perMillionScale,
                                })}
                              />
                            }
                            {ctx.props.model.pricing.image_input_price != null &&
                            ctx.props.model.pricing.image_input_price > 0 ? (
                              <PricingRow
                                {...ui.props({
                                  label: $.t($.prefixKey('imageInputPrice')),
                                  value: ctx.props.model.pricing.image_input_price,
                                  unit: $.t($.prefixKey('unitPerMillion')),
                                  scale: $.perMillionScale,
                                })}
                              />
                            ) : null}
                            {ctx.props.model.pricing.image_cache_read_price != null &&
                            ctx.props.model.pricing.image_cache_read_price > 0 ? (
                              <PricingRow
                                {...ui.props({
                                  label: $.t($.prefixKey('imageCacheReadPrice')),
                                  value: ctx.props.model.pricing.image_cache_read_price,
                                  unit: $.t($.prefixKey('unitPerMillion')),
                                  scale: $.perMillionScale,
                                })}
                              />
                            ) : null}
                            {ctx.props.model.pricing.image_output_price != null &&
                            ctx.props.model.pricing.image_output_price > 0 ? (
                              <PricingRow
                                {...ui.props({
                                  label: $.t($.prefixKey('imageOutputPrice')),
                                  value: ctx.props.model.pricing.image_output_price,
                                  unit: $.t($.prefixKey('unitPerMillion')),
                                  scale: $.perMillionScale,
                                })}
                              />
                            ) : null}
                          </>
                        ) : null}
                        {ctx.props.model.pricing.billing_mode === $.BILLING_MODE_PER_REQUEST &&
                        ctx.props.model.pricing.per_request_price != null ? (
                          <PricingRow
                            {...ui.props({
                              label: $.t($.prefixKey('perRequestPrice')),
                              value: ctx.props.model.pricing.per_request_price,
                              unit: $.t($.prefixKey('unitPerRequest')),
                              scale: 1,
                            })}
                          />
                        ) : null}
                        {ctx.props.model.pricing.billing_mode === $.BILLING_MODE_IMAGE &&
                        ctx.props.model.pricing.image_output_price != null ? (
                          <PricingRow
                            {...ui.props({
                              label: $.t($.prefixKey('imageOutputPrice')),
                              value: ctx.props.model.pricing.image_output_price,
                              unit: $.t($.prefixKey('unitPerRequest')),
                              scale: 1,
                            })}
                          />
                        ) : null}
                        {ctx.props.model.pricing.intervals && ctx.props.model.pricing.intervals.length > 0 ? (
                          <div
                            {...ui.dom({
                              className: [
                                'components-channels-supported-model-chip__panel-8',
                                [$.popoverBorderClass],
                              ],
                            })}
                          >
                            {
                              <div className="components-channels-supported-model-chip__panel-9">
                                {ui.text($.t($.prefixKey('intervals')))}
                              </div>
                            }
                            {
                              <div className="components-channels-supported-model-chip__panel-10">
                                {ui.list(ctx.props.model.pricing.intervals, (iv, idx) => (
                                  <div
                                    key={idx}
                                    className="components-channels-supported-model-chip__panel-11"
                                  >
                                    {
                                      <span className="components-channels-supported-model-chip__panel-5">
                                        {iv.tier_label
                                          ? ui.text(iv.tier_label)
                                          : ui.text($.formatRange(iv.min_tokens, iv.max_tokens))}
                                      </span>
                                    }
                                    {
                                      <span>
                                        {ui.text($.formatInterval(iv, ctx.props.model.pricing.billing_mode))}
                                      </span>
                                    }
                                  </div>
                                ))}
                              </div>
                            }
                          </div>
                        ) : null}
                      </div>
                    )}
                  </div>
                }
              </div>
            }
          </ui.Portal>
        }
      </div>
    )
  },
)
