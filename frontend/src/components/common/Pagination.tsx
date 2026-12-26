import { createRef } from 'react'
import { LiquidButton, LiquidInput, LiquidSelect } from '@/components/liquid'
import { Pagination as LiquidPagination } from '@asukacc/liquid-sc/pagination'
import { computed, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { getConfiguredTablePageSizeOptions } from '@/utils/tablePreferences'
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

    const totalPages = computed(() => Math.max(1, Math.ceil(props.total / Math.max(1, props.pageSize))))

    const pageSizeSelectOptions = computed(() => {
      const options = Array.from(
        new Set([...props.pageSizeOptions, props.pageSize].filter(size => Number.isSafeInteger(size) && size > 0)),
      ).sort((a, b) => a - b)

      return options.map((size) => ({
        value: String(size),
        label: t('pagination.pageSize', { size }),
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

    const container = createRef<HTMLDivElement>()
    const resetVerticalScroll = () => {
      const list = container.current?.closest<HTMLElement>('.list-page')
      const body = Array.from(list?.children ?? []).find(
        (child) => child.classList.contains('list-page__body'),
      )
      if (!body) return
      body.scrollTop = 0
      const viewport = body.querySelector<HTMLElement>('.data-table__viewport, .table-wrapper')
      if (viewport) viewport.scrollTop = 0
      if (body.getBoundingClientRect().top < 0) body.scrollIntoView?.({ block: 'start', behavior: 'instant' })
    }

    const goToPage = (newPage: number) => {
      if (newPage >= 1 && newPage <= totalPages.value && newPage !== props.page) {
        resetVerticalScroll()
        emit('update:page', newPage)
      }
    }

    const handlePageSizeChange = (value: string | number | boolean | null) => {
      if (value === null || typeof value === 'boolean') return
      const newPageSize = Number(value)
      if (!pageSizeSelectOptions.value.some(option => Number(option.value) === newPageSize)) return
      if (newPageSize === props.pageSize) return
      resetVerticalScroll()
      setPersistedPageSize(newPageSize)
      emit('update:pageSize', newPageSize)
    }

    const submitJump = () => {
      const value = jumpPage.value.trim()
      if (!value) return
      const pageNum = Number(value)
      if (!Number.isSafeInteger(pageNum)) return
      const nextPage = Math.min(Math.max(pageNum, 1), totalPages.value)
      jumpPage.value = ''
      goToPage(nextPage)
    }

    return () => (
      <div className="list-pagination" ref={container}>
        <span className="list-pagination__total" aria-live="polite">
          {t('pagination.totalCount', { count: props.total })}
        </span>
        <div className="list-pagination__controls">
          {props.showPageSizeSelector && (
            <LiquidSelect label={t('pagination.perPage')} value={String(props.pageSize)}
              options={pageSizeSelectOptions.value} onChange={handlePageSizeChange} className="w-auto" />
          )}
          <LiquidPagination className="list-pagination__pages mx-0 w-auto" aria-label={t('common.pagination')}>
            <LiquidButton variant="ghost" size="icon-sm" type="button" aria-label={t('pagination.previous')}
              disabled={props.page <= 1} onClick={() => goToPage(props.page - 1)}>
              <Icon name="chevronLeft" size="sm" />
            </LiquidButton>
            {visiblePages.value.map((page, i) => typeof page === 'string'
              ? <span aria-hidden="true" key={`gap-${i}`} className="list-pagination__gap">…</span>
              : <LiquidButton key={page} type="button" size="icon-sm"
                  variant={props.page === page ? 'default' : 'ghost'}
                  aria-current={props.page === page ? 'page' : undefined}
                  aria-label={t('pagination.goToPage', { page })} className="list-pagination__number"
                  onClick={() => goToPage(page)}>{page}</LiquidButton>)}
            <span className="list-pagination__position" aria-current="page"
              aria-label={t('pagination.pageOf', { page: props.page, total: totalPages.value })}>
              {props.page} / {totalPages.value}
            </span>
            <LiquidButton variant="ghost" size="icon-sm" type="button" aria-label={t('pagination.next')}
              disabled={props.page >= totalPages.value} onClick={() => goToPage(props.page + 1)}>
              <Icon name="chevronRight" size="sm" />
            </LiquidButton>
          </LiquidPagination>
          {props.showJump && (
            <div className="list-pagination__jump">
              <LiquidInput type="number" className="w-20" min={1} max={totalPages.value}
                aria-label={t('pagination.jumpTo')} placeholder={t('pagination.jumpPlaceholder')}
                value={jumpPage.value} onChange={event => { jumpPage.value = event.currentTarget.value }}
                onKeyDown={event => {
                  if (event.key === 'Enter') {
                    event.preventDefault()
                    submitJump()
                  }
                }} />
              <LiquidButton type="button" size="sm" variant="outline" onClick={submitJump}>
                {t('pagination.jumpAction')}
              </LiquidButton>
            </div>
          )}
        </div>
      </div>
    )
  },
)
