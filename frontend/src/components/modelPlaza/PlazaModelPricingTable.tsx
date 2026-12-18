import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import { formatScaled } from '@/utils/pricing'
import { platformAccentColor, platformBadgeLightClass, platformLabel } from '@/utils/platformColors'
import { combinedGroupUserRate } from '@/utils/formatters'
import GroupRateDisplay from '@/components/common/GroupRateDisplay'
import { BILLING_MODE_TOKEN, BILLING_MODE_IMAGE, type BillingMode } from '@/constants/channel'
import type { PlazaModel } from '@/api/modelPlaza'
import type { UserPricingInterval } from '@/api/channels'
import './PlazaModelPricingTable.css'

import * as ui from '@/ui/view'

export default ui.view(
  'PlazaModelPricingTable',
  [
    'models',
    'platform',
    'rateMultiplier',
    'userRateMultiplier',
    'imageRateIndependent',
    'imageRateMultiplier',
  ],
  [],
  ['imageRateIndependent'],
  (ctx) => {
    const props = ctx.inputs<{
      models: PlazaModel[]
      /** 分组平台;实付分区底色随平台着色,未知平台回退品牌青。 */
      platform?: string
      /** 分组默认倍率。 */
      rateMultiplier: number
      /** 用户专属倍率;低于默认倍率时作为最低可用倍率展示并参与价格预估。 */
      userRateMultiplier?: number | null
      /** 生图独立倍率:true 时图片计费模型的实付倍率取 imageRateMultiplier,不取分组/专属倍率。 */
      imageRateIndependent?: boolean
      imageRateMultiplier?: number | null
    }>()

    const { t } = useI18n()

    /** 实付分区只从平台拿一个主色,浅底/标题/下划线全部由 scoped CSS 用 color-mix 派生。 */
    const accentStyle = computed(() => ({ '--plaza-accent': platformAccentColor(props.platform ?? '') }))

    const PER_MILLION = 1_000_000

    /**
     * 展示顺序:
     * 1. token 计费的排在前,按图/按次计费的沉到末尾——它们的官方 token 价与实付的按张/按次价不同量纲,混排无意义;
     * 2. 组内按官方输出价从高到低,无官方价的排最后;
     * 3. 同价按名称降序(新版本号在前,如 gpt-5.6 先于 gpt-5.5)。
     */
    const sortedModels = computed(() => {
      return [...props.models].sort((a, b) => {
        const ta = billingMode(a) === BILLING_MODE_TOKEN
        const tb = billingMode(b) === BILLING_MODE_TOKEN
        if (ta !== tb) return ta ? -1 : 1
        const pa = a.official_pricing?.output_price ?? null
        const pb = b.official_pricing?.output_price ?? null
        if (pa != null && pb != null && pa !== pb) return pb - pa
        if (pa != null && pb == null) return -1
        if (pa == null && pb != null) return 1
        return b.name.localeCompare(a.name)
      })
    })

    const effectiveRate = computed(
      () => combinedGroupUserRate(props.rateMultiplier, props.userRateMultiplier) ?? props.rateMultiplier,
    )

    function billingMode(m: PlazaModel): BillingMode {
      return (m.pricing?.billing_mode || BILLING_MODE_TOKEN) as BillingMode
    }

    function billingModeLabel(m: PlazaModel): string {
      return billingMode(m) === BILLING_MODE_IMAGE
        ? t('modelPlaza.table.perImage')
        : t('modelPlaza.table.perRequest')
    }

    /** 价格统一保底 2 位小数,更长的有效小数原样保留。 */
    const MIN_DECIMALS = 2

    /** 实付价 = 渠道单价 × 生效倍率,按 $/1M token 展示。 */
    function paidPerMillion(value: number | null | undefined): string {
      if (value == null) return '-'
      return formatScaled(value * effectiveRate.value, PER_MILLION, MIN_DECIMALS)
    }

    /** 按次 / 按图片单价(乘该行生效倍率,不换算 1M)。 */
    function paidRequestPrice(_model: PlazaModel, value: number | null | undefined): string {
      if (value == null) return '-'
      return formatScaled(value * effectiveRate.value, 1, MIN_DECIMALS)
    }

    /** 官方参考价不乘倍率。 */
    function official(value: number | null | undefined): string {
      if (value == null) return '-'
      return formatScaled(value, PER_MILLION, MIN_DECIMALS)
    }

    /** 非 token 计费的单位后缀:按图片 → “/ 张”,按次 → “/ 次”。 */
    function perUnitSuffix(m: PlazaModel): string {
      return billingMode(m) === BILLING_MODE_IMAGE
        ? t('modelPlaza.table.perUnitImage')
        : t('modelPlaza.table.perUnitRequest')
    }

    function hasCachePricing(m: PlazaModel): boolean {
      return (
        m.pricing?.cache_write_price != null ||
        m.pricing?.cache_write_1h_price != null ||
        m.pricing?.cache_write_12h_price != null ||
        m.pricing?.cache_read_price != null
      )
    }

    function hasOfficialCache(o: NonNullable<PlazaModel['official_pricing']>): boolean {
      return (
        o.cache_write_price != null ||
        o.cache_read_price != null ||
        o.cache_write_1h_price != null ||
        o.cache_write_12h_price != null
      )
    }

    /** token 模式的阶梯定价(内联进输入/输出列)。 */
    function tokenIntervals(m: PlazaModel): UserPricingInterval[] {
      return m.pricing?.intervals ?? []
    }

    function hasTierCachePricing(intervals: UserPricingInterval[]): boolean {
      return intervals.some(
        (interval) =>
          interval.cache_write_price != null ||
          interval.cache_write_1h_price != null ||
          interval.cache_read_price != null,
      )
    }

    /** 按次/按图模式的阶梯定价(仅保留配了按次价的档位)。 */
    function requestIntervals(m: PlazaModel): UserPricingInterval[] {
      return (m.pricing?.intervals ?? []).filter((iv) => iv.per_request_price != null)
    }

    /** 档位标签:优先管理员配置的 tier_label,否则按 token 区间生成(≤200K / >200K / 200K–1M)。 */
    function tierLabel(iv: UserPricingInterval): string {
      if (iv.tier_label) return iv.tier_label
      const { min_tokens: min, max_tokens: max } = iv
      if (max == null) return `>${formatTokenCount(min)}`
      if (min === 0) return `≤${formatTokenCount(max)}`
      return `${formatTokenCount(min)}–${formatTokenCount(max)}`
    }

    function formatTokenCount(n: number): string {
      if (n >= 1_000_000) return `${trimZero(n / 1_000_000)}M`
      if (n >= 1_000) return `${trimZero(n / 1_000)}K`
      return String(n)
    }

    function trimZero(n: number): string {
      return String(Math.round(n * 100) / 100)
    }

    const $ = ui.bindings({
      accentStyle,
      t,
      sortedModels,
      platformBadgeLightClass,
      platformLabel,
      billingModeLabel,
      billingMode,
      BILLING_MODE_TOKEN,
      tokenIntervals,
      tierLabel,
      paidPerMillion,
      hasTierCachePricing,
      hasCachePricing,
      requestIntervals,
      paidRequestPrice,
      perUnitSuffix,
      official,
      hasOfficialCache,
    })
    return () => (
      <div
        {...ui.dom({
          'data-s-862a4b2b5': '',
          className: 'components-model-plaza-plaza-model-pricing-table__panel plaza-pricing-table',
          style: $.accentStyle,
        })}
      >
        {
          <table data-s-862a4b2b5="" className="components-model-plaza-plaza-model-pricing-table__table">
            {
              <colgroup data-s-862a4b2b5="">
                {
                  <col
                    data-s-862a4b2b5=""
                    className="components-model-plaza-plaza-model-pricing-table__col"
                  />
                }
                {
                  <col
                    data-s-862a4b2b5=""
                    className="components-model-plaza-plaza-model-pricing-table__col-2"
                  />
                }
                {
                  <col
                    data-s-862a4b2b5=""
                    className="components-model-plaza-plaza-model-pricing-table__col-2"
                  />
                }
                {
                  <col
                    data-s-862a4b2b5=""
                    className="components-model-plaza-plaza-model-pricing-table__col-3"
                  />
                }
                {
                  <col
                    data-s-862a4b2b5=""
                    className="components-model-plaza-plaza-model-pricing-table__col-2"
                  />
                }
                {
                  <col
                    data-s-862a4b2b5=""
                    className="components-model-plaza-plaza-model-pricing-table__col-2"
                  />
                }
                {
                  <col
                    data-s-862a4b2b5=""
                    className="components-model-plaza-plaza-model-pricing-table__col-3"
                  />
                }
                {
                  <col
                    data-s-862a4b2b5=""
                    className="components-model-plaza-plaza-model-pricing-table__col-2"
                  />
                }
              </colgroup>
            }
            {
              <thead data-s-862a4b2b5="">
                {
                  <tr data-s-862a4b2b5="" className="components-model-plaza-plaza-model-pricing-table__row">
                    {
                      <th
                        {...ui.dom({
                          'data-s-862a4b2b5': '',
                          rowSpan: '2',
                          className: 'components-model-plaza-plaza-model-pricing-table__heading',
                        })}
                      >
                        {ui.text($.t('modelPlaza.table.model'))}
                      </th>
                    }
                    {
                      <th
                        {...ui.dom({
                          'data-s-862a4b2b5': '',
                          colSpan: '3',
                          className: 'components-model-plaza-plaza-model-pricing-table__heading-2 pz-bg',
                        })}
                      >
                        {
                          <div
                            data-s-862a4b2b5=""
                            className="components-model-plaza-plaza-model-pricing-table__panel-2 pz-title"
                          >
                            {ui.text($.t('modelPlaza.table.paidPrice'))}{' '}
                            {
                              <span
                                data-s-862a4b2b5=""
                                className="components-model-plaza-plaza-model-pricing-table__text pz-unit"
                              >
                                {ui.text($.t('modelPlaza.table.unitPerMillion'))}
                              </span>
                            }
                          </div>
                        }
                      </th>
                    }
                    {
                      <th
                        {...ui.dom({
                          'data-s-862a4b2b5': '',
                          colSpan: '3',
                          className: 'components-model-plaza-plaza-model-pricing-table__heading-3',
                        })}
                      >
                        {
                          <div
                            data-s-862a4b2b5=""
                            className="components-model-plaza-plaza-model-pricing-table__panel-3"
                          >
                            {ui.text($.t('modelPlaza.table.officialPrice'))}{' '}
                            {
                              <span
                                data-s-862a4b2b5=""
                                className="components-model-plaza-plaza-model-pricing-table__text-2"
                              >
                                {ui.text($.t('modelPlaza.table.unitPerMillion'))}
                              </span>
                            }
                          </div>
                        }
                      </th>
                    }
                    {
                      <th
                        {...ui.dom({
                          'data-s-862a4b2b5': '',
                          rowSpan: '2',
                          className: 'components-model-plaza-plaza-model-pricing-table__heading-4',
                        })}
                      >
                        {ui.text($.t('modelPlaza.table.rate'))}
                      </th>
                    }
                  </tr>
                }
                {
                  <tr data-s-862a4b2b5="" className="components-model-plaza-plaza-model-pricing-table__row-2">
                    {
                      <th
                        data-s-862a4b2b5=""
                        className="components-model-plaza-plaza-model-pricing-table__heading-5 pz-bg"
                      >
                        {ui.text($.t('modelPlaza.table.input'))}
                      </th>
                    }
                    {
                      <th
                        data-s-862a4b2b5=""
                        className="components-model-plaza-plaza-model-pricing-table__heading-5 pz-bg"
                      >
                        {ui.text($.t('modelPlaza.table.output'))}
                      </th>
                    }
                    {
                      <th
                        data-s-862a4b2b5=""
                        className="components-model-plaza-plaza-model-pricing-table__heading-5 pz-bg"
                      >
                        {ui.text($.t('modelPlaza.table.cache'))}
                      </th>
                    }
                    {
                      <th
                        data-s-862a4b2b5=""
                        className="components-model-plaza-plaza-model-pricing-table__heading-6"
                      >
                        {ui.text($.t('modelPlaza.table.input'))}
                      </th>
                    }
                    {
                      <th
                        data-s-862a4b2b5=""
                        className="components-model-plaza-plaza-model-pricing-table__heading-5"
                      >
                        {ui.text($.t('modelPlaza.table.output'))}
                      </th>
                    }
                    {
                      <th
                        data-s-862a4b2b5=""
                        className="components-model-plaza-plaza-model-pricing-table__heading-5"
                      >
                        {ui.text($.t('modelPlaza.table.cache'))}
                      </th>
                    }
                  </tr>
                }
              </thead>
            }
            {
              <tbody data-s-862a4b2b5="">
                {ui.list($.sortedModels, (m) => (
                  <tr
                    key={`${m.platform}:${m.name}`}
                    data-s-862a4b2b5=""
                    className="components-model-plaza-plaza-model-pricing-table__row-3"
                  >
                    {
                      <td
                        data-s-862a4b2b5=""
                        className="components-model-plaza-plaza-model-pricing-table__cell"
                      >
                        {
                          <div
                            data-s-862a4b2b5=""
                            className="components-model-plaza-plaza-model-pricing-table__panel-4"
                          >
                            {
                              <span
                                data-s-862a4b2b5=""
                                className="components-model-plaza-plaza-model-pricing-table__text-3"
                              >
                                {ui.text(m.name)}
                              </span>
                            }
                            {ctx.props.platform && m.platform !== ctx.props.platform ? (
                              <span
                                {...ui.dom({
                                  'data-s-862a4b2b5': '',
                                  className: [
                                    'components-model-plaza-plaza-model-pricing-table__text-14',
                                    $.platformBadgeLightClass(m.platform),
                                  ],
                                })}
                              >
                                {ui.text($.platformLabel(m.platform))}
                              </span>
                            ) : null}
                            {$.billingMode(m) !== $.BILLING_MODE_TOKEN ? (
                              <span
                                data-s-862a4b2b5=""
                                className="components-model-plaza-plaza-model-pricing-table__text-4"
                              >
                                {ui.text($.billingModeLabel(m))}
                              </span>
                            ) : null}
                          </div>
                        }
                      </td>
                    }
                    {$.billingMode(m) === $.BILLING_MODE_TOKEN ? (
                      <>
                        {
                          <td
                            data-s-862a4b2b5=""
                            className="components-model-plaza-plaza-model-pricing-table__cell-2 pz-cell"
                          >
                            {$.tokenIntervals(m).length
                              ? ui.list($.tokenIntervals(m), (iv, idx) => (
                                  <div
                                    key={idx}
                                    data-s-862a4b2b5=""
                                    className="components-model-plaza-plaza-model-pricing-table__panel-5"
                                  >
                                    {
                                      <span
                                        data-s-862a4b2b5=""
                                        className="components-model-plaza-plaza-model-pricing-table__text-5"
                                      >
                                        {ui.text($.tierLabel(iv))}
                                      </span>
                                    }{' '}
                                    {ui.text($.paidPerMillion(iv.input_price))}
                                  </div>
                                ))
                              : ui.text($.paidPerMillion(m.pricing?.input_price))}
                          </td>
                        }
                        {
                          <td
                            data-s-862a4b2b5=""
                            className="components-model-plaza-plaza-model-pricing-table__cell-2 pz-cell"
                          >
                            {$.tokenIntervals(m).length
                              ? ui.list($.tokenIntervals(m), (iv, idx) => (
                                  <div
                                    key={idx}
                                    data-s-862a4b2b5=""
                                    className="components-model-plaza-plaza-model-pricing-table__panel-5"
                                  >
                                    {
                                      <span
                                        data-s-862a4b2b5=""
                                        className="components-model-plaza-plaza-model-pricing-table__text-5"
                                      >
                                        {ui.text($.tierLabel(iv))}
                                      </span>
                                    }{' '}
                                    {ui.text($.paidPerMillion(iv.output_price))}
                                  </div>
                                ))
                              : ui.text($.paidPerMillion(m.pricing?.output_price))}
                          </td>
                        }
                        {
                          <td
                            data-s-862a4b2b5=""
                            className="components-model-plaza-plaza-model-pricing-table__cell-3 pz-cell"
                          >
                            {$.hasTierCachePricing($.tokenIntervals(m)) ? (
                              ui.list($.tokenIntervals(m), (iv, idx) => (
                                <div
                                  key={idx}
                                  data-s-862a4b2b5=""
                                  className="components-model-plaza-plaza-model-pricing-table__panel-5"
                                >
                                  {
                                    <span
                                      data-s-862a4b2b5=""
                                      className="components-model-plaza-plaza-model-pricing-table__text-5"
                                    >
                                      {ui.text($.tierLabel(iv))}
                                    </span>
                                  }
                                  {iv.cache_write_price != null ||
                                  iv.cache_write_1h_price != null ||
                                  iv.cache_write_12h_price != null ||
                                  iv.cache_read_price != null ? (
                                    <>
                                      {
                                        <span
                                          data-s-862a4b2b5=""
                                          className="components-model-plaza-plaza-model-pricing-table__text-5"
                                        >
                                          {ui.text($.t('modelPlaza.table.cacheWrite'))}
                                        </span>
                                      }{' '}
                                      {ui.text($.paidPerMillion(iv.cache_write_price))}
                                      {iv.cache_write_1h_price != null ? (
                                        <>
                                          {
                                            <span
                                              data-s-862a4b2b5=""
                                              className="components-model-plaza-plaza-model-pricing-table__text-8"
                                            >
                                              {' (1h '}
                                            </span>
                                          }
                                          {ui.text($.paidPerMillion(iv.cache_write_1h_price))}
                                          {
                                            <span
                                              data-s-862a4b2b5=""
                                              className="components-model-plaza-plaza-model-pricing-table__text-8"
                                            >
                                              {')'}
                                            </span>
                                          }
                                        </>
                                      ) : null}
                                      {iv.cache_write_12h_price != null ? (
                                        <>
                                          {
                                            <span
                                              data-s-862a4b2b5=""
                                              className="components-model-plaza-plaza-model-pricing-table__text-8"
                                            >
                                              {' (12h '}
                                            </span>
                                          }
                                          {ui.text($.paidPerMillion(iv.cache_write_12h_price))}
                                          {
                                            <span
                                              data-s-862a4b2b5=""
                                              className="components-model-plaza-plaza-model-pricing-table__text-8"
                                            >
                                              {')'}
                                            </span>
                                          }
                                        </>
                                      ) : null}
                                      {
                                        <span
                                          data-s-862a4b2b5=""
                                          className="components-model-plaza-plaza-model-pricing-table__text-5"
                                        >
                                          {ui.text($.t('modelPlaza.table.cacheRead'))}
                                        </span>
                                      }{' '}
                                      {ui.text($.paidPerMillion(iv.cache_read_price))}
                                    </>
                                  ) : (
                                    <span
                                      data-s-862a4b2b5=""
                                      className="components-model-plaza-plaza-model-pricing-table__text-6"
                                    >
                                      {'-'}
                                    </span>
                                  )}
                                </div>
                              ))
                            ) : $.hasCachePricing(m) ? (
                              <div
                                data-s-862a4b2b5=""
                                className="components-model-plaza-plaza-model-pricing-table__panel-6"
                              >
                                {
                                  <div data-s-862a4b2b5="">
                                    {
                                      <span
                                        data-s-862a4b2b5=""
                                        className="components-model-plaza-plaza-model-pricing-table__text-5"
                                      >
                                        {ui.text($.t('modelPlaza.table.cacheWrite'))}
                                      </span>
                                    }{' '}
                                    {ui.text($.paidPerMillion(m.pricing?.cache_write_price))}
                                    {m.pricing?.cache_write_1h_price != null ? (
                                      <>
                                        {
                                          <span
                                            data-s-862a4b2b5=""
                                            className="components-model-plaza-plaza-model-pricing-table__text-8"
                                          >
                                            {' (1h '}
                                          </span>
                                        }
                                        {ui.text($.paidPerMillion(m.pricing.cache_write_1h_price))}
                                        {
                                          <span
                                            data-s-862a4b2b5=""
                                            className="components-model-plaza-plaza-model-pricing-table__text-8"
                                          >
                                            {')'}
                                          </span>
                                        }
                                      </>
                                    ) : null}
                                    {m.pricing?.cache_write_12h_price != null ? (
                                      <>
                                        {
                                          <span
                                            data-s-862a4b2b5=""
                                            className="components-model-plaza-plaza-model-pricing-table__text-8"
                                          >
                                            {' (12h '}
                                          </span>
                                        }
                                        {ui.text($.paidPerMillion(m.pricing.cache_write_12h_price))}
                                        {
                                          <span
                                            data-s-862a4b2b5=""
                                            className="components-model-plaza-plaza-model-pricing-table__text-8"
                                          >
                                            {')'}
                                          </span>
                                        }
                                      </>
                                    ) : null}
                                  </div>
                                }
                                {
                                  <div data-s-862a4b2b5="">
                                    {
                                      <span
                                        data-s-862a4b2b5=""
                                        className="components-model-plaza-plaza-model-pricing-table__text-5"
                                      >
                                        {ui.text($.t('modelPlaza.table.cacheRead'))}
                                      </span>
                                    }{' '}
                                    {ui.text($.paidPerMillion(m.pricing?.cache_read_price))}
                                  </div>
                                }
                              </div>
                            ) : (
                              <span
                                data-s-862a4b2b5=""
                                className="components-model-plaza-plaza-model-pricing-table__text-6"
                              >
                                {'-'}
                              </span>
                            )}
                          </td>
                        }
                      </>
                    ) : (
                      <td
                        {...ui.dom({
                          'data-s-862a4b2b5': '',
                          colSpan: '3',
                          className: 'components-model-plaza-plaza-model-pricing-table__cell-3 pz-cell',
                        })}
                      >
                        {$.requestIntervals(m).length ? (
                          <div
                            data-s-862a4b2b5=""
                            className="components-model-plaza-plaza-model-pricing-table__panel-4"
                          >
                            {ui.list($.requestIntervals(m), (iv, idx) => (
                              <span
                                key={idx}
                                data-s-862a4b2b5=""
                                className="components-model-plaza-plaza-model-pricing-table__text-7"
                              >
                                {
                                  <span
                                    data-s-862a4b2b5=""
                                    className="components-model-plaza-plaza-model-pricing-table__text-8"
                                  >
                                    {ui.text($.tierLabel(iv))}
                                  </span>
                                }{' '}
                                {ui.text($.paidRequestPrice(m, iv.per_request_price))}
                                {
                                  <span
                                    data-s-862a4b2b5=""
                                    className="components-model-plaza-plaza-model-pricing-table__text-8"
                                  >
                                    {ui.text($.perUnitSuffix(m))}
                                  </span>
                                }
                              </span>
                            ))}
                          </div>
                        ) : m.pricing?.per_request_price != null ? (
                          <>
                            {
                              <span
                                data-s-862a4b2b5=""
                                className="components-model-plaza-plaza-model-pricing-table__text-9"
                              >
                                {ui.text($.paidRequestPrice(m, m.pricing.per_request_price))}
                              </span>
                            }
                            {
                              <span
                                data-s-862a4b2b5=""
                                className="components-model-plaza-plaza-model-pricing-table__text-10"
                              >
                                {ui.text($.perUnitSuffix(m))}
                              </span>
                            }
                          </>
                        ) : (
                          <span
                            data-s-862a4b2b5=""
                            className="components-model-plaza-plaza-model-pricing-table__text-6"
                          >
                            {'-'}
                          </span>
                        )}
                      </td>
                    )}
                    {
                      <td
                        data-s-862a4b2b5=""
                        className="components-model-plaza-plaza-model-pricing-table__cell-4"
                      >
                        {ui.text($.official(m.official_pricing?.input_price))}
                      </td>
                    }
                    {
                      <td
                        data-s-862a4b2b5=""
                        className="components-model-plaza-plaza-model-pricing-table__cell-5"
                      >
                        {ui.text($.official(m.official_pricing?.output_price))}
                      </td>
                    }
                    {
                      <td
                        data-s-862a4b2b5=""
                        className="components-model-plaza-plaza-model-pricing-table__cell-3"
                      >
                        {m.official_pricing && $.hasOfficialCache(m.official_pricing) ? (
                          <div
                            data-s-862a4b2b5=""
                            className="components-model-plaza-plaza-model-pricing-table__panel-7"
                          >
                            {
                              <div data-s-862a4b2b5="">
                                {
                                  <span
                                    data-s-862a4b2b5=""
                                    className="components-model-plaza-plaza-model-pricing-table__text-5"
                                  >
                                    {ui.text($.t('modelPlaza.table.cacheWrite'))}
                                  </span>
                                }{' '}
                                {ui.text($.official(m.official_pricing.cache_write_price))}
                                {m.official_pricing.cache_write_1h_price != null ? (
                                  <>
                                    {
                                      <span
                                        data-s-862a4b2b5=""
                                        className="components-model-plaza-plaza-model-pricing-table__text-8"
                                      >
                                        {' (1h '}
                                      </span>
                                    }
                                    {ui.text($.official(m.official_pricing.cache_write_1h_price))}
                                    {
                                      <span
                                        data-s-862a4b2b5=""
                                        className="components-model-plaza-plaza-model-pricing-table__text-8"
                                      >
                                        {')'}
                                      </span>
                                    }
                                  </>
                                ) : null}
                                {m.official_pricing.cache_write_12h_price != null ? (
                                  <>
                                    {
                                      <span
                                        data-s-862a4b2b5=""
                                        className="components-model-plaza-plaza-model-pricing-table__text-8"
                                      >
                                        {' (12h '}
                                      </span>
                                    }
                                    {ui.text($.official(m.official_pricing.cache_write_12h_price))}
                                    {
                                      <span
                                        data-s-862a4b2b5=""
                                        className="components-model-plaza-plaza-model-pricing-table__text-8"
                                      >
                                        {')'}
                                      </span>
                                    }
                                  </>
                                ) : null}
                              </div>
                            }
                            {
                              <div data-s-862a4b2b5="">
                                {
                                  <span
                                    data-s-862a4b2b5=""
                                    className="components-model-plaza-plaza-model-pricing-table__text-5"
                                  >
                                    {ui.text($.t('modelPlaza.table.cacheRead'))}
                                  </span>
                                }{' '}
                                {ui.text($.official(m.official_pricing.cache_read_price))}
                              </div>
                            }
                          </div>
                        ) : (
                          <span
                            data-s-862a4b2b5=""
                            className="components-model-plaza-plaza-model-pricing-table__text-6"
                          >
                            {'-'}
                          </span>
                        )}
                      </td>
                    }
                    {
                      <td
                        data-s-862a4b2b5=""
                        className="components-model-plaza-plaza-model-pricing-table__cell-6"
                      >
                        {
                          <GroupRateDisplay
                            {...ui.props({
                              'data-s-862a4b2b5': '',
                              rateMultiplier: ctx.props.rateMultiplier,
                              userRateMultiplier: ctx.props.userRateMultiplier,
                            })}
                          />
                        }
                      </td>
                    }
                  </tr>
                ))}
              </tbody>
            }
          </table>
        }
      </div>
    )
  },
)
