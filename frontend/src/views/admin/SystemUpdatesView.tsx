import { LiquidButton } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import LoadingState from '@/components/common/LoadingState'
import { onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import Icon from '@/components/icons/Icon'
import { adminAPI } from '@/api'
import type { RollbackVersionInfo, VersionInfo } from '@/api/admin/system'
import { useAppStore } from '@/stores'
import './SystemUpdatesView.css'

import * as ui from '@/ui/view'

export default ui.view('SystemUpdatesView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const loading = ref(false)
  const versionInfo = ref<VersionInfo | null>(null)
  const pageError = ref('')
  const updating = ref(false)
  const updateSuccess = ref(false)
  const needRestart = ref(false)
  const restarting = ref(false)
  const rollbackLoading = ref(false)
  const rollbackLoaded = ref(false)
  const rollbackVersions = ref<RollbackVersionInfo[]>([])
  const rollbackError = ref('')
  const selectedRollbackVersion = ref('')
  const rollingBack = ref(false)

  async function checkForUpdates(force = true) {
    loading.value = true
    pageError.value = ''
    try {
      const data = await adminAPI.system.checkUpdates(force)
      versionInfo.value = data
      await appStore.fetchVersion(force)
    } catch (error: unknown) {
      const err = error as { response?: { data?: { message?: string } }; message?: string }
      pageError.value =
        err.response?.data?.message || err.message || t('admin.settings.systemUpdates.checkFailed')
    } finally {
      loading.value = false
    }
  }

  async function performUpdateNow() {
    if (updating.value) return
    updating.value = true
    pageError.value = ''
    updateSuccess.value = false
    try {
      const result = await adminAPI.system.performUpdate()
      updateSuccess.value = true
      needRestart.value = result.need_restart
      appStore.clearVersionCache()
    } catch (error: unknown) {
      const err = error as { response?: { data?: { message?: string } }; message?: string }
      pageError.value = err.response?.data?.message || err.message || t('version.updateFailed')
    } finally {
      updating.value = false
    }
  }

  async function loadRollbackVersions() {
    if (rollbackLoading.value) return
    rollbackLoading.value = true
    rollbackError.value = ''
    try {
      const data = await adminAPI.system.getRollbackVersions()
      rollbackVersions.value = data.versions || []
      rollbackLoaded.value = true
    } catch (error: unknown) {
      const err = error as { response?: { data?: { message?: string } }; message?: string }
      rollbackError.value = err.response?.data?.message || err.message || t('version.loadVersionsFailed')
    } finally {
      rollbackLoading.value = false
    }
  }

  async function rollbackNow() {
    if (!selectedRollbackVersion.value || rollingBack.value) return
    rollingBack.value = true
    pageError.value = ''
    try {
      const result = await adminAPI.system.rollback(selectedRollbackVersion.value)
      updateSuccess.value = true
      needRestart.value = result.need_restart
      selectedRollbackVersion.value = ''
      appStore.clearVersionCache()
    } catch (error: unknown) {
      const err = error as { response?: { data?: { message?: string } }; message?: string }
      pageError.value = err.response?.data?.message || err.message || t('version.rollbackFailed')
    } finally {
      rollingBack.value = false
    }
  }

  async function restartNow() {
    if (restarting.value) return
    restarting.value = true
    try {
      await adminAPI.system.restartService()
    } catch {
      // The connection is expected to close while the service restarts.
    }
    window.setTimeout(() => window.location.reload(), 8000)
  }

  function formatPublishedAt(value: string): string {
    if (!value) return ''
    const date = new Date(value)
    return Number.isNaN(date.getTime())
      ? ''
      : formatDateWithOptions(date, { year: 'numeric', month: '2-digit', day: '2-digit' }, undefined)
  }

  onMounted(() => checkForUpdates(false))

  const $ = ui.bindings({
    loading,
    checkForUpdates,
    t,
    versionInfo,
    updating,
    performUpdateNow,
    formatPublishedAt,
    rollbackLoading,
    loadRollbackVersions,
    rollbackError,
    rollbackLoaded,
    rollbackVersions,
    selectedRollbackVersion,
    rollingBack,
    rollbackNow,
    restarting,
    restartNow,
    updateSuccess,
    needRestart,
    pageError,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-fcb8ec3fc': '',
        slots: {
          'header-actions': () => (
            <LiquidButton
              {...ui.props({
                'data-s-fcb8ec3fc': '',
                variant: 'outline',
                className: 'btn btn-secondary',
                type: 'button',
                disabled: $.loading,
                onClick: () => {
                  $.checkForUpdates(true)
                },
              })}
            >
              {
                <Icon
                  {...ui.props({
                    'data-s-fcb8ec3fc': '',
                    name: 'refresh',
                    size: 'sm',
                    className: {
                      'system-updates__spin': $.loading,
                    },
                  })}
                />
              }{' '}
              {ui.text(
                $.loading
                  ? $.t('admin.settings.systemUpdates.checking')
                  : $.t('admin.settings.systemUpdates.check'),
              )}
            </LiquidButton>
          ),
        },
      })}
    >
      {
        <main data-s-fcb8ec3fc="" className="system-updates page-stack">
          {$.loading && !$.versionInfo ? (
            <LoadingState {...ui.props({ 'data-s-fcb8ec3fc': '', variant: 'page' })} />
          ) : $.versionInfo ? (
            <>
              {
                <section
                  {...ui.dom({
                    'data-s-fcb8ec3fc': '',
                    className: [
                      'system-updates__summary',
                      {
                        'is-update': $.versionInfo.has_update,
                      },
                    ],
                  })}
                >
                  {
                    <div data-s-fcb8ec3fc="" className="system-updates__summary-icon">
                      {
                        <Icon
                          {...ui.props({
                            'data-s-fcb8ec3fc': '',
                            name: $.versionInfo.has_update ? 'download' : 'check',
                            size: 'lg',
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-fcb8ec3fc="" className="system-updates__summary-copy">
                      {
                        <div data-s-fcb8ec3fc="" className="system-updates__status-line">
                          {
                            <h2 data-s-fcb8ec3fc="">
                              {ui.text(
                                $.versionInfo.has_update
                                  ? $.t('version.updateAvailable')
                                  : $.t('version.upToDate'),
                              )}
                            </h2>
                          }
                          {
                            <span data-s-fcb8ec3fc="" className="system-updates__build-tag">
                              {ui.text(
                                $.versionInfo.build_type === 'release'
                                  ? $.t('admin.settings.systemUpdates.releaseBuild')
                                  : $.t('admin.settings.systemUpdates.sourceBuild'),
                              )}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div data-s-fcb8ec3fc="" className="system-updates__versions">
                          {
                            <span data-s-fcb8ec3fc="">
                              {ui.text($.t('version.currentVersion'))}{' '}
                              {
                                <strong data-s-fcb8ec3fc="">
                                  {'v'}
                                  {ui.text($.versionInfo.current_version || '--')}
                                </strong>
                              }
                            </span>
                          }
                          {
                            <span data-s-fcb8ec3fc="">
                              {ui.text($.t('version.latestVersion'))}{' '}
                              {
                                <strong data-s-fcb8ec3fc="">
                                  {'v'}
                                  {ui.text(
                                    $.versionInfo.latest_version || $.versionInfo.current_version || '--',
                                  )}
                                </strong>
                              }
                            </span>
                          }
                        </div>
                      }
                      {$.versionInfo.build_type !== 'release' ? (
                        <p data-s-fcb8ec3fc="" className="system-updates__hint">
                          {ui.text($.t('version.sourceModeHint'))}
                        </p>
                      ) : null}
                      {$.versionInfo.warning ? (
                        <p data-s-fcb8ec3fc="" className="system-updates__hint is-warning">
                          {ui.text($.versionInfo.warning)}
                        </p>
                      ) : null}
                    </div>
                  }
                  {$.versionInfo.has_update && $.versionInfo.build_type === 'release' ? (
                    <LiquidButton
                      {...ui.props({
                        'data-s-fcb8ec3fc': '',
                        className: 'btn btn-primary system-updates__update-button',
                        type: 'button',
                        disabled: $.updating,
                        onClick: $.performUpdateNow,
                      })}
                    >
                      {$.updating ? (
                        <Icon
                          {...ui.props({
                            'data-s-fcb8ec3fc': '',
                            name: 'refresh',
                            size: 'sm',
                            className: 'system-updates__spin',
                          })}
                        />
                      ) : (
                        <Icon {...ui.props({ 'data-s-fcb8ec3fc': '', name: 'download', size: 'sm' })} />
                      )}{' '}
                      {ui.text($.updating ? $.t('version.updating') : $.t('version.updateNow'))}
                    </LiquidButton>
                  ) : null}
                </section>
              }
              {$.versionInfo.release_info ? (
                <section data-s-fcb8ec3fc="" className="system-updates__release">
                  {
                    <div data-s-fcb8ec3fc="" className="system-updates__section-heading">
                      {
                        <div data-s-fcb8ec3fc="">
                          {<h2 data-s-fcb8ec3fc="">{ui.text($.t('version.releaseNotes'))}</h2>}
                          {
                            <p data-s-fcb8ec3fc="">
                              {ui.text($.versionInfo.release_info.name || 'v' + $.versionInfo.latest_version)}
                            </p>
                          }
                        </div>
                      }
                      {$.versionInfo.release_info.html_url && $.versionInfo.release_info.html_url !== '#' ? (
                        <a
                          {...ui.dom({
                            'data-s-fcb8ec3fc': '',
                            className: 'btn btn-secondary btn-sm',
                            href: $.versionInfo.release_info.html_url,
                            target: '_blank',
                            rel: 'noopener noreferrer',
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({ 'data-s-fcb8ec3fc': '', name: 'externalLink', size: 'sm' })}
                            />
                          }{' '}
                          {ui.text($.t('version.viewChangelog'))}
                        </a>
                      ) : null}
                    </div>
                  }
                  {$.versionInfo.release_info.published_at ? (
                    <p data-s-fcb8ec3fc="" className="system-updates__published">
                      {ui.text($.formatPublishedAt($.versionInfo.release_info.published_at))}
                    </p>
                  ) : null}
                  {$.versionInfo.release_info.body ? (
                    <pre data-s-fcb8ec3fc="" className="system-updates__release-body">
                      {ui.text($.versionInfo.release_info.body)}
                    </pre>
                  ) : (
                    <p data-s-fcb8ec3fc="" className="system-updates__empty">
                      {ui.text($.t('version.noReleaseNotes'))}
                    </p>
                  )}
                </section>
              ) : null}
              {
                <section data-s-fcb8ec3fc="" className="system-updates__rollback">
                  {
                    <div data-s-fcb8ec3fc="" className="system-updates__section-heading">
                      {
                        <div data-s-fcb8ec3fc="">
                          {<h2 data-s-fcb8ec3fc="">{ui.text($.t('version.rollback'))}</h2>}
                          {
                            <p data-s-fcb8ec3fc="">
                              {ui.text($.t('admin.settings.systemUpdates.rollbackDescription'))}
                            </p>
                          }
                        </div>
                      }
                      {$.versionInfo.build_type === 'release' ? (
                        <LiquidButton
                          {...ui.props({
                            'data-s-fcb8ec3fc': '',
                            variant: 'outline',
                            size: 'sm',
                            className: 'btn btn-secondary btn-sm',
                            type: 'button',
                            disabled: $.rollbackLoading,
                            onClick: $.loadRollbackVersions,
                          })}
                        >
                          {<Icon {...ui.props({ 'data-s-fcb8ec3fc': '', name: 'clock', size: 'sm' })} />}{' '}
                          {ui.text(
                            $.rollbackLoading
                              ? $.t('common.loading')
                              : $.t('admin.settings.systemUpdates.loadRollback'),
                          )}
                        </LiquidButton>
                      ) : null}
                    </div>
                  }
                  {$.versionInfo.build_type !== 'release' ? (
                    <p data-s-fcb8ec3fc="" className="system-updates__hint">
                      {ui.text($.t('version.rollbackSourceHint'))}
                    </p>
                  ) : $.rollbackError ? (
                    <p data-s-fcb8ec3fc="" className="system-updates__error">
                      {ui.text($.rollbackError)}
                    </p>
                  ) : $.rollbackLoaded && $.rollbackVersions.length === 0 ? (
                    <p data-s-fcb8ec3fc="" className="system-updates__empty">
                      {ui.text($.t('version.noRollbackVersions'))}
                    </p>
                  ) : $.rollbackLoaded ? (
                    <div data-s-fcb8ec3fc="" className="system-updates__versions-list">
                      {ui.list($.rollbackVersions, (item) => (
                        <LiquidButton
                          key={item.version}
                          {...ui.props({
                            'data-s-fcb8ec3fc': '',
                            variant: 'ghost',
                            className: [
                              'system-updates__version-option',
                              {
                                'is-selected': $.selectedRollbackVersion === item.version,
                              },
                            ],
                            type: 'button',
                            disabled: $.rollingBack,
                            onClick: () => {
                              $.selectedRollbackVersion =
                                $.selectedRollbackVersion === item.version ? '' : item.version
                            },
                          })}
                        >
                          {
                            <span data-s-fcb8ec3fc="">
                              {'v'}
                              {ui.text(item.version)}
                            </span>
                          }
                          {
                            <small data-s-fcb8ec3fc="">
                              {ui.text($.formatPublishedAt(item.published_at))}
                            </small>
                          }
                        </LiquidButton>
                      ))}
                      {$.selectedRollbackVersion ? (
                        <LiquidButton
                          {...ui.props({
                            'data-s-fcb8ec3fc': '',
                            variant: 'destructive',
                            className: 'btn btn-danger system-updates__rollback-button',
                            type: 'button',
                            disabled: $.rollingBack,
                            onClick: $.rollbackNow,
                          })}
                        >
                          {$.rollingBack ? (
                            <Icon
                              {...ui.props({
                                'data-s-fcb8ec3fc': '',
                                name: 'refresh',
                                size: 'sm',
                                className: 'system-updates__spin',
                              })}
                            />
                          ) : (
                            <Icon {...ui.props({ 'data-s-fcb8ec3fc': '', name: 'clock', size: 'sm' })} />
                          )}{' '}
                          {ui.text(
                            $.rollingBack
                              ? $.t('version.rollingBack')
                              : $.t('version.rollbackConfirm', {
                                  version: 'v' + $.selectedRollbackVersion,
                                }),
                          )}
                        </LiquidButton>
                      ) : null}
                    </div>
                  ) : (
                    <p data-s-fcb8ec3fc="" className="system-updates__empty">
                      {ui.text($.t('admin.settings.systemUpdates.rollbackPrompt'))}
                    </p>
                  )}
                </section>
              }
              {$.updateSuccess && $.needRestart ? (
                <section data-s-fcb8ec3fc="" className="system-updates__restart">
                  {
                    <div data-s-fcb8ec3fc="">
                      {<h2 data-s-fcb8ec3fc="">{ui.text($.t('version.updateComplete'))}</h2>}
                      {<p data-s-fcb8ec3fc="">{ui.text($.t('version.restartRequired'))}</p>}
                    </div>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-fcb8ec3fc': '',
                        className: 'btn btn-primary',
                        type: 'button',
                        disabled: $.restarting,
                        onClick: $.restartNow,
                      })}
                    >
                      {$.restarting ? (
                        <Icon
                          {...ui.props({
                            'data-s-fcb8ec3fc': '',
                            name: 'refresh',
                            size: 'sm',
                            className: 'system-updates__spin',
                          })}
                        />
                      ) : (
                        <Icon {...ui.props({ 'data-s-fcb8ec3fc': '', name: 'refresh', size: 'sm' })} />
                      )}{' '}
                      {ui.text($.restarting ? $.t('version.restarting') : $.t('version.restartNow'))}
                    </LiquidButton>
                  }
                </section>
              ) : null}
              {$.pageError ? (
                <p data-s-fcb8ec3fc="" className="system-updates__error" role="alert">
                  {ui.text($.pageError)}
                </p>
              ) : null}
            </>
          ) : null}
        </main>
      }
    </AppLayout>
  )
})
