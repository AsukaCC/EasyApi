import { LiquidButton } from '@/components/liquid'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import PlatformIcon from '@/components/common/PlatformIcon'
import { platformAccentColor } from '@/utils/platformColors'
import type { GroupPlatform } from '@/types'
import './PlazaFilterBar.css'

import * as ui from '@/ui/view'

export default ui.view(
  'PlazaFilterBar',
  ['platforms', 'groups', 'rates', 'platform', 'groupId', 'rate', 'search'],
  ['onUpdatePlatform', 'onUpdateGroupId', 'onUpdateRate', 'onUpdateSearch'],
  [],
  (ctx) => {
    const props = ctx.inputs<{
      /** 数据中出现的平台(去重排序后)。 */
      platforms: string[]
      /** 全量分组(含平台与生效倍率),三个维度的置灰联动由此推导。 */
      groups: Array<{ id: string; name: string; platform: string; rate: number }>
      /** 全量生效倍率去重升序。 */
      rates: number[]
      platform: string
      groupId: string | 'all'
      rate: number | 'all'
      /** 模型名搜索词(纯前端过滤)。 */
      search: string
    }>()

    ctx.events<{
      'update:platform': [value: string]
      'update:groupId': [value: string | 'all']
      'update:rate': [value: number | 'all']
      'update:search': [value: string]
    }>()

    const { t } = useI18n()

    /**
     * 三个维度互为约束(faceted):某选项可点 ⟺ 在「其他两维」当前选择下仍有分组命中。
     * 「全部」永远可点,作为解除本维约束的出口;可点项组合恒有结果,无需选择修正。
     */
    function platformEnabled(p: string): boolean {
      return props.groups.some(
        (g) =>
          g.platform === p &&
          (props.groupId === 'all' || g.id === props.groupId) &&
          (props.rate === 'all' || g.rate === props.rate),
      )
    }

    function groupEnabled(g: { platform: string; rate: number }): boolean {
      return (
        (props.platform === 'all' || g.platform === props.platform) &&
        (props.rate === 'all' || g.rate === props.rate)
      )
    }

    function rateEnabled(r: number): boolean {
      return props.groups.some(
        (g) =>
          g.rate === r &&
          (props.platform === 'all' || g.platform === props.platform) &&
          (props.groupId === 'all' || g.id === props.groupId),
      )
    }

    function chipClass(active: boolean): string {
      return active ? 'plaza-chip plaza-chip--active' : 'plaza-chip plaza-chip--idle'
    }

    const $ = ui.bindings({ t, chipClass, platformAccentColor, platformEnabled, groupEnabled, rateEnabled })
    return () => (
      <div data-s-c94502710="" className="components-model-plaza-plaza-filter-bar__panel">
        {
          <div data-s-c94502710="" className="components-model-plaza-plaza-filter-bar__panel-2">
            {
              <span data-s-c94502710="" className="components-model-plaza-plaza-filter-bar__text">
                {ui.text($.t('modelPlaza.filters.platformLabel'))}
              </span>
            }
            {
              <div data-s-c94502710="" className="components-model-plaza-plaza-filter-bar__panel-3">
                {ui.list(['all', ...ctx.props.platforms], (p) => (
                  <button
                    key={`platform-${p}`}
                    {...ui.dom({
                      'data-s-c94502710': '',
                      type: 'button',
                      className: [
                        'components-model-plaza-plaza-filter-bar__action',
                        p === 'all'
                          ? $.chipClass(ctx.props.platform === 'all')
                          : ctx.props.platform === p
                            ? 'chip-tinted-active'
                            : 'chip-tinted',
                      ],
                      style:
                        p === 'all'
                          ? undefined
                          : {
                              '--chip-accent': $.platformAccentColor(p),
                            },
                      disabled: p !== 'all' && !$.platformEnabled(p),
                      onClick: () => {
                        ctx.emit('update:platform', p)
                      },
                    })}
                  >
                    {p !== 'all' ? (
                      <PlatformIcon
                        {...ui.props({ 'data-s-c94502710': '', platform: p as GroupPlatform, size: 'xs' })}
                      />
                    ) : null}{' '}
                    {ui.text(p === 'all' ? $.t('modelPlaza.filters.all') : p)}
                  </button>
                ))}
              </div>
            }
          </div>
        }
        {
          <div data-s-c94502710="" className="components-model-plaza-plaza-filter-bar__panel-2">
            {
              <span data-s-c94502710="" className="components-model-plaza-plaza-filter-bar__text">
                {ui.text($.t('modelPlaza.filters.groupLabel'))}
              </span>
            }
            {
              <div data-s-c94502710="" className="components-model-plaza-plaza-filter-bar__panel-3">
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-c94502710': '',
                      variant: 'ghost',
                      type: 'button',
                      className: [
                        'components-model-plaza-plaza-filter-bar__action-2',
                        $.chipClass(ctx.props.groupId === 'all'),
                      ],
                      onClick: () => {
                        ctx.emit('update:groupId', 'all')
                      },
                    })}
                  >
                    {ui.text($.t('modelPlaza.filters.all'))}
                  </LiquidButton>
                }
                {ui.list(ctx.props.groups, (g) => (
                  <button
                    key={`group-${g.id}`}
                    {...ui.dom({
                      'data-s-c94502710': '',
                      type: 'button',
                      className: [
                        'components-model-plaza-plaza-filter-bar__action-3',
                        ctx.props.groupId === g.id ? 'chip-tinted-active' : 'chip-tinted',
                      ],
                      style: {
                        '--chip-accent': $.platformAccentColor(g.platform),
                      },
                      disabled: !$.groupEnabled(g),
                      onClick: () => {
                        ctx.emit('update:groupId', g.id)
                      },
                    })}
                  >
                    {ui.text(g.name)}
                  </button>
                ))}
              </div>
            }
          </div>
        }
        {
          <div data-s-c94502710="" className="components-model-plaza-plaza-filter-bar__panel-2">
            {
              <span data-s-c94502710="" className="components-model-plaza-plaza-filter-bar__text">
                {ui.text($.t('modelPlaza.filters.rateLabel'))}
              </span>
            }
            {
              <div data-s-c94502710="" className="components-model-plaza-plaza-filter-bar__panel-3">
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-c94502710': '',
                      variant: 'ghost',
                      type: 'button',
                      className: [
                        'components-model-plaza-plaza-filter-bar__action-2',
                        $.chipClass(ctx.props.rate === 'all'),
                      ],
                      onClick: () => {
                        ctx.emit('update:rate', 'all')
                      },
                    })}
                  >
                    {ui.text($.t('modelPlaza.filters.all'))}
                  </LiquidButton>
                }
                {ui.list(ctx.props.rates, (r) => (
                  <LiquidButton
                    key={`rate-${r}`}
                    {...ui.props({
                      'data-s-c94502710': '',
                      variant: 'ghost',
                      type: 'button',
                      className: [
                        'components-model-plaza-plaza-filter-bar__action-4',
                        $.chipClass(ctx.props.rate === r),
                      ],
                      disabled: !$.rateEnabled(r),
                      onClick: () => {
                        ctx.emit('update:rate', r)
                      },
                    })}
                  >
                    {ui.text(r)}
                    {'x '}
                  </LiquidButton>
                ))}
              </div>
            }
          </div>
        }
        {
          <div data-s-c94502710="" className="components-model-plaza-plaza-filter-bar__panel-4">
            {
              <span data-s-c94502710="" className="components-model-plaza-plaza-filter-bar__text">
                {ui.text($.t('modelPlaza.filters.modelLabel'))}
              </span>
            }
            {
              <div data-s-c94502710="" className="components-model-plaza-plaza-filter-bar__panel-5">
                {
                  <Icon
                    {...ui.props({
                      'data-s-c94502710': '',
                      name: 'search',
                      size: 'sm',
                      className: 'components-model-plaza-plaza-filter-bar__icon',
                    })}
                  />
                }
                {
                  <input
                    {...ui.dom({
                      'data-s-c94502710': '',
                      value: ctx.props.search,
                      type: 'text',
                      placeholder: $.t('modelPlaza.filters.searchPlaceholder'),
                      className: 'components-model-plaza-plaza-filter-bar__field input',
                      onInput: ($event: any) => {
                        ctx.emit('update:search', ($event.target as HTMLInputElement).value)
                      },
                    })}
                  />
                }
                {ctx.props.search ? (
                  <LiquidButton
                    {...ui.props({
                      'data-s-c94502710': '',
                      variant: 'ghost',
                      type: 'button',
                      className: 'components-model-plaza-plaza-filter-bar__action-5',
                      onClick: () => {
                        ctx.emit('update:search', '')
                      },
                    })}
                  >
                    {
                      <Icon
                        {...ui.props({
                          'data-s-c94502710': '',
                          name: 'x',
                          size: 'xs',
                          className: 'components-model-plaza-plaza-filter-bar__icon-2',
                        })}
                      />
                    }
                  </LiquidButton>
                ) : null}
              </div>
            }
          </div>
        }
      </div>
    )
  },
)
