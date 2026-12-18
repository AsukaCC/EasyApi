import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import BulkFingerprintModal from '../BulkFingerprintModal.vue'
import { getFingerprintKeys, getFingerprintModels, getFingerprintSchedule, setFingerprintSchedule, startModelFingerprint } from '@/api/admin/modelFingerprint'

vi.mock('vue-i18n', async importOriginal => ({ ...await importOriginal<typeof import('vue-i18n')>(), useI18n: () => ({ t: (key: string) => key }) }))
vi.mock('@/api/admin/modelFingerprint', async importOriginal => ({
  ...await importOriginal<typeof import('@/api/admin/modelFingerprint')>(),
  getFingerprintKeys: vi.fn(), getFingerprintModels: vi.fn(), getFingerprintSchedule: vi.fn(),
  setFingerprintSchedule: vi.fn(), startModelFingerprint: vi.fn()
}))

const schedule = {
  enabled: true, tests_per_day: 6,
  time_window: { start_hour: 9, end_hour: 18, timezone: 'Asia/Shanghai' },
  options: { api_key_id: 'key', model_id: 'model', protocol: 'auto' as const, reasoning_effort: 'high' }
}
const mountModal = (count = 2) => mount(BulkFingerprintModal, {
  props: { targets: Array.from({ length: count }, (_, i) => ({ id: String(i), name: `Account ${i}` })) },
  global: { stubs: {
    BaseDialog: { template: '<div><slot /><slot name="footer" /></div>' },
    Select: {
      props: ['options', 'modelValue', 'valueKey'], emits: ['update:modelValue'],
      template: `<select :value="modelValue" @change="$emit('update:modelValue', $event.target.value)">
        <option v-for="item in options" :key="item.id || item.value" :value="item[valueKey || 'value']">{{ item.name || item.id || item.value }}</option>
      </select>`
    }
  } }
})

describe('Bulk model attribution schedules', () => {
  beforeEach(() => {
    vi.resetAllMocks()
    vi.mocked(getFingerprintKeys).mockResolvedValue([{ id: 'key', name: 'Key' }])
    vi.mocked(getFingerprintModels).mockResolvedValue([{ id: 'model', display_name: 'Model', reasoning_levels: ['high'] }])
    vi.mocked(setFingerprintSchedule).mockResolvedValue(schedule)
  })

  it('saves only on apply, shows per-account errors and removes just successful IDs from selection', async () => {
    vi.mocked(setFingerprintSchedule).mockRejectedValueOnce({ reason: 'FINGERPRINT_API_KEY_PLATFORM' })
    const wrapper = mountModal()
    await flushPromises()
    expect(getFingerprintKeys).toHaveBeenCalledTimes(1)
    const [reference, key, , model, effort] = wrapper.findAll('select')
    await reference.setValue('1')
    await flushPromises()
    await key.setValue('key')
    await flushPromises()
    expect(getFingerprintModels).toHaveBeenCalledWith('1', 'key', expect.any(AbortSignal))
    await model.setValue('model')
    await effort.setValue('high')
    await wrapper.get('#fingerprint-start-hour').setValue('9')
    await wrapper.get('#fingerprint-end-hour').setValue('10')
    await wrapper.get('#fingerprint-tests-per-day').setValue(61)
    expect(wrapper.get('.btn-primary').attributes('disabled')).toBeDefined()
    await wrapper.get('#fingerprint-end-hour').setValue('18')
    await wrapper.get('#fingerprint-tests-per-day').setValue(6)
    expect(setFingerprintSchedule).not.toHaveBeenCalled()
    await wrapper.get('.btn-primary').trigger('click')
    await flushPromises()
    expect(setFingerprintSchedule).toHaveBeenCalledTimes(2)
    for (const id of ['0', '1']) expect(setFingerprintSchedule).toHaveBeenCalledWith(id, schedule)
    expect(wrapper.get('.failed').text()).toContain('Account 0')
    expect(wrapper.get('.failed').text()).toContain('groupMismatch')
    expect(wrapper.emitted('saved')).toEqual([[['1']]])
    expect(startModelFingerprint).not.toHaveBeenCalled()
    wrapper.unmount()
  })

  it('discards stale models when a different reference account is chosen and can retry a failed catalog', async () => {
    let resolve!: (models: Awaited<ReturnType<typeof getFingerprintModels>>) => void
    vi.mocked(getFingerprintModels).mockImplementationOnce(() => new Promise(done => { resolve = done }))
      .mockRejectedValueOnce(new Error('temporarily unavailable'))
    const wrapper = mountModal()
    await flushPromises()
    const [reference, key, , model] = wrapper.findAll('select')
    await key.setValue('key')
    await reference.setValue('1')
    await flushPromises()
    await key.setValue('key')
    await flushPromises()
    resolve([{ id: 'old', display_name: 'Old', reasoning_levels: [] }])
    await flushPromises()
    expect(model.text()).not.toContain('old')
    expect(wrapper.get('[role="alert"]').text()).toContain('temporarily unavailable')
    await wrapper.get('.bulk-fingerprint button').trigger('click')
    await flushPromises()
    expect(model.text()).toContain('model')
    expect(getFingerprintKeys).toHaveBeenCalledTimes(2)
    expect(setFingerprintSchedule).not.toHaveBeenCalled()
    wrapper.unmount()
  })

  it('disables without a usable key, retaining each existing plan and skipping disabled ones', async () => {
    vi.mocked(getFingerprintKeys).mockRejectedValue(new Error('offline'))
    vi.mocked(getFingerprintSchedule).mockResolvedValueOnce(schedule)
      .mockResolvedValueOnce({ ...schedule, enabled: false }).mockRejectedValueOnce(new Error('read failed'))
    const wrapper = mountModal(3)
    await flushPromises()
    await wrapper.get('[value="disable"]').setValue()
    await wrapper.get('.btn-primary').trigger('click')
    await flushPromises()
    expect(setFingerprintSchedule).toHaveBeenCalledTimes(1)
    expect(setFingerprintSchedule).toHaveBeenCalledWith('0', { ...schedule, enabled: false })
    expect(wrapper.get('.failed').text()).toContain('read failed')
    expect(wrapper.emitted('saved')?.[0][0]).toEqual(expect.arrayContaining(['0', '1']))
    wrapper.unmount()
  })

  it('limits concurrent requests and guards close and resubmission during a batch', async () => {
    let release!: () => void
    const pending = new Promise<void>(resolve => { release = resolve })
    vi.mocked(getFingerprintSchedule).mockImplementation(async () => { await pending; return schedule })
    const wrapper = mountModal(9)
    await wrapper.get('[value="disable"]').setValue()
    await wrapper.get('.btn-primary').trigger('click')
    await wrapper.get('.btn-primary').trigger('click')
    await wrapper.get('.btn-secondary').trigger('click')
    expect(wrapper.emitted('close')).toBeUndefined()
    expect(getFingerprintSchedule).toHaveBeenCalledTimes(4)
    release()
    await flushPromises()
    expect(setFingerprintSchedule).toHaveBeenCalledTimes(9)
    expect(wrapper.findAll('li')).toHaveLength(9)
    wrapper.unmount()
  })
})
