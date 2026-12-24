import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { UserSupportedModelPricing } from '@/api/channels'
import ChannelTags from '../ChannelTags'
import SupportedModelChip from '../SupportedModelChip'
import AvailableChannelsTable from '../AvailableChannelsTable'

vi.mock('@/stores/app', () => ({ useAppStore: () => ({}) }))
vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key.split('.').at(-1) }) }))

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

const price: UserSupportedModelPricing = {
  billing_mode: 'token', input_price: 0.000002, output_price: 0.000008,
  cache_read_price: 0.0000005, cache_write_price: null, image_input_price: null,
  image_output_price: null, per_request_price: null, intervals: [],
}

function chip(pricing: UserSupportedModelPricing | null) {
  return <SupportedModelChip model={{ name: 'model-A', platform: 'openai', pricing }}
    noPricingLabel="No pricing" showPlatform={false} />
}

describe('channel pricing', () => {
  it.each([
    [price, '$2 unitPerMillion'],
    [{ ...price, billing_mode: 'per_request', per_request_price: 0.5 }, '$0.5 unitPerRequest'],
    [{ ...price, billing_mode: 'image', image_output_price: 0.25 }, '$0.25 unitPerRequest'],
    [null, 'No pricing'],
  ] as const)('keeps an opaque pricing panel for %s', async (pricing, text) => {
    render(chip(pricing))
    fireEvent.click(screen.getByRole('button', { name: 'model-A' }))
    const panel = await screen.findByRole('dialog')
    expect(panel.getAttribute('data-glass')).toBe('off')
    expect(within(panel).getByText(text)).toBeTruthy()
  })
})

describe('available channel list', () => {
  it('keeps the five-column table, mobile cards and the empty-model fallback', () => {
    const columns = { name: 'Channel', description: 'About', platform: 'Platform', groups: 'Groups', supportedModels: 'Models' }
    render(<AvailableChannelsTable columns={columns} loading={false} userGroupRates={{}} noPricingLabel="No price"
      noModelsLabel="No models" emptyLabel="Empty" pricingKeyPrefix="availableChannels.pricing"
      rows={[{ name: 'Primary', description: '', platforms: [{ platform: 'openai', groups: [], supported_models: [] }] }]} />)
    const desktop = screen.getByTestId('desktop-channels')
    expect(within(desktop).getAllByRole('columnheader')).toHaveLength(5)
    expect(desktop.closest('.table-wrapper')).toBeTruthy()
    expect(within(desktop).getByText('No models')).toBeTruthy()
    expect(within(screen.getByTestId('mobile-channels')).getByText('No models')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'viewAllModels' })).toBeNull()
  })

  it('reserves room for the ellipsis only if a third line exists and restores tags after resizing', () => {
    let measure = () => {}
    vi.stubGlobal('ResizeObserver', class {
      constructor(callback: () => void) { measure = callback }
      observe() {}
      disconnect() {}
    })
    const items = ['A', 'B', 'C', 'D', 'E'].map(name => <span key={name}>{name}</span>)
    render(<ChannelTags channel="Primary" kind="models" label="Models" empty="No models" items={items} />)
    const list = screen.getByText('A').parentElement!.parentElement!
    const more = list.nextElementSibling!
    const sizes = (cols: number) => {
      const width = cols * 80
      vi.spyOn(list, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, width, 52))
      vi.spyOn(more, 'getBoundingClientRect').mockReturnValue(new DOMRect(width - 32, 28, 32, 24))
      Array.from(list.children).forEach((item, i) => {
        vi.spyOn(item, 'getBoundingClientRect').mockReturnValue(new DOMRect((i % cols) * 80, Math.floor(i / cols) * 28, 76, 24))
      })
      act(measure)
    }
    sizes(3)
    expect(list.querySelectorAll('[inert]')).toHaveLength(0)
    expect(screen.queryByRole('button', { name: 'viewAllModels' })).toBeNull()
    sizes(2)
    expect(list.querySelectorAll('[inert]')).toHaveLength(2)
    expect(screen.getByRole('button', { name: 'viewAllModels' })).toBeTruthy()
    sizes(3)
    expect(list.querySelectorAll('[inert]')).toHaveLength(0)
    expect(screen.queryByRole('button', { name: 'viewAllModels' })).toBeNull()
  })
})
