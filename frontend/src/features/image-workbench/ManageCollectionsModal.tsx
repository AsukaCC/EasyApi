import { LiquidButton } from '@/components/liquid'
import { ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
import type { FavoriteCollection } from './favorites'
import './ManageCollectionsModal.css'

import * as ui from '@/ui/view'

export default ui.view(
  'ManageCollectionsModal',
  ['show', 'collections', 'defaultFavoriteCollectionId'],
  ['onClose', 'onCreate', 'onRename', 'onRemove', 'onSetDefault'],
  ['show'],
  (ctx) => {
    const props = ctx.inputs<{
      show: boolean
      collections: FavoriteCollection[]
      defaultFavoriteCollectionId: string | null
    }>()

    const emit = ctx.events<{
      close: []
      create: [name: string]
      rename: [id: string, name: string]
      remove: [id: string]
      setDefault: [id: string]
    }>()

    const { t } = useI18n()
    const draft = ref('')
    const editingId = ref<string | null>(null)
    const editingName = ref('')

    watch(
      () => props.show,
      (open) => {
        if (!open) return
        draft.value = ''
        editingId.value = null
        editingName.value = ''
      },
    )

    function startRename(collection: FavoriteCollection) {
      editingId.value = collection.id
      editingName.value = collection.name
    }

    function confirmRename() {
      if (editingId.value && editingName.value.trim())
        emit('rename', editingId.value, editingName.value.trim())
      cancelRename()
    }

    function cancelRename() {
      editingId.value = null
      editingName.value = ''
    }

    function create() {
      if (!draft.value.trim()) return
      emit('create', draft.value)
      draft.value = ''
    }

    const $ = ui.bindings({
      t,
      emit,
      confirmRename,
      cancelRename,
      editingName,
      editingId,
      startRename,
      create,
      draft,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          'data-s-90939aaa7': '',
          show: ctx.props.show,
          title: $.t('imageWorkbench.manageCollections'),
          width: 'normal',
          closeOnClickOutside: true,
          zIndex: 60,
          onClose: () => {
            $.emit('close')
          },
        })}
      >
        {
          <p data-s-90939aaa7="" className="input-hint">
            {ui.text($.t('imageWorkbench.manageCollectionsHint'))}
          </p>
        }
        {
          <ul data-s-90939aaa7="" className="collection-list">
            {ui.list(ctx.props.collections, (collection) => (
              <li key={collection.id} data-s-90939aaa7="" className="collection-list__item">
                {$.editingId === collection.id ? (
                  <input
                    {...ui.dom(
                      {
                        'data-s-90939aaa7': '',
                        className: 'input',
                        maxLength: '60',
                        onKeyDown: ui.chain(
                          ui.event(['enter', 'prevent'], $.confirmRename),
                          ui.event(['esc', 'prevent'], $.cancelRename),
                        ),
                        onBlur: $.confirmRename,
                      },
                      ui.control(
                        'input',
                        '',
                        $.editingName,
                        ($next: any) => {
                          $.editingName = $next
                        },
                        [],
                        undefined,
                      ),
                    )}
                  />
                ) : (
                  <span data-s-90939aaa7="">{ui.text(collection.name)}</span>
                )}
                {
                  <div data-s-90939aaa7="" className="collection-list__actions">
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-90939aaa7': '',
                          variant: 'ghost',
                          type: 'button',
                          className: {
                            active: collection.id === ctx.props.defaultFavoriteCollectionId,
                          },
                          title: $.t('imageWorkbench.setDefaultCollection'),
                          onClick: () => {
                            $.emit('setDefault', collection.id)
                          },
                        })}
                      >
                        {<Icon {...ui.props({ 'data-s-90939aaa7': '', name: 'star', size: 'xs' })} />}
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-90939aaa7': '',
                          variant: 'ghost',
                          type: 'button',
                          title: $.t('common.edit'),
                          onClick: () => {
                            $.startRename(collection)
                          },
                        })}
                      >
                        {<Icon {...ui.props({ 'data-s-90939aaa7': '', name: 'edit', size: 'xs' })} />}
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-90939aaa7': '',
                          variant: 'ghost',
                          type: 'button',
                          disabled: ctx.props.collections.length <= 1,
                          title: $.t('common.delete'),
                          onClick: () => {
                            $.emit('remove', collection.id)
                          },
                        })}
                      >
                        {<Icon {...ui.props({ 'data-s-90939aaa7': '', name: 'trash', size: 'xs' })} />}
                      </LiquidButton>
                    }
                  </div>
                }
              </li>
            ))}
          </ul>
        }
        {
          <div data-s-90939aaa7="" className="collection-create">
            {
              <input
                {...ui.dom(
                  {
                    'data-s-90939aaa7': '',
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
                  'data-s-90939aaa7': '',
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
