import { computed, ref, onMounted, onUnmounted, watch, nextTick } from '@/ui/state'
import { usePageLoading } from '@/composables/usePageLoading'
import { useVirtualizer, observeElementRect as observeElementRectDefault } from '@/ui/virtual'
import { useI18n } from '@/i18n'
import type { Column } from './types'
import Icon from '@/components/icons/Icon'
import './DataTable.css'

import * as ui from '@/ui/view'

export default ui.view(
  'DataTable',
  [
    'columns',
    'data',
    'sorting',
    'loading',
    'stickyFirstColumn',
    'stickyActionsColumn',
    'expandableActions',
    'actionsCount',
    'rowKey',
    'defaultSortKey',
    'defaultSortOrder',
    'sortStorageKey',
    'resizableColumns',
    'columnWidthStorageKey',
    'minColumnWidth',
    'serverSideSort',
    'clickableRows',
    'estimateRowHeight',
    'overscan',
    'virtualizeThreshold',
    'selectable',
    'selectedKeys',
    'selectionLabel',
  ],
  ['onSort', 'onRowClick', 'onUpdateSelectedKeys', 'onSelectionChange'],
  ['sorting', 'clickableRows'],
  (ctx) => {
    const { t } = useI18n()

    const desktopViewportQuery = '(min-width: 768px)'
    const isDesktopViewport = ref(
      typeof window === 'undefined' ? true : window.matchMedia(desktopViewportQuery).matches,
    )

    const emit = ctx.events<{
      sort: [key: string, order: 'asc' | 'desc']
      rowClick: [row: any]
      'update:selectedKeys': [keys: Array<string | number>]
      selectionChange: [keys: Array<string | number>]
    }>()

    // 表格容器引用
    const tableWrapperRef = ref<HTMLElement | null>(null)
    const isScrollable = ref(false)
    const actionsColumnNeedsExpanding = ref(false)

    // --- 虚拟滚动「整表空白」根治 ---
    // 根因:本组件根 .table-wrapper 为 flex:1 / min-h-0,高度由父级 flex 链决定。@tanstack 虚拟化器
    // 仅在 observeElementRect 回调里写 scrollRect;一旦该回调读到 0 高度(加载瞬间 flex 未结算,或
    // 滚动中动态行高校正触发的 reflow),scrollRect 被钉死为 0 → calculateRange 返回 null → 整表空白。
    // 对策(见下方 virtualizer 选项):
    //   1) 覆写 observeElementRect,直接丢弃 height<=0 的读数,scrollRect 永不被钉成 0;
    //   2) initialRect 给一屏兜底高度,首个有效读数到来前也有行可渲染,绝不空白。
    // 兜底高度:表格区域大致 = 视口高度 - 顶栏/外边距/筛选/分页 ≈ 320px
    const estimatedViewportHeight = () => {
      if (typeof window === 'undefined') return 600
      return Math.max(window.innerHeight - 320, 400)
    }

    // 覆写默认 observeElementRect:过滤掉 0 高度读数(根治整表空白的关键)
    const observeElementRectNonZero = (
      instance: any,
      cb: (rect: { width: number; height: number }) => void,
    ) =>
      observeElementRectDefault(instance, (rect) => {
        if (rect.height > 0) cb(rect)
      })

    // 检查是否可滚动
    const checkScrollable = () => {
      if (tableWrapperRef.value) {
        isScrollable.value = tableWrapperRef.value.scrollWidth > tableWrapperRef.value.clientWidth
      }
    }

    // 检查操作列是否需要展开
    const checkActionsColumnWidth = () => {
      if (!props.expandableActions) {
        actionsColumnNeedsExpanding.value = false
        actionsExpanded.value = false
        return
      }
      if (!tableWrapperRef.value) return

      // 查找第一行的操作列单元格
      const firstActionCell = tableWrapperRef.value.querySelector('tbody tr:first-child td:last-child')
      if (!firstActionCell) return

      // 查找操作列内容的容器div
      const actionsContainer = firstActionCell.querySelector('div')
      if (!actionsContainer) return

      // 临时展开以测量完整宽度
      const wasExpanded = actionsExpanded.value
      actionsExpanded.value = true

      // 等待DOM更新
      nextTick(() => {
        // 测量所有按钮的总宽度
        const actionItems = actionsContainer.querySelectorAll('button, a, [role="button"]')
        if (actionItems.length <= 2) {
          actionsColumnNeedsExpanding.value = false
          actionsExpanded.value = wasExpanded
          return
        }

        // 计算所有按钮的总宽度（包括gap）
        let totalWidth = 0
        actionItems.forEach((item, index) => {
          totalWidth += (item as HTMLElement).offsetWidth
          if (index < actionItems.length - 1) {
            totalWidth += 4 // gap-1 = 4px
          }
        })

        // 获取单元格可用宽度（减去padding）
        const cellWidth = (firstActionCell as HTMLElement).clientWidth - 32 // 减去左右padding

        // 如果总宽度超过可用宽度，需要展开功能
        actionsColumnNeedsExpanding.value = totalWidth > cellWidth

        // 恢复原来的展开状态
        actionsExpanded.value = wasExpanded
      })
    }

    // 监听尺寸变化
    let resizeObserver: ResizeObserver | null = null
    let resizeHandler: (() => void) | null = null
    let desktopViewportMediaQuery: MediaQueryList | null = null
    let desktopViewportListener: ((event: MediaQueryListEvent) => void) | null = null

    const detachDesktopTableTracking = () => {
      resizeObserver?.disconnect()
      resizeObserver = null
      if (resizeHandler) {
        window.removeEventListener('resize', resizeHandler)
        resizeHandler = null
      }
    }

    const attachDesktopTableTracking = () => {
      checkScrollable()
      checkActionsColumnWidth()
      if (tableWrapperRef.value && typeof ResizeObserver !== 'undefined') {
        resizeObserver = new ResizeObserver(() => {
          checkScrollable()
          checkActionsColumnWidth()
        })
        resizeObserver.observe(tableWrapperRef.value)
      } else {
        // 降级方案：不支持 ResizeObserver 时使用 window resize
        resizeHandler = () => {
          checkScrollable()
          checkActionsColumnWidth()
        }
        window.addEventListener('resize', resizeHandler)
      }
    }

    onMounted(() => {
      if (typeof window !== 'undefined') {
        desktopViewportMediaQuery = window.matchMedia(desktopViewportQuery)
        isDesktopViewport.value = desktopViewportMediaQuery.matches
        desktopViewportListener = (event: MediaQueryListEvent) => {
          isDesktopViewport.value = event.matches
        }
        if (typeof desktopViewportMediaQuery.addEventListener === 'function') {
          desktopViewportMediaQuery.addEventListener('change', desktopViewportListener)
        } else {
          desktopViewportMediaQuery.addListener(desktopViewportListener)
        }
      }
    })

    onUnmounted(() => {
      cleanupColumnResizeListeners()
      if (columnResizeFrame !== null && typeof window !== 'undefined') {
        window.cancelAnimationFrame(columnResizeFrame)
        columnResizeFrame = null
      }
      detachDesktopTableTracking()
      if (desktopViewportMediaQuery && desktopViewportListener) {
        if (typeof desktopViewportMediaQuery.removeEventListener === 'function') {
          desktopViewportMediaQuery.removeEventListener('change', desktopViewportListener)
        } else {
          desktopViewportMediaQuery.removeListener(desktopViewportListener)
        }
        desktopViewportListener = null
      }
      desktopViewportMediaQuery = null
    })

    interface Props {
      columns: Column[]
      data: any[]
      sorting?: boolean
      loading?: boolean
      stickyFirstColumn?: boolean
      stickyActionsColumn?: boolean
      expandableActions?: boolean
      actionsCount?: number // 操作按钮总数，用于判断是否需要展开功能
      rowKey?: string | ((row: any) => string | number)
      /**
       * Default sort configuration (only applied when there is no persisted sort state)
       */
      defaultSortKey?: string
      defaultSortOrder?: 'asc' | 'desc'
      /**
       * Persist sort state (key + order) to localStorage using this key.
       * If provided, DataTable will load the stored sort state on mount.
       */
      sortStorageKey?: string
      /** Enable desktop column resizing (default true). */
      resizableColumns?: boolean
      /**
       * Persist resized column widths to localStorage. When omitted, a key is
       * derived from sortStorageKey when available; otherwise widths last for the
       * lifetime of this component instance.
       */
      columnWidthStorageKey?: string
      /** Smallest user-selected column width in pixels (default 72). */
      minColumnWidth?: number
      /**
       * Enable server-side sorting mode. When true, clicking sort headers
       * will emit 'sort' events instead of performing client-side sorting.
       */
      serverSideSort?: boolean
      /** Emit 'rowClick' on row/card click and show pointer cursor (interactive cells should @click.stop) */
      clickableRows?: boolean
      /** Estimated row height in px for the virtualizer (default 56) */
      estimateRowHeight?: number
      /** Number of rows to render beyond the visible area (default 5) */
      overscan?: number
      /**
       * Only virtualize when the row count exceeds this threshold (default 100).
       * Smaller lists render in full, avoiding the scroll-compensation jank caused by
       * estimated-vs-actual row heights when rows have variable height.
       */
      virtualizeThreshold?: number
      /** Enable controlled row selection. Stable row keys are strongly recommended. */
      selectable?: boolean
      /** Selected row keys. Keys outside the current data page are preserved. */
      selectedKeys?: Array<string | number>
      /** Accessible label for a row selection checkbox. */
      selectionLabel?: string | ((row: any) => string)
    }

    const props = ctx.defaults<Props>({
      loading: false,
      stickyFirstColumn: true,
      stickyActionsColumn: true,
      expandableActions: true,
      defaultSortOrder: 'asc',
      serverSideSort: false,
      resizableColumns: true,
      minColumnWidth: 72,
      selectable: false,
      selectedKeys: () => [],
    })

    const isInitialLoading = computed(() => props.loading && props.data.length === 0)
    const headerSortPending = ref(false)
    const showRefreshFeedback = computed(
      () => props.loading && (props.data.length === 0 || !(props.sorting || headerSortPending.value)),
    )
    const isRefreshing = computed(() => showRefreshFeedback.value && props.data.length > 0)
    usePageLoading(showRefreshFeedback)

    watch(
      () => props.loading,
      (loading) => {
        if (!loading) headerSortPending.value = false
      },
    )

    const sortKey = ref<string>('')
    const sortOrder = ref<'asc' | 'desc'>('asc')
    const actionsExpanded = ref(false)
    const columnWidths = ref<Record<string, number>>({})
    const resizingColumnKey = ref('')

    type ActiveColumnResize = {
      key: string
      pointerId: number
      startX: number
      startWidth: number
      minWidth: number
      maxWidth: number
    }

    let activeColumnResize: ActiveColumnResize | null = null
    let columnResizeFrame: number | null = null

    const resolvedColumnWidthStorageKey = computed(() => {
      if (props.columnWidthStorageKey) return props.columnWidthStorageKey
      return props.sortStorageKey ? `${props.sortStorageKey}:column-widths` : ''
    })

    const hasCustomColumnWidth = (key: string) => Number.isFinite(columnWidths.value[key])

    const isColumnResizable = (column: Column) =>
      props.resizableColumns && column.resizable !== false && column.key !== 'select'

    const readPersistedColumnWidths = () => {
      const storageKey = resolvedColumnWidthStorageKey.value
      if (!storageKey || typeof window === 'undefined') return {}

      try {
        const raw = localStorage.getItem(storageKey)
        if (!raw) return {}
        const parsed = JSON.parse(raw) as Record<string, unknown>
        if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {}

        return Object.fromEntries(
          Object.entries(parsed).filter(
            ([key, value]) =>
              key !== '__proto__' &&
              key !== 'constructor' &&
              key !== 'prototype' &&
              typeof value === 'number' &&
              Number.isFinite(value) &&
              value >= 40 &&
              value <= 2400,
          ),
        ) as Record<string, number>
      } catch (e) {
        console.error('[DataTable] Failed to read persisted column widths:', e)
        return {}
      }
    }

    const writePersistedColumnWidths = () => {
      const storageKey = resolvedColumnWidthStorageKey.value
      if (!storageKey || typeof window === 'undefined') return

      try {
        localStorage.setItem(storageKey, JSON.stringify(columnWidths.value))
      } catch (e) {
        console.error('[DataTable] Failed to persist column widths:', e)
      }
    }

    const resolveCssLengthInPixels = (value: string | undefined, context: HTMLElement, fallback: number) => {
      if (!value || typeof document === 'undefined') return fallback

      const probe = document.createElement('div')
      probe.style.position = 'absolute'
      probe.style.visibility = 'hidden'
      probe.style.pointerEvents = 'none'
      probe.style.width = value
      probe.style.padding = '0'
      probe.style.border = '0'
      context.appendChild(probe)
      const width = probe.getBoundingClientRect().width
      probe.remove()
      return Number.isFinite(width) && width > 0 ? width : fallback
    }

    const getColumnResizeBounds = (column: Column, headerCell: HTMLElement) => {
      const minWidth = Math.max(
        40,
        resolveCssLengthInPixels(column.minWidth, headerCell, props.minColumnWidth),
      )
      const configuredMax = resolveCssLengthInPixels(column.maxWidth, headerCell, Number.POSITIVE_INFINITY)
      return {
        minWidth,
        maxWidth: Math.max(minWidth, configuredMax),
      }
    }

    const clampColumnWidth = (width: number, minWidth: number, maxWidth: number) =>
      Math.round(Math.min(maxWidth, Math.max(minWidth, width)))

    const refreshTableAfterColumnResize = () => {
      if (columnResizeFrame !== null || typeof window === 'undefined') return
      columnResizeFrame = window.requestAnimationFrame(() => {
        columnResizeFrame = null
        checkScrollable()
      })
    }

    const setColumnWidth = (key: string, width: number) => {
      columnWidths.value = { ...columnWidths.value, [key]: width }
      refreshTableAfterColumnResize()
    }

    const handleColumnResizeMove = (event: PointerEvent) => {
      const resize = activeColumnResize
      if (!resize || event.pointerId !== resize.pointerId) return
      event.preventDefault()
      setColumnWidth(
        resize.key,
        clampColumnWidth(resize.startWidth + event.clientX - resize.startX, resize.minWidth, resize.maxWidth),
      )
    }

    const finishColumnResize = () => {
      if (!activeColumnResize) return
      cleanupColumnResizeListeners()
      writePersistedColumnWidths()
      nextTick(() => {
        checkScrollable()
        checkActionsColumnWidth()
        rowVirtualizer.value.measure()
      })
    }

    const cleanupColumnResizeListeners = () => {
      if (typeof window !== 'undefined') {
        window.removeEventListener('pointermove', handleColumnResizeMove)
        window.removeEventListener('pointerup', finishColumnResize)
        window.removeEventListener('pointercancel', finishColumnResize)
      }
      if (typeof document !== 'undefined') {
        document.documentElement.classList.remove('data-table-column-resizing')
      }
      activeColumnResize = null
      resizingColumnKey.value = ''
    }

    const startColumnResize = (event: PointerEvent, column: Column) => {
      if (!isColumnResizable(column) || event.button !== 0) return
      const headerCell = (event.currentTarget as HTMLElement).closest('th') as HTMLElement | null
      if (!headerCell) return

      cleanupColumnResizeListeners()
      const bounds = getColumnResizeBounds(column, headerCell)
      activeColumnResize = {
        key: column.key,
        pointerId: event.pointerId,
        startX: event.clientX,
        startWidth: headerCell.getBoundingClientRect().width,
        ...bounds,
      }
      resizingColumnKey.value = column.key
      document.documentElement.classList.add('data-table-column-resizing')
      window.addEventListener('pointermove', handleColumnResizeMove, { passive: false })
      window.addEventListener('pointerup', finishColumnResize)
      window.addEventListener('pointercancel', finishColumnResize)
    }

    const resetColumnWidth = (key: string) => {
      if (!hasCustomColumnWidth(key)) return
      const next = { ...columnWidths.value }
      delete next[key]
      columnWidths.value = next
      writePersistedColumnWidths()
      nextTick(() => {
        checkScrollable()
        checkActionsColumnWidth()
        rowVirtualizer.value.measure()
      })
    }

    const resetColumnWidths = () => {
      if (Object.keys(columnWidths.value).length === 0) return
      columnWidths.value = {}
      writePersistedColumnWidths()
      nextTick(() => {
        checkScrollable()
        checkActionsColumnWidth()
        rowVirtualizer.value.measure()
      })
    }

    const handleColumnResizeKeydown = (event: KeyboardEvent, column: Column) => {
      if (event.key === 'Enter' || event.key === 'Home') {
        event.preventDefault()
        event.stopPropagation()
        resetColumnWidth(column.key)
        return
      }
      if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return

      event.preventDefault()
      event.stopPropagation()

      const handle = event.currentTarget as HTMLElement
      const headerCell = handle.closest('th') as HTMLElement | null
      if (!headerCell) return
      const bounds = getColumnResizeBounds(column, headerCell)
      const currentWidth = columnWidths.value[column.key] ?? headerCell.getBoundingClientRect().width
      const direction = event.key === 'ArrowLeft' ? -1 : 1
      const step = event.shiftKey ? 32 : 8
      setColumnWidth(
        column.key,
        clampColumnWidth(currentWidth + direction * step, bounds.minWidth, bounds.maxWidth),
      )
      writePersistedColumnWidths()
      nextTick(() => rowVirtualizer.value.measure())
    }

    type PersistedSortState = {
      key: string
      order: 'asc' | 'desc'
    }

    const collator = new Intl.Collator(undefined, {
      numeric: true,
      sensitivity: 'base',
    })

    const getSortableKeys = () => {
      const keys = new Set<string>()
      for (const col of props.columns) {
        if (col.sortable) keys.add(col.key)
      }
      return keys
    }

    const normalizeSortKey = (candidate: string) => {
      if (!candidate) return ''
      const sortableKeys = getSortableKeys()
      return sortableKeys.has(candidate) ? candidate : ''
    }

    const normalizeSortOrder = (candidate: any): 'asc' | 'desc' => {
      return candidate === 'desc' ? 'desc' : 'asc'
    }

    const readPersistedSortState = (): PersistedSortState | null => {
      if (!props.sortStorageKey) return null
      try {
        const raw = localStorage.getItem(props.sortStorageKey)
        if (!raw) return null
        const parsed = JSON.parse(raw) as Partial<PersistedSortState>
        const key = normalizeSortKey(typeof parsed.key === 'string' ? parsed.key : '')
        if (!key) return null
        return { key, order: normalizeSortOrder(parsed.order) }
      } catch (e) {
        console.error('[DataTable] Failed to read persisted sort state:', e)
        return null
      }
    }

    const writePersistedSortState = (state: PersistedSortState) => {
      if (!props.sortStorageKey) return
      try {
        localStorage.setItem(props.sortStorageKey, JSON.stringify(state))
      } catch (e) {
        console.error('[DataTable] Failed to persist sort state:', e)
      }
    }

    const clearSort = () => {
      sortKey.value = ''
      sortOrder.value = 'asc'
      if (!props.sortStorageKey) return
      try {
        localStorage.removeItem(props.sortStorageKey)
      } catch (e) {
        console.error('[DataTable] Failed to clear persisted sort state:', e)
      }
    }

    const setSort = (key: string, order: 'asc' | 'desc') => {
      const normalizedKey = normalizeSortKey(key)
      if (!normalizedKey) return
      sortKey.value = normalizedKey
      sortOrder.value = normalizeSortOrder(order)
    }

    const resolveInitialSortState = (): PersistedSortState | null => {
      const persisted = readPersistedSortState()
      if (persisted) return persisted

      const key = normalizeSortKey(props.defaultSortKey || '')
      if (!key) return null
      return { key, order: normalizeSortOrder(props.defaultSortOrder) }
    }

    const applySortState = (state: PersistedSortState | null) => {
      if (!state) return
      sortKey.value = state.key
      sortOrder.value = state.order
    }

    const getSortIndicatorClass = (key: string, order: 'asc' | 'desc') => {
      return sortKey.value === key && sortOrder.value === order ? 'is-active' : ''
    }

    const getColumnAriaSort = (key: string) => {
      if (sortKey.value !== key) return 'none'
      return sortOrder.value === 'asc' ? 'ascending' : 'descending'
    }

    const getColumnAlignmentClass = (column: Column) => `data-table__cell--align-${column.align || 'start'}`

    const getColumnStyle = (column: Column) => {
      const resizedWidth = columnWidths.value[column.key]
      if (Number.isFinite(resizedWidth)) {
        const width = `${resizedWidth}px`
        return { width, minWidth: width, maxWidth: width }
      }

      return {
        width: column.width,
        minWidth: column.minWidth,
        maxWidth: column.maxWidth,
      }
    }

    const isNullishOrEmpty = (value: any) => value === null || value === undefined || value === ''

    const toFiniteNumberOrNull = (value: any): number | null => {
      if (typeof value === 'number') return Number.isFinite(value) ? value : null
      if (typeof value === 'boolean') return value ? 1 : 0
      if (typeof value === 'string') {
        const trimmed = value.trim()
        if (!trimmed) return null
        const n = Number(trimmed)
        return Number.isFinite(n) ? n : null
      }
      return null
    }

    const toSortableString = (value: any): string => {
      if (value === null || value === undefined) return ''
      if (typeof value === 'string') return value
      if (typeof value === 'number' || typeof value === 'boolean') return String(value)
      if (value instanceof Date) return value.toISOString()
      try {
        return JSON.stringify(value)
      } catch {
        return String(value)
      }
    }

    const compareSortValues = (a: any, b: any): number => {
      const aEmpty = isNullishOrEmpty(a)
      const bEmpty = isNullishOrEmpty(b)
      if (aEmpty && bEmpty) return 0
      if (aEmpty) return 1
      if (bEmpty) return -1

      const aNum = toFiniteNumberOrNull(a)
      const bNum = toFiniteNumberOrNull(b)
      if (aNum !== null && bNum !== null) {
        if (aNum === bNum) return 0
        return aNum < bNum ? -1 : 1
      }

      const aStr = toSortableString(a)
      const bStr = toSortableString(b)
      const res = collator.compare(aStr, bStr)
      if (res === 0) return 0
      return res < 0 ? -1 : 1
    }
    const resolveStableRowKey = (row: any): string | number | undefined => {
      if (typeof props.rowKey === 'function') {
        const key = props.rowKey(row)
        return key ?? undefined
      }
      if (typeof props.rowKey === 'string' && props.rowKey) {
        const key = row?.[props.rowKey]
        return key ?? undefined
      }
      const key = row?.id
      return key ?? undefined
    }

    const resolveRowKey = (row: any, index: number) => resolveStableRowKey(row) ?? index

    const dataColumns = computed(() => props.columns.filter((column) => column.key !== 'actions'))
    const columnsSignature = computed(() =>
      props.columns.map((column) => `${column.key}:${column.sortable ? '1' : '0'}`).join('|'),
    )

    watch(
      isDesktopViewport,
      async (isDesktop) => {
        detachDesktopTableTracking()
        if (!isDesktop) return
        await nextTick()
        attachDesktopTableTracking()
      },
      { immediate: true, flush: 'post' },
    )

    // 数据/列变化时重新检查滚动状态
    // 注意：不能监听 actionsExpanded，因为 checkActionsColumnWidth 会临时修改它，会导致无限循环
    watch(
      [() => props.data.length, columnsSignature],
      async () => {
        await nextTick()
        checkScrollable()
        checkActionsColumnWidth()
      },
      { flush: 'post' },
    )

    // 单独监听展开状态变化，只更新滚动状态
    watch(actionsExpanded, async () => {
      await nextTick()
      checkScrollable()
    })

    const handleSort = (key: string) => {
      let newOrder: 'asc' | 'desc' = 'asc'
      if (sortKey.value === key) {
        newOrder = sortOrder.value === 'asc' ? 'desc' : 'asc'
      }

      if (props.serverSideSort) {
        // Server-side sort mode: emit event and update internal state for UI feedback
        sortKey.value = key
        sortOrder.value = newOrder
        headerSortPending.value = true
        emit('sort', key, newOrder)
        // A parent may handle the sort without starting a list request.
        void nextTick(() => {
          if (!props.loading) headerSortPending.value = false
        })
      } else {
        // Client-side sort mode: just update internal state
        sortKey.value = key
        sortOrder.value = newOrder
      }
    }

    const sortedData = computed(() => {
      // Server-side sort mode: return data as-is (server handles sorting)
      if (props.serverSideSort || !sortKey.value || !props.data) return props.data

      const key = sortKey.value
      const order = sortOrder.value

      // Stable sort (tie-break with original index) to avoid jitter when values are equal.
      return props.data
        .map((row, index) => ({ row, index }))
        .sort((a, b) => {
          const cmp = compareSortValues(a.row?.[key], b.row?.[key])
          if (cmp !== 0) return order === 'asc' ? cmp : -cmp
          return a.index - b.index
        })
        .map((item) => item.row)
    })

    const tableColumnCount = computed(() => props.columns.length + (props.selectable ? 1 : 0))
    const selectedKeySet = computed(() => new Set(props.selectedKeys))
    const visibleRowKeys = computed(() =>
      (sortedData.value ?? []).map((row, index) => resolveRowKey(row, index)),
    )
    const allVisibleSelected = computed(
      () =>
        visibleRowKeys.value.length > 0 && visibleRowKeys.value.every((key) => selectedKeySet.value.has(key)),
    )
    const someVisibleSelected = computed(() => {
      if (allVisibleSelected.value) return false
      return visibleRowKeys.value.some((key) => selectedKeySet.value.has(key))
    })

    const emitSelection = (next: Set<string | number>) => {
      const keys = Array.from(next)
      emit('update:selectedKeys', keys)
      emit('selectionChange', keys)
    }

    const isRowSelected = (row: any, index: number) => selectedKeySet.value.has(resolveRowKey(row, index))

    const getRowSelectionLabel = (row: any, index: number) => {
      if (typeof props.selectionLabel === 'function') return props.selectionLabel(row)
      if (props.selectionLabel) return props.selectionLabel
      return `${t('common.selectOption')} ${resolveRowKey(row, index)}`
    }

    const toggleRowSelection = (row: any, index: number, checked: boolean) => {
      const next = new Set(props.selectedKeys)
      const key = resolveRowKey(row, index)
      if (checked) next.add(key)
      else next.delete(key)
      emitSelection(next)
    }

    const toggleAllVisible = (checked: boolean) => {
      const next = new Set(props.selectedKeys)
      for (const key of visibleRowKeys.value) {
        if (checked) next.add(key)
        else next.delete(key)
      }
      emitSelection(next)
    }

    // --- Virtual scrolling ---
    // 是否启用虚拟化:仅桌面端且行数超过阈值时开启。小列表全量渲染,彻底绕开虚拟器的
    // 估算/测量/滚动补偿链路,消除可变行高导致的滚动抖动。
    const shouldVirtualize = computed(
      () => isDesktopViewport.value && (sortedData.value?.length ?? 0) > (props.virtualizeThreshold ?? 100),
    )

    const rowVirtualizer = useVirtualizer(
      computed(() => ({
        count: shouldVirtualize.value ? (sortedData.value?.length ?? 0) : 0,
        getScrollElement: () => tableWrapperRef.value,
        // 用行主键(与模板 :key 一致)而非默认的 index 作为 itemSizeCache 键,
        // 这样排序/筛选/跨阈值来回都能复用正确的已测行高,而不是残留的按 index 缓存 → 消除高度校正抖动。
        getItemKey: (index: number) => {
          const row = sortedData.value?.[index]
          return row != null ? resolveRowKey(row, index) : index
        },
        estimateSize: () => props.estimateRowHeight ?? 56,
        overscan: props.overscan ?? 5,
        // 兜底高度:首个有效高度读数到来前,先按一屏渲染,避免空白帧
        initialRect: { width: 0, height: estimatedViewportHeight() },
        // 关键:过滤 0 高度读数,杜绝 scrollRect 被钉成 0 → calculateRange 返回 null → 整表空白
        observeElementRect: observeElementRectNonZero,
        // 把测量类 ResizeObserver 回调批到 rAF,避免滚动中同步 reflow 风暴导致的校正抖动/空白
        useAnimationFrameWithResizeObserver: true,
      })),
    )

    const virtualItems = computed(() => rowVirtualizer.value.getVirtualItems())

    const virtualPaddingTop = computed(() => {
      const items = virtualItems.value
      return items.length > 0 ? items[0].start : 0
    })

    const virtualPaddingBottom = computed(() => {
      const items = virtualItems.value
      if (items.length === 0) return 0
      return rowVirtualizer.value.getTotalSize() - items[items.length - 1].end
    })

    const measureElement = (el: any) => {
      if (el) {
        rowVirtualizer.value.measureElement(el as Element)
      }
    }

    type RowIdentityToken = string | number | object | symbol

    const rowIdentityKeys = computed<RowIdentityToken[]>(() =>
      (sortedData.value ?? []).map((row) => {
        const stableKey = resolveStableRowKey(row)
        if (stableKey !== undefined) return stableKey

        // Object references survive pure reordering but change across page/filter results.
        // Primitive rows have no stable identity, so force conservative invalidation.
        return row !== null && typeof row === 'object' ? row : Symbol('unstable-row')
      }),
    )

    const hasSameRowIdentitySet = (current: RowIdentityToken[], previous: RowIdentityToken[]) => {
      if (current.length !== previous.length) return false
      const currentKeys = new Set(current)
      const previousKeys = new Set(previous)
      // Duplicate keys make row-to-cache ownership ambiguous, even when the unique
      // key set looks unchanged (for example [1, 1, 2] -> [1, 2, 2]).
      if (currentKeys.size !== current.length || previousKeys.size !== previous.length) return false
      return [...currentKeys].every((key) => previousKeys.has(key))
    }

    watch(
      rowIdentityKeys,
      (current, previous) => {
        if (hasSameRowIdentitySet(current, previous)) return

        // The virtualizer owns caches across option updates. A new page/filter result
        // must release detached rows and sizes, while pure reordering keeps them.
        rowVirtualizer.value.measureElement(null)
        rowVirtualizer.value.measure()
      },
      { flush: 'post' },
    )

    // 统一的渲染行列表:虚拟化开启时只取窗口内的行(需 measure 交给虚拟器测量),
    // 关闭时取全部行(无需测量)。模板据此渲染,两种模式共用同一套单元格结构。
    const renderRows = computed<Array<{ index: number; row: any; measure: boolean }>>(() => {
      const data = sortedData.value ?? []
      if (shouldVirtualize.value) {
        return virtualItems.value.map((vr) => ({ index: vr.index, row: data[vr.index], measure: true }))
      }
      return data.map((row, index) => ({ index, row, measure: false }))
    })

    const hasActionsColumn = computed(() => {
      return props.columns.some((column) => column.key === 'actions')
    })

    const hasSelectColumn = computed(() => {
      return props.columns.length > 0 && props.columns[0].key === 'select'
    })

    // 生成固定列的 CSS 类
    const getStickyColumnClass = (column: Column, index: number) => {
      const classes: string[] = []

      if (props.stickyFirstColumn) {
        // 如果第一列是勾选列，固定前两列（勾选+名称）
        if (hasSelectColumn.value) {
          if (index === 0) {
            classes.push('sticky-col sticky-col-left-first')
          } else if (index === 1) {
            classes.push('sticky-col sticky-col-left-second')
          }
        } else {
          // 否则只固定第一列
          if (index === 0) {
            classes.push('sticky-col sticky-col-left')
          }
        }
      }

      // 操作列固定（最后一列）
      if (props.stickyActionsColumn && column.key === 'actions') {
        classes.push('sticky-col sticky-col-right')
      }

      return classes.join(' ')
    }

    // 根据列数自适应调整内边距
    const getAdaptivePaddingClass = () => {
      const columnCount = props.columns.length

      if (columnCount >= 10) {
        return 'data-table__cell--padding-compact'
      } else if (columnCount >= 7) {
        return 'data-table__cell--padding-condensed'
      } else if (columnCount >= 5) {
        return 'data-table__cell--padding-default'
      } else {
        return 'data-table__cell--padding-comfortable'
      }
    }

    // Init + keep persisted sort state consistent with current columns
    const didInitSort = ref(false)

    onMounted(() => {
      const initial = resolveInitialSortState()
      applySortState(initial)
      didInitSort.value = true
    })

    onMounted(() => {
      columnWidths.value = readPersistedColumnWidths()
      nextTick(() => {
        checkScrollable()
        rowVirtualizer.value.measure()
      })
    })

    watch(resolvedColumnWidthStorageKey, () => {
      columnWidths.value = readPersistedColumnWidths()
      nextTick(() => {
        checkScrollable()
        rowVirtualizer.value.measure()
      })
    })

    watch(
      columnsSignature,
      () => {
        // If current sort key is no longer sortable/visible, fall back to default/persisted.
        const normalized = normalizeSortKey(sortKey.value)
        if (!sortKey.value) {
          const initial = resolveInitialSortState()
          applySortState(initial)
          return
        }

        if (!normalized) {
          const fallback = resolveInitialSortState()
          if (fallback) {
            applySortState(fallback)
          } else {
            sortKey.value = ''
            sortOrder.value = 'asc'
          }
        }
      },
      { flush: 'post' },
    )

    watch(
      [sortKey, sortOrder],
      ([nextKey, nextOrder]) => {
        if (!didInitSort.value) return
        if (!props.sortStorageKey) return
        const key = normalizeSortKey(nextKey)
        if (!key) return
        writePersistedSortState({ key, order: normalizeSortOrder(nextOrder) })
      },
      { flush: 'post' },
    )

    const exposedHandle = ctx.expose({
      virtualizer: rowVirtualizer,
      shouldVirtualize,
      sortedData,
      resolveRowKey,
      tableWrapperEl: tableWrapperRef,
      resetColumnWidth,
      resetColumnWidths,
      clearSort,
      setSort,
    })

    const $ = ui.bindings({
      isDesktopViewport,
      isRefreshing,
      resizingColumnKey,
      dataColumns,
      hasActionsColumn,
      isInitialLoading,
      t,
      allVisibleSelected,
      someVisibleSelected,
      toggleAllVisible,
      sortedData,
      resolveRowKey,
      isRowSelected,
      emit,
      getRowSelectionLabel,
      toggleRowSelection,
      actionsExpanded,
      isScrollable,
      getColumnStyle,
      getColumnAriaSort,
      getAdaptivePaddingClass,
      getColumnAlignmentClass,
      getStickyColumnClass,
      hasCustomColumnWidth,
      handleSort,
      sortKey,
      sortOrder,
      getSortIndicatorClass,
      resetColumnWidth,
      startColumnResize,
      handleColumnResizeKeydown,
      isColumnResizable,
      tableColumnCount,
      virtualPaddingTop,
      renderRows,
      measureElement,
      virtualPaddingBottom,
    })
    return Object.assign(
      () => (
        <div
          {...ui.dom({
            'data-s-be0b18855': '',
            className: [
              'data-table',
              {
                'data-table--mobile': !$.isDesktopViewport,
                'data-table--refreshing': $.isRefreshing,
                'data-table--resizing': Boolean($.resizingColumnKey),
              },
            ],
            'aria-busy': ctx.props.loading ? 'true' : undefined,
          })}
        >
          {!$.isDesktopViewport ? (
            <div
              {...ui.dom({
                'data-s-be0b18855': '',
                className: 'data-table__mobile-list',
                inert: ctx.props.loading || undefined,
              })}
            >
              {$.isInitialLoading ? (
                ui.list(5, (i) => (
                  <div
                    key={i}
                    data-s-be0b18855=""
                    className="data-table__mobile-card data-table__mobile-card--skeleton"
                  >
                    {ui.list($.dataColumns, (column) => (
                      <div key={column.key} data-s-be0b18855="" className="data-table__mobile-field">
                        {
                          <span
                            data-s-be0b18855=""
                            className="data-table__skeleton data-table__skeleton--label"
                          />
                        }
                        {
                          <span
                            data-s-be0b18855=""
                            className="data-table__skeleton data-table__skeleton--value"
                          />
                        }
                      </div>
                    ))}
                    {$.hasActionsColumn ? (
                      <div data-s-be0b18855="" className="data-table__mobile-actions">
                        {
                          <span
                            data-s-be0b18855=""
                            className="data-table__skeleton data-table__skeleton--action"
                          />
                        }
                      </div>
                    ) : null}
                  </div>
                ))
              ) : !ctx.props.data || ctx.props.data.length === 0 ? (
                <div data-s-be0b18855="" className="data-table__mobile-empty">
                  {ctx.slot('empty', { 'data-s-be0b18855': '' }, () => (
                    <div data-s-be0b18855="" className="data-table__empty-content">
                      {
                        <Icon
                          {...ui.props({
                            'data-s-be0b18855': '',
                            name: 'inbox',
                            size: 'xl',
                            className: 'data-table__empty-icon',
                          })}
                        />
                      }
                      {
                        <p data-s-be0b18855="" className="data-table__empty-title">
                          {ui.text($.t('empty.noData'))}
                        </p>
                      }
                    </div>
                  ))}
                </div>
              ) : (
                <>
                  {ctx.props.selectable ? (
                    <div data-s-be0b18855="" className="data-table__mobile-selection">
                      {
                        <label data-s-be0b18855="" className="data-table__selection-label">
                          {
                            <input
                              {...ui.dom({
                                'data-s-be0b18855': '',
                                type: 'checkbox',
                                className: 'data-table__checkbox',
                                checked: $.allVisibleSelected,
                                indeterminate: $.someVisibleSelected,
                                'data-test': 'select-all-mobile',
                                onNativeChange: ($event: any) => {
                                  $.toggleAllVisible(($event.target as HTMLInputElement).checked)
                                },
                              })}
                            />
                          }
                          {<span data-s-be0b18855="">{ui.text($.t('common.selectAll'))}</span>}
                        </label>
                      }
                    </div>
                  ) : null}
                  {ui.list($.sortedData, (row, index) => (
                    <div
                      key={$.resolveRowKey(row, index)}
                      {...ui.dom({
                        'data-s-be0b18855': '',
                        className: [
                          'data-table__mobile-card',
                          {
                            'is-clickable': ctx.props.clickableRows,
                            'is-selected': ctx.props.selectable && $.isRowSelected(row, index),
                          },
                        ],
                        onClick: () => {
                          ctx.props.clickableRows && $.emit('rowClick', row)
                        },
                      })}
                    >
                      {ctx.props.selectable ? (
                        <div data-s-be0b18855="" className="data-table__mobile-row-selection">
                          {
                            <input
                              {...ui.dom({
                                'data-s-be0b18855': '',
                                type: 'checkbox',
                                className: 'data-table__checkbox',
                                checked: $.isRowSelected(row, index),
                                'aria-label': $.getRowSelectionLabel(row, index),
                                'data-test': 'select-row',
                                onClick: ui.event(['stop'], () => {}),
                                onNativeChange: ($event: any) => {
                                  $.toggleRowSelection(
                                    row,
                                    index,
                                    ($event.target as HTMLInputElement).checked,
                                  )
                                },
                              })}
                            />
                          }
                          {$.isRefreshing ? (
                            <span
                              data-s-be0b18855=""
                              className="data-table__skeleton data-table__refresh-placeholder data-table__skeleton--checkbox"
                              aria-hidden="true"
                            />
                          ) : null}
                        </div>
                      ) : null}
                      {ui.list($.dataColumns, (column) => (
                        <div
                          key={column.key}
                          {...ui.dom({
                            'data-s-be0b18855': '',
                            'data-field': column.key,
                            className: 'data-table__mobile-field',
                          })}
                        >
                          {
                            <span data-s-be0b18855="" className="data-table__mobile-label">
                              {ui.text(column.label)}
                            </span>
                          }
                          {
                            <div data-s-be0b18855="" className="data-table__mobile-value">
                              {
                                <span
                                  {...ui.dom({
                                    'data-s-be0b18855': '',
                                    className: 'data-table__cell-content',
                                    'aria-hidden': $.isRefreshing || undefined,
                                  })}
                                >
                                  {ctx.slot(
                                    `cell-${column.key}`,
                                    {
                                      'data-s-be0b18855': '',
                                      row: row,
                                      value: row[column.key],
                                      expanded: $.actionsExpanded,
                                    },
                                    () =>
                                      ui.text(
                                        column.formatter
                                          ? column.formatter(row[column.key], row)
                                          : row[column.key],
                                      ),
                                  )}
                                </span>
                              }
                              {$.isRefreshing ? (
                                <span
                                  data-s-be0b18855=""
                                  className="data-table__skeleton data-table__refresh-placeholder"
                                  aria-hidden="true"
                                />
                              ) : null}
                            </div>
                          }
                        </div>
                      ))}
                      {$.hasActionsColumn ? (
                        <div data-s-be0b18855="" className="data-table__mobile-actions">
                          {
                            <span
                              {...ui.dom({
                                'data-s-be0b18855': '',
                                className: 'data-table__cell-content',
                                'aria-hidden': $.isRefreshing || undefined,
                              })}
                            >
                              {ctx.slot('cell-actions', {
                                'data-s-be0b18855': '',
                                row: row,
                                value: row.actions,
                                expanded: $.actionsExpanded,
                              })}
                            </span>
                          }
                          {$.isRefreshing ? (
                            <span
                              data-s-be0b18855=""
                              className="data-table__skeleton data-table__refresh-placeholder"
                              aria-hidden="true"
                            />
                          ) : null}
                        </div>
                      ) : null}
                    </div>
                  ))}
                </>
              )}
            </div>
          ) : (
            <div
              {...ui.dom({
                'data-s-be0b18855': '',
                ref: ctx.attach('tableWrapperRef', tableWrapperRef),
                className: [
                  'data-table__viewport table-wrapper',
                  {
                    'actions-expanded': $.actionsExpanded,
                    'is-scrollable': $.isScrollable,
                  },
                ],
                inert: ctx.props.loading || undefined,
              })}
            >
              {
                <table data-s-be0b18855="" className="data-table__table">
                  {
                    <colgroup data-s-be0b18855="">
                      {ctx.props.selectable ? (
                        <col data-s-be0b18855="" className="data-table__selection-column" />
                      ) : null}
                      {ui.list(ctx.props.columns, (column) => (
                        <col
                          key={column.key}
                          {...ui.dom({ 'data-s-be0b18855': '', style: $.getColumnStyle(column) })}
                        />
                      ))}
                    </colgroup>
                  }
                  {
                    <thead data-s-be0b18855="" className="data-table__header table-header">
                      {
                        <tr data-s-be0b18855="">
                          {ctx.props.selectable ? (
                            <th
                              {...ui.dom({
                                'data-s-be0b18855': '',
                                scope: 'col',
                                className:
                                  'data-table__header-cell data-table__selection-cell sticky-header-cell glass-sticky-cell',
                              })}
                            >
                              {
                                <input
                                  {...ui.dom({
                                    'data-s-be0b18855': '',
                                    type: 'checkbox',
                                    className: 'data-table__checkbox',
                                    checked: $.allVisibleSelected,
                                    indeterminate: $.someVisibleSelected,
                                    'aria-label': $.t('common.selectAll'),
                                    'data-test': 'select-all',
                                    onNativeChange: ($event: any) => {
                                      $.toggleAllVisible(($event.target as HTMLInputElement).checked)
                                    },
                                  })}
                                />
                              }
                            </th>
                          ) : null}
                          {ui.list(ctx.props.columns, (column, index) => (
                            <th
                              key={column.key}
                              {...ui.dom({
                                'data-s-be0b18855': '',
                                scope: 'col',
                                'aria-sort': column.sortable ? $.getColumnAriaSort(column.key) : undefined,
                                style: $.getColumnStyle(column),
                                className: [
                                  'data-table__header-cell sticky-header-cell glass-sticky-cell',
                                  $.getAdaptivePaddingClass(),
                                  $.getColumnAlignmentClass(column),
                                  $.getStickyColumnClass(column, index),
                                  column.headerClass,
                                  {
                                    'is-sortable': column.sortable,
                                    'is-resized': $.hasCustomColumnWidth(column.key),
                                    'is-being-resized': $.resizingColumnKey === column.key,
                                  },
                                ],
                                onClick: () => {
                                  column.sortable && $.handleSort(column.key)
                                },
                              })}
                            >
                              {
                                <div data-s-be0b18855="" className="data-table__header-content">
                                  {ctx.slot(
                                    `header-${column.key}`,
                                    {
                                      'data-s-be0b18855': '',
                                      column: column,
                                      'sort-key': $.sortKey,
                                      'sort-order': $.sortOrder,
                                    },
                                    () => (
                                      <span data-s-be0b18855="">{ui.text(column.label)}</span>
                                    ),
                                  )}
                                  {column.sortable ? (
                                    <span
                                      data-s-be0b18855=""
                                      className="data-table__sort-indicator"
                                      aria-hidden="true"
                                    >
                                      {
                                        <svg
                                          {...ui.dom({
                                            'data-s-be0b18855': '',
                                            className: [
                                              'data-table__sort-arrow data-table__sort-arrow--ascending',
                                              $.getSortIndicatorClass(column.key, 'asc'),
                                            ],
                                            fill: 'currentColor',
                                            viewBox: '0 0 10 10',
                                          })}
                                        >
                                          {<path data-s-be0b18855="" d="M5 2L1.5 6.5h7L5 2z" />}
                                        </svg>
                                      }
                                      {
                                        <svg
                                          {...ui.dom({
                                            'data-s-be0b18855': '',
                                            className: [
                                              'data-table__sort-arrow data-table__sort-arrow--descending',
                                              $.getSortIndicatorClass(column.key, 'desc'),
                                            ],
                                            fill: 'currentColor',
                                            viewBox: '0 0 10 10',
                                          })}
                                        >
                                          {<path data-s-be0b18855="" d="M5 8L1.5 3.5h7L5 8z" />}
                                        </svg>
                                      }
                                    </span>
                                  ) : null}
                                </div>
                              }
                              {$.isColumnResizable(column) ? (
                                <button
                                  {...ui.dom({
                                    'data-s-be0b18855': '',
                                    type: 'button',
                                    className: [
                                      'data-table__resize-handle',
                                      {
                                        'is-active': $.resizingColumnKey === column.key,
                                      },
                                    ],
                                    'aria-label': $.t('common.resizeColumn', {
                                      column: column.label,
                                    }),
                                    title: $.t('common.resizeColumnHint', {
                                      column: column.label,
                                    }),
                                    'data-test': 'column-resize-handle',
                                    onClick: ui.event(['stop', 'prevent'], () => {}),
                                    onDoubleClick: ui.event(['stop', 'prevent'], () => {
                                      $.resetColumnWidth(column.key)
                                    }),
                                    onPointerDown: ui.event(['stop', 'prevent'], ($event: any) => {
                                      $.startColumnResize($event, column)
                                    }),
                                    onKeyDown: ($event: any) => {
                                      $.handleColumnResizeKeydown($event, column)
                                    },
                                  })}
                                />
                              ) : null}
                            </th>
                          ))}
                        </tr>
                      }
                    </thead>
                  }
                  {
                    <tbody data-s-be0b18855="" className="data-table__body table-body">
                      {$.isInitialLoading ? (
                        ui.list(5, (i) => (
                          <tr key={i} data-s-be0b18855="" className="data-table__skeleton-row">
                            {ctx.props.selectable ? (
                              <td
                                data-s-be0b18855=""
                                className="data-table__selection-cell data-table__body-cell"
                              >
                                {
                                  <span
                                    data-s-be0b18855=""
                                    className="data-table__skeleton data-table__skeleton--checkbox"
                                  />
                                }
                              </td>
                            ) : null}
                            {ui.list(ctx.props.columns, (column) => (
                              <td
                                key={column.key}
                                {...ui.dom({
                                  'data-s-be0b18855': '',
                                  style: $.getColumnStyle(column),
                                  className: [
                                    'data-table__body-cell',
                                    $.getAdaptivePaddingClass(),
                                    {
                                      'is-resized': $.hasCustomColumnWidth(column.key),
                                    },
                                  ],
                                })}
                              >
                                {
                                  <span
                                    data-s-be0b18855=""
                                    className="data-table__skeleton data-table__skeleton--cell"
                                  />
                                }
                              </td>
                            ))}
                          </tr>
                        ))
                      ) : ctx.props.data && ctx.props.data.length > 0 ? (
                        <>
                          {$.virtualPaddingTop > 0 ? (
                            <tr data-s-be0b18855="" aria-hidden="true">
                              {
                                <td
                                  {...ui.dom({
                                    'data-s-be0b18855': '',
                                    colSpan: $.tableColumnCount,
                                    style: {
                                      height: `${$.virtualPaddingTop}px`,
                                      padding: 0,
                                      border: 'none',
                                    },
                                  })}
                                />
                              }
                            </tr>
                          ) : null}
                          {ui.list($.renderRows, (item) => (
                            <tr
                              key={$.resolveRowKey(item.row, item.index)}
                              {...ui.dom({
                                'data-s-be0b18855': '',
                                'data-row-id': $.resolveRowKey(item.row, item.index),
                                'data-index': item.index,
                                ref: item.measure ? $.measureElement : undefined,
                                className: [
                                  'data-table__row',
                                  {
                                    'is-clickable': ctx.props.clickableRows,
                                    'is-selected':
                                      ctx.props.selectable && $.isRowSelected(item.row, item.index),
                                  },
                                ],
                                onClick: () => {
                                  ctx.props.clickableRows && $.emit('rowClick', item.row)
                                },
                              })}
                            >
                              {ctx.props.selectable ? (
                                <td
                                  data-s-be0b18855=""
                                  className="data-table__body-cell data-table__selection-cell"
                                >
                                  {
                                    <input
                                      {...ui.dom({
                                        'data-s-be0b18855': '',
                                        type: 'checkbox',
                                        className: 'data-table__checkbox',
                                        checked: $.isRowSelected(item.row, item.index),
                                        'aria-label': $.getRowSelectionLabel(item.row, item.index),
                                        'data-test': 'select-row',
                                        onClick: ui.event(['stop'], () => {}),
                                        onNativeChange: ($event: any) => {
                                          $.toggleRowSelection(
                                            item.row,
                                            item.index,
                                            ($event.target as HTMLInputElement).checked,
                                          )
                                        },
                                      })}
                                    />
                                  }
                                  {$.isRefreshing ? (
                                    <span
                                      data-s-be0b18855=""
                                      className="data-table__skeleton data-table__refresh-placeholder data-table__skeleton--checkbox"
                                      aria-hidden="true"
                                    />
                                  ) : null}
                                </td>
                              ) : null}
                              {ui.list(ctx.props.columns, (column, colIndex) => (
                                <td
                                  key={column.key}
                                  {...ui.dom({
                                    'data-s-be0b18855': '',
                                    style: $.getColumnStyle(column),
                                    className: [
                                      'data-table__body-cell',
                                      $.getAdaptivePaddingClass(),
                                      $.getColumnAlignmentClass(column),
                                      $.getStickyColumnClass(column, colIndex),
                                      column.cellClass,
                                      {
                                        'is-resized': $.hasCustomColumnWidth(column.key),
                                      },
                                    ],
                                  })}
                                >
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-be0b18855': '',
                                        className: 'data-table__cell-content',
                                        'aria-hidden': $.isRefreshing || undefined,
                                      })}
                                    >
                                      {ctx.slot(
                                        `cell-${column.key}`,
                                        {
                                          'data-s-be0b18855': '',
                                          row: item.row,
                                          value: item.row[column.key],
                                          expanded: $.actionsExpanded,
                                        },
                                        () =>
                                          ui.text(
                                            column.formatter
                                              ? column.formatter(item.row[column.key], item.row)
                                              : item.row[column.key],
                                          ),
                                      )}
                                    </span>
                                  }
                                  {$.isRefreshing ? (
                                    <span
                                      data-s-be0b18855=""
                                      className="data-table__skeleton data-table__refresh-placeholder"
                                      aria-hidden="true"
                                    />
                                  ) : null}
                                </td>
                              ))}
                            </tr>
                          ))}
                          {$.virtualPaddingBottom > 0 ? (
                            <tr data-s-be0b18855="" aria-hidden="true">
                              {
                                <td
                                  {...ui.dom({
                                    'data-s-be0b18855': '',
                                    colSpan: $.tableColumnCount,
                                    style: {
                                      height: `${$.virtualPaddingBottom}px`,
                                      padding: 0,
                                      border: 'none',
                                    },
                                  })}
                                />
                              }
                            </tr>
                          ) : null}
                        </>
                      ) : null}
                    </tbody>
                  }
                </table>
              }
              {!$.isInitialLoading && (!ctx.props.data || ctx.props.data.length === 0) ? (
                <div data-s-be0b18855="" className="data-table__empty-pane">
                  {ctx.slot('empty', { 'data-s-be0b18855': '' }, () => (
                    <div data-s-be0b18855="" className="data-table__empty-content">
                      {
                        <Icon
                          {...ui.props({
                            'data-s-be0b18855': '',
                            name: 'inbox',
                            size: 'xl',
                            className: 'data-table__empty-icon',
                          })}
                        />
                      }
                      {
                        <p data-s-be0b18855="" className="data-table__empty-title">
                          {ui.text($.t('empty.noData'))}
                        </p>
                      }
                    </div>
                  ))}
                </div>
              ) : null}
            </div>
          )}
          {ctx.props.loading ? (
            <span
              data-s-be0b18855=""
              className="data-table__loading-status"
              role="status"
              aria-live="polite"
              aria-atomic="true"
            >
              {ui.text($.t('common.loading'))}
            </span>
          ) : null}
        </div>
      ),
      { handle: exposedHandle },
    )
  },
)
