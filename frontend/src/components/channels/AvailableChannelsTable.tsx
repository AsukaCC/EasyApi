import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import PlatformIcon from '@/components/common/PlatformIcon'
import GroupBadge from '@/components/common/GroupBadge'
import SupportedModelChip from './SupportedModelChip'
import type { UserAvailableChannel, UserAvailableGroup, UserChannelPlatformSection } from '@/api/channels'
import type { GroupPlatform, SubscriptionType } from '@/types'
import { platformBadgeClass } from '@/utils/platformColors'
import { useAppStore } from '@/stores/app'
import { hasPeakRate as groupHasPeakRate, formatPeakRateWindow, serverTimezoneLabel } from '@/utils/peak-rate'

import * as ui from '@/ui/view'

export default ui.view(
  'AvailableChannelsTable',
  [
    'columns',
    'rows',
    'loading',
    'pricingKeyPrefix',
    'noPricingLabel',
    'noModelsLabel',
    'emptyLabel',
    'userGroupRates',
  ],
  [],
  ['loading'],
  (ctx) => {
    const props = ctx.inputs<{
      columns: {
        name: string
        description: string
        platform: string
        groups: string
        supportedModels: string
      }
      rows: UserAvailableChannel[]
      loading: boolean
      pricingKeyPrefix: string
      noPricingLabel: string
      noModelsLabel: string
      emptyLabel: string
      /** 用户专属倍率（group_id → multiplier）；无专属时由 GroupBadge 仅显示默认倍率。 */
      userGroupRates: Record<string, number>
    }>()

    // Suppress unused warning — props is accessed via template automatically but
    // the explicit reference here keeps the linter from flagging userGroupRates.
    void props.userGroupRates

    const { t } = useI18n()

    function exclusiveGroups(section: UserChannelPlatformSection): UserAvailableGroup[] {
      return section.groups.filter((g) => g.is_exclusive)
    }

    function publicGroups(section: UserChannelPlatformSection): UserAvailableGroup[] {
      return section.groups.filter((g) => !g.is_exclusive)
    }

    const appStore = useAppStore()

    function hasPeakRate(group: UserAvailableGroup): boolean {
      return groupHasPeakRate(group)
    }

    function peakRateLabel(group: UserAvailableGroup): string {
      return formatPeakRateWindow(
        group,
        serverTimezoneLabel(appStore.cachedPublicSettings?.server_utc_offset),
      )
    }

    function peakRateTitle(group: UserAvailableGroup): string {
      return t('common.peakRateTooltip', { window: peakRateLabel(group) }) + t('common.peakRateImageNote')
    }

    const $ = ui.bindings({
      platformBadgeClass,
      t,
      exclusiveGroups,
      peakRateTitle,
      peakRateLabel,
      hasPeakRate,
      publicGroups,
    })
    return () => (
      <div className="table-wrapper">
        {
          <table
            data-testid="desktop-channels"
            className="components-channels-available-channels-table__table"
          >
            {
              <thead>
                {
                  <tr className="components-channels-available-channels-table__row">
                    {
                      <th className="components-channels-available-channels-table__heading">
                        {ui.text(ctx.props.columns.name)}
                      </th>
                    }
                    {
                      <th className="components-channels-available-channels-table__heading-2">
                        {ui.text(ctx.props.columns.description)}
                      </th>
                    }
                    {
                      <th className="components-channels-available-channels-table__heading-3">
                        {ui.text(ctx.props.columns.platform)}
                      </th>
                    }
                    {
                      <th className="components-channels-available-channels-table__heading-4">
                        {ui.text(ctx.props.columns.groups)}
                      </th>
                    }
                    {
                      <th className="components-channels-available-channels-table__heading-4">
                        {ui.text(ctx.props.columns.supportedModels)}
                      </th>
                    }
                  </tr>
                }
              </thead>
            }
            {ctx.props.loading ? (
              <tbody>
                {
                  <tr>
                    {
                      <td
                        {...ui.dom({
                          colSpan: '5',
                          className: 'components-channels-available-channels-table__cell',
                        })}
                      >
                        {
                          <Icon
                            {...ui.props({
                              name: 'refresh',
                              size: 'lg',
                              className: 'components-channels-available-channels-table__icon',
                            })}
                          />
                        }
                      </td>
                    }
                  </tr>
                }
              </tbody>
            ) : ctx.props.rows.length === 0 ? (
              <tbody>
                {
                  <tr>
                    {
                      <td
                        {...ui.dom({
                          colSpan: '5',
                          className: 'components-channels-available-channels-table__cell-2',
                        })}
                      >
                        {
                          <Icon
                            {...ui.props({
                              name: 'inbox',
                              size: 'xl',
                              className: 'components-channels-available-channels-table__icon-2',
                            })}
                          />
                        }
                        {
                          <p className="components-channels-available-channels-table__description">
                            {ui.text(ctx.props.emptyLabel)}
                          </p>
                        }
                      </td>
                    }
                  </tr>
                }
              </tbody>
            ) : (
              ui.list(ctx.props.rows, (channel, chIdx) => (
                <tbody
                  key={`${channel.name}-${chIdx}`}
                  className="components-channels-available-channels-table__body"
                >
                  {ui.list(channel.platforms, (section, secIdx) => (
                    <tr
                      key={`${channel.name}-${section.platform}`}
                      {...ui.dom({
                        className: [
                          'components-channels-available-channels-table__row-2',
                          {
                            'components-channels-available-channels-table__row-3': secIdx > 0,
                          },
                        ],
                      })}
                    >
                      {secIdx === 0 ? (
                        <td
                          {...ui.dom({
                            rowSpan: channel.platforms.length,
                            className: 'components-channels-available-channels-table__cell-3',
                          })}
                        >
                          {ui.text(channel.name)}
                        </td>
                      ) : null}
                      {secIdx === 0 ? (
                        <td
                          {...ui.dom({
                            rowSpan: channel.platforms.length,
                            className: 'components-channels-available-channels-table__cell-4',
                          })}
                        >
                          {channel.description ? (
                            ui.text(channel.description)
                          ) : (
                            <span className="components-channels-available-channels-table__text">{'-'}</span>
                          )}
                        </td>
                      ) : null}
                      {
                        <td className="components-channels-available-channels-table__cell-5">
                          {
                            <span
                              {...ui.dom({
                                className: [
                                  'components-channels-available-channels-table__text-6',
                                  $.platformBadgeClass(section.platform),
                                ],
                              })}
                            >
                              {
                                <PlatformIcon
                                  {...ui.props({ platform: section.platform as GroupPlatform, size: 'xs' })}
                                />
                              }{' '}
                              {ui.text(section.platform)}
                            </span>
                          }
                        </td>
                      }
                      {
                        <td className="components-channels-available-channels-table__cell-5">
                          {
                            <div className="components-channels-available-channels-table__panel">
                              {$.exclusiveGroups(section).length > 0 ? (
                                <div className="components-channels-available-channels-table__panel-2">
                                  {
                                    <span
                                      {...ui.dom({
                                        className: 'components-channels-available-channels-table__text-2',
                                        title: $.t('availableChannels.exclusiveTooltip'),
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({
                                            name: 'shield',
                                            size: 'xs',
                                            className: 'components-channels-available-channels-table__icon-3',
                                          })}
                                        />
                                      }{' '}
                                      {ui.text($.t('availableChannels.exclusive'))}
                                    </span>
                                  }
                                  {ui.list($.exclusiveGroups(section), (g) => (
                                    <div
                                      key={`ex-${g.id}`}
                                      className="components-channels-available-channels-table__panel-3"
                                    >
                                      {
                                        <GroupBadge
                                          {...ui.props({
                                            name: g.name,
                                            platform: g.platform as GroupPlatform,
                                            subscriptionType: (g.subscription_type ||
                                              'standard') as SubscriptionType,
                                            rateMultiplier: g.rate_multiplier,
                                            userRateMultiplier: ctx.props.userGroupRates[g.id] ?? null,
                                            alwaysShowRate: true,
                                          })}
                                        />
                                      }
                                      {$.hasPeakRate(g) ? (
                                        <span
                                          {...ui.dom({
                                            className: 'components-channels-available-channels-table__text-3',
                                            title: $.peakRateTitle(g),
                                          })}
                                        >
                                          {
                                            <Icon
                                              {...ui.props({
                                                name: 'clock',
                                                size: 'xs',
                                                className:
                                                  'components-channels-available-channels-table__icon-3',
                                              })}
                                            />
                                          }{' '}
                                          {ui.text($.peakRateLabel(g))}
                                        </span>
                                      ) : null}
                                    </div>
                                  ))}
                                </div>
                              ) : null}
                              {$.publicGroups(section).length > 0 ? (
                                <div className="components-channels-available-channels-table__panel-2">
                                  {
                                    <span
                                      {...ui.dom({
                                        className: 'components-channels-available-channels-table__text-4',
                                        title: $.t('availableChannels.publicTooltip'),
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({
                                            name: 'globe',
                                            size: 'xs',
                                            className: 'components-channels-available-channels-table__icon-3',
                                          })}
                                        />
                                      }{' '}
                                      {ui.text($.t('availableChannels.public'))}
                                    </span>
                                  }
                                  {ui.list($.publicGroups(section), (g) => (
                                    <div
                                      key={`pub-${g.id}`}
                                      className="components-channels-available-channels-table__panel-3"
                                    >
                                      {
                                        <GroupBadge
                                          {...ui.props({
                                            name: g.name,
                                            platform: g.platform as GroupPlatform,
                                            subscriptionType: (g.subscription_type ||
                                              'standard') as SubscriptionType,
                                            rateMultiplier: g.rate_multiplier,
                                            userRateMultiplier: ctx.props.userGroupRates[g.id] ?? null,
                                            alwaysShowRate: true,
                                          })}
                                        />
                                      }
                                      {$.hasPeakRate(g) ? (
                                        <span
                                          {...ui.dom({
                                            className: 'components-channels-available-channels-table__text-3',
                                            title: $.peakRateTitle(g),
                                          })}
                                        >
                                          {
                                            <Icon
                                              {...ui.props({
                                                name: 'clock',
                                                size: 'xs',
                                                className:
                                                  'components-channels-available-channels-table__icon-3',
                                              })}
                                            />
                                          }{' '}
                                          {ui.text($.peakRateLabel(g))}
                                        </span>
                                      ) : null}
                                    </div>
                                  ))}
                                </div>
                              ) : null}
                              {section.groups.length === 0 ? (
                                <span className="components-channels-available-channels-table__text-5">
                                  {'-'}
                                </span>
                              ) : null}
                            </div>
                          }
                        </td>
                      }
                      {
                        <td className="components-channels-available-channels-table__cell-5">
                          {
                            <div className="components-channels-available-channels-table__panel-4">
                              {ui.list(section.supported_models, (m) => (
                                <SupportedModelChip
                                  key={`${section.platform}-${m.name}`}
                                  {...ui.props({
                                    model: m,
                                    pricingKeyPrefix: ctx.props.pricingKeyPrefix,
                                    noPricingLabel: ctx.props.noPricingLabel,
                                    showPlatform: false,
                                    platformHint: section.platform,
                                  })}
                                />
                              ))}
                              {section.supported_models.length === 0 ? (
                                <span className="components-channels-available-channels-table__text-5">
                                  {ui.text(ctx.props.noModelsLabel)}
                                </span>
                              ) : null}
                            </div>
                          }
                        </td>
                      }
                    </tr>
                  ))}
                </tbody>
              ))
            )}
          </table>
        }
        {
          <div
            data-testid="mobile-channels"
            className="components-channels-available-channels-table__panel-5"
          >
            {ctx.props.loading ? (
              <div
                data-testid="mobile-loading"
                className="components-channels-available-channels-table__cell"
              >
                {
                  <Icon
                    {...ui.props({
                      name: 'refresh',
                      size: 'lg',
                      className: 'components-channels-available-channels-table__icon',
                    })}
                  />
                }
              </div>
            ) : ctx.props.rows.length === 0 ? (
              <div
                data-testid="mobile-empty"
                className="components-channels-available-channels-table__cell-2"
              >
                {
                  <Icon
                    {...ui.props({
                      name: 'inbox',
                      size: 'xl',
                      className: 'components-channels-available-channels-table__icon-2',
                    })}
                  />
                }
                {
                  <p className="components-channels-available-channels-table__description">
                    {ui.text(ctx.props.emptyLabel)}
                  </p>
                }
              </div>
            ) : (
              ui.list(ctx.props.rows, (channel, chIdx) => (
                <section
                  key={`mobile-${channel.name}-${chIdx}`}
                  className="components-channels-available-channels-table__section"
                >
                  {
                    <header className="components-channels-available-channels-table__header">
                      {
                        <h3 className="components-channels-available-channels-table__heading-5">
                          {ui.text(channel.name)}
                        </h3>
                      }
                      {
                        <p className="components-channels-available-channels-table__description-2">
                          {ui.text(channel.description || '-')}
                        </p>
                      }
                    </header>
                  }
                  {
                    <div className="components-channels-available-channels-table__panel-6">
                      {ui.list(channel.platforms, (section) => (
                        <div
                          key={`mobile-${channel.name}-${section.platform}`}
                          className="components-channels-available-channels-table__panel-7"
                        >
                          {
                            <span
                              {...ui.dom({
                                className: [
                                  'components-channels-available-channels-table__text-6',
                                  $.platformBadgeClass(section.platform),
                                ],
                              })}
                            >
                              {
                                <PlatformIcon
                                  {...ui.props({ platform: section.platform as GroupPlatform, size: 'xs' })}
                                />
                              }{' '}
                              {ui.text(section.platform)}
                            </span>
                          }
                          {
                            <dl className="components-channels-available-channels-table__dl">
                              {
                                <div className="components-channels-available-channels-table__panel-8">
                                  {
                                    <dt className="components-channels-available-channels-table__dt">
                                      {ui.text(ctx.props.columns.groups)}
                                    </dt>
                                  }
                                  {
                                    <dd className="components-channels-available-channels-table__dd">
                                      {$.exclusiveGroups(section).length > 0 ? (
                                        <div className="components-channels-available-channels-table__panel-9">
                                          {
                                            <span
                                              {...ui.dom({
                                                className:
                                                  'components-channels-available-channels-table__text-2',
                                                title: $.t('availableChannels.exclusiveTooltip'),
                                              })}
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    name: 'shield',
                                                    size: 'xs',
                                                    className:
                                                      'components-channels-available-channels-table__icon-3',
                                                  })}
                                                />
                                              }{' '}
                                              {ui.text($.t('availableChannels.exclusive'))}
                                            </span>
                                          }
                                          {ui.list($.exclusiveGroups(section), (g) => (
                                            <div
                                              key={`mobile-ex-${g.id}`}
                                              className="components-channels-available-channels-table__panel-10"
                                            >
                                              {
                                                <GroupBadge
                                                  {...ui.props({
                                                    className:
                                                      'components-channels-available-channels-table__group-badge',
                                                    name: g.name,
                                                    platform: g.platform as GroupPlatform,
                                                    subscriptionType: (g.subscription_type ||
                                                      'standard') as SubscriptionType,
                                                    rateMultiplier: g.rate_multiplier,
                                                    userRateMultiplier:
                                                      ctx.props.userGroupRates[g.id] ?? null,
                                                    alwaysShowRate: true,
                                                  })}
                                                />
                                              }
                                              {$.hasPeakRate(g) ? (
                                                <span
                                                  {...ui.dom({
                                                    className:
                                                      'components-channels-available-channels-table__text-3',
                                                    title: $.peakRateTitle(g),
                                                  })}
                                                >
                                                  {
                                                    <Icon
                                                      {...ui.props({
                                                        name: 'clock',
                                                        size: 'xs',
                                                        className:
                                                          'components-channels-available-channels-table__icon-3',
                                                      })}
                                                    />
                                                  }{' '}
                                                  {ui.text($.peakRateLabel(g))}
                                                </span>
                                              ) : null}
                                            </div>
                                          ))}
                                        </div>
                                      ) : null}
                                      {$.publicGroups(section).length > 0 ? (
                                        <div className="components-channels-available-channels-table__panel-9">
                                          {
                                            <span
                                              {...ui.dom({
                                                className:
                                                  'components-channels-available-channels-table__text-4',
                                                title: $.t('availableChannels.publicTooltip'),
                                              })}
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    name: 'globe',
                                                    size: 'xs',
                                                    className:
                                                      'components-channels-available-channels-table__icon-3',
                                                  })}
                                                />
                                              }{' '}
                                              {ui.text($.t('availableChannels.public'))}
                                            </span>
                                          }
                                          {ui.list($.publicGroups(section), (g) => (
                                            <div
                                              key={`mobile-pub-${g.id}`}
                                              className="components-channels-available-channels-table__panel-10"
                                            >
                                              {
                                                <GroupBadge
                                                  {...ui.props({
                                                    className:
                                                      'components-channels-available-channels-table__group-badge',
                                                    name: g.name,
                                                    platform: g.platform as GroupPlatform,
                                                    subscriptionType: (g.subscription_type ||
                                                      'standard') as SubscriptionType,
                                                    rateMultiplier: g.rate_multiplier,
                                                    userRateMultiplier:
                                                      ctx.props.userGroupRates[g.id] ?? null,
                                                    alwaysShowRate: true,
                                                  })}
                                                />
                                              }
                                              {$.hasPeakRate(g) ? (
                                                <span
                                                  {...ui.dom({
                                                    className:
                                                      'components-channels-available-channels-table__text-3',
                                                    title: $.peakRateTitle(g),
                                                  })}
                                                >
                                                  {
                                                    <Icon
                                                      {...ui.props({
                                                        name: 'clock',
                                                        size: 'xs',
                                                        className:
                                                          'components-channels-available-channels-table__icon-3',
                                                      })}
                                                    />
                                                  }{' '}
                                                  {ui.text($.peakRateLabel(g))}
                                                </span>
                                              ) : null}
                                            </div>
                                          ))}
                                        </div>
                                      ) : null}
                                      {section.groups.length === 0 ? (
                                        <span className="components-channels-available-channels-table__text-5">
                                          {'-'}
                                        </span>
                                      ) : null}
                                    </dd>
                                  }
                                </div>
                              }
                              {
                                <div className="components-channels-available-channels-table__panel-8">
                                  {
                                    <dt className="components-channels-available-channels-table__dt">
                                      {ui.text(ctx.props.columns.supportedModels)}
                                    </dt>
                                  }
                                  {
                                    <dd className="components-channels-available-channels-table__dd-2">
                                      {ui.list(section.supported_models, (m) => (
                                        <SupportedModelChip
                                          key={`mobile-${section.platform}-${m.name}`}
                                          {...ui.props({
                                            className:
                                              'components-channels-available-channels-table__supported-model-chip',
                                            model: m,
                                            pricingKeyPrefix: ctx.props.pricingKeyPrefix,
                                            noPricingLabel: ctx.props.noPricingLabel,
                                            showPlatform: false,
                                            platformHint: section.platform,
                                          })}
                                        />
                                      ))}
                                      {section.supported_models.length === 0 ? (
                                        <span className="components-channels-available-channels-table__text-5">
                                          {ui.text(ctx.props.noModelsLabel)}
                                        </span>
                                      ) : null}
                                    </dd>
                                  }
                                </div>
                              }
                            </dl>
                          }
                        </div>
                      ))}
                    </div>
                  }
                </section>
              ))
            )}
          </div>
        }
      </div>
    )
  },
)
