import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import ModelFingerprintModal from '../ModelFingerprintModal.vue'
import ModelFingerprintResult from '../ModelFingerprintResult.vue'
import ModelFingerprintCell from '../ModelFingerprintCell.vue'
import type { Account } from '@/types'
import type { ModelFingerprintSnapshot } from '@/api/admin/modelFingerprint'

const { cancelModelFingerprint, getFingerprintModels, getModelFingerprint, startModelFingerprint, getFingerprintSchedule, setFingerprintSchedule, getFingerprintHistory, getFingerprintKeys } = vi.hoisted(() => ({
  cancelModelFingerprint: vi.fn(),
  getFingerprintModels: vi.fn(), getModelFingerprint: vi.fn(), startModelFingerprint: vi.fn(),
  getFingerprintSchedule: vi.fn(), setFingerprintSchedule: vi.fn(), getFingerprintHistory: vi.fn(), getFingerprintKeys: vi.fn()
}))
vi.mock('@/api/admin/modelFingerprint', async importOriginal => ({
  ...await importOriginal<typeof import('@/api/admin/modelFingerprint')>(), getModelFingerprint, startModelFingerprint, cancelModelFingerprint,
  getFingerprintModels, getFingerprintSchedule, setFingerprintSchedule, getFingerprintHistory, getFingerprintKeys
}))
vi.mock('vue-i18n', async importOriginal => ({ ...await importOriginal<typeof import('vue-i18n')>(), useI18n: () => ({ t: (key: string) => key }) }))

const running: ModelFingerprintSnapshot = {
  id: 'job-one', model: 'gpt-6-astra', status: 'running', sampling_mode: 'single_conversation',
  total: 3, completed: 0, valid: 0, started_at: '2026-09-21T00:00:00Z', expires_at: '2026-09-21T00:05:00Z'
}
const account = (id: string) => ({ id, name: `Account ${id}`, type: 'apikey', platform: 'openai', extra: {} }) as Account
const completed: ModelFingerprintSnapshot = {
  ...running, status: 'completed', finished_at: '2026-09-21T00:00:00Z',
  result: {
    revision: 'reference',
    models: [{ model: 'gpt-5.4', family: 'gpt', probability: 0.3 }, { model: 'claude-sonnet-4-6', family: 'claude', probability: 0.7 }],
    families: [{ family: 'gpt', display_name: 'GPT', probability: 0.3 }, { family: 'claude', display_name: 'Claude', probability: 0.7 }]
  }
}
const mounts: ReturnType<typeof mount>[] = []
const mountModal = () => {
  const wrapper = mount(ModelFingerprintModal, {
    props: { show: true, account: account('one') },
    global: { stubs: {
      BaseDialog: { template: '<div><slot /><slot name="footer" /></div>' },
      Select: { props: ['options', 'modelValue', 'valueKey'], emits: ['update:modelValue'], template: '<select :value="modelValue" @change="$emit(\'update:modelValue\', $event.target.value)"><option v-for="item in options" :key="item.id || item.value" :value="item[valueKey || \'value\']">{{ item.id || item.value }}</option></select>' },
      RouterLink: { template: '<a><slot /></a>' }, DataTable: true, Pagination: true,
      Icon: true
    } }
  })
  mounts.push(wrapper)
  return wrapper
}

describe('Model fingerprint workflow', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date(running.started_at))
    vi.clearAllMocks()
    getFingerprintModels.mockResolvedValue([{ id: 'gpt-6-astra', reasoning_levels: ['low', 'high'] }])
    getFingerprintKeys.mockResolvedValue([{ id: 'key-one', name: 'First key' }, { id: 'key-two', name: 'Second key' }])
    getFingerprintSchedule.mockResolvedValue({ enabled: false, options: { api_key_id: 'key-one' } })
    setFingerprintSchedule.mockResolvedValue({ enabled: true, next_run_at: '2026-09-21T01:00:00Z' })
    getFingerprintHistory.mockResolvedValue({ items: [], total: 0, page: 1, page_size: 10 })
    getModelFingerprint.mockResolvedValue(null)
    startModelFingerprint.mockResolvedValue(running)
  })
  afterEach(() => { mounts.splice(0).forEach(wrapper => wrapper.unmount()); vi.useRealTimers() })

  it.each(['queued', 'waiting', 'running'] as const)('cancels a %s job and stops polling', async status => {
    getModelFingerprint.mockResolvedValue({ ...running, status, queue_reason: 'account_busy' })
    cancelModelFingerprint.mockResolvedValue({ ...running, status: 'cancelled', finished_at: running.started_at })
    const wrapper = mountModal()
    await flushPromises()
    expect(wrapper.get('.btn-primary').attributes('disabled')).toBeDefined()
    const cancel = wrapper.findAll('button').find(button => button.text().includes('fingerprint.cancelTest'))!
    await cancel.trigger('click')
    await flushPromises()
    expect(cancelModelFingerprint).toHaveBeenCalledWith('one', 'job-one')
    expect(wrapper.text()).toContain('fingerprint.cancelled')
    expect(wrapper.get('.btn-primary').attributes('disabled')).toBeUndefined()
    const calls = getModelFingerprint.mock.calls.length
    await vi.advanceTimersByTimeAsync(6000)
    expect(getModelFingerprint).toHaveBeenCalledTimes(calls)
  })

  it('polls a queued job until it starts and preserves cancellation on errors', async () => {
    getModelFingerprint.mockResolvedValue({ ...running, status: 'queued', queue_reason: 'workers_busy' })
    const wrapper = mountModal()
    await flushPromises()
    expect(wrapper.text()).toContain('fingerprint.queue.workers_busy')
    getModelFingerprint.mockResolvedValue(running)
    await vi.advanceTimersByTimeAsync(3100)
    expect(wrapper.text()).toContain('fingerprint.inBackground')
    cancelModelFingerprint.mockRejectedValue(new Error('offline'))
    await wrapper.findAll('button').find(button => button.text().includes('fingerprint.cancelTest'))!.trigger('click')
    await flushPromises()
    expect(wrapper.get('.btn-primary').attributes('disabled')).toBeDefined()
    expect(wrapper.text()).toContain('offline')
  })

  it('selects text models and starts exactly once, then polls without generating more samples', async () => {
    const wrapper = mountModal()
    await flushPromises()
    expect(getFingerprintKeys).toHaveBeenCalledWith('one')
    expect(getFingerprintModels).toHaveBeenCalledWith('one', 'key-one')
    expect(wrapper.findAll('select')[0].findAll('option').map(item => item.text())).toEqual(['key-one', 'key-two'])
    expect(wrapper.findAll('select')[2].findAll('option').map(item => item.text())).toEqual(['gpt-6-astra'])
    const start = wrapper.get('.btn-primary')
    await start.trigger('click')
    await flushPromises()
    await start.trigger('click')
    expect(startModelFingerprint).toHaveBeenCalledTimes(1)
    expect(startModelFingerprint).toHaveBeenCalledWith('one', 'gpt-6-astra', { api_key_id: 'key-one', protocol: 'auto', reasoning_effort: '' })
    expect(start.attributes('disabled')).toBeDefined()
    getModelFingerprint.mockResolvedValue({ ...running, status: 'failed', completed: 3, error: 'insufficient_samples' })
    await vi.advanceTimersByTimeAsync(1600)
    await flushPromises()
    expect(wrapper.text()).toContain('insufficient_samples')
    expect(startModelFingerprint).toHaveBeenCalledTimes(1)
    const calls = getModelFingerprint.mock.calls.length
    await vi.advanceTimersByTimeAsync(6000)
    expect(getModelFingerprint).toHaveBeenCalledTimes(calls)
  })

  it.each(['quota_exhausted', 'account_busy', 'account_unavailable', 'account_activity_unknown'])('shows a skipped test reason (%s) without continuing job polling', async reason => {
    startModelFingerprint.mockResolvedValue({ ...running, status: 'skipped', error: reason, finished_at: running.started_at })
    const wrapper = mountModal()
    await flushPromises()
    await wrapper.get('.btn-primary').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain(`admin.accounts.fingerprint.skips.${reason}`)
    expect(wrapper.get('.btn-primary').attributes('disabled')).toBeUndefined()
    const calls = getModelFingerprint.mock.calls.length
    await vi.advanceTimersByTimeAsync(6000)
    expect(getModelFingerprint).toHaveBeenCalledTimes(calls)
    expect(startModelFingerprint).toHaveBeenCalledTimes(1)
  })

  it('closing stops polling and does not cancel the server job', async () => {
    getModelFingerprint.mockResolvedValue(running)
    const wrapper = mountModal()
    await flushPromises()
    await wrapper.setProps({ show: false })
    const calls = getModelFingerprint.mock.calls.length
    await vi.advanceTimersByTimeAsync(10000)
    expect(getModelFingerprint).toHaveBeenCalledTimes(calls)
    expect(startModelFingerprint).not.toHaveBeenCalled()
  })

  it('does not apply an old account response after switching accounts', async () => {
    let resolveOld!: (value: ModelFingerprintSnapshot) => void
    getModelFingerprint.mockImplementationOnce(() => new Promise(resolve => { resolveOld = resolve }))
    const wrapper = mountModal()
    await flushPromises()
    await wrapper.setProps({ account: account('two') })
    await flushPromises()
    resolveOld(running)
    await flushPromises()
    expect(wrapper.get('.btn-primary').attributes('disabled')).toBeUndefined()
    expect(wrapper.emitted('update')?.some(args => args[0] === 'two' && (args[1] as ModelFingerprintSnapshot)?.id === running.id)).toBeFalsy()
  })

  it('renders model shares and family proportions without implying requested-model identity', () => {
    const wrapper = mount(ModelFingerprintResult, {
      props: { snapshot: { ...running, status: 'completed', result: {
        revision: 'reference',
        models: [{ model: 'claude-sonnet-4-6', family: 'claude', probability: 0.7 }, { model: 'gpt-5.4', family: 'gpt', probability: 0.3 }],
        families: [{ family: 'gpt', display_name: 'GPT', probability: 0.3 }, { family: 'claude', display_name: 'Claude', probability: 0.7 }]
      } } }, global: { stubs: { Icon: true } }
    })
    mounts.push(wrapper)
    expect(wrapper.text()).toContain('claude-sonnet-4-6')
    expect(wrapper.text()).toContain('70.0%')
    expect(wrapper.get('[role="img"]').attributes('aria-label')).toBe('GPT 30.0%, Claude 70.0%')
  })

  it('keeps an unidentified result distinct from its highest scoring candidate', async () => {
    const snapshot: ModelFingerprintSnapshot = {
      ...completed,
      result: {
        revision: 'v6', decision: 'reject', reject_reason: 'outside_library_or_incompatible', unknown_probability: 0.7,
        models: [{ model: 'gpt-5.4', family: 'gpt', probability: 0.3 }],
        families: [{ family: 'gpt', display_name: 'GPT', probability: 0.3 }]
      }
    }
    const wrapper = mount(ModelFingerprintResult, { props: { snapshot, compact: true } })
    mounts.push(wrapper)
    expect(wrapper.text()).toContain('fingerprint.notAttributed')
    expect(wrapper.text()).not.toContain('gpt-5.4')

    await wrapper.setProps({ compact: false })
    expect(wrapper.text()).toContain('rejectReasons.outside_library_or_incompatible')
    expect(wrapper.get('[role="img"]').attributes('aria-label')).toContain('fingerprint.unknown 70.0%')
    expect(wrapper.text()).toContain('gpt-5.4')
  })

  it.each(['5h', '7d'])('shows a current %s quota pause without changing historical failures', async window => {
    const failed = { ...running, status: 'failed', error: 'analysis_failed', finished_at: running.started_at } as const
    const extra = {
      model_fingerprint: failed,
      [`codex_${window}_used_percent`]: 100,
      [`codex_${window}_reset_at`]: new Date(Date.now() + 1000).toISOString()
    }
    const wrapper = mount(ModelFingerprintCell, {
      props: { account: { ...account('one'), extra } }, global: { stubs: { Icon: true } }
    })
    mounts.push(wrapper)
    expect(wrapper.text()).toContain('fingerprint.quotaPaused')
    expect(wrapper.text()).not.toContain('analysis_failed')
    await vi.advanceTimersByTimeAsync(1000)
    expect(wrapper.text()).toContain('fingerprint.errors.analysis_failed')
    expect(wrapper.emitted('update')).toBeUndefined()
    expect(startModelFingerprint).not.toHaveBeenCalled()
  })

  it('shows only the highest share and expires saved list results exactly after 7 days', async () => {
    vi.setSystemTime(new Date('2026-09-27T23:59:59Z'))
    const wrapper = mount(ModelFingerprintCell, {
      props: { account: { ...account('one'), extra: { model_fingerprint: completed } } },
      global: { stubs: { Icon: true } }
    })
    mounts.push(wrapper)
    expect(wrapper.findAll('.fingerprint-row > span').map(item => item.text())).toEqual(['claude-sonnet-4-6', '70.0%'])
    expect(wrapper.find('.fingerprint-model').exists()).toBe(false)
    expect(wrapper.find('.fingerprint-bar').exists()).toBe(false)
    expect(wrapper.get('.fingerprint-candidate').attributes('title')).toBe('claude-sonnet-4-6')
    await vi.advanceTimersByTimeAsync(999)
    expect(wrapper.text()).toContain('70.0%')
    await vi.advanceTimersByTimeAsync(1)
    expect(wrapper.find('.fingerprint-result').exists()).toBe(false)
    expect(wrapper.emitted('update')).toEqual([['one', null]])
    expect(getModelFingerprint).not.toHaveBeenCalled()
    expect(startModelFingerprint).not.toHaveBeenCalled()
  })

  it('replaces the expiry timer when a newer result arrives', async () => {
    vi.setSystemTime(new Date('2026-09-21T23:59:59Z'))
    const wrapper = mount(ModelFingerprintCell, {
      props: { account: { ...account('one'), extra: { model_fingerprint: completed } } },
      global: { stubs: { Icon: true } }
    })
    mounts.push(wrapper)
    const newer = { ...completed, id: 'job-two', finished_at: new Date().toISOString() }
    await wrapper.setProps({ account: { ...account('one'), extra: { model_fingerprint: newer } } })
    await vi.advanceTimersByTimeAsync(1000)
    expect(wrapper.text()).toContain('70.0%')
    expect(wrapper.emitted('update')).toBeUndefined()
    await vi.advanceTimersByTimeAsync(7 * 24 * 60 * 60 * 1000 - 1000)
    expect(wrapper.emitted('update')).toEqual([['one', null]])
  })

  it('expires dialog results without polling or rerunning model tests', async () => {
    vi.setSystemTime(new Date('2026-09-27T23:59:59Z'))
    getModelFingerprint.mockResolvedValue(completed)
    const wrapper = mountModal()
    await flushPromises()
    expect(wrapper.find('.fingerprint-output').exists()).toBe(true)
    await vi.advanceTimersByTimeAsync(1000)
    expect(wrapper.find('.fingerprint-output').exists()).toBe(false)
    expect(wrapper.emitted('update')?.at(-1)).toEqual(['one', null])
    expect(getModelFingerprint).toHaveBeenCalledTimes(1)
    expect(startModelFingerprint).not.toHaveBeenCalled()
  })

  it('hides already expired API results and rechecks saved results after tab suspension', async () => {
    vi.setSystemTime(new Date('2026-09-28T00:00:00Z'))
    getModelFingerprint.mockResolvedValue(completed)
    const modal = mountModal()
    await flushPromises()
    expect(modal.find('.fingerprint-output').exists()).toBe(false)
    expect(modal.emitted('update')).toEqual([['one', null]])

    vi.setSystemTime(new Date('2026-09-21T01:00:00Z'))
    const cell = mount(ModelFingerprintCell, {
      props: { account: { ...account('two'), extra: { model_fingerprint: completed } } },
      global: { stubs: { Icon: true } }
    })
    mounts.push(cell)
    vi.setSystemTime(new Date('2026-09-28T01:00:00Z'))
    document.dispatchEvent(new Event('visibilitychange'))
    await flushPromises()
    expect(cell.find('.fingerprint-result').exists()).toBe(false)
    expect(cell.emitted('update')).toEqual([['two', null]])
  })

  it('keeps the current account and uses the selected API key for manual and scheduled tests', async () => {
    const wrapper = mountModal()
    await flushPromises()
    await wrapper.findAll('select')[0].setValue('key-two')
    await flushPromises()
    expect(getFingerprintModels).toHaveBeenLastCalledWith('one', 'key-two')
    await wrapper.findAll('select')[1].setValue('anthropic')
    await wrapper.findAll('select')[3].setValue('high')
    await wrapper.get('input[type="checkbox"]').setValue(true)
    await wrapper.get('.fingerprint-schedule button').trigger('click')
    await flushPromises()
    expect(setFingerprintSchedule).toHaveBeenCalledWith('one', { enabled: true, tests_per_day: 24, time_window: { start_hour: 0, end_hour: 24, timezone: 'Asia/Shanghai' }, options: { api_key_id: 'key-two', model_id: 'gpt-6-astra', protocol: 'anthropic', reasoning_effort: 'high' } })
    await wrapper.get('.btn-primary').trigger('click')
    await flushPromises()
    expect(startModelFingerprint).toHaveBeenCalledWith('one', 'gpt-6-astra', { api_key_id: 'key-two', protocol: 'anthropic', reasoning_effort: 'high' })
  })

  it('locks OAuth accounts to the native protocol and localizes unsupported accounts', async () => {
    getFingerprintSchedule.mockResolvedValue({ enabled: true, options: { api_key_id: 'key-one', model_id: 'gpt-6-astra', protocol: 'chat', reasoning_effort: 'high' } })
    const wrapper = mount(ModelFingerprintModal, {
      props: { show: true, account: { ...account('one'), type: 'oauth' } },
      global: { stubs: {
        BaseDialog: { template: '<div><slot /><slot name="footer" /></div>' },
        Select: { props: ['options', 'modelValue', 'valueKey', 'disabled'], emits: ['update:modelValue'], template: '<select :value="modelValue" :disabled="disabled" @change="$emit(\'update:modelValue\', $event.target.value)"><option v-for="item in options" :key="item.id || item.value" :value="item[valueKey || \'value\']">{{ item.id || item.value }}</option></select>' },
        RouterLink: { template: '<a><slot /></a>' }, DataTable: true, Pagination: true, Icon: true
      } }
    })
    mounts.push(wrapper)
    await flushPromises()
    const protocolSelect = wrapper.findAll('select')[1]
    expect(protocolSelect.findAll('option').map(item => item.text())).toEqual(['native'])
    expect(protocolSelect.attributes('disabled')).toBeDefined()
    expect(wrapper.text()).toContain('admin.accounts.fingerprint.nativeProtocolHint')
    await wrapper.get('.btn-primary').trigger('click')
    await flushPromises()
    expect(startModelFingerprint).toHaveBeenCalledWith('one', 'gpt-6-astra', { api_key_id: 'key-one', protocol: 'native', reasoning_effort: 'high' })
  })

  it('localizes unsupported fingerprint accounts when model listing fails', async () => {
    getFingerprintSchedule.mockResolvedValue({ enabled: true, options: { api_key_id: 'key-one', model_id: 'gpt-6-astra', protocol: 'auto' } })
    getFingerprintModels.mockRejectedValueOnce({ reason: 'UNSUPPORTED_FINGERPRINT_ACCOUNT', message: 'Model fingerprinting supports OpenAI and Anthropic accounts' })
    const wrapper = mountModal()
    await flushPromises()
    expect(wrapper.text()).toContain('admin.accounts.fingerprint.unsupportedAccount')
    expect(wrapper.get('.btn-primary').attributes('disabled')).toBeDefined()
  })

  it('restores saved parameters and cannot start when upstream models fail to load', async () => {
    getFingerprintSchedule.mockResolvedValue({ enabled: true, options: { api_key_id: 'key-one', model_id: 'gpt-6-astra', protocol: 'chat', reasoning_effort: 'high' } })
    const wrapper = mountModal()
    await flushPromises()
    expect((wrapper.findAll('select')[3].element as HTMLSelectElement).value).toBe('high')
    getFingerprintModels.mockRejectedValueOnce(new Error('offline'))
    await wrapper.findAll('select')[0].setValue('key-two')
    await flushPromises()
    expect(wrapper.get('.btn-primary').attributes('disabled')).toBeDefined()
    expect(startModelFingerprint).not.toHaveBeenCalled()
  })

  it('does not request models until a key is explicitly selected', async () => {
    getFingerprintSchedule.mockResolvedValue({ enabled: false, options: {} })
    const wrapper = mountModal()
    await flushPromises()
    expect(getFingerprintModels).not.toHaveBeenCalled()
    expect(wrapper.get('.btn-primary').attributes('disabled')).toBeDefined()
    await wrapper.findAll('select')[0].setValue('key-two')
    await flushPromises()
    expect(getFingerprintModels).toHaveBeenCalledWith('one', 'key-two')
  })

  it('shows the model error and retries without reopening', async () => {
    getFingerprintModels.mockRejectedValueOnce({ message: 'Upstream model list request failed with HTTP 403' })
    const wrapper = mountModal()
    await flushPromises()
    expect(wrapper.text()).toContain('HTTP 403')
    expect(wrapper.get('.btn-primary').attributes('disabled')).toBeDefined()
    await wrapper.get('.fingerprint-model-error button').trigger('click')
    await flushPromises()
    expect(getFingerprintModels).toHaveBeenCalledTimes(2)
    expect(wrapper.find('.fingerprint-model-error').exists()).toBe(false)
    expect(wrapper.get('.btn-primary').attributes('disabled')).toBeUndefined()
  })

  it('cannot run or enable a schedule without a supported API key', async () => {
    getFingerprintKeys.mockResolvedValue([])
    const wrapper = mountModal()
    await flushPromises()
    expect(wrapper.text()).toContain('admin.accounts.fingerprint.noKeys')
    expect(wrapper.get('.btn-primary').attributes('disabled')).toBeDefined()
    await wrapper.get('input[type="checkbox"]').setValue(true)
    expect(wrapper.get('.fingerprint-schedule button').attributes('disabled')).toBeDefined()
    expect(getFingerprintModels).not.toHaveBeenCalled()
  })

  it.each(['deleted-key', ''])('requires an explicit selection for missing scheduled key %s', async apiKeyId => {
    getFingerprintSchedule.mockResolvedValue({ enabled: true, options: { api_key_id: apiKeyId, model_id: 'gpt-6-astra', protocol: 'chat' } })
    const wrapper = mountModal()
    await flushPromises()
    expect(wrapper.text()).toContain('admin.accounts.fingerprint.scheduleKeyRequired')
    expect(wrapper.get('.btn-primary').attributes('disabled')).toBeDefined()
    expect(getFingerprintModels).not.toHaveBeenCalled()
    await wrapper.get('input[type="checkbox"]').setValue(false)
    await wrapper.get('.fingerprint-schedule button').trigger('click')
    await flushPromises()
    expect(setFingerprintSchedule).toHaveBeenCalledWith('one', expect.objectContaining({ enabled: false }))
  })

  it('retains keyless schedule parameters after selecting a key', async () => {
    getFingerprintSchedule.mockResolvedValue({ enabled: true, options: { model_id: 'gpt-6-astra', protocol: 'anthropic', reasoning_effort: 'high' } })
    const wrapper = mountModal()
    await flushPromises()
    expect(getFingerprintModels).not.toHaveBeenCalled()
    await wrapper.findAll('select')[0].setValue('key-two')
    await flushPromises()
    expect((wrapper.findAll('select')[1].element as HTMLSelectElement).value).toBe('anthropic')
    expect((wrapper.findAll('select')[3].element as HTMLSelectElement).value).toBe('high')
    await wrapper.get('.fingerprint-schedule button').trigger('click')
    await flushPromises()
    expect(setFingerprintSchedule).toHaveBeenCalledWith('one', { enabled: true, tests_per_day: 24, time_window: { start_hour: 0, end_hour: 24, timezone: 'Asia/Shanghai' }, options: { api_key_id: 'key-two', model_id: 'gpt-6-astra', protocol: 'anthropic', reasoning_effort: 'high' } })
  })

  it('discards model lists from the previous API key', async () => {
    let resolveOld!: (value: unknown[]) => void
    getFingerprintModels.mockImplementationOnce(() => new Promise(resolve => { resolveOld = resolve }))
    const wrapper = mountModal()
    await flushPromises()
    await wrapper.findAll('select')[0].setValue('key-two')
    await flushPromises()
    resolveOld([{ id: 'stale-model' }])
    await flushPromises()
    expect(wrapper.findAll('select')[2].findAll('option').map(item => item.text())).toEqual(['gpt-6-astra'])
  })

  it('restores the daily window, saves edited hours, and resets when switching accounts', async () => {
    getFingerprintSchedule.mockResolvedValueOnce({
      enabled: true,
      options: { api_key_id: 'key-one', model_id: 'gpt-6-astra', protocol: 'chat' },
      time_window: { start_hour: 9, end_hour: 18, timezone: 'Asia/Shanghai' }
    })
    const wrapper = mountModal()
    await flushPromises()
    expect((wrapper.get('#fingerprint-start-hour').element as HTMLSelectElement).value).toBe('9')
    expect((wrapper.get('#fingerprint-end-hour').element as HTMLSelectElement).value).toBe('18')
    await wrapper.get('#fingerprint-start-hour').setValue('10')
    await wrapper.get('#fingerprint-end-hour').setValue('20')
    await wrapper.get('.fingerprint-schedule button').trigger('click')
    await flushPromises()
    expect(setFingerprintSchedule).toHaveBeenCalledWith('one', expect.objectContaining({
      time_window: { start_hour: 10, end_hour: 20, timezone: 'Asia/Shanghai' }
    }))
    await wrapper.setProps({ account: account('two') })
    await flushPromises()
    await wrapper.get('input[type="checkbox"]').setValue(true)
    expect((wrapper.get('#fingerprint-start-hour').element as HTMLSelectElement).value).toBe('0')
    expect((wrapper.get('#fingerprint-end-hour').element as HTMLSelectElement).value).toBe('24')
  })

  it('only permits end hours later than the start and preserves the saved timezone', async () => {
    getFingerprintSchedule.mockResolvedValueOnce({
      enabled: true,
      options: { api_key_id: 'key-one' },
      time_window: { start_hour: 9, end_hour: 18, timezone: 'UTC' }
    })
    const wrapper = mountModal()
    await flushPromises()
    await wrapper.get('#fingerprint-start-hour').setValue('23')
    expect(wrapper.get('#fingerprint-end-hour').findAll('option').map(option => option.attributes('value'))).toEqual(['24'])
    expect((wrapper.get('#fingerprint-end-hour').element as HTMLSelectElement).value).toBe('24')
    await wrapper.get('.fingerprint-schedule button').trigger('click')
    await flushPromises()
    expect(setFingerprintSchedule).toHaveBeenCalledWith('one', expect.objectContaining({
      time_window: { start_hour: 23, end_hour: 24, timezone: 'UTC' }
    }))
  })

  it('restores and saves daily counts and rejects invalid frequency', async () => {
    getFingerprintSchedule.mockResolvedValueOnce({ enabled: true, tests_per_day: 4, options: { api_key_id: 'key-one' } })
    const wrapper = mountModal()
    await flushPromises()
    const input = wrapper.get('#fingerprint-tests-per-day')
    expect((input.element as HTMLInputElement).value).toBe('4')
    for (const value of ['0', '1.5', '145', '']) {
      await input.setValue(value)
      await wrapper.get('.fingerprint-schedule button').trigger('click')
      expect(setFingerprintSchedule).not.toHaveBeenCalled()
      expect(wrapper.text()).toContain('admin.accounts.fingerprint.invalidFrequency')
    }
    await input.setValue('7')
    await wrapper.get('.fingerprint-schedule button').trigger('click')
    await flushPromises()
    expect(setFingerprintSchedule).toHaveBeenCalledWith('one', expect.objectContaining({ tests_per_day: 7 }))
  })

  it('renders a timeout error and enables another test after polling finishes', async () => {
    getModelFingerprint.mockResolvedValueOnce(running).mockResolvedValue({ ...running, status: 'failed', error: 'timeout' })
    const wrapper = mountModal()
    await flushPromises()
    expect(wrapper.get('.btn-primary').attributes('disabled')).toBeDefined()
    await vi.advanceTimersByTimeAsync(3000)
    expect(wrapper.text()).toContain('admin.accounts.fingerprint.errors.timeout')
    expect(wrapper.get('.btn-primary').attributes('disabled')).toBeUndefined()
  })
})
