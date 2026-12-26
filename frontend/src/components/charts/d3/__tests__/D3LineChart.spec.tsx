import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { lab, rgb } from 'd3'
import { afterEach, describe, expect, it } from 'vitest'
import { chartPalette } from '../chartPalette'
import D3LineChart from '../D3LineChart'

// Machado et al. (2009), severity 1.0. Apply to linear RGB, not encoded sRGB.
const simulations = {
  protanopia: [
    [0.152286, 1.052583, -0.204868],
    [0.114503, 0.786281, 0.099216],
    [-0.003882, -0.048116, 1.051998],
  ],
  deuteranopia: [
    [0.367322, 0.860646, -0.227968],
    [0.280085, 0.672501, 0.047413],
    [-0.01182, 0.04294, 0.968881],
  ],
}

function linear(color: string) {
  const { r, g, b } = rgb(color)
  return [r, g, b].map(channel => {
    const x = channel / 255
    return x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4
  })
}

function luminance(color: string) {
  const [r, g, b] = linear(color)
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

function simulate(color: string, matrix: number[][]) {
  const channels = linear(color)
  const [r, g, b] = matrix.map(row => {
    const x = Math.max(0, Math.min(1, row.reduce((sum, v, i) => sum + v * channels[i], 0)))
    return 255 * (x <= 0.0031308 ? 12.92 * x : 1.055 * x ** (1 / 2.4) - 0.055)
  })
  return lab(rgb(r, g, b))
}

describe.each([false, true])('chartPalette(dark = %s)', dark => {
  const colors = chartPalette(dark)
  it('contrasts at least 3:1 on cards and muted surfaces', () => {
    expect(new Set(colors).size).toBe(6)
    expect(colors).toHaveLength(6)
    for (const background of dark ? ['#151619', '#27272a'] : ['#ffffff', '#f4f4f5']) {
      for (const color of colors) {
        const a = luminance(background)
        const b = luminance(color)
        expect((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05), color).toBeGreaterThanOrEqual(3)
      }
    }
  })

  for (const [name, matrix] of Object.entries(simulations)) {
    it(`keeps adjacent colours at least 20 ΔE76 apart under ${name}, including wraparound`, () => {
      const simulated = colors.map(color => simulate(color, matrix))
      simulated.forEach((a, i) => {
        const b = simulated[(i + 1) % simulated.length]
        expect(Math.hypot(a.l - b.l, a.a - b.a, a.b - b.b), colors[i]).toBeGreaterThanOrEqual(20)
      })
    })
  }
})

const data = {
  labels: ['A', 'B', 'C', 'D'],
  datasets: [
    { label: 'Requests', data: [1.23456789, null, 3, 4], fill: true },
    { label: 'Errors', data: [0, null, 1, 2], pointRadius: 0 },
  ],
}

afterEach(() => {
  cleanup()
  document.documentElement.classList.remove('dark')
})

it('uses the live theme for round 2px lines and preserves explicit styles', async () => {
  const { container, rerender } = render(<D3LineChart data={data} />)
  const line = container.querySelector('g[data-series="0"] path')!
  expect(line.getAttribute('stroke-width')).toBe('2')
  expect(line.getAttribute('stroke-linejoin')).toBe('round')
  expect(line.getAttribute('stroke-linecap')).toBe('round')
  expect(line.getAttribute('stroke')).toBe(chartPalette(false)[0])
  document.documentElement.classList.add('dark')
  await waitFor(() => expect(line.getAttribute('stroke')).toBe(chartPalette(true)[0]))
  rerender(<D3LineChart data={{ ...data, datasets: [{ ...data.datasets[0], borderColor: '#123abc', borderWidth: 3 }] }} />)
  expect(line.getAttribute('stroke')).toBe('#123abc')
  expect(line.getAttribute('stroke-width')).toBe('3')
})

it('navigates exact values, skips gaps and supplies the full labelled table', () => {
  render(<D3LineChart data={data} ariaLabel="Traffic" />)
  const chart = screen.getByRole('img', { name: 'Traffic' })
  const table = screen.getByRole('table', { name: 'Traffic' })
  expect(table.parentElement?.classList.contains('sr-only')).toBe(true)
  expect(table.querySelectorAll('tbody tr')).toHaveLength(4)
  expect(table.querySelector('tbody td')?.textContent).toBe('1.23456789')
  fireEvent.focus(chart)
  expect(screen.getByRole('tooltip').textContent).toContain('Requests: 1.23456789')
  fireEvent.keyDown(chart, { key: 'ArrowRight' })
  expect(screen.getByRole('tooltip').textContent).toContain('CRequests: 3')
  fireEvent.keyDown(chart, { key: 'End' })
  expect(screen.getByRole('tooltip').textContent).toContain('DRequests: 4')
  fireEvent.keyDown(chart, { key: 'Escape' })
  expect(screen.queryByRole('tooltip')).toBeNull()
})

it('supports series selection without a legend, keyboard zoom and custom tooltip callbacks', () => {
  const options = {
    plugins: {
      legend: { display: false },
      zoom: { zoom: { wheel: { enabled: true } } },
      tooltip: { callbacks: { label: ({ raw }: { raw: number }) => `${raw} units` } },
    },
  }
  render(<D3LineChart data={data} options={options} />)
  const chart = screen.getByRole('img')
  fireEvent.focus(chart)
  fireEvent.keyDown(chart, { key: 'ArrowDown' })
  expect(chart.querySelector('g[data-series="1"]')?.getAttribute('opacity')).toBe('0.2')
  expect(screen.getByRole('tooltip').textContent).toContain('1.23456789 units')
  fireEvent.keyDown(chart, { key: '+' })
  fireEvent.keyDown(chart, { key: 'End' })
  expect(screen.getByRole('tooltip').textContent).toContain('C3 units')
  fireEvent.keyDown(chart, { key: '-' })
  fireEvent.keyDown(chart, { key: 'End' })
  expect(screen.getByRole('tooltip').textContent).toContain('D4 units')
})

it('highlights the active legend or line and restores keyboard focus after pointer exit', () => {
  const { container } = render(<D3LineChart data={data} />)
  const first = container.querySelector('g[data-series="0"]')!
  const second = container.querySelector('g[data-series="1"]')!
  const legend = screen.getByText('Errors', { selector: 'span' }).parentElement!
  fireEvent.mouseEnter(legend)
  expect(first.getAttribute('opacity')).toBe('0.2')
  fireEvent.mouseLeave(legend)
  fireEvent.focus(legend)
  expect(first.getAttribute('opacity')).toBe('0.2')
  fireEvent.mouseMove(first.querySelector('path')!, { clientX: 80, clientY: 80 })
  expect(second.getAttribute('opacity')).toBe('0.2')
  expect(screen.getByRole('tooltip').textContent).toContain('Requests: 1.23456789')
  fireEvent.mouseLeave(screen.getByRole('img'))
  expect(first.getAttribute('opacity')).toBe('0.2')
  fireEvent.blur(legend)
  expect(first.getAttribute('opacity')).toBe('1')
  expect(screen.queryByRole('tooltip')).toBeNull()
})
