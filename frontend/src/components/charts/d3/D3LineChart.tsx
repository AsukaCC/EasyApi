import { area, curveLinear, curveMonotoneX, line, pointer, range, scaleLinear, scalePoint } from 'd3'
import { computed, getCurrentInstance, ref, watch, type CSSProperties } from '@/ui/state'
import type { ScaleLinear } from 'd3'
import type { KeyboardEvent } from 'react'
import { useThemeColors } from '@/composables/useThemeColors'
import { chartPalette } from './chartPalette'
import type { D3ChartData, D3ChartDataset, D3ChartOptions, D3LineTooltipItem } from './chartTypes'
import { useChartSize } from './useChartSize'
import './D3LineChart.css'

import * as ui from '@/ui/view'

export default ui.view('D3LineChart', ['data', 'options', 'ariaLabel'], [], [], (ctx) => {
  interface TickOptions {
    color?: string
    maxTicksLimit?: number
    minSpacing?: number
    callback?: (value: string | number) => unknown
    font?: { size?: number }
  }

  interface AxisOptions {
    display?: boolean
    position?: 'left' | 'right'
    min?: number
    max?: number
    suggestedMax?: number
    beginAtZero?: boolean
    grid?: { display?: boolean; color?: string; drawOnChartArea?: boolean; borderDash?: number[] }
    ticks?: TickOptions
    title?: { display?: boolean; text?: string; color?: string; font?: { size?: number } }
  }

  interface TooltipOptions {
    backgroundColor?: string
    titleColor?: string
    bodyColor?: string
    borderColor?: string
    borderWidth?: number
    displayColors?: boolean
    callbacks?: {
      title?: (items: D3LineTooltipItem[]) => unknown
      label?: (item: D3LineTooltipItem) => unknown
      footer?: (items: D3LineTooltipItem[]) => unknown
    }
  }

  interface LineOptions {
    plugins?: {
      legend?: {
        display?: boolean
        position?: string
        align?: string
        labels?: { color?: string; font?: { size?: number }; padding?: number }
      }
      tooltip?: TooltipOptions
      zoom?: { zoom?: { wheel?: { enabled?: boolean } } }
    }
    scales?: Record<string, AxisOptions>
  }

  interface AxisModel {
    key: string
    options: AxisOptions
    position: 'left' | 'right'
    scale: ScaleLinear<number, number>
    ticks: number[]
  }

  interface RenderPoint {
    index: number
    value: number | null
    x: number
    y: number
  }

  interface SeriesModel {
    dataset: D3ChartDataset
    datasetIndex: number
    color: string
    fillColor: string
    linePath: string
    areaPath: string
    dash: string | undefined
    lineWidth: number
    pointRadius: number
    points: RenderPoint[]
  }

  const props = ctx.defaults<{
    data: D3ChartData
    options?: D3ChartOptions
    ariaLabel?: string
  }>({
    options: () => ({}),
    ariaLabel: 'Line chart',
  })

  const theme = useThemeColors()
  const palette = computed(() => chartPalette(theme.value.dark))
  const clipId = `d3-line-clip-${getCurrentInstance()!.uid}`
  const frameRef = ref<HTMLElement | null>(null)
  const svgRef = ref<SVGSVGElement | null>(null)
  const { width, height } = useChartSize(frameRef)
  const keyboardIndex = ref<number | null>(null)
  const keyboardSeries = ref<number | null>(null)
  const pointerIndex = ref<number | null>(null)
  const pointerSeries = ref<number | null>(null)
  const hoverIndex = computed(() => pointerIndex.value ?? keyboardIndex.value)
  const activeSeries = computed(() =>
    pointerIndex.value === null ? pointerSeries.value ?? keyboardSeries.value : pointerSeries.value,
  )
  const tooltipX = ref(0)
  const tooltipY = ref(0)
  const zoomStart = ref(0)
  const zoomEnd = ref(Number.MAX_SAFE_INTEGER)

  const chartOptions = computed(() => props.options as LineOptions)
  const scalesOptions = computed(() => chartOptions.value.scales ?? {})
  const rightAxisKeys = computed(() =>
    axisKeys.value.filter((key) => scalesOptions.value[key]?.position === 'right'),
  )
  const leftAxisKeys = computed(() =>
    axisKeys.value.filter((key) => scalesOptions.value[key]?.position !== 'right'),
  )

  const plot = computed(() => {
    const leftHasTitle = leftAxisKeys.value.some((key) => scalesOptions.value[key]?.title?.display)
    const rightHasTitle = rightAxisKeys.value.some((key) => scalesOptions.value[key]?.title?.display)
    const left = leftHasTitle ? 72 : 54
    const right = rightAxisKeys.value.length ? (rightHasTitle ? 72 : 56) : 18
    const top = 10
    const bottom = 34
    return {
      left,
      right: Math.max(left + 1, width.value - right),
      top,
      bottom: Math.max(top + 1, height.value - bottom),
    }
  })

  const axisKeys = computed(() => {
    const keys: string[] = []
    for (const dataset of props.data.datasets) {
      const key = dataset.yAxisID || 'y'
      if (!keys.includes(key)) keys.push(key)
    }
    return keys.length ? keys : ['y']
  })

  const zoomBounds = computed(() => {
    const last = Math.max(0, props.data.labels.length - 1)
    return {
      start: Math.min(Math.max(0, zoomStart.value), last),
      end: Math.min(Math.max(zoomStart.value, zoomEnd.value), last),
    }
  })

  const visibleIndices = computed(() => {
    if (!props.data.labels.length) return []
    return range(zoomBounds.value.start, zoomBounds.value.end + 1)
  })

  const xScale = computed(() =>
    scalePoint<number>()
      .domain(visibleIndices.value)
      .range([plot.value.left, plot.value.right])
      .padding(0.16),
  )

  const axisModels = computed<AxisModel[]>(() =>
    axisKeys.value.map((key) => {
      const options = scalesOptions.value[key] ?? {}
      const values = props.data.datasets
        .filter((dataset) => (dataset.yAxisID || 'y') === key)
        .flatMap((dataset) => visibleIndices.value.map((index) => numericValue(dataset.data[index])))
        .filter((value): value is number => value !== null)

      const dataMin = values.length ? Math.min(...values) : 0
      const dataMax = values.length ? Math.max(...values) : 1
      let minimum = options.min ?? (options.beginAtZero !== false && dataMin >= 0 ? 0 : dataMin)
      let maximum = options.max ?? Math.max(dataMax, options.suggestedMax ?? Number.NEGATIVE_INFINITY)

      if (!Number.isFinite(minimum)) minimum = 0
      if (!Number.isFinite(maximum)) maximum = 1
      if (minimum === maximum) {
        maximum = minimum === 0 ? 1 : minimum + Math.abs(minimum * 0.1)
        minimum = minimum > 0 ? 0 : minimum - 1
      }

      const scale = scaleLinear().domain([minimum, maximum]).range([plot.value.bottom, plot.value.top])

      if (options.min === undefined && options.max === undefined) scale.nice(5)

      return {
        key,
        options,
        position: options.position === 'right' ? 'right' : 'left',
        scale,
        ticks: scale.ticks(5),
      }
    }),
  )

  const xTicks = computed(() => {
    const indices = visibleIndices.value
    if (indices.length <= 1) return indices
    const { maxTicksLimit, minSpacing } = scalesOptions.value.x?.ticks ?? {}
    // Snapping to whole points can put two labels closer than the average gap.
    const stride = minSpacing ? Math.max(1, Math.ceil(minSpacing / xScale.value.step())) : 1
    const spaced = Math.floor((indices.length - 1) / stride) + 1
    const capacity = Math.max(2, Math.floor((plot.value.right - plot.value.left) / 72) + 1)
    const count = Math.min(Math.max(2, spaced), capacity, Math.max(2, Math.floor(maxTicksLimit ?? capacity)))
    return range(count).map(i => indices[Math.round(i * (indices.length - 1) / (count - 1))])
  })

  const seriesModels = computed<SeriesModel[]>(() =>
    props.data.datasets.map((dataset, datasetIndex) => {
      const axis =
        axisModels.value.find((item) => item.key === (dataset.yAxisID || 'y')) ?? axisModels.value[0]
      const points = visibleIndices.value.map((index) => {
        const value = numericValue(dataset.data[index])
        return {
          index,
          value,
          x: xScale.value(index) ?? plot.value.left,
          y: value === null ? plot.value.bottom : axis.scale(value),
        }
      })
      const curve = Number(dataset.tension ?? 0) > 0 ? curveMonotoneX : curveLinear
      const defined = (point: RenderPoint) => point.value !== null
      const path =
        line<RenderPoint>()
          .defined(defined)
          .x((point) => point.x)
          .y((point) => point.y)
          .curve(curve)(points) ?? ''
      const baselineValue = Math.max(axis.scale.domain()[0], Math.min(0, axis.scale.domain()[1]))
      const fillPath = dataset.fill
        ? (area<RenderPoint>()
            .defined(defined)
            .x((point) => point.x)
            .y0(axis.scale(baselineValue))
            .y1((point) => point.y)
            .curve(curve)(points) ?? '')
        : ''
      const color = dataset.borderColor || palette.value[datasetIndex % palette.value.length]
      const background = typeof dataset.backgroundColor === 'string' ? dataset.backgroundColor : `${color}20`

      return {
        dataset,
        datasetIndex,
        color,
        fillColor: background,
        linePath: path,
        areaPath: fillPath,
        dash: dataset.borderDash?.join(' '),
        lineWidth: Number(dataset.borderWidth ?? 2),
        pointRadius: Number(dataset.pointRadius ?? (points.length === 1 ? 2.5 : 0)),
        points,
      }
    }),
  )

  const primaryAxis = computed(
    () => axisModels.value.find((axis) => axis.position === 'left') ?? axisModels.value[0],
  )
  const showLegend = computed(() => chartOptions.value.plugins?.legend?.display ?? props.data.datasets.length > 1)
  const drawOrder = computed(() => {
    const active = activeSeries.value
    const series = seriesModels.value
    if (active === null || !series[active]) return series
    return [...series.filter(item => item.datasetIndex !== active), series[active]]
  })

  function isDimmed(index: number) {
    const active = activeSeries.value
    return active !== null && active < props.data.datasets.length && active !== index
  }

  const legendStyle = computed<CSSProperties>(() => ({
    color: chartOptions.value.plugins?.legend?.labels?.color ?? 'var(--color-text-tertiary)',
    justifyContent: chartOptions.value.plugins?.legend?.align === 'end' ? 'flex-end' : 'center',
    fontSize: `${chartOptions.value.plugins?.legend?.labels?.font?.size ?? 11}px`,
    gap: `${chartOptions.value.plugins?.legend?.labels?.padding ?? 14}px`,
  }))

  const hoverItems = computed<D3LineTooltipItem[]>(() => {
    if (hoverIndex.value === null) return []
    return props.data.datasets.flatMap((dataset, datasetIndex) => {
      const raw = dataset.data[hoverIndex.value as number]
      const value = numericValue(raw)
      if (value === null) return []
      return [
        {
          dataset,
          datasetIndex,
          dataIndex: hoverIndex.value as number,
          label: String(props.data.labels[hoverIndex.value as number] ?? ''),
          raw,
          parsed: { x: hoverIndex.value as number, y: value },
        },
      ]
    })
  })

  const tooltipContent = computed(() => {
    const tooltip = chartOptions.value.plugins?.tooltip
    const callbacks = tooltip?.callbacks
    const items = hoverItems.value
    if (!items.length) return null
    const customTitle = normalizeText(callbacks?.title?.(items))
    const lines = items.map((item) => {
      const custom = normalizeText(callbacks?.label?.(item))
      return {
        color: seriesModels.value[item.datasetIndex].color,
        text: custom.length
          ? custom
          : [`${item.dataset.label || 'Value'}: ${exactNumber.format(item.parsed.y!)}`],
      }
    })
    return {
      title: customTitle.length ? customTitle : [items[0].label],
      lines,
      footer: normalizeText(callbacks?.footer?.(items)),
      displayColors: tooltip?.displayColors !== false,
    }
  })

  const tooltipStyle = computed<CSSProperties>(() => {
    const options = chartOptions.value.plugins?.tooltip
    const keyboard = pointerIndex.value === null
    const x = keyboard ? hoverX.value ?? 0 : tooltipX.value
    const y = keyboard ? height.value / 2 : tooltipY.value
    const rightHalf = x > width.value / 2
    return {
      left: `${(x / width.value) * 100}%`,
      top: `${(y / height.value) * 100}%`,
      transform: `translate(${rightHalf ? 'calc(-100% - 12px)' : '12px'}, -${(y / height.value) * 100}%)`,
      maxWidth: `min(240px, calc(${Math.max(x, width.value - x) / width.value * 100}% - 16px))`,
      color: 'var(--color-text-secondary)',
      borderColor: options?.borderColor ?? 'var(--glass-border-hover)',
      borderWidth: `${options?.borderWidth ?? 1}px`,
    }
  })

  const tooltipTitleStyle = computed<CSSProperties>(() => ({
    color: 'var(--color-text-primary)',
  }))

  const hoverX = computed(() => (hoverIndex.value === null ? null : xScale.value(hoverIndex.value)))
  const xAxisOptions = computed(() => scalesOptions.value.x ?? {})

  watch(
    () => [props.data.labels.length, props.data.labels[0], props.data.labels[props.data.labels.length - 1]],
    () => resetZoom(),
  )

  function numericValue(value: unknown): number | null {
    if (value === null || value === undefined || value === '') return null
    const result = Number(value)
    return Number.isFinite(result) ? result : null
  }

  function normalizeText(value: unknown): string[] {
    if (Array.isArray(value)) return value.map(String).filter(Boolean)
    if (value === null || value === undefined || value === '') return []
    return [String(value)]
  }

  const exactNumber = new Intl.NumberFormat(undefined, { maximumSignificantDigits: 21 })

  function formatDefault(value: number) {
    return new Intl.NumberFormat(undefined, { maximumFractionDigits: 2 }).format(value)
  }

  function formatXTick(index: number) {
    const label = String(props.data.labels[index] ?? '')
    const callback = xAxisOptions.value.ticks?.callback
    return callback ? String(callback(label)) : label
  }

  function formatYTick(axis: AxisModel, value: number) {
    const callback = axis.options.ticks?.callback
    return callback ? String(callback(value)) : formatDefault(value)
  }

  function clearPointer() {
    pointerIndex.value = null
    pointerSeries.value = null
  }

  function clearFocus() {
    keyboardIndex.value = null
    keyboardSeries.value = null
  }

  function focusPoint(series: number | null, start = zoomBounds.value.start, step = 1) {
    clearPointer()
    const { start: first, end } = zoomBounds.value
    for (let i = start; i >= first && i <= end; i += step) {
      if (props.data.datasets.some((dataset, index) =>
        (series === null || index === series) && numericValue(dataset.data[i]) !== null,
      )) {
        keyboardIndex.value = i
        keyboardSeries.value = series
        return
      }
    }
  }

  function onKeyDown(event: KeyboardEvent, series = keyboardSeries.value) {
    if (event.altKey || event.ctrlKey || event.metaKey) return
    const { start, end } = zoomBounds.value
    const index = keyboardIndex.value
    switch (event.key) {
      case 'Home': focusPoint(series); break
      case 'End': focusPoint(series, end, -1); break
      case 'ArrowLeft': focusPoint(series, index === null ? end : index - 1, -1); break
      case 'ArrowRight': focusPoint(series, index === null ? start : index + 1); break
      case 'ArrowUp':
      case 'ArrowDown': {
        if (event.currentTarget !== svgRef.value || props.data.datasets.length < 2) return
        const step = event.key === 'ArrowDown' ? 1 : -1
        const count = props.data.datasets.length
        let next = series ?? (step === 1 ? -1 : count)
        for (let i = 0; i < count; i++) {
          next = (next + step + count) % count
          if (index !== null && numericValue(props.data.datasets[next].data[index]) === null) continue
          focusPoint(next, index ?? start)
          break
        }
        break
      }
      case 'Escape':
        if (hoverIndex.value === null && activeSeries.value === null) return
        clearPointer()
        clearFocus()
        break
      case '+':
      case '-':
      case '=':
        if (!canZoom.value) return
        zoom(event.key !== '-', index === null ? 0.5 : (index - start) / Math.max(end - start, 1))
        break
      default: return
    }
    event.preventDefault()
    event.stopPropagation()
  }

  function onPointerMove(event: MouseEvent) {
    if (!svgRef.value || !visibleIndices.value.length) return
    const [x, y] = pointer(event, svgRef.value)
    if (x < plot.value.left || x > plot.value.right || y < plot.value.top || y > plot.value.bottom) {
      clearPointer()
      return
    }
    const { start, end } = zoomBounds.value
    const offset = Math.round((x - xScale.value(start)!) / xScale.value.step())
    pointerIndex.value = Math.max(start, Math.min(end, start + offset))
    const series = (event.target as Element).closest('[data-series]')
    pointerSeries.value = series ? Number(series.getAttribute('data-series')) : null
    tooltipX.value = x
    tooltipY.value = y
  }

  const canZoom = computed(() => chartOptions.value.plugins?.zoom?.zoom?.wheel?.enabled && props.data.labels.length >= 4)

  function onWheel(event: WheelEvent) {
    if (!canZoom.value) return
    event.preventDefault()
    const rect = svgRef.value?.getBoundingClientRect()
    const ratio = rect?.width ? Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width)) : 0.5
    zoom(event.deltaY < 0, ratio)
  }

  function zoom(inward: boolean, ratio: number) {
    const current = zoomBounds.value
    const currentCount = current.end - current.start + 1
    const nextCount = Math.max(
      3,
      Math.min(props.data.labels.length, Math.round(currentCount * (inward ? 0.8 : 1.25))),
    )
    clearPointer()
    const anchor = current.start + Math.round((currentCount - 1) * ratio)
    let start = Math.round(anchor - (nextCount - 1) * ratio)
    start = Math.max(0, Math.min(props.data.labels.length - nextCount, start))
    zoomStart.value = start
    zoomEnd.value = start + nextCount - 1
    const index = keyboardIndex.value
    if (index !== null && (index < start || index > zoomEnd.value)) clearFocus()
  }

  function resetZoom() {
    zoomStart.value = 0
    zoomEnd.value = Number.MAX_SAFE_INTEGER
    clearFocus()
    clearPointer()
  }

  // Do not rebuild the accessible table on every pointer move.
  const dataTable = computed(() => (
    <table>
      <caption>{props.ariaLabel}</caption>
      <thead>
        <tr>
          <td />
          {props.data.datasets.map((dataset, i) => <th key={i} scope="col">{dataset.label || 'Value'}</th>)}
        </tr>
      </thead>
      <tbody>
        {props.data.labels.map((label, index) => (
          <tr key={index}>
            <th scope="row">{label}</th>
            {props.data.datasets.map((dataset, i) => {
              const value = numericValue(dataset.data[index])
              return <td key={i}>{value === null ? '—' : exactNumber.format(value)}</td>
            })}
          </tr>
        ))}
      </tbody>
    </table>
  ))

  function toDataUrl() {
    if (!svgRef.value || typeof XMLSerializer === 'undefined') return null
    const clone = svgRef.value.cloneNode(true) as SVGSVGElement
    clone.setAttribute('xmlns', 'http://www.w3.org/2000/svg')
    clone.setAttribute('width', String(width.value))
    clone.setAttribute('height', String(height.value))
    return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(new XMLSerializer().serializeToString(clone))}`
  }

  const exposedHandle = ctx.expose({ resetZoom, toDataUrl })

  const $ = ui.bindings({
    legendStyle,
    seriesModels,
    showLegend,
    width,
    height,
    onPointerMove,
    drawOrder,
    onWheel,
    clipId,
    plot,
    primaryAxis,
    hoverX,
    hoverItems,
    axisModels,
    xTicks,
    xScale,
    xAxisOptions,
    formatXTick,
    formatYTick,
    tooltipStyle,
    tooltipContent,
    tooltipTitleStyle,
  })
  return Object.assign(
    () => (
      <div data-s-1c3e8b3fe="" className="d3-line-chart">
        {$.showLegend ? (
          <div
            {...ui.dom({ 'data-s-1c3e8b3fe': '', className: 'd3-line-chart__legend', style: $.legendStyle })}
          >
            {ui.list($.seriesModels, (series) => (
              <span
                key={series.datasetIndex}
                className="d3-line-chart__legend-item"
                tabIndex={0}
                data-dimmed={isDimmed(series.datasetIndex)}
                aria-describedby={keyboardSeries.value === series.datasetIndex && $.tooltipContent ? `${clipId}-tooltip` : undefined}
                onMouseEnter={() => { pointerSeries.value = series.datasetIndex }}
                onMouseLeave={clearPointer}
                onFocus={() => focusPoint(series.datasetIndex)}
                onBlur={clearFocus}
                onKeyDown={event => onKeyDown(event, series.datasetIndex)}
              >
                {
                  <span
                    {...ui.dom({
                      'data-s-1c3e8b3fe': '',
                      className: 'd3-line-chart__legend-mark',
                      style: {
                        backgroundColor: series.color,
                      },
                    })}
                  />
                }
                {<span data-s-1c3e8b3fe="">{ui.text(series.dataset.label)}</span>}
              </span>
            ))}
          </div>
        ) : null}
        {
          <div
            {...ui.dom({
              'data-s-1c3e8b3fe': '',
              ref: ctx.attach('frameRef', frameRef),
              className: 'd3-line-chart__frame',
            })}
          >
            {
              <svg
                {...ui.dom({
                  'data-s-1c3e8b3fe': '',
                  ref: ctx.attach('svgRef', svgRef),
                  className: 'd3-line-chart__svg',
                  viewBox: `0 0 ${$.width} ${$.height}`,
                  preserveAspectRatio: 'none',
                  role: 'img',
                  'aria-label': props.ariaLabel,
                  tabIndex: visibleIndices.value.length && $.seriesModels.length ? 0 : undefined,
                  'aria-keyshortcuts': 'ArrowLeft ArrowRight ArrowUp ArrowDown Home End Escape',
                  'aria-describedby': $.tooltipContent ? `${clipId}-tooltip` : undefined,
                  onFocus: () => focusPoint(null),
                  onBlur: clearFocus,
                  onKeyDown,
                  onMouseMove: $.onPointerMove,
                  onMouseLeave: clearPointer,
                  onWheel: $.onWheel,
                })}
              >
                {<title data-s-1c3e8b3fe="">{ui.text(ctx.props.ariaLabel)}</title>}
                {
                  <defs data-s-1c3e8b3fe="">
                    {
                      <clipPath {...ui.dom({ 'data-s-1c3e8b3fe': '', id: $.clipId })}>
                        {
                          <rect
                            {...ui.dom({
                              'data-s-1c3e8b3fe': '',
                              x: $.plot.left,
                              y: $.plot.top,
                              width: $.plot.right - $.plot.left,
                              height: $.plot.bottom - $.plot.top,
                            })}
                          />
                        }
                      </clipPath>
                    }
                  </defs>
                }
                {$.primaryAxis &&
                $.primaryAxis.options.grid?.display !== false &&
                $.primaryAxis.options.grid?.drawOnChartArea !== false ? (
                  <g data-s-1c3e8b3fe="">
                    {ui.list($.primaryAxis.ticks, (tick) => (
                      <line
                        key={`grid-${tick}`}
                        {...ui.dom({
                          'data-s-1c3e8b3fe': '',
                          x1: $.plot.left,
                          x2: $.plot.right,
                          y1: $.primaryAxis.scale(tick),
                          y2: $.primaryAxis.scale(tick),
                          stroke: $.primaryAxis.options.grid?.color ?? 'var(--color-border)',
                          strokeWidth: '1',
                          strokeDasharray: $.primaryAxis.options.grid?.borderDash?.join(' '),
                        })}
                      />
                    ))}
                  </g>
                ) : null}
                {
                  <g {...ui.dom({ 'data-s-1c3e8b3fe': '', clipPath: `url(#${$.clipId})` })}>
                    {ui.list(
                      $.drawOrder.filter((item) => item.areaPath),
                      (series) => (
                        <path
                          key={`area-${series.datasetIndex}`}
                          data-series={series.datasetIndex}
                          opacity={isDimmed(series.datasetIndex) ? 0.2 : 1}
                          d={series.areaPath}
                          fill={series.fillColor}
                        />
                      ),
                    )}
                    {ui.list($.drawOrder, (series) => (
                      <g
                        key={series.datasetIndex}
                        data-series={series.datasetIndex}
                        opacity={isDimmed(series.datasetIndex) ? 0.2 : 1}
                      >
                        <path
                          d={series.linePath}
                          fill="none"
                          stroke={series.color}
                          strokeWidth={series.lineWidth}
                          strokeDasharray={series.dash}
                          strokeLinecap="round"
                          strokeLinejoin="round"
                        />
                        <path d={series.linePath} fill="none" stroke="transparent" strokeWidth={12} />
                        {ui.list(
                          series.points.filter((item) => item.value !== null && series.pointRadius > 0),
                          (point) => (
                            <circle
                              key={point.index}
                              {...ui.dom({
                                'data-s-1c3e8b3fe': '',
                                cx: point.x,
                                cy: point.y,
                                r: series.pointRadius,
                                fill: String(series.dataset.pointBackgroundColor ?? series.color),
                                stroke: String(series.dataset.pointBorderColor ?? '#ffffff'),
                                strokeWidth: Number(series.dataset.pointBorderWidth ?? 0),
                              })}
                            />
                          ),
                        )}
                      </g>
                    ))}
                    {$.hoverX !== null && $.hoverX !== undefined ? (
                      <line
                        {...ui.dom({
                          'data-s-1c3e8b3fe': '',
                          x1: $.hoverX,
                          x2: $.hoverX,
                          y1: $.plot.top,
                          y2: $.plot.bottom,
                          stroke: 'var(--color-text-tertiary)',
                          strokeWidth: '1',
                          strokeDasharray: '3 3',
                          pointerEvents: 'none',
                        })}
                      />
                    ) : null}
                    {ui.list($.hoverItems, (item) => (
                      <circle
                        key={`hover-${item.datasetIndex}`}
                        {...ui.dom({
                          'data-s-1c3e8b3fe': '',
                          cx: $.hoverX ?? 0,
                          cy: $.axisModels
                            .find((axis) => axis.key === (item.dataset.yAxisID || 'y'))
                            ?.scale(item.parsed.y ?? 0),
                          r: '4',
                          fill: $.seriesModels[item.datasetIndex].color,
                          opacity: isDimmed(item.datasetIndex) ? 0.2 : 1,
                          stroke: theme.value.dark ? '#18181b' : '#ffffff',
                          strokeWidth: '2',
                          pointerEvents: 'none',
                        })}
                      />
                    ))}
                  </g>
                }
                {$.xAxisOptions.display !== false ? (
                  <g data-s-1c3e8b3fe="">
                    {
                      <line
                        {...ui.dom({
                          'data-s-1c3e8b3fe': '',
                          x1: $.plot.left,
                          x2: $.plot.right,
                          y1: $.plot.bottom,
                          y2: $.plot.bottom,
                          stroke: 'var(--color-border)',
                        })}
                      />
                    }
                    {ui.list($.xTicks, (index) => (
                      <g key={`x-${index}`} data-s-1c3e8b3fe="">
                        {
                          <line
                            {...ui.dom({
                              'data-s-1c3e8b3fe': '',
                              x1: $.xScale(index),
                              x2: $.xScale(index),
                              y1: $.plot.bottom,
                              y2: $.plot.bottom + 4,
                              stroke: 'var(--color-text-tertiary)',
                            })}
                          />
                        }
                        {
                          <text
                            {...ui.dom({
                              'data-s-1c3e8b3fe': '',
                              x: $.xScale(index),
                              y: $.plot.bottom + 17,
                              textAnchor: 'middle',
                              fill: $.xAxisOptions.ticks?.color ?? 'var(--color-text-tertiary)',
                              fontSize: $.xAxisOptions.ticks?.font?.size ?? 10,
                            })}
                          >
                            {ui.text($.formatXTick(index))}
                          </text>
                        }
                      </g>
                    ))}
                  </g>
                ) : null}
                {ui.list(
                  $.axisModels.filter((item) => item.options.display !== false),
                  (axis) => (
                    <g key={axis.key} data-s-1c3e8b3fe="">
                      {
                        <line
                          {...ui.dom({
                            'data-s-1c3e8b3fe': '',
                            x1: axis.position === 'right' ? $.plot.right : $.plot.left,
                            x2: axis.position === 'right' ? $.plot.right : $.plot.left,
                            y1: $.plot.top,
                            y2: $.plot.bottom,
                            stroke: 'var(--color-border)',
                          })}
                        />
                      }
                      {ui.list(axis.ticks, (tick) => (
                        <g key={`${axis.key}-${tick}`} data-s-1c3e8b3fe="">
                          {
                            <line
                              {...ui.dom({
                                'data-s-1c3e8b3fe': '',
                                x1: axis.position === 'right' ? $.plot.right : $.plot.left - 4,
                                x2: axis.position === 'right' ? $.plot.right + 4 : $.plot.left,
                                y1: axis.scale(tick),
                                y2: axis.scale(tick),
                                stroke: 'var(--color-text-tertiary)',
                              })}
                            />
                          }
                          {
                            <text
                              {...ui.dom({
                                'data-s-1c3e8b3fe': '',
                                x: axis.position === 'right' ? $.plot.right + 8 : $.plot.left - 8,
                                y: axis.scale(tick) + 3,
                                textAnchor: axis.position === 'right' ? 'start' : 'end',
                                fill: axis.options.ticks?.color ?? 'var(--color-text-tertiary)',
                                fontSize: axis.options.ticks?.font?.size ?? 10,
                              })}
                            >
                              {ui.text($.formatYTick(axis, tick))}
                            </text>
                          }
                        </g>
                      ))}
                      {axis.options.title?.display ? (
                        <text
                          {...ui.dom({
                            'data-s-1c3e8b3fe': '',
                            x: axis.position === 'right' ? $.width - 12 : 12,
                            y: ($.plot.top + $.plot.bottom) / 2,
                            transform: `rotate(${axis.position === 'right' ? 90 : -90} ${axis.position === 'right' ? $.width - 12 : 12} ${($.plot.top + $.plot.bottom) / 2})`,
                            textAnchor: 'middle',
                            fill:
                              axis.options.title.color ??
                              axis.options.ticks?.color ??
                              'var(--color-text-tertiary)',
                            fontSize: axis.options.title.font?.size ?? 11,
                          })}
                        >
                          {ui.text(axis.options.title.text)}
                        </text>
                      ) : null}
                    </g>
                  ),
                )}
              </svg>
            }
            {$.tooltipContent ? (
              <div
                {...ui.dom({
                  'data-s-1c3e8b3fe': '',
                  className: 'd3-line-chart__tooltip',
                  role: 'tooltip',
                  id: `${clipId}-tooltip`,
                  'aria-live': pointerIndex.value === null ? 'polite' : 'off',
                  'aria-atomic': true,
                  style: $.tooltipStyle,
                })}
              >
                {ui.list($.tooltipContent.title, (title) => (
                  <div
                    key={title}
                    {...ui.dom({
                      'data-s-1c3e8b3fe': '',
                      className: 'd3-line-chart__tooltip-title',
                      style: $.tooltipTitleStyle,
                    })}
                  >
                    {ui.text(title)}
                  </div>
                ))}
                {ui.list($.tooltipContent.lines, (lineItem, lineIndex) => (
                  <div key={lineIndex} data-s-1c3e8b3fe="" className="d3-line-chart__tooltip-line">
                    {$.tooltipContent!.displayColors ? (
                      <span
                        {...ui.dom({
                          'data-s-1c3e8b3fe': '',
                          className: 'd3-line-chart__tooltip-swatch',
                          style: {
                            backgroundColor: lineItem.color,
                          },
                        })}
                      />
                    ) : null}
                    {
                      <span data-s-1c3e8b3fe="">
                        {ui.list(lineItem.text, (text) => (
                          <span key={text} data-s-1c3e8b3fe="" className="d3-line-chart__tooltip-text">
                            {ui.text(text)}
                          </span>
                        ))}
                      </span>
                    }
                  </div>
                ))}
                {ui.list($.tooltipContent.footer, (footer) => (
                  <div key={footer} data-s-1c3e8b3fe="" className="d3-line-chart__tooltip-footer">
                    {ui.text(footer)}
                  </div>
                ))}
              </div>
            ) : null}
          </div>
        }
        {/* A table's intrinsic minimum width can expand an otherwise one-pixel box. */}
        <div className="sr-only">{dataTable.value}</div>
      </div>
    ),
    { handle: exposedHandle },
  )
})
