import { LiquidButton, LiquidInput, LiquidSelect } from '@/components/liquid'
import { Pagination as LiquidPagination } from '@asukacc/liquid-sc/pagination'
import { computed, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { getConfiguredTablePageSizeOptions, normalizeTablePageSize } from '@/utils/tablePreferences'
import { setPersistedPageSize } from '@/composables/usePersistedPageSize'
import './Pagination.css'

import * as ui from '@/ui/view'

export default ui.view(
  'Pagination',
  ['total', 'page', 'pageSize', 'pageSizeOptions', 'showPageSizeSelector', 'showJump'],
  ['onUpdatePage', 'onUpdatePageSize'],
  [],
  (ctx) => {
    const { t } = useI18n()

    interface Props {
      total: number
      page: number
      pageSize: number
      pageSizeOptions?: number[]
      showPageSizeSelector?: boolean
      showJump?: boolean
    }

    interface Emits {
      (e: 'update:page', page: number): void
      (e: 'update:pageSize', pageSize: number): void
    }

    const props = ctx.defaults<Props>({
      pageSizeOptions: () => getConfiguredTablePageSizeOptions(),
      showPageSizeSelector: true,
      showJump: false,
    })

    const emit = ctx.events<Emits>()

    const totalPages = computed(() => Math.ceil(props.total / props.pageSize))

    const fromItem = computed(() => {
      if (props.total === 0) return 0
      return (props.page - 1) * props.pageSize + 1
    })

    const toItem = computed(() => {
      const to = props.page * props.pageSize
      return to > props.total ? props.total : to
    })

    const pageSizeSelectOptions = computed(() => {
      const options = Array.from(
        new Set([...getConfiguredTablePageSizeOptions(), normalizeTablePageSize(props.pageSize)]),
      ).sort((a, b) => a - b)

      return options.map((size) => ({
        value: String(size),
        label: String(size),
      }))
    })

    const jumpPage = ref('')

    const visiblePages = computed(() => {
      const pages: (number | string)[] = []
      const maxVisible = 7
      const total = totalPages.value

      if (total <= maxVisible) {
        // Show all pages if total is small
        for (let i = 1; i <= total; i++) {
          pages.push(i)
        }
      } else {
        // Always show first page
        pages.push(1)

        const start = Math.max(2, props.page - 2)
        const end = Math.min(total - 1, props.page + 2)

        // Add ellipsis before if needed
        if (start > 2) {
          pages.push('...')
        }

        // Add middle pages
        for (let i = start; i <= end; i++) {
          pages.push(i)
        }

        // Add ellipsis after if needed
        if (end < total - 1) {
          pages.push('...')
        }

        // Always show last page
        pages.push(total)
      }

      return pages
    })

    const goToPage = (newPage: number) => {
      if (newPage >= 1 && newPage <= totalPages.value && newPage !== props.page) {
        emit('update:page', newPage)
      }
    }

    const handlePageSizeChange = (value: string | number | boolean | null) => {
      if (value === null || typeof value === 'boolean') return
      const newPageSize = normalizeTablePageSize(typeof value === 'string' ? parseInt(value, 10) : value)
      setPersistedPageSize(newPageSize)
      emit('update:pageSize', newPageSize)
    }

    const submitJump = () => {
      const value = jumpPage.value.trim()
      if (!value) return
      const pageNum = Number.parseInt(value, 10)
      if (Number.isNaN(pageNum)) return
      const nextPage = Math.min(Math.max(pageNum, 1), totalPages.value)
      jumpPage.value = ''
      goToPage(nextPage)
    }

    const $ = ui.bindings({
      goToPage,
      t,
      totalPages,
      fromItem,
      toItem,
      pageSizeSelectOptions,
      handlePageSizeChange,
      submitJump,
      jumpPage,
      visiblePages,
    })
    return () => (
      <div data-s-362b4cd6a="" className="components-common-pagination__panel">
        {
          <div data-s-362b4cd6a="" className="components-common-pagination__panel-2">
            {
              <LiquidButton
                {...ui.props({
                  'data-s-362b4cd6a': '',
                  variant: 'ghost',
                  onClick: () => {
                    $.goToPage(ctx.props.page - 1)
                  },
                  disabled: ctx.props.page === 1,
                  className: 'components-common-pagination__action',
                })}
              >
                {ui.text($.t('pagination.previous'))}
              </LiquidButton>
            }
            {
              <span data-s-362b4cd6a="" className="components-common-pagination__text">
                {ui.text(
                  $.t('pagination.pageOf', {
                    page: ctx.props.page,
                    total: $.totalPages,
                  }),
                )}
              </span>
            }
            {
              <LiquidButton
                {...ui.props({
                  'data-s-362b4cd6a': '',
                  variant: 'ghost',
                  onClick: () => {
                    $.goToPage(ctx.props.page + 1)
                  },
                  disabled: ctx.props.page === $.totalPages,
                  className: 'components-common-pagination__action-2',
                })}
              >
                {ui.text($.t('pagination.next'))}
              </LiquidButton>
            }
          </div>
        }
        {
          <div data-s-362b4cd6a="" className="components-common-pagination__panel-3">
            {
              <div data-s-362b4cd6a="" className="components-common-pagination__panel-4">
                {
                  <p data-s-362b4cd6a="" className="components-common-pagination__text">
                    {ui.text($.t('pagination.showing'))}{' '}
                    {
                      <span data-s-362b4cd6a="" className="components-common-pagination__text-2">
                        {ui.text($.fromItem)}
                      </span>
                    }{' '}
                    {ui.text($.t('pagination.to'))}{' '}
                    {
                      <span data-s-362b4cd6a="" className="components-common-pagination__text-2">
                        {ui.text($.toItem)}
                      </span>
                    }{' '}
                    {ui.text($.t('pagination.of'))}{' '}
                    {
                      <span data-s-362b4cd6a="" className="components-common-pagination__text-2">
                        {ui.text(ctx.props.total)}
                      </span>
                    }{' '}
                    {ui.text($.t('pagination.results'))}
                  </p>
                }
                {ctx.props.showPageSizeSelector ? (
                  <div data-s-362b4cd6a="" className="components-common-pagination__panel-5">
                    {
                      <span data-s-362b4cd6a="" className="components-common-pagination__text">
                        {ui.text($.t('pagination.perPage'))}
                        {':'}
                      </span>
                    }
                    {
                      <div
                        data-s-362b4cd6a=""
                        className="components-common-pagination__panel-6 page-size-select"
                      >
                        {
                          <LiquidSelect
                            label={$.t('pagination.perPage')}
                            value={String(ctx.props.pageSize)}
                            options={$.pageSizeSelectOptions}
                            onChange={$.handlePageSizeChange}
                          />
                        }
                      </div>
                    }
                  </div>
                ) : null}
                {ctx.props.showJump ? (
                  <div data-s-362b4cd6a="" className="components-common-pagination__panel-5">
                    {
                      <span data-s-362b4cd6a="" className="components-common-pagination__text">
                        {ui.text($.t('pagination.jumpTo'))}
                      </span>
                    }
                    {
                      <LiquidInput
                        {...ui.dom(
                          {
                            'data-s-362b4cd6a': '',
                            type: 'number',
                            min: '1',
                            max: $.totalPages,
                            className: 'components-common-pagination__field input',
                            placeholder: $.t('pagination.jumpPlaceholder'),
                            onKeyUp: ui.event(['enter'], $.submitJump),
                          },
                          ui.control(
                            'input',
                            'number',
                            $.jumpPage,
                            ($next: any) => {
                              $.jumpPage = $next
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
                          'data-s-362b4cd6a': '',
                          variant: 'ghost',
                          size: 'sm',
                          type: 'button',
                          className: '',
                          onClick: $.submitJump,
                        })}
                      >
                        {ui.text($.t('pagination.jumpAction'))}
                      </LiquidButton>
                    }
                  </div>
                ) : null}
              </div>
            }
            {
              <LiquidPagination
                {...ui.dom({
                  'data-s-362b4cd6a': '',
                  className: 'components-common-pagination__navigation mx-0 w-auto',
                  'aria-label': $.t('common.pagination'),
                })}
              >
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-362b4cd6a': '',
                      variant: 'ghost',
                      onClick: () => {
                        $.goToPage(ctx.props.page - 1)
                      },
                      disabled: ctx.props.page === 1,
                      className: 'components-common-pagination__action-3',
                      'aria-label': $.t('pagination.previous'),
                    })}
                  >
                    {<Icon {...ui.props({ 'data-s-362b4cd6a': '', name: 'chevronLeft', size: 'md' })} />}
                  </LiquidButton>
                }
                {ui.list($.visiblePages, (pageNum, index) => (
                  <LiquidButton
                    variant="ghost"
                    key={`${pageNum}-${index}`}
                    {...ui.dom({
                      'data-s-362b4cd6a': '',
                      onClick: () => {
                        typeof pageNum === 'number' && $.goToPage(pageNum)
                      },
                      disabled: typeof pageNum !== 'number',
                      className: [
                        'components-common-pagination__action-5',
                        pageNum === ctx.props.page
                          ? 'components-common-pagination__action-6'
                          : 'components-common-pagination__action-7',
                        typeof pageNum !== 'number' && 'components-common-pagination__action-8',
                      ],
                      'aria-label':
                        typeof pageNum === 'number'
                          ? $.t('pagination.goToPage', {
                              page: pageNum,
                            })
                          : undefined,
                      'aria-current': pageNum === ctx.props.page ? 'page' : undefined,
                    })}
                  >
                    {ui.text(pageNum)}
                  </LiquidButton>
                ))}
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-362b4cd6a': '',
                      variant: 'ghost',
                      onClick: () => {
                        $.goToPage(ctx.props.page + 1)
                      },
                      disabled: ctx.props.page === $.totalPages,
                      className: 'components-common-pagination__action-4',
                      'aria-label': $.t('pagination.next'),
                    })}
                  >
                    {<Icon {...ui.props({ 'data-s-362b4cd6a': '', name: 'chevronRight', size: 'md' })} />}
                  </LiquidButton>
                }
              </LiquidPagination>
            }
          </div>
        }
      </div>
    )
  },
)
