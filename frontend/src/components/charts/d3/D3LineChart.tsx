import { area, curveLinear, curveMonotoneX, line, pointer, range, scaleLinear, scalePoint } from 'd3'
import { computed, getCurrentInstance, ref, watch, type CSSProperties } from '@/ui/state'
import type { ScaleLinear } from 'd3'
import type { D3ChartData, D3ChartDataset, D3ChartOptions, D3LineTooltipItem } from './chartTypes'
import { useChartSize } from './useChartSize'
import './D3LineChart.css'

import * as ui from '@/ui/view'

export default ui.view('D3LineChart', ['data', 'options', 'ariaLabel'], [], [], (ctx) => {
  interface TickOptions {
    color?: string
    maxTicksLimit?: number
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

  const palette = ['#2563eb', '#059669', '#d97706', '#dc2626', '#7c3aed', '#0891b2', '#db2777']
  const clipId = `d3-line-clip-${getCurrentInstance()!.uid}`
  const frameRef = ref<HTMLElement | null>(null)
  const svgRef = ref<SVGSVGElement | null>(null)
  const { width, height } = useChartSize(frameRef)
  const hoverIndex = ref<number | null>(null)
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
    const configured = scalesOptions.value.x?.ticks?.maxTicksLimit
    const maximum = Math.max(2, configured ?? Math.floor((plot.value.right - plot.value.left) / 72))
    const step = Math.max(1, Math.ceil(indices.length / maximum))
    const ticks = indices.filter((_, index) => index % step === 0)
    const last = indices[indices.length - 1]
    if (ticks[ticks.length - 1] !== last) ticks.push(last)
    return ticks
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
      const color = dataset.borderColor || palette[datasetIndex % palette.length]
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
        pointRadius: Number(dataset.pointRadius ?? 2.5),
        points,
      }
    }),
  )

  const primaryAxis = computed(
    () => axisModels.value.find((axis) => axis.position === 'left') ?? axisModels.value[0],
  )
  const showLegend = computed(() => chartOptions.value.plugins?.legend?.display !== false)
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
        color: item.dataset.borderColor || palette[item.datasetIndex % palette.length],
        text: custom.length
          ? custom
          : [`${item.dataset.label || 'Value'}: ${formatDefault(item.parsed.y ?? 0)}`],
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
    return {
      left: `${tooltipX.value}px`,
      top: `${tooltipY.value}px`,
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

  function onPointerMove(event: MouseEvent) {
    if (!svgRef.value || !visibleIndices.value.length) return
    const [x, y] = pointer(event, svgRef.value)
    if (x < plot.value.left || x > plot.value.right || y < plot.value.top || y > plot.value.bottom) {
      hoverIndex.value = null
      return
    }
    let nearest = visibleIndices.value[0]
    let distance = Number.POSITIVE_INFINITY
    for (const index of visibleIndices.value) {
      const position = xScale.value(index)
      if (position === undefined) continue
      const nextDistance = Math.abs(position - x)
      if (nextDistance < distance) {
        distance = nextDistance
        nearest = index
      }
    }
    hoverIndex.value = nearest
    tooltipX.value = Math.max(8, Math.min(width.value - 210, x + 12))
    tooltipY.value = Math.max(8, Math.min(height.value - 80, y - 18))
  }

  function onWheel(event: WheelEvent) {
    if (!chartOptions.value.plugins?.zoom?.zoom?.wheel?.enabled || props.data.labels.length < 4) return
    event.preventDefault()
    const current = zoomBounds.value
    const currentCount = current.end - current.start + 1
    const nextCount = Math.max(
      3,
      Math.min(props.data.labels.length, Math.round(currentCount * (event.deltaY < 0 ? 0.8 : 1.25))),
    )
    const rect = svgRef.value?.getBoundingClientRect()
    const ratio = rect?.width ? Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width)) : 0.5
    const anchor = current.start + Math.round((currentCount - 1) * ratio)
    let start = Math.round(anchor - (nextCount - 1) * ratio)
    start = Math.max(0, Math.min(props.data.labels.length - nextCount, start))
    zoomStart.value = start
    zoomEnd.value = start + nextCount - 1
  }

  function resetZoom() {
    zoomStart.value = 0
    zoomEnd.value = Number.MAX_SAFE_INTEGER
    hoverIndex.value = null
  }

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
    hoverIndex,
    onWheel,
    clipId,
    plot,
    primaryAxis,
    hoverX,
    hoverItems,
    axisModels,
    palette,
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
              <span key={series.datasetIndex} data-s-1c3e8b3fe="" className="d3-line-chart__legend-item">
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
                  'aria-label': ctx.props.ariaLabel,
                  onMouseMove: $.onPointerMove,
                  onMouseLeave: () => {
                    $.hoverIndex = null
                  },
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
                      $.seriesModels.filter((item) => item.areaPath),
                      (series) => (
                        <path
                          key={`area-${series.datasetIndex}`}
                          {...ui.dom({ 'data-s-1c3e8b3fe': '', d: series.areaPath, fill: series.fillColor })}
                        />
                      ),
                    )}
                    {ui.list($.seriesModels, (series) => (
                      <path
                        key={`line-${series.datasetIndex}`}
                        {...ui.dom({
                          'data-s-1c3e8b3fe': '',
                          d: series.linePath,
                          fill: 'none',
                          stroke: series.color,
                          strokeWidth: series.lineWidth,
                          strokeDasharray: series.dash,
                          strokeLinecap: 'round',
                          strokeLinejoin: 'round',
                        })}
                      />
                    ))}
                    {ui.list($.seriesModels, (series) => (
                      <ui.Fragment key={`points-${series.datasetIndex}`}>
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
                      </ui.Fragment>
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
                          fill: item.dataset.borderColor || $.palette[item.datasetIndex % $.palette.length],
                          stroke: '#ffffff',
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
      </div>
    ),
    { handle: exposedHandle },
  )
})
