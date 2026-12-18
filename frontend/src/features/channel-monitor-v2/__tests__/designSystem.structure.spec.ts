import { stylesFor } from '@/__tests__/generatedStyles'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'

const root = resolve(__dirname, '../../..')

function read(rel: string) {
  return readFileSync(resolve(root, rel), 'utf8')
}

describe('channel-monitor-v2 design system structure', () => {
  it('user ChannelStatus V2 shell uses page-header, card, btn, tabs utilities', () => {
    const src = read('views/user/ChannelStatusV2View.tsx')
    expect(src).toContain('page-header')
    expect(src).toContain('page-title')
    expect(src).toContain(' card')
    expect(src).toContain('btn btn-secondary')
    expect(src).toContain(' tab ')
    expect(src).toContain('tab-active')
    expect(src).toContain('badge badge-warning')
    // Compact single-row toolbar
    expect(src).toContain('monitor-toolbar')
    expect(src).toContain('clearFilters')
    expect(src).toContain('filter.platforms')
    expect(src).toContain('filter.models')
    expect(src).toContain('monitor-glass-card')
    // Overview-first KPI strip before primary viz
    expect(src.indexOf('summaryAria')).toBeLessThan(src.indexOf('MonitorTrendChart'))
    // No page-level fixed min-width that forces viewport horizontal scroll
    expect(src).not.toMatch(/min-width:\s*980px/)
    expect(src).not.toMatch(/min-w-\[980px\]/)
    expect(src).toContain('monitor-table-container')
    expect(src).toContain('views-user-channel-status-v2-view__panel-15')
    expect(stylesFor('views-user-channel-status-v2-view__panel-15')).toMatchObject({
      'max-height': 'min(52vh,520px)', overflow: 'auto',
    })
    expect(src).toContain('MonitorTrendChart')
    expect(src).toContain('api.getSnapshot(filter.value, isAdmin.value')
  })

  it('RelayPulseMatrix uses card chrome, matrix scroll, and hover tooltips (no click modal)', () => {
    const src = read('features/channel-monitor-v2/RelayPulseMatrix.tsx')
    expect(src).toContain(' card')
    expect(src).toContain('card-header')
    expect(src).toContain('card-body')
    expect(src).toContain('matrix-scroll')
    expect(stylesFor('features-channel-monitor-v2-relay-pulse-matrix__panel-5')).toMatchObject({
      'max-height': 'min(42vh,420px)', overflow: 'auto',
    })
    expect(src).toContain('pulse-tooltip')
    expect(src).toContain('monitor-glass-card')
    expect(src).not.toContain('modal-overlay')
    expect(src).not.toContain('modal-content')
  })

  it('MetricCell uses stat-card utility', () => {
    const src = read('features/channel-monitor-v2/MetricCell.tsx')
    expect(src).toContain('stat-card')
    expect(src).toContain('stat-label')
    expect(src).toContain('stat-value')
    expect(src).toContain('monitor-glass-card')
  })

  it('MonitorTrendChart uses Ops chart shell tokens', () => {
    const src = read('features/channel-monitor-v2/MonitorTrendChart.tsx')
    expect(src).toContain(' card')
    expect(src).toContain('monitor-glass-card')
    expect(src).toContain('card-header')
    expect(src).toContain('EmptyState')
    expect(stylesFor('features-channel-monitor-v2-monitor-trend-chart__section')['min-height']).toBe('360px')
  })

  it('FilterMultiSelect uses shared input chrome and dropdown utility', () => {
    const src = read('features/channel-monitor-v2/FilterMultiSelect.tsx')
    expect(src).toContain('select-trigger')
    expect(src).toContain('dropdown')
    expect(src).toContain('select-option')
    expect(src).toContain('role="listbox"')
  })

  it('MonitorSettingsPanel uses page-header, card, btn-primary, tabs', () => {
    const src = read('features/channel-monitor-v2/MonitorSettingsPanel.tsx')
    expect(src).toContain('page-header')
    expect(src).toContain('btn btn-primary')
    expect(src).toContain(' card')
    expect(src).toContain('tab-active')
    expect(src).toContain('features-channel-monitor-v2-monitor-settings-panel__panel-12')
    expect(stylesFor('features-channel-monitor-v2-monitor-settings-panel__panel-12')).toMatchObject({
      'max-height': 'min(40vh,280px)', 'overflow-y': 'auto',
    })
  })

  it('admin ChannelMonitorView delegates to the V2 shell with shared tabs', () => {
    expect(read('views/admin/ChannelMonitorView.tsx')).toContain('<ChannelStatusV2View />')
    const src = read('views/user/ChannelStatusV2View.tsx')
    expect(src).toContain('page-header')
    expect(src).toContain('page-title')
    expect(src).toContain('tabs monitor-tabs')
    expect(src).toContain('tab-active')
    expect(src).toContain('role="tablist"')
  })
})
