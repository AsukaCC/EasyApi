import { flushPromises, mount } from '@vue/test-utils'
import { describe, expect, it, vi } from 'vitest'
import { adminAPI } from '@/api'
import type { AdminGroup } from '@/types'
import GroupLevelRatesModal from '../GroupLevelRatesModal.vue'

vi.mock('@/api', () => ({ adminAPI: { groups: { update: vi.fn(), getModelsListCandidates: vi.fn().mockResolvedValue(['model-a', 'model-b', 'model-b', 'prefix-*']) } } }))
vi.mock('@/stores/app', () => ({ useAppStore: () => ({ showError: vi.fn() }) }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))

function mountModal() {
  const rule = { id: 'a', name: 'Morning', enabled: true, start_at: '2026-12-01T00:00:00Z', end_at: '2026-12-31T00:00:00Z', discount_coefficient: 0.8, activation_spend: 0 }
  return mount(GroupLevelRatesModal, {
    props: { show: true, group: { id: 'group', platform: 'openai', model_forwarding: { 'old-alias': 'model-a' }, models_list_config: { enabled: true, models: ['old-alias'] }, dynamic_rate_rules: [rule, { ...rule, id: 'b', model: 'old-alias', apply_user_multiplier: true }] } as AdminGroup },
    global: { stubs: { BaseDialog: { template: '<div><slot/><slot name="footer"/></div>' }, PlatformIcon: true, Icon: true, DateTimePicker: true } },
  })
}

describe('GroupLevelRatesModal user multiplier', () => {
  it('defaults legacy and new rules to off without resetting configured rules', async () => {
    const wrapper = mountModal()
    await wrapper.get('.level-rates-modal__section-heading button').trigger('click')
    expect(wrapper.findAll('select').map(select => select.element.value)).toEqual(['', 'old-alias', ''])
    expect(wrapper.findAll('[role="switch"]').map(button => button.attributes('aria-checked'))).toEqual(['false', 'true', 'false'])
    wrapper.unmount()
  })
  it('persists each switch independently', async () => {
    const wrapper = mountModal()
    await wrapper.get('#dynamic-user-rate-0').trigger('click')
    await wrapper.get('#dynamic-user-rate-1').trigger('click')
    await wrapper.get('.btn-primary').trigger('click')
    await flushPromises()
    expect(adminAPI.groups.update).toHaveBeenCalledWith('group', { dynamic_rate_rules: [
      expect.objectContaining({ id: 'a', apply_user_multiplier: true }),
      expect.objectContaining({ id: 'b', apply_user_multiplier: false }),
    ] })
    wrapper.unmount()
  })
})


describe('GroupLevelRatesModal model scope', () => {
  it('only offers mapped targets, preserves old selections and saves independent changes', async () => {
    const wrapper = mountModal()
    await flushPromises()
    expect(adminAPI.groups.getModelsListCandidates).toHaveBeenCalledWith('group', 'openai', 'dynamic_rate')
    const [first, second] = wrapper.findAll('select')
    expect(first!.findAll('option').map(option => option.element.value)).toEqual(['', 'model-a', 'model-b'])
    expect(second!.get('option[hidden][disabled]').text()).toContain('reselectModel')
    expect(second!.findAll('option:not([hidden])').map(option => option.element.value)).toEqual(['', 'model-a', 'model-b'])
    await first!.setValue('model-b')
    await second!.setValue('')
    await wrapper.get('.btn-primary').trigger('click')
    await flushPromises()
    expect(adminAPI.groups.update).toHaveBeenLastCalledWith('group', { dynamic_rate_rules: [
      expect.objectContaining({ id: 'a', model: 'model-b', discount_coefficient: 0.8 }),
      expect.objectContaining({ id: 'b', model: '' }),
    ] })
    wrapper.unmount()
  })
  it('retains the saved model if candidates are unavailable', async () => {
    vi.mocked(adminAPI.groups.getModelsListCandidates).mockRejectedValueOnce(new Error('offline'))
    const wrapper = mountModal()
    await flushPromises()
    expect(wrapper.get('[role="alert"]').text()).toContain('modelsFailed')
    expect(wrapper.findAll('select')[1]!.element.value).toBe('old-alias')
    wrapper.unmount()
  })
})
