import { LiquidButton } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import LoadingButtonContent from './LoadingButtonContent'
import LoadingSpinner from './LoadingSpinner'
import { ref, computed, onMounted, onBeforeUnmount } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAuthStore, useAppStore } from '@/stores'
import {
  performUpdate,
  restartService,
  getRollbackVersions,
  rollback as rollbackAPI,
  type RollbackVersionInfo,
} from '@/api/admin/system'
import { useClipboard } from '@/composables/useClipboard'
import { useFloatingPanel } from '@/composables/useFloatingPanel'
import Icon from '@/components/icons/Icon'
import './VersionBadge.css'

import * as ui from '@/ui/view'

export default ui.view('VersionBadge', ['version'], [], [], (ctx) => {
  const GITHUB_REPO = 'AsukaCC/EasySub2api'
  // OCI image published by CI (tags carry no "v" prefix, e.g. ghcr.io/asukacc/easysub2api:0.1.183)
  const DOCKER_IMAGE = 'ghcr.io/asukacc/easysub2api'

  const { t } = useI18n()

  const props = ctx.inputs<{
    version?: string
  }>()

  const authStore = useAuthStore()
  const appStore = useAppStore()

  const isAdmin = computed(() => authStore.isAdmin)

  const dropdownOpen = ref(false)
  const containerRef = ref<HTMLElement | null>(null)
  const triggerRef = ref<HTMLButtonElement | null>(null)
  const { panelRef, style: panelStyle } = useFloatingPanel(triggerRef, dropdownOpen, {
    maxWidth: 320,
    align: 'start',
    minComfortableHeight: 260,
  })

  // Use store's cached version state
  const loading = computed(() => appStore.versionLoading)
  const currentVersion = computed(() => appStore.currentVersion || props.version || '')
  const latestVersion = computed(() => appStore.latestVersion)
  const hasUpdate = computed(() => appStore.hasUpdate)
  const releaseInfo = computed(() => appStore.releaseInfo)
  const buildType = computed(() => appStore.buildType)

  // Update process states (local to this component)
  const updating = ref(false)
  const restarting = ref(false)
  const needRestart = ref(false)
  const updateError = ref('')
  const updateSuccess = ref(false)
  const restartCountdown = ref(0)
  // Distinguishes the success + restart panel between update and rollback flows
  const successKind = ref<'update' | 'rollback'>('update')

  // Rollback states
  const rollbackPanelOpen = ref(false)
  const rollbackVersions = ref<RollbackVersionInfo[]>([])
  const rollbackVersionsLoading = ref(false)
  const rollbackVersionsError = ref('')
  const selectedRollbackVersion = ref('')
  const rollingBack = ref(false)
  const rollbackError = ref('')

  const { copied, copyToClipboard } = useClipboard()

  // Manual rollback methods differ by deployment: script installs use install.sh,
  // docker deployments pin the image tag instead
  const manualTab = ref<'script' | 'docker'>('script')

  const manualTabs = computed(() => [
    { key: 'script' as const, label: t('version.deployScript') },
    { key: 'docker' as const, label: t('version.deployDocker') },
  ])

  const scriptRollbackCommand = computed(() => {
    if (!selectedRollbackVersion.value) return ''
    const tag = `v${selectedRollbackVersion.value}`
    return `curl -sSL https://raw.githubusercontent.com/${GITHUB_REPO}/${tag}/deploy/install.sh | sudo bash -s -- rollback ${tag}`
  })

  const dockerRollbackCommand = computed(() => {
    if (!selectedRollbackVersion.value) return ''
    return [
      `# ${t('version.dockerEditCompose')}`,
      `image: ${DOCKER_IMAGE}:${selectedRollbackVersion.value}`,
      '',
      `# ${t('version.dockerRecreate')}`,
      'docker compose up -d',
    ].join('\n')
  })

  const activeManualCommand = computed(() =>
    manualTab.value === 'docker' ? dockerRollbackCommand.value : scriptRollbackCommand.value,
  )

  // Only show update check for release builds (binary/docker deployment)
  const isReleaseBuild = computed(() => buildType.value === 'release')
  const panelStyleWithWidth = computed(() => ({
    ...panelStyle.value,
    width: rollbackPanelOpen.value && isReleaseBuild.value ? '320px' : '256px',
  }))

  function toggleDropdown() {
    dropdownOpen.value = !dropdownOpen.value
  }

  function closeDropdown() {
    dropdownOpen.value = false
  }

  async function refreshVersion(force = true) {
    if (!isAdmin.value) return

    // Reset update states when refreshing
    updateError.value = ''
    updateSuccess.value = false
    needRestart.value = false
    resetRollbackState()

    await appStore.fetchVersion(force)
  }

  async function handleUpdate() {
    if (updating.value) return

    updating.value = true
    updateError.value = ''
    updateSuccess.value = false

    try {
      const result = await performUpdate()
      successKind.value = 'update'
      updateSuccess.value = true
      needRestart.value = result.need_restart
      // Clear version cache to reflect update completed
      appStore.clearVersionCache()
    } catch (error: unknown) {
      const err = error as { response?: { data?: { message?: string } }; message?: string }
      updateError.value = err.response?.data?.message || err.message || t('version.updateFailed')
    } finally {
      updating.value = false
    }
  }

  function resetRollbackState() {
    rollbackPanelOpen.value = false
    rollbackVersions.value = []
    rollbackVersionsError.value = ''
    selectedRollbackVersion.value = ''
    rollbackError.value = ''
    manualTab.value = 'script'
  }

  async function toggleRollbackPanel() {
    if (!isAdmin.value) return
    rollbackPanelOpen.value = !rollbackPanelOpen.value
    // Source builds only show a hint, no version list to fetch
    if (
      rollbackPanelOpen.value &&
      isReleaseBuild.value &&
      rollbackVersions.value.length === 0 &&
      !rollbackVersionsLoading.value
    ) {
      await loadRollbackVersions()
    }
  }

  async function loadRollbackVersions() {
    if (!isAdmin.value) return
    rollbackVersionsLoading.value = true
    rollbackVersionsError.value = ''
    try {
      const data = await getRollbackVersions()
      rollbackVersions.value = data.versions || []
    } catch (error: unknown) {
      const err = error as { response?: { data?: { message?: string } }; message?: string }
      rollbackVersionsError.value =
        err.response?.data?.message || err.message || t('version.loadVersionsFailed')
    } finally {
      rollbackVersionsLoading.value = false
    }
  }

  function selectRollbackVersion(version: string) {
    if (rollingBack.value) return
    rollbackError.value = ''
    selectedRollbackVersion.value = selectedRollbackVersion.value === version ? '' : version
  }

  function formatPublishedAt(publishedAt: string): string {
    if (!publishedAt) return ''
    const date = new Date(publishedAt)
    if (Number.isNaN(date.getTime())) return ''
    return formatDateWithOptions(date, { year: 'numeric', month: '2-digit', day: '2-digit' }, undefined)
  }

  async function handleRollback() {
    if (!isAdmin.value) return
    if (rollingBack.value || !selectedRollbackVersion.value) return

    rollingBack.value = true
    rollbackError.value = ''

    try {
      const result = await rollbackAPI(selectedRollbackVersion.value)
      successKind.value = 'rollback'
      updateSuccess.value = true
      needRestart.value = result.need_restart
      rollbackPanelOpen.value = false
      // Clear version cache so the next check reflects the rolled-back version
      appStore.clearVersionCache()
    } catch (error: unknown) {
      const err = error as { response?: { data?: { message?: string } }; message?: string }
      rollbackError.value = err.response?.data?.message || err.message || t('version.rollbackFailed')
    } finally {
      rollingBack.value = false
    }
  }

  async function handleRestart() {
    if (restarting.value) return

    restarting.value = true
    restartCountdown.value = 8

    try {
      await restartService()
      // Service will restart, page will reload automatically or show disconnected
    } catch (error) {
      // Expected - connection will be lost during restart
      console.log('Service restarting...')
    }

    // Start countdown
    const countdownInterval = setInterval(() => {
      restartCountdown.value--
      if (restartCountdown.value <= 0) {
        clearInterval(countdownInterval)
        // Try to check if service is back before reload
        checkServiceAndReload()
      }
    }, 1000)
  }

  async function checkServiceAndReload() {
    const maxRetries = 5
    const retryDelay = 1000

    for (let i = 0; i < maxRetries; i++) {
      try {
        const response = await fetch('/health', {
          method: 'GET',
          cache: 'no-cache',
        })
        if (response.ok) {
          // Service is back, reload page
          window.location.reload()
          return
        }
      } catch {
        // Service not ready yet
      }

      if (i < maxRetries - 1) {
        await new Promise((resolve) => setTimeout(resolve, retryDelay))
      }
    }

    // After retries, reload anyway
    window.location.reload()
  }

  function handleClickOutside(event: MouseEvent) {
    const target = event.target as Node
    if (containerRef.value?.contains(target) || panelRef.value?.contains(target)) return
    closeDropdown()
  }

  onMounted(() => {
    if (isAdmin.value) {
      // Use cached version if available, otherwise fetch
      appStore.fetchVersion(false)
    }
    document.addEventListener('click', handleClickOutside)
  })

  onBeforeUnmount(() => {
    document.removeEventListener('click', handleClickOutside)
  })

  const $ = ui.bindings({
    closeDropdown,
    toggleDropdown,
    hasUpdate,
    t,
    currentVersion,
    panelStyleWithWidth,
    rollbackPanelOpen,
    isReleaseBuild,
    refreshVersion,
    loading,
    latestVersion,
    updateError,
    handleUpdate,
    updating,
    successKind,
    restarting,
    handleRestart,
    restartCountdown,
    updateSuccess,
    needRestart,
    releaseInfo,
    toggleRollbackPanel,
    rollbackVersionsLoading,
    rollbackVersionsError,
    loadRollbackVersions,
    rollbackVersions,
    selectRollbackVersion,
    rollingBack,
    selectedRollbackVersion,
    formatPublishedAt,
    manualTabs,
    manualTab,
    copyToClipboard,
    activeManualCommand,
    copied,
    rollbackError,
    handleRollback,
    dropdownOpen,
    isAdmin,
  })
  return () => (
    <div
      {...ui.dom({
        'data-s-89c7007a5': '',
        ref: ctx.attach('containerRef', containerRef),
        className: 'components-common-version-badge__panel',
        onKeyDown: ui.event(['esc', 'prevent', 'stop'], $.closeDropdown),
      })}
    >
      {$.isAdmin ? (
        <>
          {
            <button
              {...ui.dom({
                'data-s-89c7007a5': '',
                ref: ctx.attach('triggerRef', triggerRef),
                onClick: $.toggleDropdown,
                className: [
                  'components-common-version-badge__action',
                  [
                    $.hasUpdate
                      ? 'components-common-version-badge__action-12'
                      : 'components-common-version-badge__action-13',
                  ],
                ],
                title: $.hasUpdate ? $.t('version.updateAvailable') : $.t('version.upToDate'),
              })}
            >
              {$.currentVersion ? (
                <span data-s-89c7007a5="" className="components-common-version-badge__text">
                  {'v'}
                  {ui.text($.currentVersion)}
                </span>
              ) : (
                <span data-s-89c7007a5="" className="components-common-version-badge__text-2" />
              )}
              {$.hasUpdate ? (
                <span data-s-89c7007a5="" className="components-common-version-badge__text-3">
                  {<span data-s-89c7007a5="" className="components-common-version-badge__text-4" />}
                  {<span data-s-89c7007a5="" className="components-common-version-badge__text-5" />}
                </span>
              ) : null}
            </button>
          }
          {
            <ui.Portal {...ui.props({ 'data-s-89c7007a5': '', to: 'body' })}>
              {
                <ui.Transition {...ui.props({ 'data-s-89c7007a5': '', name: 'dropdown' })}>
                  {$.dropdownOpen ? (
                    <div
                      {...ui.dom({
                        'data-s-89c7007a5': '',
                        ref: ctx.attach('panelRef', panelRef),
                        style: $.panelStyleWithWidth,
                        className: [
                          'components-common-version-badge__panel-2 dropdown dropdown--portal',
                          $.rollbackPanelOpen && $.isReleaseBuild
                            ? 'components-common-version-badge__panel-23'
                            : 'components-common-version-badge__panel-24',
                        ],
                        onClick: ui.event(['stop'], () => {}),
                      })}
                    >
                      {
                        <div data-s-89c7007a5="" className="components-common-version-badge__panel-3">
                          {
                            <span data-s-89c7007a5="" className="components-common-version-badge__text-6">
                              {ui.text($.t('version.currentVersion'))}
                            </span>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-89c7007a5': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.refreshVersion(true)
                                },
                                className: 'components-common-version-badge__action-2',
                                disabled: $.loading,
                                title: $.t('version.refresh'),
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-89c7007a5': '',
                                    name: 'refresh',
                                    size: 'sm',
                                    strokeWidth: 2,
                                    className: {
                                      'components-common-version-badge__icon-13': $.loading,
                                    },
                                  })}
                                />
                              }
                            </LiquidButton>
                          }
                        </div>
                      }
                      {
                        <div data-s-89c7007a5="" className="components-common-version-badge__panel-4">
                          {$.loading ? (
                            <div data-s-89c7007a5="" className="components-common-version-badge__panel-5">
                              {
                                <LoadingSpinner
                                  {...ui.props({
                                    'data-s-89c7007a5': '',
                                    size: 'sm',
                                    color: 'inherit',
                                    decorative: true,
                                  })}
                                />
                              }
                            </div>
                          ) : (
                            <>
                              {
                                <div data-s-89c7007a5="" className="components-common-version-badge__panel-6">
                                  {
                                    <div
                                      data-s-89c7007a5=""
                                      className="components-common-version-badge__panel-7"
                                    >
                                      {$.currentVersion ? (
                                        <span
                                          data-s-89c7007a5=""
                                          className="components-common-version-badge__text-7"
                                        >
                                          {'v'}
                                          {ui.text($.currentVersion)}
                                        </span>
                                      ) : (
                                        <span
                                          data-s-89c7007a5=""
                                          className="components-common-version-badge__text-8"
                                        >
                                          {'--'}
                                        </span>
                                      )}
                                      {!$.hasUpdate ? (
                                        <span
                                          data-s-89c7007a5=""
                                          className="components-common-version-badge__text-9"
                                        >
                                          {
                                            <svg
                                              data-s-89c7007a5=""
                                              className="components-common-version-badge__icon-2"
                                              fill="currentColor"
                                              viewBox="0 0 20 20"
                                            >
                                              {
                                                <path
                                                  {...ui.dom({
                                                    'data-s-89c7007a5': '',
                                                    fillRule: 'evenodd',
                                                    d: 'M16.707 5.293a1 1 0 010 1.414l-8 8a1 1 0 01-1.414 0l-4-4a1 1 0 011.414-1.414L8 12.586l7.293-7.293a1 1 0 011.414 0z',
                                                    clipRule: 'evenodd',
                                                  })}
                                                />
                                              }
                                            </svg>
                                          }
                                        </span>
                                      ) : null}
                                    </div>
                                  }
                                  {
                                    <p
                                      data-s-89c7007a5=""
                                      className="components-common-version-badge__description"
                                    >
                                      {ui.text(
                                        $.hasUpdate
                                          ? $.t('version.latestVersion') + ': v' + $.latestVersion
                                          : $.t('version.upToDate'),
                                      )}
                                    </p>
                                  }
                                </div>
                              }
                              {$.updateError ? (
                                <div data-s-89c7007a5="" className="components-common-version-badge__panel-8">
                                  {
                                    <div
                                      data-s-89c7007a5=""
                                      className="components-common-version-badge__panel-9"
                                    >
                                      {
                                        <div
                                          data-s-89c7007a5=""
                                          className="components-common-version-badge__panel-10"
                                        >
                                          {
                                            <Icon
                                              {...ui.props({
                                                'data-s-89c7007a5': '',
                                                name: 'x',
                                                size: 'sm',
                                                strokeWidth: 2,
                                                className: 'components-common-version-badge__icon-3',
                                              })}
                                            />
                                          }
                                        </div>
                                      }
                                      {
                                        <div
                                          data-s-89c7007a5=""
                                          className="components-common-version-badge__panel-11"
                                        >
                                          {
                                            <p
                                              data-s-89c7007a5=""
                                              className="components-common-version-badge__description-2"
                                            >
                                              {ui.text($.t('version.updateFailed'))}
                                            </p>
                                          }
                                          {
                                            <p
                                              data-s-89c7007a5=""
                                              className="components-common-version-badge__description-3"
                                            >
                                              {ui.text($.updateError)}
                                            </p>
                                          }
                                        </div>
                                      }
                                    </div>
                                  }
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-89c7007a5': '',
                                        variant: 'ghost',
                                        onClick: $.handleUpdate,
                                        disabled: $.updating,
                                        className: 'components-common-version-badge__action-3',
                                      })}
                                    >
                                      {ui.text($.t('version.retry'))}
                                    </LiquidButton>
                                  }
                                </div>
                              ) : $.updateSuccess && $.needRestart ? (
                                <div data-s-89c7007a5="" className="components-common-version-badge__panel-8">
                                  {
                                    <div
                                      data-s-89c7007a5=""
                                      className="components-common-version-badge__panel-12"
                                    >
                                      {
                                        <div
                                          data-s-89c7007a5=""
                                          className="components-common-version-badge__panel-13"
                                        >
                                          {
                                            <svg
                                              {...ui.dom({
                                                'data-s-89c7007a5': '',
                                                className: 'components-common-version-badge__icon-4',
                                                fill: 'none',
                                                viewBox: '0 0 24 24',
                                                stroke: 'currentColor',
                                                strokeWidth: '2',
                                              })}
                                            >
                                              {
                                                <path
                                                  data-s-89c7007a5=""
                                                  strokeLinecap="round"
                                                  strokeLinejoin="round"
                                                  d="M5 13l4 4L19 7"
                                                />
                                              }
                                            </svg>
                                          }
                                        </div>
                                      }
                                      {
                                        <div
                                          data-s-89c7007a5=""
                                          className="components-common-version-badge__panel-11"
                                        >
                                          {
                                            <p
                                              data-s-89c7007a5=""
                                              className="components-common-version-badge__description-4"
                                            >
                                              {ui.text(
                                                $.successKind === 'rollback'
                                                  ? $.t('version.rollbackComplete')
                                                  : $.t('version.updateComplete'),
                                              )}
                                            </p>
                                          }
                                          {
                                            <p
                                              data-s-89c7007a5=""
                                              className="components-common-version-badge__description-5"
                                            >
                                              {ui.text($.t('version.restartRequired'))}
                                            </p>
                                          }
                                        </div>
                                      }
                                    </div>
                                  }
                                  {
                                    <button
                                      {...ui.dom({
                                        'data-s-89c7007a5': '',
                                        'aria-busy': $.restarting,
                                        onClick: $.handleRestart,
                                        disabled: $.restarting,
                                        className: 'components-common-version-badge__action-4',
                                      })}
                                    >
                                      {$.restarting ? (
                                        <LoadingSpinner
                                          {...ui.props({
                                            'data-s-89c7007a5': '',
                                            size: 'sm',
                                            color: 'inherit',
                                            decorative: true,
                                          })}
                                        />
                                      ) : (
                                        <svg
                                          {...ui.dom({
                                            'data-s-89c7007a5': '',
                                            className: 'components-common-version-badge__icon-6',
                                            fill: 'none',
                                            viewBox: '0 0 24 24',
                                            stroke: 'currentColor',
                                            strokeWidth: '2',
                                          })}
                                        >
                                          {
                                            <path
                                              data-s-89c7007a5=""
                                              strokeLinecap="round"
                                              strokeLinejoin="round"
                                              d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"
                                            />
                                          }
                                        </svg>
                                      )}
                                      {$.restarting ? (
                                        <>
                                          {
                                            <span data-s-89c7007a5="">
                                              {ui.text($.t('version.restarting'))}
                                            </span>
                                          }
                                          {$.restartCountdown > 0 ? (
                                            <span
                                              data-s-89c7007a5=""
                                              className="components-common-version-badge__text-10"
                                            >
                                              {'('}
                                              {ui.text($.restartCountdown)}
                                              {'s)'}
                                            </span>
                                          ) : null}
                                        </>
                                      ) : (
                                        <span data-s-89c7007a5="">{ui.text($.t('version.restartNow'))}</span>
                                      )}
                                    </button>
                                  }
                                </div>
                              ) : $.hasUpdate && !$.isReleaseBuild ? (
                                <div data-s-89c7007a5="" className="components-common-version-badge__panel-8">
                                  {$.releaseInfo?.html_url && $.releaseInfo.html_url !== '#' ? (
                                    <a
                                      {...ui.dom({
                                        'data-s-89c7007a5': '',
                                        href: $.releaseInfo.html_url,
                                        target: '_blank',
                                        rel: 'noopener noreferrer',
                                        className: 'components-common-version-badge__link',
                                      })}
                                    >
                                      {
                                        <div
                                          data-s-89c7007a5=""
                                          className="components-common-version-badge__panel-14"
                                        >
                                          {
                                            <Icon
                                              {...ui.props({
                                                'data-s-89c7007a5': '',
                                                name: 'download',
                                                size: 'sm',
                                                strokeWidth: 2,
                                                className: 'components-common-version-badge__icon-7',
                                              })}
                                            />
                                          }
                                        </div>
                                      }
                                      {
                                        <div
                                          data-s-89c7007a5=""
                                          className="components-common-version-badge__panel-11"
                                        >
                                          {
                                            <p
                                              data-s-89c7007a5=""
                                              className="components-common-version-badge__description-6"
                                            >
                                              {ui.text($.t('version.updateAvailable'))}
                                            </p>
                                          }
                                          {
                                            <p
                                              data-s-89c7007a5=""
                                              className="components-common-version-badge__description-7"
                                            >
                                              {' v'}
                                              {ui.text($.latestVersion)}
                                            </p>
                                          }
                                        </div>
                                      }
                                      {
                                        <svg
                                          {...ui.dom({
                                            'data-s-89c7007a5': '',
                                            className: 'components-common-version-badge__icon-8',
                                            fill: 'none',
                                            viewBox: '0 0 24 24',
                                            stroke: 'currentColor',
                                            strokeWidth: '2',
                                          })}
                                        >
                                          {
                                            <path
                                              data-s-89c7007a5=""
                                              strokeLinecap="round"
                                              strokeLinejoin="round"
                                              d="M9 5l7 7-7 7"
                                            />
                                          }
                                        </svg>
                                      }
                                    </a>
                                  ) : null}
                                  {
                                    <div
                                      data-s-89c7007a5=""
                                      className="components-common-version-badge__panel-15"
                                    >
                                      {
                                        <svg
                                          {...ui.dom({
                                            'data-s-89c7007a5': '',
                                            className: 'components-common-version-badge__icon-9',
                                            fill: 'none',
                                            viewBox: '0 0 24 24',
                                            stroke: 'currentColor',
                                            strokeWidth: '2',
                                          })}
                                        >
                                          {
                                            <path
                                              data-s-89c7007a5=""
                                              strokeLinecap="round"
                                              strokeLinejoin="round"
                                              d="M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"
                                            />
                                          }
                                        </svg>
                                      }
                                      {
                                        <p
                                          data-s-89c7007a5=""
                                          className="components-common-version-badge__description-8"
                                        >
                                          {ui.text($.t('version.sourceModeHint'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                </div>
                              ) : $.hasUpdate && $.isReleaseBuild ? (
                                <div data-s-89c7007a5="" className="components-common-version-badge__panel-8">
                                  {
                                    <div
                                      data-s-89c7007a5=""
                                      className="components-common-version-badge__panel-16"
                                    >
                                      {
                                        <div
                                          data-s-89c7007a5=""
                                          className="components-common-version-badge__panel-14"
                                        >
                                          {
                                            <Icon
                                              {...ui.props({
                                                'data-s-89c7007a5': '',
                                                name: 'download',
                                                size: 'sm',
                                                strokeWidth: 2,
                                                className: 'components-common-version-badge__icon-7',
                                              })}
                                            />
                                          }
                                        </div>
                                      }
                                      {
                                        <div
                                          data-s-89c7007a5=""
                                          className="components-common-version-badge__panel-11"
                                        >
                                          {
                                            <p
                                              data-s-89c7007a5=""
                                              className="components-common-version-badge__description-6"
                                            >
                                              {ui.text($.t('version.updateAvailable'))}
                                            </p>
                                          }
                                          {
                                            <p
                                              data-s-89c7007a5=""
                                              className="components-common-version-badge__description-7"
                                            >
                                              {' v'}
                                              {ui.text($.latestVersion)}
                                            </p>
                                          }
                                        </div>
                                      }
                                    </div>
                                  }
                                  {
                                    <button
                                      {...ui.dom({
                                        'data-s-89c7007a5': '',
                                        'aria-busy': $.updating,
                                        onClick: $.handleUpdate,
                                        disabled: $.updating,
                                        className: 'components-common-version-badge__action-5',
                                      })}
                                    >
                                      {
                                        <LoadingButtonContent
                                          {...ui.props({
                                            'data-s-89c7007a5': '',
                                            loading: $.updating,
                                            loadingText: $.t('version.updating'),
                                          })}
                                        >
                                          {
                                            <Icon
                                              {...ui.props({
                                                'data-s-89c7007a5': '',
                                                name: 'download',
                                                size: 'sm',
                                                strokeWidth: 2,
                                              })}
                                            />
                                          }{' '}
                                          {ui.text($.t('version.updateNow'))}
                                        </LoadingButtonContent>
                                      }
                                    </button>
                                  }
                                  {$.releaseInfo?.html_url && $.releaseInfo.html_url !== '#' ? (
                                    <a
                                      {...ui.dom({
                                        'data-s-89c7007a5': '',
                                        href: $.releaseInfo.html_url,
                                        target: '_blank',
                                        rel: 'noopener noreferrer',
                                        className: 'components-common-version-badge__link-2',
                                      })}
                                    >
                                      {ui.text($.t('version.viewChangelog'))}{' '}
                                      {
                                        <Icon
                                          {...ui.props({
                                            'data-s-89c7007a5': '',
                                            name: 'externalLink',
                                            size: 'xs',
                                            strokeWidth: 2,
                                          })}
                                        />
                                      }
                                    </a>
                                  ) : null}
                                </div>
                              ) : (
                                <div data-s-89c7007a5="" className="components-common-version-badge__panel-8">
                                  {$.releaseInfo?.html_url && $.releaseInfo.html_url !== '#' ? (
                                    <a
                                      {...ui.dom({
                                        'data-s-89c7007a5': '',
                                        href: $.releaseInfo.html_url,
                                        target: '_blank',
                                        rel: 'noopener noreferrer',
                                        className: 'components-common-version-badge__link-3',
                                      })}
                                    >
                                      {
                                        <svg
                                          data-s-89c7007a5=""
                                          className="components-common-version-badge__icon-6"
                                          fill="currentColor"
                                          viewBox="0 0 24 24"
                                        >
                                          {
                                            <path
                                              {...ui.dom({
                                                'data-s-89c7007a5': '',
                                                fillRule: 'evenodd',
                                                clipRule: 'evenodd',
                                                d: 'M12 2C6.477 2 2 6.477 2 12c0 4.42 2.865 8.17 6.839 9.49.5.092.682-.217.682-.482 0-.237-.008-.866-.013-1.7-2.782.604-3.369-1.34-3.369-1.34-.454-1.156-1.11-1.464-1.11-1.464-.908-.62.069-.608.069-.608 1.003.07 1.531 1.03 1.531 1.03.892 1.529 2.341 1.087 2.91.831.092-.646.35-1.086.636-1.336-2.22-.253-4.555-1.11-4.555-4.943 0-1.091.39-1.984 1.029-2.683-.103-.253-.446-1.27.098-2.647 0 0 .84-.269 2.75 1.025A9.578 9.578 0 0112 6.836c.85.004 1.705.114 2.504.336 1.909-1.294 2.747-1.025 2.747-1.025.546 1.377.203 2.394.1 2.647.64.699 1.028 1.592 1.028 2.683 0 3.842-2.339 4.687-4.566 4.935.359.309.678.919.678 1.852 0 1.336-.012 2.415-.012 2.743 0 .267.18.578.688.48C19.138 20.167 22 16.418 22 12c0-5.523-4.477-10-10-10z',
                                              })}
                                            />
                                          }
                                        </svg>
                                      }{' '}
                                      {ui.text($.t('version.viewRelease'))}
                                    </a>
                                  ) : null}
                                  {
                                    <div
                                      data-s-89c7007a5=""
                                      className="components-common-version-badge__panel-17"
                                    >
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-89c7007a5': '',
                                            variant: 'ghost',
                                            onClick: $.toggleRollbackPanel,
                                            className: 'components-common-version-badge__action-6',
                                          })}
                                        >
                                          {
                                            <span
                                              data-s-89c7007a5=""
                                              className="components-common-version-badge__text-11"
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    'data-s-89c7007a5': '',
                                                    name: 'clock',
                                                    size: 'xs',
                                                    strokeWidth: 2,
                                                  })}
                                                />
                                              }{' '}
                                              {ui.text($.t('version.rollback'))}
                                            </span>
                                          }
                                          {
                                            <Icon
                                              {...ui.props({
                                                'data-s-89c7007a5': '',
                                                name: 'chevronDown',
                                                size: 'xs',
                                                strokeWidth: 2,
                                                className: [
                                                  'components-common-version-badge__icon-10',
                                                  {
                                                    'components-common-version-badge__icon-14':
                                                      $.rollbackPanelOpen,
                                                  },
                                                ],
                                              })}
                                            />
                                          }
                                        </LiquidButton>
                                      }
                                      {
                                        <ui.Transition
                                          {...ui.props({ 'data-s-89c7007a5': '', name: 'rollback' })}
                                        >
                                          {$.rollbackPanelOpen ? (
                                            <div
                                              data-s-89c7007a5=""
                                              className="components-common-version-badge__panel-18"
                                            >
                                              {!$.isReleaseBuild ? (
                                                <div
                                                  data-s-89c7007a5=""
                                                  className="components-common-version-badge__panel-15"
                                                >
                                                  {
                                                    <svg
                                                      {...ui.dom({
                                                        'data-s-89c7007a5': '',
                                                        className: 'components-common-version-badge__icon-9',
                                                        fill: 'none',
                                                        viewBox: '0 0 24 24',
                                                        stroke: 'currentColor',
                                                        strokeWidth: '2',
                                                      })}
                                                    >
                                                      {
                                                        <path
                                                          data-s-89c7007a5=""
                                                          strokeLinecap="round"
                                                          strokeLinejoin="round"
                                                          d="M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"
                                                        />
                                                      }
                                                    </svg>
                                                  }
                                                  {
                                                    <p
                                                      data-s-89c7007a5=""
                                                      className="components-common-version-badge__description-9"
                                                    >
                                                      {ui.text($.t('version.rollbackSourceHint'))}
                                                    </p>
                                                  }
                                                </div>
                                              ) : $.rollbackVersionsLoading ? (
                                                <div
                                                  data-s-89c7007a5=""
                                                  className="components-common-version-badge__panel-19"
                                                >
                                                  {
                                                    <LoadingSpinner
                                                      {...ui.props({
                                                        'data-s-89c7007a5': '',
                                                        size: 'sm',
                                                        color: 'inherit',
                                                        decorative: true,
                                                      })}
                                                    />
                                                  }
                                                </div>
                                              ) : $.rollbackVersionsError ? (
                                                <div
                                                  data-s-89c7007a5=""
                                                  className="components-common-version-badge__panel-8"
                                                >
                                                  {
                                                    <p
                                                      data-s-89c7007a5=""
                                                      className="components-common-version-badge__description-10"
                                                    >
                                                      {ui.text($.rollbackVersionsError)}
                                                    </p>
                                                  }
                                                  {
                                                    <LiquidButton
                                                      {...ui.props({
                                                        'data-s-89c7007a5': '',
                                                        variant: 'ghost',
                                                        onClick: $.loadRollbackVersions,
                                                        className:
                                                          'components-common-version-badge__action-7',
                                                      })}
                                                    >
                                                      {ui.text($.t('version.retry'))}
                                                    </LiquidButton>
                                                  }
                                                </div>
                                              ) : $.rollbackVersions.length === 0 ? (
                                                <p
                                                  data-s-89c7007a5=""
                                                  className="components-common-version-badge__description-11"
                                                >
                                                  {ui.text($.t('version.noRollbackVersions'))}
                                                </p>
                                              ) : (
                                                <>
                                                  {
                                                    <p
                                                      data-s-89c7007a5=""
                                                      className="components-common-version-badge__description-12"
                                                    >
                                                      {ui.text($.t('version.rollbackSelectVersion'))}
                                                    </p>
                                                  }
                                                  {ui.list($.rollbackVersions, (item) => (
                                                    <LiquidButton
                                                      key={item.version}
                                                      {...ui.props({
                                                        'data-s-89c7007a5': '',
                                                        variant: 'ghost',
                                                        onClick: () => {
                                                          $.selectRollbackVersion(item.version)
                                                        },
                                                        disabled: $.rollingBack,
                                                        className: [
                                                          'components-common-version-badge__action-8',
                                                          $.selectedRollbackVersion === item.version
                                                            ? 'components-common-version-badge__action-14'
                                                            : 'components-common-version-badge__action-15',
                                                        ],
                                                      })}
                                                    >
                                                      {
                                                        <span
                                                          data-s-89c7007a5=""
                                                          className="components-common-version-badge__text-12"
                                                        >
                                                          {
                                                            <span
                                                              {...ui.dom({
                                                                'data-s-89c7007a5': '',
                                                                className: [
                                                                  'components-common-version-badge__text-13',
                                                                  $.selectedRollbackVersion === item.version
                                                                    ? 'components-common-version-badge__text-18'
                                                                    : 'components-common-version-badge__text-19',
                                                                ],
                                                              })}
                                                            >
                                                              {$.selectedRollbackVersion === item.version ? (
                                                                <span
                                                                  data-s-89c7007a5=""
                                                                  className="components-common-version-badge__text-14"
                                                                />
                                                              ) : null}
                                                            </span>
                                                          }
                                                          {
                                                            <span
                                                              {...ui.dom({
                                                                'data-s-89c7007a5': '',
                                                                className: [
                                                                  'components-common-version-badge__text-15',
                                                                  $.selectedRollbackVersion === item.version
                                                                    ? 'components-common-version-badge__text-20'
                                                                    : 'components-common-version-badge__text-21',
                                                                ],
                                                              })}
                                                            >
                                                              {'v'}
                                                              {ui.text(item.version)}
                                                            </span>
                                                          }
                                                        </span>
                                                      }
                                                      {
                                                        <span
                                                          data-s-89c7007a5=""
                                                          className="components-common-version-badge__text-16"
                                                        >
                                                          {ui.text($.formatPublishedAt(item.published_at))}
                                                        </span>
                                                      }
                                                    </LiquidButton>
                                                  ))}
                                                  {
                                                    <ui.Transition
                                                      {...ui.props({
                                                        'data-s-89c7007a5': '',
                                                        name: 'rollback',
                                                      })}
                                                    >
                                                      {$.selectedRollbackVersion ? (
                                                        <div
                                                          data-s-89c7007a5=""
                                                          className="components-common-version-badge__panel-8"
                                                        >
                                                          {
                                                            <p
                                                              data-s-89c7007a5=""
                                                              className="components-common-version-badge__description-12"
                                                            >
                                                              {ui.text($.t('version.manualRollbackCommand'))}
                                                            </p>
                                                          }
                                                          {
                                                            <div
                                                              data-s-89c7007a5=""
                                                              className="components-common-version-badge__panel-20"
                                                            >
                                                              {
                                                                <div
                                                                  data-s-89c7007a5=""
                                                                  className="components-common-version-badge__panel-21"
                                                                >
                                                                  {
                                                                    <div
                                                                      data-s-89c7007a5=""
                                                                      className="components-common-version-badge__panel-22"
                                                                    >
                                                                      {ui.list($.manualTabs, (tab) => (
                                                                        <LiquidButton
                                                                          key={tab.key}
                                                                          {...ui.props({
                                                                            'data-s-89c7007a5': '',
                                                                            variant: 'ghost',
                                                                            onClick: () => {
                                                                              $.manualTab = tab.key
                                                                            },
                                                                            className: [
                                                                              'components-common-version-badge__action-9',
                                                                              $.manualTab === tab.key
                                                                                ? 'components-common-version-badge__action-16'
                                                                                : 'components-common-version-badge__action-17',
                                                                            ],
                                                                          })}
                                                                        >
                                                                          {ui.text(tab.label)}
                                                                        </LiquidButton>
                                                                      ))}
                                                                    </div>
                                                                  }
                                                                  {
                                                                    <LiquidButton
                                                                      {...ui.props({
                                                                        'data-s-89c7007a5': '',
                                                                        variant: 'ghost',
                                                                        onClick: () => {
                                                                          $.copyToClipboard(
                                                                            $.activeManualCommand,
                                                                          )
                                                                        },
                                                                        className:
                                                                          'components-common-version-badge__action-10',
                                                                      })}
                                                                    >
                                                                      {
                                                                        <Icon
                                                                          {...ui.props({
                                                                            'data-s-89c7007a5': '',
                                                                            name: $.copied ? 'check' : 'copy',
                                                                            size: 'xs',
                                                                            strokeWidth: 2,
                                                                            className: $.copied
                                                                              ? 'components-common-version-badge__icon-15'
                                                                              : '',
                                                                          })}
                                                                        />
                                                                      }{' '}
                                                                      {ui.text(
                                                                        $.copied
                                                                          ? $.t('version.copied')
                                                                          : $.t('version.copyCommand'),
                                                                      )}
                                                                    </LiquidButton>
                                                                  }
                                                                </div>
                                                              }
                                                              {
                                                                <code
                                                                  data-s-89c7007a5=""
                                                                  className="components-common-version-badge__code"
                                                                >
                                                                  {ui.text($.activeManualCommand)}
                                                                </code>
                                                              }
                                                            </div>
                                                          }
                                                          {
                                                            <p
                                                              data-s-89c7007a5=""
                                                              className="components-common-version-badge__description-13"
                                                            >
                                                              {
                                                                <Icon
                                                                  {...ui.props({
                                                                    'data-s-89c7007a5': '',
                                                                    name: 'exclamationTriangle',
                                                                    size: 'xs',
                                                                    strokeWidth: 2,
                                                                    className:
                                                                      'components-common-version-badge__icon-12',
                                                                  })}
                                                                />
                                                              }{' '}
                                                              {ui.text($.t('version.rollbackWarning'))}
                                                            </p>
                                                          }
                                                          {$.rollbackError ? (
                                                            <p
                                                              data-s-89c7007a5=""
                                                              className="components-common-version-badge__description-14"
                                                            >
                                                              {ui.text($.rollbackError)}
                                                            </p>
                                                          ) : null}
                                                          {
                                                            <button
                                                              {...ui.dom({
                                                                'data-s-89c7007a5': '',
                                                                'aria-busy': $.rollingBack,
                                                                onClick: $.handleRollback,
                                                                disabled: $.rollingBack,
                                                                className:
                                                                  'components-common-version-badge__action-11',
                                                              })}
                                                            >
                                                              {
                                                                <LoadingButtonContent
                                                                  {...ui.props({
                                                                    'data-s-89c7007a5': '',
                                                                    loading: $.rollingBack,
                                                                    loadingText: $.t('version.rollingBack'),
                                                                  })}
                                                                >
                                                                  {
                                                                    <Icon
                                                                      {...ui.props({
                                                                        'data-s-89c7007a5': '',
                                                                        name: 'clock',
                                                                        size: 'sm',
                                                                        strokeWidth: 2,
                                                                      })}
                                                                    />
                                                                  }
                                                                  {
                                                                    <span data-s-89c7007a5="">
                                                                      {ui.text(
                                                                        $.t('version.rollbackConfirm', {
                                                                          version:
                                                                            'v' + $.selectedRollbackVersion,
                                                                        }),
                                                                      )}
                                                                    </span>
                                                                  }
                                                                </LoadingButtonContent>
                                                              }
                                                            </button>
                                                          }
                                                        </div>
                                                      ) : null}
                                                    </ui.Transition>
                                                  }
                                                </>
                                              )}
                                            </div>
                                          ) : null}
                                        </ui.Transition>
                                      }
                                    </div>
                                  }
                                </div>
                              )}
                            </>
                          )}
                        </div>
                      }
                    </div>
                  ) : null}
                </ui.Transition>
              }
            </ui.Portal>
          }
        </>
      ) : ctx.props.version ? (
        <span data-s-89c7007a5="" className="components-common-version-badge__text-17">
          {' v'}
          {ui.text(ctx.props.version)}
        </span>
      ) : null}
    </div>
  )
})
