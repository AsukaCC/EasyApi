import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import type { UserDashboardStats as UserStatsType } from '@/api/usage'
import { formatPoints } from '@/utils/format'
import './UserDashboardStats.css'

import * as ui from '@/ui/view'

export default ui.view('UserDashboardStats', ['stats', 'balance', 'isSimple'], [], ['isSimple'], (ctx) => {
  ctx.inputs<{
    stats: UserStatsType
    balance: number
    isSimple: boolean
  }>()
  const { t } = useI18n()

  const formatNumber = (n: number) => n.toLocaleString()
  const formatTokens = (value: number) => {
    if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(1)}M`
    if (value >= 1000) return `${(value / 1000).toFixed(1)}K`
    return value.toString()
  }

  const $ = ui.bindings({ t, formatPoints, formatNumber, formatTokens })
  return () => (
    <>
      {
        <div data-s-0c075d535="" className="stat-grid">
          {!ctx.props.isSimple ? (
            <div data-s-0c075d535="" className="stat-card card">
              {
                <div data-s-0c075d535="" className="stat-card__row">
                  {
                    <div data-s-0c075d535="" className="stat-card__icon stat-card__icon--balance">
                      {
                        <svg data-s-0c075d535="" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                          {
                            <path
                              {...ui.dom({
                                'data-s-0c075d535': '',
                                strokeLinecap: 'round',
                                strokeLinejoin: 'round',
                                strokeWidth: '2',
                                d: 'M2.25 18.75a60.07 60.07 0 0115.797 2.101c.727.198 1.453-.342 1.453-1.096V18.75M3.75 4.5v.75A.75.75 0 013 6h-.75m0 0v-.375c0-.621.504-1.125 1.125-1.125H20.25M2.25 6v9m18-10.5v.75c0 .414.336.75.75.75h.75m-1.5-1.5h.375c.621 0 1.125.504 1.125 1.125v9.75c0 .621-.504 1.125-1.125 1.125h-.375m1.5-1.5H21a.75.75 0 00-.75.75v.75m0 0H3.75m0 0h-.375a1.125 1.125 0 01-1.125-1.125V15m1.5 1.5v-.75A.75.75 0 003 15h-.75M15 10.5a3 3 0 11-6 0 3 3 0 016 0zm3 0h.008v.008H18V10.5zm-12 0h.008v.008H6V10.5z',
                              })}
                            />
                          }
                        </svg>
                      }
                    </div>
                  }
                  {
                    <div data-s-0c075d535="">
                      {
                        <p data-s-0c075d535="" className="stat-card__label">
                          {ui.text($.t('dashboard.balance'))}
                        </p>
                      }
                      {
                        <p data-s-0c075d535="" className="stat-card__value">
                          {ui.text($.formatPoints(ctx.props.balance))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          ) : null}
          {
            <div data-s-0c075d535="" className="stat-card card">
              {
                <div data-s-0c075d535="" className="stat-card__row">
                  {
                    <div data-s-0c075d535="" className="stat-card__icon stat-card__icon--keys">
                      {
                        <Icon
                          {...ui.props({ 'data-s-0c075d535': '', name: 'key', size: 'md', strokeWidth: 2 })}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-0c075d535="">
                      {
                        <p data-s-0c075d535="" className="stat-card__label">
                          {ui.text($.t('dashboard.apiKeys'))}
                        </p>
                      }
                      {
                        <p data-s-0c075d535="" className="stat-card__value">
                          {ui.text(ctx.props.stats?.total_api_keys || 0)}
                        </p>
                      }
                      {
                        <p data-s-0c075d535="" className="stat-card__hint">
                          {ui.text(ctx.props.stats?.active_api_keys || 0)} {ui.text($.t('common.active'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          }
          {
            <div data-s-0c075d535="" className="stat-card card">
              {
                <div data-s-0c075d535="" className="stat-card__row">
                  {
                    <div data-s-0c075d535="" className="stat-card__icon stat-card__icon--bolt">
                      {
                        <Icon
                          {...ui.props({ 'data-s-0c075d535': '', name: 'bolt', size: 'md', strokeWidth: 2 })}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-0c075d535="">
                      {
                        <p data-s-0c075d535="" className="stat-card__label">
                          {ui.text($.t('dashboard.concurrency'))}
                        </p>
                      }
                      {
                        <p data-s-0c075d535="" className="stat-card__value">
                          {ui.text($.formatNumber(ctx.props.stats?.current_concurrency || 0))}
                          {' / '}
                          {ui.text($.formatNumber(ctx.props.stats?.concurrency || 0))}
                        </p>
                      }
                      {
                        <p data-s-0c075d535="" className="stat-card__hint">
                          {ui.text($.t('dashboard.concurrencyUsage'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          }
        </div>
      }
      {
        <div data-s-0c075d535="" className="stat-grid">
          {
            <div data-s-0c075d535="" className="stat-card card">
              {
                <div data-s-0c075d535="" className="stat-card__row">
                  {
                    <div data-s-0c075d535="" className="stat-card__icon stat-card__icon--cube">
                      {
                        <Icon
                          {...ui.props({ 'data-s-0c075d535': '', name: 'cube', size: 'md', strokeWidth: 2 })}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-0c075d535="">
                      {
                        <p data-s-0c075d535="" className="stat-card__label">
                          {ui.text($.t('dashboard.todayTokens'))}
                        </p>
                      }
                      {
                        <p data-s-0c075d535="" className="stat-card__value">
                          {ui.text($.formatTokens(ctx.props.stats?.today_tokens || 0))}
                        </p>
                      }
                      {
                        <p data-s-0c075d535="" className="stat-card__hint">
                          {ui.text($.t('dashboard.input'))}
                          {': '}
                          {ui.text($.formatTokens(ctx.props.stats?.today_input_tokens || 0))}
                          {' / '}
                          {ui.text($.t('dashboard.output'))}
                          {': '}
                          {ui.text($.formatTokens(ctx.props.stats?.today_output_tokens || 0))}
                          {' / '}
                          {ui.text($.t('dashboard.cache'))}
                          {': '}
                          {ui.text(
                            $.formatTokens(
                              (ctx.props.stats?.today_cache_creation_tokens || 0) +
                                (ctx.props.stats?.today_cache_read_tokens || 0),
                            ),
                          )}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          }
          {
            <div data-s-0c075d535="" className="stat-card card">
              {
                <div data-s-0c075d535="" className="stat-card__row">
                  {
                    <div data-s-0c075d535="" className="stat-card__icon stat-card__icon--data">
                      {
                        <Icon
                          {...ui.props({
                            'data-s-0c075d535': '',
                            name: 'database',
                            size: 'md',
                            strokeWidth: 2,
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-0c075d535="">
                      {
                        <p data-s-0c075d535="" className="stat-card__label">
                          {ui.text($.t('dashboard.totalTokens'))}
                        </p>
                      }
                      {
                        <p data-s-0c075d535="" className="stat-card__value">
                          {ui.text($.formatTokens(ctx.props.stats?.total_tokens || 0))}
                        </p>
                      }
                      {
                        <p data-s-0c075d535="" className="stat-card__hint">
                          {ui.text($.t('dashboard.input'))}
                          {': '}
                          {ui.text($.formatTokens(ctx.props.stats?.total_input_tokens || 0))}
                          {' / '}
                          {ui.text($.t('dashboard.output'))}
                          {': '}
                          {ui.text($.formatTokens(ctx.props.stats?.total_output_tokens || 0))}
                          {' / '}
                          {ui.text($.t('dashboard.cache'))}
                          {': '}
                          {ui.text(
                            $.formatTokens(
                              (ctx.props.stats?.total_cache_creation_tokens || 0) +
                                (ctx.props.stats?.total_cache_read_tokens || 0),
                            ),
                          )}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          }
          {
            <div data-s-0c075d535="" className="stat-card card">
              {
                <div data-s-0c075d535="" className="stat-card__row">
                  {
                    <div data-s-0c075d535="" className="stat-card__icon stat-card__icon--bolt">
                      {
                        <Icon
                          {...ui.props({ 'data-s-0c075d535': '', name: 'bolt', size: 'md', strokeWidth: 2 })}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-0c075d535="" className="stat-card__metrics">
                      {
                        <p data-s-0c075d535="" className="stat-card__label">
                          {ui.text($.t('dashboard.performance'))}
                        </p>
                      }
                      {
                        <div data-s-0c075d535="" className="stat-card__metric">
                          {
                            <p data-s-0c075d535="" className="stat-card__value">
                              {ui.text($.formatTokens(ctx.props.stats?.rpm || 0))}
                            </p>
                          }
                          {
                            <span data-s-0c075d535="" className="stat-card__hint">
                              {'RPM'}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div data-s-0c075d535="" className="stat-card__metric">
                          {
                            <p data-s-0c075d535="" className="stat-card__value">
                              {ui.text($.formatTokens(ctx.props.stats?.tpm || 0))}
                            </p>
                          }
                          {
                            <span data-s-0c075d535="" className="stat-card__hint">
                              {'TPM'}
                            </span>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          }
        </div>
      }
    </>
  )
})
