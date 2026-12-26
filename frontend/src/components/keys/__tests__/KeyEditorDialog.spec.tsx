import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { LiquidProviders } from '@/components/liquid'
import { reactive } from '@/ui/state'
import type { ApiKey, Group } from '@/types'
import KeyEditorDialog, { newKeyDraft } from '../KeyEditorDialog'

vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }), getLocale: () => 'en' }))

const group = { id: 'sample', name: 'Group', platform: 'openai', rate_multiplier: 1 } as Group

function mount(groups = [group], editing: ApiKey | null = null) {
  const form = reactive(newKeyDraft())
  if (editing) {
    form.group_id = group.id
    form.enable_rate_limit = true
  }
  const actions = {
    onClose: vi.fn(), onSubmit: vi.fn(async () => {}), onResetQuota: vi.fn(), onResetRates: vi.fn(), onPreset: vi.fn(),
  }
  render(
    <LiquidProviders locale="en">
      <KeyEditorDialog show editing={editing} form={form} groups={groups} rates={{}} saving={false}
        customKeyError="" {...actions} />
    </LiquidProviders>,
  )
  return { actions, form }
}

afterEach(cleanup)

it('keeps optional fields closed and preserves the draft when a limit is collapsed', () => {
  const { form } = mount()
  const toggle = (name: string) => fireEvent.click(screen.getByRole('switch', { name }))
  expect(screen.getAllByRole('switch')).toHaveLength(4)
  expect(document.querySelector('#ip_whitelist')).toBeNull()
  expect(document.querySelector('#rate_limit_5h')).toBeNull()
  fireEvent.change(document.querySelector('#key-quota')!, { target: { value: '21.25' } })
  expect(form.quota).toBe(21.25)
  toggle('keys.ipRestriction')
  fireEvent.change(document.querySelector('#ip_whitelist')!, { target: { value: '192.0.2.1' } })
  toggle('keys.ipRestriction')
  expect(form.enable_ip_restriction).toBe(false)
  toggle('keys.ipRestriction')
  expect((document.querySelector('#ip_whitelist') as HTMLTextAreaElement).value).toBe('192.0.2.1')
  toggle('keys.rateLimitSection')
  fireEvent.change(document.querySelector('#rate_limit_5h')!, { target: { value: '1.75' } })
  expect(form.rate_limit_5h).toBe(1.75)
  expect(newKeyDraft().rate_limit_5h).toBeNull()
})

it('does not offer submission without an available group', () => {
  const { actions } = mount([])
  expect((screen.getByRole('button', { name: 'common.create' }) as HTMLButtonElement).disabled).toBe(true)
  fireEvent.submit(document.querySelector('#key-form')!)
  expect(actions.onSubmit).not.toHaveBeenCalled()
})

it('keeps the two independent reset actions and omits custom keys when editing', () => {
  const { actions } = mount([group], {
    quota: 8, quota_used: 1, usage_5h: 2, rate_limit_5h: 3,
  } as ApiKey)
  expect(screen.queryByRole('switch', { name: 'keys.customKeyLabel' })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'keys.reset' }))
  expect(actions.onResetQuota).toHaveBeenCalledOnce()
  expect(actions.onResetRates).not.toHaveBeenCalled()
  fireEvent.click(screen.getByRole('button', { name: 'keys.resetRateLimitUsage' }))
  expect(actions.onResetRates).toHaveBeenCalledOnce()
})
