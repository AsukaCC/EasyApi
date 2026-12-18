import { LiquidButton } from '@/components/liquid'
import { ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import type { FavoriteCollection } from './favorites'
import './FavoritePickerModal.css'

import * as ui from '@/ui/view'

export default ui.view(
  'FavoritePickerModal',
  ['show', 'collections', 'initialIds'],
  ['onClose', 'onCreate', 'onConfirm'],
  ['show'],
  (ctx) => {
    const props = ctx.inputs<{
      show: boolean
      collections: FavoriteCollection[]
      initialIds: string[]
    }>()

    const emit = ctx.events<{
      close: []
      create: [name: string]
      confirm: [ids: string[]]
    }>()

    const { t } = useI18n()
    const draft = ref('')
    const checkedIds = ref<string[]>([])
    const idsAtOpen = ref<string[]>([])

    watch(
      () => props.show,
      (open) => {
        if (!open) return
        draft.value = ''
        checkedIds.value = [...props.initialIds]
        idsAtOpen.value = props.collections.map((collection) => collection.id)
      },
    )

    watch(
      () => props.collections.map((collection) => collection.id).join(','),
      () => {
        if (!props.show) return
        for (const collection of props.collections) {
          if (!idsAtOpen.value.includes(collection.id) && !checkedIds.value.includes(collection.id)) {
            checkedIds.value.push(collection.id)
          }
        }
      },
    )

    function create() {
      if (!draft.value.trim()) return
      emit('create', draft.value)
      draft.value = ''
    }

    function confirm() {
      emit('confirm', [...checkedIds.value])
    }

    const $ = ui.bindings({ t, emit, confirm, checkedIds, create, draft })
    return () => (
      <BaseDialog
        {...ui.props({
          'data-s-11a837f9a': '',
          show: ctx.props.show,
          title: $.t('imageWorkbench.saveToCollection'),
          width: 'normal',
          closeOnClickOutside: true,
          zIndex: 60,
          onClose: () => {
            $.emit('close')
          },
          slots: {
            footer: () => (
              <>
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-11a837f9a': '',
                      variant: 'outline',
                      type: 'button',
                      className: 'btn btn-secondary',
                      onClick: () => {
                        $.emit('close')
                      },
                    })}
                  >
                    {ui.text($.t('common.cancel'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-11a837f9a': '',
                      type: 'button',
                      className: 'btn btn-primary',
                      onClick: $.confirm,
                    })}
                  >
                    {ui.text($.t('common.confirm'))}
                  </LiquidButton>
                }
              </>
            ),
          },
        })}
      >
        {
          <p data-s-11a837f9a="" className="input-hint">
            {ui.text($.t('imageWorkbench.saveToCollectionHint'))}
          </p>
        }
        {
          <ul data-s-11a837f9a="" className="collection-list">
            {ui.list(ctx.props.collections, (collection) => (
              <li key={collection.id} data-s-11a837f9a="">
                {
                  <label data-s-11a837f9a="" className="collection-check">
                    {
                      <input
                        {...ui.dom(
                          { 'data-s-11a837f9a': '', type: 'checkbox', value: collection.id },
                          ui.control(
                            'input',
                            'checkbox',
                            $.checkedIds,
                            ($next: any) => {
                              $.checkedIds = $next
                            },
                            [],
                            collection.id,
                          ),
                        )}
                      />
                    }
                    {<span data-s-11a837f9a="">{ui.text(collection.name)}</span>}
                  </label>
                }
              </li>
            ))}
          </ul>
        }
        {
          <div data-s-11a837f9a="" className="collection-create">
            {
              <input
                {...ui.dom(
                  {
                    'data-s-11a837f9a': '',
                    className: 'input',
                    placeholder: $.t('imageWorkbench.newCollectionPlaceholder'),
                    onKeyDown: ui.event(['enter', 'prevent'], $.create),
                  },
                  ui.control(
                    'input',
                    '',
                    $.draft,
                    ($next: any) => {
                      $.draft = $next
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
                  'data-s-11a837f9a': '',
                  variant: 'outline',
                  type: 'button',
                  className: 'btn btn-secondary',
                  disabled: !$.draft.trim(),
                  onClick: $.create,
                })}
              >
                {ui.text($.t('common.create'))}
              </LiquidButton>
            }
          </div>
        }
      </BaseDialog>
    )
  },
)
