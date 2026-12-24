import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { VersionInfo } from '@/api/admin/system'
import SystemUpdatesDialog from '../SystemUpdatesView'

const app = vi.hoisted(() => ({
  checkVersion: vi.fn(),
  clearVersionCache: vi.fn(),
  loadRunningVersion: vi.fn(),
  pendingRestart: null as 'update' | 'rollback' | null,
}))
const api = vi.hoisted(() => ({
  getRollbackVersions: vi.fn(),
  performUpdate: vi.fn(),
  rollback: vi.fn(),
  restartService: vi.fn(),
}))
vi.mock('@/api/admin/system', () => api)
vi.mock('@/stores', () => ({ useAppStore: () => app }))
vi.mock('@/i18n', () => ({
  useI18n: () => ({ t: (key: string, args?: Record<string, string>) =>
    args ? key + ' ' + Object.values(args).join(' ') : key }),
}))

const release: VersionInfo = {
  current_version: '1.2.3', latest_version: '1.2.4', has_update: true, build_type: 'release', cached: false,
}
const close = vi.fn()
const view = (open = true) => <SystemUpdatesDialog open={open} onClose={close} returnFocus={() => null} />
const button = (name: string) => screen.getByRole('button', { name })

beforeEach(() => {
  vi.resetAllMocks()
  app.pendingRestart = null
  app.checkVersion.mockResolvedValue(release)
})
afterEach(cleanup)

describe('system update dialog', () => {
  it('waits until open, renders source builds read-only and never offers an unsafe release URL', async () => {
    app.checkVersion.mockResolvedValue({
      ...release, build_type: 'source',
      release_info: { name: 'Notes', html_url: 'javascript:void(0)', body: '<b>Release</b>', published_at: '' },
    })
    const { rerender } = render(view(false))
    expect(app.checkVersion).not.toHaveBeenCalled()
    rerender(view())
    expect(await screen.findByText('version.sourceLimit')).toBeTruthy()
    expect(screen.getByText('<b>Release</b>')).toBeTruthy()
    expect(screen.queryByRole('link')).toBeNull()
    expect(screen.queryByText('version.updateNow')).toBeNull()
    expect(screen.queryByText('version.rollback')).toBeNull()
    expect(app.checkVersion).toHaveBeenCalledOnce()
    expect(app.checkVersion).toHaveBeenCalledWith(false)
  })

  it('does not call an offline build up to date and lets an administrator force a fresh check', async () => {
    app.checkVersion.mockResolvedValueOnce({ ...release, has_update: false, warning: 'offline' })
      .mockRejectedValueOnce(new Error('check failed'))
    render(view())
    await screen.findByText('offline')
    expect(screen.queryByText('version.upToDate')).toBeNull()
    fireEvent.click(button('version.check'))
    expect((await screen.findByRole('alert')).textContent).toBe('check failed')
    fireEvent.click(button('version.check'))
    await screen.findByText('version.updateAvailable')
    expect(app.checkVersion.mock.calls).toEqual([[false], [true], [true]])
    expect(screen.queryByRole('alert')).toBeNull()
    expect(api.performUpdate).not.toHaveBeenCalled()
  })

  it('distinguishes an unavailable release from a stale cached result and localizes the reason', async () => {
    app.checkVersion.mockResolvedValueOnce({ ...release, has_update: false, warning: 'Failed to request GitHub releases' })
      .mockResolvedValueOnce({ ...release, cached: true, warning: 'Using cached data: GitHub API returned 503' })
    render(view())
    await screen.findByText('version.releaseUnavailable')
    expect(screen.getByText('version.checkFailed')).toBeTruthy()
    expect(screen.queryByText('v1.2.4')).toBeNull()
    fireEvent.click(button('version.check'))
    await screen.findByText('version.releaseStatus 503')
    expect(screen.getByText('version.cachedRelease')).toBeTruthy()
    expect(screen.getByText('v1.2.4')).toBeTruthy()
  })

  it('only rolls back the explicitly selected version and allows retry after an error', async () => {
    api.getRollbackVersions.mockResolvedValue({ versions: [{ version: '1.1.0', published_at: '' }] })
    api.rollback.mockRejectedValueOnce(new Error('rollback failed')).mockResolvedValueOnce({ need_restart: true })
    render(view())
    await screen.findByText('version.releaseBuild')
    expect(api.getRollbackVersions).not.toHaveBeenCalled()
    fireEvent.click(button('version.rollback'))
    const target = await screen.findByRole('button', { name: 'v1.1.0' })
    expect(screen.queryByText('version.updateNow')).toBeNull()
    fireEvent.click(target)
    expect(api.rollback).not.toHaveBeenCalled()
    fireEvent.click(button('version.rollbackConfirm v1.1.0'))
    expect((await screen.findByRole('alert')).textContent).toBe('rollback failed')
    fireEvent.click(button('version.rollbackConfirm v1.1.0'))
    await screen.findByText('version.rollbackComplete')
    expect(api.rollback).toHaveBeenLastCalledWith('1.1.0')
    expect(api.performUpdate).not.toHaveBeenCalled()
    expect(app.pendingRestart).toBe('rollback')
    expect(app.clearVersionCache).toHaveBeenCalledOnce()
    expect(app.loadRunningVersion).toHaveBeenCalledOnce()
    expect(api.restartService).not.toHaveBeenCalled()
  })

  it('prevents duplicate writes and retains the restart prompt after closing and reopening', async () => {
    let finish!: (value: { need_restart: boolean }) => void
    api.performUpdate.mockImplementation(() => new Promise(resolve => { finish = resolve }))
    const { rerender } = render(view())
    fireEvent.click(await screen.findByRole('button', { name: 'version.updateNow' }))
    fireEvent.click(button('version.updating'))
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' })
    expect(close).not.toHaveBeenCalled()
    expect(api.performUpdate).toHaveBeenCalledOnce()
    finish({ need_restart: true })
    await screen.findByText('version.updateComplete')
    expect(api.restartService).not.toHaveBeenCalled()
    rerender(view(false))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    rerender(view())
    await screen.findByText('version.restartRequired')
    expect(app.checkVersion).toHaveBeenCalledOnce()
    api.restartService.mockRejectedValueOnce({ status: 503, message: 'restart refused' })
    fireEvent.click(button('version.restartNow'))
    expect((await screen.findByRole('alert')).textContent).toBe('restart refused')
    expect((button('version.restartNow') as HTMLButtonElement).disabled).toBe(false)
  })
})
