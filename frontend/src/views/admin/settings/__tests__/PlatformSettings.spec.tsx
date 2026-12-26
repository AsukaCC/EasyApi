import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { reactive } from '@/ui/state'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { LiquidProviders } from '@/components/liquid'
import type { CustomEndpoint } from '@/types'
import PlatformSettings from '../PlatformSettings'

vi.mock('@/i18n', () => ({
  useI18n: () => ({
    t: (key: string, options?: { n: number }) => key.replace('admin.settings.site.', '') + (options?.n ?? ''),
  }),
}))

afterEach(cleanup)

function editor() {
  const form = reactive({
    site_name: 'EasySub2api', site_subtitle: '', site_logo: '', theme_accent: '#0a84ff',
    backend_mode_enabled: false, api_base_url: '', doc_url: '', contact_info: '',
    home_content: '', compact_home_enabled: false, hide_ccs_import_button: false,
    table_default_page_size: 20, custom_endpoints: [] as CustomEndpoint[],
  })
  const onEdit = vi.fn()
  const onPageSizesChange = vi.fn()
  const panel = (topic: string) => (
    <LiquidProviders locale="en">
      <PlatformSettings form={form} topic={topic} pageSizes="10, 20"
        onEdit={onEdit} onPageSizesChange={onPageSizesChange} />
    </LiquidProviders>
  )
  const view = render(panel('site'))
  return { form, onEdit, onPageSizesChange, open: (topic: string) => view.rerender(panel(topic)) }
}

describe('platform settings', () => {
  it('shows the default branding without writing to the form and preserves drafts between topics', () => {
    const { form, onEdit, open } = editor()
    const name = () => screen.getByRole<HTMLInputElement>('textbox', { name: 'siteName' })
    expect(name().value).toBe('EasyApi')
    expect(form.site_name).toBe('EasySub2api')
    expect(onEdit).not.toHaveBeenCalled()
    fireEvent.change(name(), { target: { value: 'My workspace' } })
    fireEvent.click(screen.getByRole('switch', { name: 'backendMode' }))
    expect(form.backend_mode_enabled).toBe(true)
    open('layout')
    expect(screen.queryByRole('textbox', { name: 'siteName' })).toBeNull()
    fireEvent.change(screen.getByLabelText('homeContent'), { target: { value: 'https://example.invalid/' } })
    expect(screen.getByText('homeContentIframeWarning')).toBeTruthy()
    fireEvent.change(screen.getByLabelText('homeContent'), { target: { value: '## Title' } })
    expect(screen.queryByText('homeContentIframeWarning')).toBeNull()
    open('site')
    expect(name().value).toBe('My workspace')
    expect(form.home_content).toBe('## Title')
    expect(onEdit).toHaveBeenCalled()
  })

  it('keeps preset and custom colors in sync', () => {
    const { form } = editor()
    const preset = screen.getByRole('button', { name: 'colors.purple' })
    const color = screen.getByLabelText<HTMLInputElement>('themeAccentCustom')
    fireEvent.click(preset)
    expect(color.value).toBe('#7c3aed')
    expect(preset.getAttribute('aria-pressed')).toBe('true')
    fireEvent.change(color, { target: { value: '#1278dc' } })
    expect(form.theme_accent).toBe('#1278dc')
    expect(preset.getAttribute('aria-pressed')).toBe('false')
  })

  it('rejects invalid uploads, previews an uploaded logo and restores the default', async () => {
    const { form } = editor()
    const upload = screen.getByLabelText('uploadLogo')
    const logo = screen.getByRole<HTMLImageElement>('img', { name: 'siteLogo' })
    const select = (file: File) => fireEvent.change(upload, { target: { files: [file] } })
    select(new File(['text'], 'other.txt', { type: 'text/plain' }))
    expect(screen.getByRole('alert').textContent).toBe('common.selectImageFile')
    select(new File([new Uint8Array(300 * 1024 + 1)], 'large.png', { type: 'image/png' }))
    expect(screen.getByRole('alert').textContent).toBe('common.fileTooLargeKb')
    expect(form.site_logo).toBe('')
    select(new File(['<svg xmlns="http://www.w3.org/2000/svg"/>'], 'tiny.svg', { type: 'image/svg+xml' }))
    await waitFor(() => expect(logo.getAttribute('src')).toMatch(/^data:image\/svg\+xml/))
    expect(screen.queryByRole('alert')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'restoreLogo' }))
    expect(form.site_logo).toBe('')
    expect(logo.getAttribute('src')).toBe('/logo.svg')
  })

  it('edits pagination and endpoints without submitting the form', () => {
    const { form, onPageSizesChange, open } = editor()
    open('layout')
    fireEvent.change(screen.getByLabelText('tableDefaultPageSize'), { target: { value: '25' } })
    fireEvent.change(screen.getByLabelText('tablePageSizeOptions'), { target: { value: '25, 50' } })
    expect(form.table_default_page_size).toBe(25)
    expect(onPageSizesChange).toHaveBeenCalledWith('25, 50')
    const add = screen.getByRole<HTMLButtonElement>('button', { name: 'customEndpoints.add' })
    expect(add.type).toBe('button')
    fireEvent.click(add)
    fireEvent.click(add)
    fireEvent.change(screen.getAllByLabelText('customEndpoints.endpointUrl')[1], {
      target: { value: 'https://api.example.invalid' },
    })
    fireEvent.click(screen.getByRole('button', { name: 'customEndpoints.remove1' }))
    expect(form.custom_endpoints).toHaveLength(1)
    expect(form.custom_endpoints[0].endpoint).toBe('https://api.example.invalid')
  })
})
