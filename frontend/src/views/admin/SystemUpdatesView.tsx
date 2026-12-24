import { useEffect, useState } from 'react'
import { observer } from 'mobx-react-lite'
import {
  Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle,
} from '@asukacc/liquid-sc/dialog'
import {
  getRollbackVersions, performUpdate, restartService, rollback,
  type ReleaseInfo, type RollbackVersionInfo, type VersionInfo,
} from '@/api/admin/system'
import { LiquidBadge, LiquidButton, buttonVariants } from '@/components/liquid'
import Icon from '@/components/icons/Icon'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores'
import { extractApiErrorMessage } from '@/utils/apiError'
import { formatDateWithOptions } from '@/utils/datetime'
import { sanitizeUrl } from '@/utils/url'

type Operation = 'update' | 'rollback' | 'restart'

function versionLabel(value?: string) {
  const version = value?.trim()
  return version ? 'v' + version.replace(/^v(?=\d)/i, '') : '—'
}

function publishedAt(value: string) {
  if (!value || Number.isNaN(Date.parse(value))) return ''
  return formatDateWithOptions(new Date(value), { year: 'numeric', month: '2-digit', day: '2-digit' })
}

function releaseWarning(message: string, t: ReturnType<typeof useI18n>['t']) {
  const reason = message.replace(/^Using cached data: /, '')
  if (/^Failed to (request GitHub releases|read GitHub release metadata|initialize release client)$/.test(reason)) {
    return t('version.releaseUnavailable')
  }
  const status = /^GitHub API returned (\d{3})$/.exec(reason)?.[1]
  return status ? t('version.releaseStatus', { status }) : reason
}

function ReleaseNotes({ release, latest }: { release: ReleaseInfo; latest: string }) {
  const { t } = useI18n()
  const url = sanitizeUrl(release.html_url || '')
  const name = release.name?.trim()
  const date = publishedAt(release.published_at)
  return (
    <section className="space-y-2">
      <div className="flex items-center gap-2">
        <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
          <h3 className="text-sm font-semibold">{t('version.releaseNotes')}</h3>
          {name && versionLabel(name) !== versionLabel(latest) && (
            <span className="wrap-anywhere text-muted-foreground">{name}</span>
          )}
          {date && <time className="text-xs tabular-nums text-muted-foreground">{date}</time>}
        </div>
        {url && (
          <a href={url} target="_blank" rel="noopener noreferrer" aria-label={t('version.viewChangelog')}
            title={t('version.viewChangelog')}
            className={buttonVariants({ variant: 'ghost', size: 'icon-sm', className: 'ms-auto' })}>
            <Icon name="externalLink" size="sm" />
          </a>
        )}
      </div>
      <p className="whitespace-pre-wrap wrap-anywhere leading-relaxed text-muted-foreground">
        {release.body?.trim() || t('version.noReleaseNotes')}
      </p>
    </section>
  )
}

function VersionSummary({ info }: { info: VersionInfo }) {
  const { t } = useI18n()
  const unavailable = info.warning && !info.cached
  const status = info.warning
    ? t(info.cached ? 'version.cachedRelease' : 'version.checkFailed')
    : t(info.has_update ? 'version.updateAvailable' : 'version.upToDate')
  return (
    <section className="space-y-3 rounded-xl bg-muted/60 p-4">
      <div className="flex flex-wrap items-center gap-2">
        <div role="status" className="flex min-w-0 items-center gap-2 font-semibold">
          {info.warning
            ? <Icon name="exclamationTriangle" size="md" className="text-(--color-text-warning)" />
            : <Icon name={info.has_update ? 'arrowUpCircle' : 'checkCircle'} size="md"
                className={info.has_update ? 'text-primary' : 'text-(--color-text-success)'} />}
          {status}
        </div>
        <LiquidBadge variant="secondary" size="sm" glass={false} className="ms-auto">
          {t(info.build_type === 'release' ? 'version.releaseBuild' : 'version.sourceMode')}
        </LiquidBadge>
      </div>
      <dl className="grid grid-cols-2 gap-x-4 text-xs text-muted-foreground">
        <div>
          <dt>{t('version.currentVersion')}</dt>
          <dd className="mt-1 wrap-anywhere font-mono text-sm font-semibold text-foreground">
            {versionLabel(info.current_version)}
          </dd>
        </div>
        <div>
          <dt>{t('version.latestVersion')}</dt>
          <dd className="mt-1 wrap-anywhere font-mono text-sm font-semibold text-foreground">
            {unavailable ? '—' : versionLabel(info.latest_version)}
          </dd>
        </div>
      </dl>
      {info.warning && <p className="wrap-anywhere text-xs text-muted-foreground">{releaseWarning(info.warning, t)}</p>}
      {info.build_type !== 'release' && <p className="text-xs text-muted-foreground">{t('version.sourceLimit')}</p>}
    </section>
  )
}

interface DialogProps {
  open: boolean
  onClose: () => void
  returnFocus: () => HTMLElement | null
}

export default function SystemUpdatesDialog({ open, onClose, returnFocus }: DialogProps) {
  const [operation, setOperation] = useState<Operation>()
  return (
    <Dialog open={open} disablePointerDismissal={!!operation}
      onOpenChange={next => { if (!next && !operation) onClose() }}>
      <DialogContent size="lg" glass={false} showCloseButton={!operation} finalFocus={returnFocus}
        className="sm:max-w-[35rem]">
        <UpdatePanel operation={operation} setOperation={setOperation} />
      </DialogContent>
    </Dialog>
  )
}

interface PanelProps {
  operation?: Operation
  setOperation: (operation?: Operation) => void
}

const UpdatePanel = observer(function UpdatePanel({ operation, setOperation }: PanelProps) {
  const { t } = useI18n()
  const app = useAppStore()
  const [info, setInfo] = useState<VersionInfo>()
  const [checking, setChecking] = useState(!app.pendingRestart)
  const [error, setError] = useState('')
  const [completed, setCompleted] = useState(app.pendingRestart)
  const [loadingVersions, setLoadingVersions] = useState(false)
  const [versions, setVersions] = useState<RollbackVersionInfo[]>()
  const [selected, setSelected] = useState('')
  const busy = checking || loadingVersions || !!operation

  async function check(force: boolean) {
    setChecking(true)
    setError('')
    setSelected('')
    setVersions(undefined)
    try {
      setInfo(await app.checkVersion(force))
    } catch (err) {
      setInfo(undefined)
      setError(extractApiErrorMessage(err, t('version.checkFailed')))
    } finally {
      setChecking(false)
    }
  }

  useEffect(() => {
    if (!app.pendingRestart) void check(false)
  }, [])

  async function toggleVersions() {
    setError('')
    setSelected('')
    if (versions) {
      setVersions(undefined)
      return
    }
    setLoadingVersions(true)
    try {
      const result = await getRollbackVersions()
      setVersions(result.versions)
    } catch (err) {
      setError(releaseWarning(extractApiErrorMessage(err, t('version.loadVersionsFailed')), t))
    } finally {
      setLoadingVersions(false)
    }
  }

  async function install() {
    if (busy || info?.build_type !== 'release' || (!selected && !info.has_update)) return
    const action = selected ? 'rollback' : 'update'
    setOperation(action)
    setError('')
    try {
      const result = selected ? await rollback(selected) : await performUpdate()
      app.clearVersionCache()
      void app.loadRunningVersion()
      if (result.need_restart) app.pendingRestart = action
      setCompleted(action)
    } catch (err) {
      setError(extractApiErrorMessage(err, t(selected ? 'version.rollbackFailed' : 'version.updateFailed')))
    } finally {
      setOperation()
    }
  }

  async function restart() {
    if (busy || !app.pendingRestart) return
    setError('')
    setOperation('restart')
    try {
      await restartService()
    } catch (err) {
      // A successful restart can close the connection before the response arrives.
      if ((err as { status?: number })?.status !== 0) {
        setError(extractApiErrorMessage(err, t('version.restartFailed')))
        setOperation()
        return
      }
    }
    window.setTimeout(() => window.location.reload(), 8000)
  }

  return (
    <>
      <DialogHeader>
        <DialogTitle className="font-semibold">{t('nav.settingsUpdates')}</DialogTitle>
      </DialogHeader>
      <DialogBody className="space-y-4 wrap-anywhere">
        {completed ? (
          <div role="status" className="flex items-start gap-3 rounded-xl bg-muted/60 p-4">
            <Icon name="checkCircle" size="md" className="text-(--color-text-success)" />
            <div>
              <p className="font-semibold">{t(completed === 'update' ? 'version.updateComplete' : 'version.rollbackComplete')}</p>
              {app.pendingRestart && <p className="mt-1 text-muted-foreground">{t('version.restartRequired')}</p>}
            </div>
          </div>
        ) : info ? (
          <>
            <VersionSummary info={info} />
            {info.release_info && <ReleaseNotes release={info.release_info} latest={info.latest_version} />}
            {info.build_type === 'release' && (
              <section className="border-t border-(--color-border-subtle) pt-2">
                <LiquidButton variant="ghost" size="sm" className="w-full justify-between px-1"
                  aria-expanded={!!versions} disabled={busy} onClick={toggleVersions}>
                  {t('version.rollback')}
                  <Icon name={loadingVersions ? 'refresh' : versions ? 'chevronUp' : 'chevronDown'} size="sm"
                    className={loadingVersions ? 'motion-safe:animate-spin' : ''} />
                </LiquidButton>
                {versions && (
                  <div className="mt-2 flex flex-wrap gap-2">
                    {versions.length === 0 && <p className="text-muted-foreground">{t('version.noRollbackVersions')}</p>}
                    {versions.map(item => (
                      <LiquidButton key={item.version} size="sm" disabled={busy}
                        variant={selected === item.version ? 'default' : 'outline'}
                        className="h-auto max-w-full flex-wrap gap-1.5 border-(--color-border-subtle) py-2 tabular-nums"
                        aria-pressed={selected === item.version}
                        onClick={() => setSelected(selected === item.version ? '' : item.version)}>
                        <span className="whitespace-normal wrap-anywhere">{versionLabel(item.version)}</span>
                        <span className="text-xs opacity-80">{publishedAt(item.published_at)}</span>
                      </LiquidButton>
                    ))}
                    {selected && <p className="text-xs text-muted-foreground">{t('version.rollbackWarning')}</p>}
                  </div>
                )}
              </section>
            )}
          </>
        ) : checking ? (
          <div role="status" className="flex items-center justify-center gap-2 py-8 text-muted-foreground">
            <Icon name="refresh" size="sm" className="motion-safe:animate-spin" />
            {t('version.checking')}
          </div>
        ) : null}
      </DialogBody>
      {error && <p role="alert" className="max-h-[22dvh] overflow-y-auto wrap-anywhere text-destructive">{error}</p>}
      {!completed ? (
        <DialogFooter className="flex-row flex-wrap justify-end border-(--color-border-subtle) max-sm:*:flex-auto">
          <LiquidButton variant="outline" className="border-(--color-border-strong)" disabled={busy} onClick={() => void check(true)}>
            <Icon name="refresh" size="sm" className={checking ? 'motion-safe:animate-spin' : ''} />
            {t('version.check')}
          </LiquidButton>
          {info?.build_type === 'release' && (selected || (!versions && info.has_update)) && (
            <LiquidButton variant={selected ? 'destructive' : 'default'} disabled={busy} onClick={install}
              className="h-auto min-h-9 whitespace-normal wrap-anywhere">
              <Icon name={operation ? 'refresh' : 'download'} size="sm" className={operation ? 'motion-safe:animate-spin' : ''} />
              {selected
                ? operation ? t('version.rollingBack') : t('version.rollbackConfirm', { version: versionLabel(selected) })
                : t(operation ? 'version.updating' : 'version.updateNow')}
            </LiquidButton>
          )}
        </DialogFooter>
      ) : app.pendingRestart ? (
        <DialogFooter className="border-(--color-border-subtle)">
          <LiquidButton disabled={busy} onClick={restart}>
            <Icon name="power" size="sm" />
            {t(operation ? 'version.restarting' : 'version.restartNow')}
          </LiquidButton>
        </DialogFooter>
      ) : null}
    </>
  )
})
