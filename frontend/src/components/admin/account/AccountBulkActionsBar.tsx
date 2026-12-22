import { LiquidButton } from '@/components/liquid'
import { useI18n } from '@/i18n'

import * as ui from '@/ui/view'

export default ui.view(
  'AccountBulkActionsBar',
  ['selectedIds', 'totalResults', 'selectingAll', 'allResultsSelected'],
  [
    'onArchive',
    'onEditSelected',
    'onEditFiltered',
    'onClear',
    'onSelectPage',
    'onSelectAllResults',
    'onToggleSchedulable',
    'onResetStatus',
    'onRefreshToken',
    'onProbeUpstreamBilling',
  ],
  ['selectingAll', 'allResultsSelected'],
  (ctx) => {
    ctx.inputs<{
      selectedIds: string[]
      totalResults: number
      selectingAll: boolean
      allResultsSelected: boolean
    }>()

    ctx.emit

    const { t } = useI18n()

    const $ = ui.bindings({ t })
    return () => (
      <div className="admin-row justify-between">
        {
          <div className="components-admin-account-account-bulk-actions-bar__panel-2">
            {ctx.props.allResultsSelected ? (
              <span className="components-admin-account-account-bulk-actions-bar__text">
                {ui.text(
                  $.t('admin.accounts.bulkActions.selectedAll', {
                    count: ctx.props.selectedIds.length,
                  }),
                )}
              </span>
            ) : ctx.props.selectedIds.length > 0 ? (
              <span className="components-admin-account-account-bulk-actions-bar__text">
                {ui.text(
                  $.t('admin.accounts.bulkActions.selected', {
                    count: ctx.props.selectedIds.length,
                  }),
                )}
              </span>
            ) : (
              <span className="components-admin-account-account-bulk-actions-bar__text">
                {ui.text($.t('admin.accounts.bulkEdit.title'))}
              </span>
            )}
            {ctx.props.selectedIds.length > 0 ? (
              <LiquidButton
                {...ui.props({
                  variant: 'ghost',
                  onClick: () => {
                    ctx.emit('select-page')
                  },
                  className: 'components-admin-account-account-bulk-actions-bar__action',
                })}
              >
                {ui.text($.t('admin.accounts.bulkActions.selectCurrentPage'))}
              </LiquidButton>
            ) : null}
            {!ctx.props.allResultsSelected && ctx.props.totalResults > ctx.props.selectedIds.length ? (
              <>
                {ctx.props.selectedIds.length > 0 ? (
                  <span className="components-admin-account-account-bulk-actions-bar__text-2">{'•'}</span>
                ) : null}
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      disabled: ctx.props.selectingAll,
                      onClick: () => {
                        ctx.emit('select-all-results')
                      },
                      className: 'components-admin-account-account-bulk-actions-bar__action-2',
                    })}
                  >
                    {ui.text(
                      ctx.props.selectingAll
                        ? $.t('admin.accounts.bulkActions.selectingAll')
                        : $.t('admin.accounts.bulkActions.selectAllResults', {
                            count: ctx.props.totalResults,
                          }),
                    )}
                  </LiquidButton>
                }
              </>
            ) : null}
            {ctx.props.selectedIds.length > 0 ? (
              <>
                {<span className="components-admin-account-account-bulk-actions-bar__text-2">{'•'}</span>}
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      onClick: () => {
                        ctx.emit('clear')
                      },
                      className: 'components-admin-account-account-bulk-actions-bar__action',
                    })}
                  >
                    {ui.text($.t('admin.accounts.bulkActions.clear'))}
                  </LiquidButton>
                }
              </>
            ) : null}
          </div>
        }
        {
          <div className="components-admin-account-account-bulk-actions-bar__panel-3">
            {ctx.props.selectedIds.length > 0 ? (
              <>
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      size: 'sm',
                      onClick: () => {
                        ctx.emit('archive')
                      },
                      className: '',
                    })}
                  >
                    {ui.text($.t('admin.accounts.bulkActions.archive'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      size: 'sm',
                      onClick: () => {
                        ctx.emit('reset-status')
                      },
                      className: '',
                    })}
                  >
                    {ui.text($.t('admin.accounts.bulkActions.resetStatus'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      size: 'sm',
                      onClick: () => {
                        ctx.emit('refresh-token')
                      },
                      className: '',
                    })}
                  >
                    {ui.text($.t('admin.accounts.bulkActions.refreshToken'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      size: 'sm',
                      onClick: () => {
                        ctx.emit('probe-upstream-billing')
                      },
                      className: '',
                    })}
                  >
                    {ui.text($.t('admin.accounts.bulkActions.probeUpstreamBilling'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      onClick: () => {
                        ctx.emit('toggle-schedulable', true)
                      },
                      size: 'sm',
                      className: 'text-success hover:text-success',
                    })}
                  >
                    {ui.text($.t('admin.accounts.bulkActions.enableScheduling'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      onClick: () => {
                        ctx.emit('toggle-schedulable', false)
                      },
                      size: 'sm',
                      className: 'text-warning hover:text-warning',
                    })}
                  >
                    {ui.text($.t('admin.accounts.bulkActions.disableScheduling'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      size: 'sm',
                      onClick: () => {
                        ctx.emit('edit-selected')
                      },
                      className: '',
                    })}
                  >
                    {ui.text($.t('admin.accounts.bulkActions.edit'))}
                  </LiquidButton>
                }
              </>
            ) : null}
            {
              <LiquidButton
                {...ui.props({
                  size: 'sm',
                  onClick: () => {
                    ctx.emit('edit-filtered')
                  },
                  className: '',
                })}
              >
                {ui.text($.t('admin.accounts.bulkEdit.submit'))}
              </LiquidButton>
            }
          </div>
        }
      </div>
    )
  },
)
