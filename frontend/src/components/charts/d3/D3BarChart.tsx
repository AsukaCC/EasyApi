import { pointer, range, scaleBand, scaleLinear } from 'd3'
import { computed, ref, type CSSProperties } from '@/ui/state'
import type { D3ChartData, D3ChartOptions, D3LineTooltipItem } from './chartTypes'
import { useChartSize } from './useChartSize'
import './D3BarChart.css'

import * as ui from '@/ui/view'

export default ui.view('D3BarChart', ['data', 'options', 'ariaLabel'], [], [], (ctx) => {
  interface AxisOptions {
    display?: boolean
    min?: number
    max?: number
    suggestedMax?: number
    beginAtZero?: boolean
    grid?: { display?: boolean; color?: string; borderDash?: number[] }
    ticks?: {
      color?: string
      maxTicksLimit?: number
      callback?: (value: string | number) => unknown
      font?: { size?: number }
    }
    title?: { display?: boolean; text?: string; color?: string; font?: { size?: number } }
  }

  interface BarOptions {
    plugins?: {
      legend?: {
        display?: boolean
        align?: string
        labels?: { color?: string; font?: { size?: number }; padding?: number }
      }
      tooltip?: {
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
    }
    scales?: Record<string, AxisOptions>
  }

  interface BarModel {
    datasetIndex: number
    dataIndex: number
    x: number
    y: number
    width: number
    height: number
    value: number
    color: string
    radius: number
  }

  const props = ctx.defaults<{
    data: D3ChartData
    options?: D3ChartOptions
    ariaLabel?: string
  }>({
    options: () => ({}),
    ariaLabel: 'Bar chart',
  })

  const palette = ['#2563eb', '#059669', '#d97706', '#dc2626', '#7c3aed', '#0891b2']
  const frameRef = ref<HTMLElement | null>(null)
  const { width, height } = useChartSize(frameRef)
  const hovered = ref<{ datasetIndex: number; dataIndex: number } | null>(null)
  const tooltipX = ref(0)
  const tooltipY = ref(0)
  const chartOptions = computed(() => props.options as BarOptions)
  const xOptions = computed(() => chartOptions.value.scales?.x ?? {})
  const yOptions = computed(() => chartOptions.value.scales?.y ?? {})

  const plot = computed(() => ({
    left: yOptions.value.title?.display ? 70 : 52,
    right: Math.max(53, width.value - 16),
    top: 10,
    bottom: Math.max(11, height.value - 36),
  }))

  const indices = computed(() => range(props.data.labels.length))
  const xScale = computed(() =>
    scaleBand<number>().domain(indices.value).range([plot.value.left, plot.value.right]).padding(0.18),
  )
  const groupScale = computed(() =>
    scaleBand<number>()
      .domain(range(props.data.datasets.length))
      .range([0, xScale.value.bandwidth()])
      .padding(props.data.datasets.length > 1 ? 0.1 : 0),
  )

  const yScale = computed(() => {
    const values = props.data.datasets
      .flatMap((dataset) => dataset.data.map(numericValue))
      .filter((value): value is number => value !== null)
    const dataMin = values.length ? Math.min(...values) : 0
    const dataMax = values.length ? Math.max(...values) : 1
    let minimum = yOptions.value.min ?? (yOptions.value.beginAtZero !== false && dataMin >= 0 ? 0 : dataMin)
    let maximum =
      yOptions.value.max ?? Math.max(dataMax, yOptions.value.suggestedMax ?? Number.NEGATIVE_INFINITY)
    if (!Number.isFinite(minimum)) minimum = 0
    if (!Number.isFinite(maximum)) maximum = 1
    if (minimum === maximum) maximum = minimum === 0 ? 1 : minimum + Math.abs(minimum * 0.1)
    const scale = scaleLinear().domain([minimum, maximum]).range([plot.value.bottom, plot.value.top])
    if (yOptions.value.min === undefined && yOptions.value.max === undefined) scale.nice(5)
    return scale
  })

  const bars = computed<BarModel[]>(() =>
    props.data.datasets.flatMap((dataset, datasetIndex) => {
      const zeroY = yScale.value(Math.max(yScale.value.domain()[0], Math.min(0, yScale.value.domain()[1])))
      return indices.value.flatMap((dataIndex) => {
        const value = numericValue(dataset.data[dataIndex])
        if (value === null) return []
        const valueY = yScale.value(value)
        const baseX = xScale.value(dataIndex)
        const groupX = groupScale.value(datasetIndex)
        if (baseX === undefined || groupX === undefined) return []
        return [
          {
            datasetIndex,
            dataIndex,
            x: baseX + groupX,
            y: Math.min(valueY, zeroY),
            width: groupScale.value.bandwidth(),
            height: Math.max(1, Math.abs(zeroY - valueY)),
            value,
            color: colorAt(datasetIndex, dataIndex),
            radius: Number(dataset.borderRadius ?? 3),
          },
        ]
      })
    }),
  )

  const yTicks = computed(() => yScale.value.ticks(5))
  const xTicks = computed(() => {
    const maximum = Math.max(
      2,
      xOptions.value.ticks?.maxTicksLimit ?? Math.floor((plot.value.right - plot.value.left) / 64),
    )
    const step = Math.max(1, Math.ceil(indices.value.length / maximum))
    const ticks = indices.value.filter((_, index) => index % step === 0)
    const last = indices.value[indices.value.length - 1]
    if (last !== undefined && ticks[ticks.length - 1] !== last) ticks.push(last)
    return ticks
  })

  const showLegend = computed(() => chartOptions.value.plugins?.legend?.display !== false)
  const legendStyle = computed<CSSProperties>(() => ({
    color: chartOptions.value.plugins?.legend?.labels?.color ?? 'var(--color-text-tertiary)',
    justifyContent: chartOptions.value.plugins?.legend?.align === 'end' ? 'flex-end' : 'center',
    fontSize: `${chartOptions.value.plugins?.legend?.labels?.font?.size ?? 11}px`,
    gap: `${chartOptions.value.plugins?.legend?.labels?.padding ?? 12}px`,
  }))

  const tooltipItem = computed<D3LineTooltipItem | null>(() => {
    if (!hovered.value) return null
    const dataset = props.data.datasets[hovered.value.datasetIndex]
    const raw = dataset?.data[hovered.value.dataIndex]
    const value = numericValue(raw)
    if (!dataset || value === null) return null
    return {
      dataset,
      datasetIndex: hovered.value.datasetIndex,
      dataIndex: hovered.value.dataIndex,
      label: String(props.data.labels[hovered.value.dataIndex] ?? ''),
      raw,
      parsed: { x: hovered.value.dataIndex, y: value },
    }
  })

  const tooltipContent = computed(() => {
    const item = tooltipItem.value
    if (!item) return null
    const callbacks = chartOptions.value.plugins?.tooltip?.callbacks
    const customTitle = normalizeText(callbacks?.title?.([item]))
    const customLabel = normalizeText(callbacks?.label?.(item))
    return {
      title: customTitle.length ? customTitle : [item.label],
      body: customLabel.length
        ? customLabel
        : [`${item.dataset.label || 'Value'}: ${formatDefault(item.parsed.y ?? 0)}`],
      footer: normalizeText(callbacks?.footer?.([item])),
      color: colorAt(item.datasetIndex, item.dataIndex),
      displayColors: chartOptions.value.plugins?.tooltip?.displayColors !== false,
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

  function numericValue(value: unknown): number | null {
    if (value === null || value === undefined || value === '') return null
    const result = Number(value)
    return Number.isFinite(result) ? result : null
  }

  function colorAt(datasetIndex: number, dataIndex: number) {
    const background = props.data.datasets[datasetIndex]?.backgroundColor
    if (Array.isArray(background))
      return String(background[dataIndex] ?? palette[datasetIndex % palette.length])
    if (typeof background === 'string') return background
    return palette[datasetIndex % palette.length]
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
    const callback = xOptions.value.ticks?.callback
    return callback ? String(callback(label)) : label
  }

  function formatYTick(value: number) {
    const callback = yOptions.value.ticks?.callback
    return callback ? String(callback(value)) : formatDefault(value)
  }

  function showTooltip(bar: BarModel, event: MouseEvent) {
    hovered.value = { datasetIndex: bar.datasetIndex, dataIndex: bar.dataIndex }
    if (!frameRef.value) return
    const [x, y] = pointer(event, frameRef.value)
    tooltipX.value = Math.max(8, Math.min(width.value - 190, x + 10))
    tooltipY.value = Math.max(8, Math.min(height.value - 70, y - 16))
  }

  const $ = ui.bindings({
    legendStyle,
    colorAt,
    showLegend,
    width,
    height,
    hovered,
    yTicks,
    plot,
    yScale,
    yOptions,
    bars,
    showTooltip,
    xTicks,
    xScale,
    xOptions,
    formatXTick,
    formatYTick,
    tooltipStyle,
    tooltipContent,
    tooltipTitleStyle,
  })
  return () => (
    <div data-s-5087585b3="" className="d3-bar-chart">
      {$.showLegend ? (
        <div {...ui.dom({ 'data-s-5087585b3': '', className: 'd3-bar-chart__legend', style: $.legendStyle })}>
          {ui.list(ctx.props.data.datasets, (dataset, index) => (
            <span key={index} data-s-5087585b3="" className="d3-bar-chart__legend-item">
              {
                <span
                  {...ui.dom({
                    'data-s-5087585b3': '',
                    className: 'd3-bar-chart__legend-mark',
                    style: {
                      backgroundColor: $.colorAt(index, 0),
                    },
                  })}
                />
              }
              {<span data-s-5087585b3="">{ui.text(dataset.label)}</span>}
            </span>
          ))}
        </div>
      ) : null}
      {
        <div
          {...ui.dom({
            'data-s-5087585b3': '',
            ref: ctx.attach('frameRef', frameRef),
            className: 'd3-bar-chart__frame',
          })}
        >
          {
            <svg
              {...ui.dom({
                'data-s-5087585b3': '',
                className: 'd3-bar-chart__svg',
                viewBox: `0 0 ${$.width} ${$.height}`,
                preserveAspectRatio: 'none',
                role: 'img',
                'aria-label': ctx.props.ariaLabel,
                onMouseLeave: () => {
                  $.hovered = null
                },
              })}
            >
              {<title data-s-5087585b3="">{ui.text(ctx.props.ariaLabel)}</title>}
              {$.yOptions.grid?.display !== false ? (
                <g data-s-5087585b3="">
                  {ui.list($.yTicks, (tick) => (
                    <line
                      key={`grid-${tick}`}
                      {...ui.dom({
                        'data-s-5087585b3': '',
                        x1: $.plot.left,
                        x2: $.plot.right,
                        y1: $.yScale(tick),
                        y2: $.yScale(tick),
                        stroke: $.yOptions.grid?.color ?? 'var(--color-border)',
                        strokeDasharray: $.yOptions.grid?.borderDash?.join(' '),
                      })}
                    />
                  ))}
                </g>
              ) : null}
              {ui.list($.bars, (bar) => (
                <rect
                  key={`${bar.datasetIndex}-${bar.dataIndex}`}
                  {...ui.dom({
                    'data-s-5087585b3': '',
                    className: 'd3-bar-chart__bar',
                    x: bar.x,
                    y: bar.y,
                    width: bar.width,
                    height: bar.height,
                    rx: bar.radius,
                    fill: bar.color,
                    opacity:
                      $.hovered &&
                      ($.hovered.datasetIndex !== bar.datasetIndex || $.hovered.dataIndex !== bar.dataIndex)
                        ? 0.58
                        : 0.9,
                    onMouseMove: ($event: any) => {
                      $.showTooltip(bar, $event)
                    },
                  })}
                />
              ))}
              {$.xOptions.display !== false ? (
                <g data-s-5087585b3="">
                  {
                    <line
                      {...ui.dom({
                        'data-s-5087585b3': '',
                        x1: $.plot.left,
                        x2: $.plot.right,
                        y1: $.plot.bottom,
                        y2: $.plot.bottom,
                        stroke: 'var(--color-border)',
                      })}
                    />
                  }
                  {ui.list($.xTicks, (index) => (
                    <text
                      key={`x-${index}`}
                      {...ui.dom({
                        'data-s-5087585b3': '',
                        x: ($.xScale(index) ?? $.plot.left) + $.xScale.bandwidth() / 2,
                        y: $.plot.bottom + 18,
                        textAnchor: 'middle',
                        fill: $.xOptions.ticks?.color ?? 'var(--color-text-tertiary)',
                        fontSize: $.xOptions.ticks?.font?.size ?? 10,
                      })}
                    >
                      {ui.text($.formatXTick(index))}
                    </text>
                  ))}
                </g>
              ) : null}
              {$.yOptions.display !== false ? (
                <g data-s-5087585b3="">
                  {
                    <line
                      {...ui.dom({
                        'data-s-5087585b3': '',
                        x1: $.plot.left,
                        x2: $.plot.left,
                        y1: $.plot.top,
                        y2: $.plot.bottom,
                        stroke: 'var(--color-border)',
                      })}
                    />
                  }
                  {ui.list($.yTicks, (tick) => (
                    <g key={`y-${tick}`} data-s-5087585b3="">
                      {
                        <line
                          {...ui.dom({
                            'data-s-5087585b3': '',
                            x1: $.plot.left - 4,
                            x2: $.plot.left,
                            y1: $.yScale(tick),
                            y2: $.yScale(tick),
                            stroke: 'var(--color-text-tertiary)',
                          })}
                        />
                      }
                      {
                        <text
                          {...ui.dom({
                            'data-s-5087585b3': '',
                            x: $.plot.left - 8,
                            y: $.yScale(tick) + 3,
                            textAnchor: 'end',
                            fill: $.yOptions.ticks?.color ?? 'var(--color-text-tertiary)',
                            fontSize: $.yOptions.ticks?.font?.size ?? 10,
                          })}
                        >
                          {ui.text($.formatYTick(tick))}
                        </text>
                      }
                    </g>
                  ))}
                  {$.yOptions.title?.display ? (
                    <text
                      {...ui.dom({
                        'data-s-5087585b3': '',
                        x: '12',
                        y: ($.plot.top + $.plot.bottom) / 2,
                        transform: `rotate(-90 12 ${($.plot.top + $.plot.bottom) / 2})`,
                        textAnchor: 'middle',
                        fill:
                          $.yOptions.title.color ?? $.yOptions.ticks?.color ?? 'var(--color-text-tertiary)',
                        fontSize: $.yOptions.title.font?.size ?? 11,
                      })}
                    >
                      {ui.text($.yOptions.title.text)}
                    </text>
                  ) : null}
                </g>
              ) : null}
            </svg>
          }
          {$.tooltipContent ? (
            <div
              {...ui.dom({
                'data-s-5087585b3': '',
                className: 'd3-bar-chart__tooltip',
                style: $.tooltipStyle,
              })}
            >
              {ui.list($.tooltipContent.title, (title) => (
                <div
                  key={title}
                  {...ui.dom({
                    'data-s-5087585b3': '',
                    className: 'd3-bar-chart__tooltip-title',
                    style: $.tooltipTitleStyle,
                  })}
                >
                  {ui.text(title)}
                </div>
              ))}
              {
                <div data-s-5087585b3="" className="d3-bar-chart__tooltip-line">
                  {$.tooltipContent.displayColors ? (
                    <span
                      {...ui.dom({
                        'data-s-5087585b3': '',
                        className: 'd3-bar-chart__tooltip-swatch',
                        style: {
                          backgroundColor: $.tooltipContent.color,
                        },
                      })}
                    />
                  ) : null}
                  {
                    <span data-s-5087585b3="">
                      {ui.list($.tooltipContent.body, (body) => (
                        <span key={body} data-s-5087585b3="" className="d3-bar-chart__tooltip-text">
                          {ui.text(body)}
                        </span>
                      ))}
                    </span>
                  }
                </div>
              }
              {ui.list($.tooltipContent.footer, (footer) => (
                <div key={footer} data-s-5087585b3="" className="d3-bar-chart__tooltip-footer">
                  {ui.text(footer)}
                </div>
              ))}
            </div>
          ) : null}
        </div>
      }
    </div>
  )
})
