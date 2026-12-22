import { LiquidButton, LiquidInput } from '@/components/liquid'
import { useI18n } from '@/i18n'
import { createStableObjectKeyResolver } from '@/utils/stableObjectKey'
import HeaderOverrideJsonTools from './HeaderOverrideJsonTools'
import type { HeaderOverrideRow } from './credentialsBuilder'

import * as ui from '@/ui/view'

export default ui.view('HeaderOverrideEditor', ['rows'], ['onUpdateRows'], [], (ctx) => {
  const props = ctx.inputs<{
    rows: HeaderOverrideRow[]
  }>()

  const emit = ctx.events<{
    (e: 'update:rows', rows: HeaderOverrideRow[]): void
  }>()

  const { t } = useI18n()

  const getHeaderOverrideRowKey = createStableObjectKeyResolver<HeaderOverrideRow>('header-override-row')

  const addRow = () => {
    emit('update:rows', [...props.rows, { name: '', value: '' }])
  }

  const removeRow = (index: number) => {
    emit(
      'update:rows',
      props.rows.filter((_, i) => i !== index),
    )
  }

  const $ = ui.bindings({ getHeaderOverrideRowKey, t, removeRow, addRow, emit })
  return () => (
    <>
      {ctx.props.rows.length > 0 ? (
        <div className="components-account-header-override-editor__panel">
          {ui.list(ctx.props.rows, (row, index) => (
            <div
              key={$.getHeaderOverrideRowKey(row)}
              className="components-account-header-override-editor__panel-2"
            >
              {
                <LiquidInput
                  {...ui.dom(
                    {
                      type: 'text',
                      className: 'components-account-header-override-editor__field input',
                      placeholder: $.t('admin.accounts.headerOverride.namePlaceholder'),
                    },
                    ui.control(
                      'input',
                      'text',
                      row.name,
                      ($next: any) => {
                        row.name = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
              {
                <LiquidInput
                  {...ui.dom(
                    {
                      type: 'text',
                      className: 'components-account-header-override-editor__field input',
                      placeholder: $.t('admin.accounts.headerOverride.valuePlaceholder'),
                    },
                    ui.control(
                      'input',
                      'text',
                      row.value,
                      ($next: any) => {
                        row.value = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'ghost',
                    type: 'button',
                    className: 'components-account-header-override-editor__action',
                    onClick: () => {
                      $.removeRow(index)
                    },
                  })}
                >
                  {
                    <svg
                      className="components-account-header-override-editor__icon"
                      fill="none"
                      viewBox="0 0 24 24"
                      stroke="currentColor"
                    >
                      {
                        <path
                          {...ui.dom({
                            strokeLinecap: 'round',
                            strokeLinejoin: 'round',
                            strokeWidth: '2',
                            d: 'M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16',
                          })}
                        />
                      }
                    </svg>
                  }
                </LiquidButton>
              }
            </div>
          ))}
        </div>
      ) : null}
      {
        <LiquidButton
          {...ui.props({
            variant: 'ghost',
            type: 'button',
            className: 'components-account-header-override-editor__action-2',
            onClick: $.addRow,
          })}
        >
          {
            <svg
              className="components-account-header-override-editor__icon-2"
              fill="none"
              viewBox="0 0 24 24"
              stroke="currentColor"
            >
              {
                <path
                  {...ui.dom({
                    strokeLinecap: 'round',
                    strokeLinejoin: 'round',
                    strokeWidth: '2',
                    d: 'M12 4v16m8-8H4',
                  })}
                />
              }
            </svg>
          }{' '}
          {ui.text($.t('admin.accounts.headerOverride.addRow'))}
        </LiquidButton>
      }
      {
        <div className="components-account-header-override-editor__panel-3">
          {
            <HeaderOverrideJsonTools
              {...ui.props({
                rows: ctx.props.rows,
                onUpdateRows: ($event: any) => {
                  $.emit('update:rows', $event)
                },
              })}
            />
          }
        </div>
      }
      {
        <p className="components-account-header-override-editor__description">
          {ui.text($.t('admin.accounts.headerOverride.emptyValueHint'))}
        </p>
      }
    </>
  )
})
