import { cleanup, fireEvent, render, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import AccountBulkActionsBar from '../AccountBulkActionsBar'
import ImportDataModal from '../ImportDataModal'

const api = vi.hoisted(() => ({ importData: vi.fn() }))
const alerts = vi.hoisted(() => ({ showError: vi.fn(), showWarning: vi.fn(), showSuccess: vi.fn() }))
vi.mock('@/api/admin', () => ({ adminAPI: { accounts: api } }))
vi.mock('@/stores/app', () => ({ useAppStore: () => alerts }))
vi.mock('@/i18n', () => {
  const t = (key: string) => key.split('.').at(-1)
  return { useI18n: () => ({ t }), getLocale: () => 'en', i18n: { global: { t } } }
})

afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})

it('shows only five actions and lets an admin import with an empty selection', () => {
  const actions = { onArchive: vi.fn(), onEditSelected: vi.fn(), onExportOriginal: vi.fn(), onExportConfig: vi.fn(), onImport: vi.fn() }
  const view = render(<AccountBulkActionsBar hasSelection={false} busy={false} {...actions} />)
  const buttons = () => within(view.getByRole('group')).getAllByRole('button') as HTMLButtonElement[]
  expect(buttons().map((button) => button.textContent?.trim())).toEqual(['archive', 'edit', 'exportOriginal', 'exportConfig', 'import'])
  expect(buttons().map((button) => button.disabled)).toEqual([true, true, true, true, false])
  expect(view.queryByRole('checkbox')).toBeNull()
  buttons().forEach((button) => fireEvent.click(button))
  expect(actions.onImport).toHaveBeenCalledTimes(1)
  view.rerender(<AccountBulkActionsBar hasSelection busy={false} {...actions} />)
  buttons().forEach((button) => fireEvent.click(button))
  expect(Object.values(actions).map((fn) => fn.mock.calls.length)).toEqual([1, 1, 1, 1, 2])
  view.rerender(<AccountBulkActionsBar hasSelection busy {...actions} />)
  expect(buttons().every((button) => button.disabled)).toBe(true)
})

const config = (name: string) => ({
  type: 'easyapi-account-config', version: 1,
  accounts: [{ name, type: 'apikey', platform: 'openai', credentials: { api_key: crypto.randomUUID() } }],
})

const file = (data: unknown) => new File([JSON.stringify(data)], 'accounts.json', { type: 'application/json' })
const success = { account_created: 2, account_failed: 0, proxy_created: 0, proxy_reused: 0, proxy_failed: 0 }

async function openImport() {
  const imported = vi.fn()
  const view = render(<ImportDataModal show onClose={vi.fn()} onImported={imported} />)
  const dialog = within(await view.findByRole('dialog'))
  const choose = (...files: File[]) => {
    fireEvent.change(dialog.getByLabelText('dataImportFile'), { target: { files } })
  }
  const submit = () => fireEvent.click(dialog.getByRole('button', { name: 'dataImportButton' }))
  return { dialog, choose, submit, imported }
}

it('merges core JSON files without adding proxy, group or scheduler settings', async () => {
  api.importData.mockResolvedValue(success)
  const { choose, submit, imported } = await openImport()
  choose(file(config('first')), file(config('second')))
  submit()
  await waitFor(() => expect(imported).toHaveBeenCalledOnce())
  const payload = api.importData.mock.calls[0][0]
  expect(payload.skip_default_group_bind).toBe(true)
  expect(Object.keys(payload.data).sort()).toEqual(['accounts', 'type', 'version'])
  expect(payload.data.accounts.map((entry: { name: string }) => entry.name)).toEqual(['first', 'second'])
  expect(alerts.showError).not.toHaveBeenCalled()
})

it('rejects an unsupported file and does not mix legacy backups with new files', async () => {
  const { choose, submit } = await openImport()
  choose(file({ ...config('first'), version: 99 }))
  submit()
  await waitFor(() => expect(alerts.showError).toHaveBeenCalledWith('dataImportInvalidFile'))
  choose(file(config('second')), file({ proxies: [], accounts: [] }))
  submit()
  await waitFor(() => expect(alerts.showError).toHaveBeenCalledWith('dataImportMixed'))
  expect(api.importData).not.toHaveBeenCalled()
})

it('requires explicit legacy confirmation and never echoes raw failure details', async () => {
  const marker = crypto.randomUUID()
  api.importData.mockResolvedValue({
    ...success, proxy_failed: 1, account_failed: 1,
    errors: [{ kind: 'proxy', name: marker, proxy_key: marker, message: marker },
      { kind: 'account', name: '#3', message: 'matching credentials already imported' }],
  })
  const { choose, submit, dialog, imported } = await openImport()
  choose(file({ proxies: [], accounts: [] }))
  submit()
  await dialog.findByText('dataImportLegacyWarning')
  expect(api.importData).not.toHaveBeenCalled()
  fireEvent.click(dialog.getByRole('button', { name: 'dataImportConfirmBackup' }))
  await dialog.findByText(/#3.*dataImportDuplicate/)
  expect(document.body.textContent?.includes(marker)).toBe(false)
  expect(imported).not.toHaveBeenCalled()
  fireEvent.click(dialog.getByRole('button', { name: 'close' }))
  expect(imported).toHaveBeenCalledOnce()
})
