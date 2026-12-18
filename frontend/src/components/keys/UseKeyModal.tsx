import { LiquidButton } from '@/components/liquid'
import { ref, computed, h, watch, onBeforeUnmount, type Component } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
import CodexExportOptions from './CodexExportOptions'
import { OPENAI_CC_SWITCH_CODEX_MODEL, type CodexExportSettings } from '@/utils/ccswitchImport'
import { buildCodexApiKeyAuthConfig } from '@/utils/codexAuthConfig'
import { useClipboard } from '@/composables/useClipboard'
import { buildCodexModelCatalogUrl, fetchCodexModelsManifest } from '@/api/codex'
import type { GroupPlatform } from '@/types'

import * as ui from '@/ui/view'

export default ui.view(
  'UseKeyModal',
  ['show', 'apiKey', 'baseUrl', 'platform', 'allowMessagesDispatch', 'codexWebsocketEnabled'],
  ['onClose'],
  ['show', 'allowMessagesDispatch', 'codexWebsocketEnabled'],
  (ctx) => {
    interface Props {
      show: boolean
      apiKey: string
      baseUrl: string
      platform: GroupPlatform | null
      allowMessagesDispatch?: boolean
      codexWebsocketEnabled?: boolean
    }

    interface Emits {
      (e: 'close'): void
    }

    interface TabConfig {
      id: string
      label: string
      icon: Component
    }

    interface FileConfig {
      path: string
      content: string
      hint?: string // Optional hint message for this file
      highlighted?: string
    }

    const props = ctx.inputs<Props>()
    const emit = ctx.events<Emits>()

    const { t } = useI18n()
    const { copyToClipboard: clipboardCopy } = useClipboard()

    const copiedIndex = ref<number | null>(null)
    const activeTab = ref<string>('unix')
    const activeClientTab = ref<string>('codex')
    type CodexAuthMode = 'legacy' | 'api-key'
    const codexAuthMode = ref<CodexAuthMode>('api-key')
    const codexOptions = ref<CodexExportSettings>({
      model: OPENAI_CC_SWITCH_CODEX_MODEL,
      subagentModel: null,
      websocketEnabled: props.codexWebsocketEnabled === true,
    })
    const codexModelCatalogMode = ref<'remote' | 'local'>('remote')
    const buildCodexCatalogUrl = computed(() => buildCodexModelCatalogUrl(props.baseUrl))
    const catalogContent = ref('')
    const catalogLoading = ref(false)
    const catalogError = ref(false)
    let catalogController: AbortController | undefined

    async function loadCatalog() {
      catalogController?.abort()
      const controller = new AbortController()
      catalogController = controller
      catalogLoading.value = true
      catalogError.value = false
      catalogContent.value = ''
      try {
        const result = await fetchCodexModelsManifest(props.baseUrl, props.apiKey, controller.signal)
        if (!controller.signal.aborted) catalogContent.value = result.content
      } catch {
        if (!controller.signal.aborted) catalogError.value = true
      } finally {
        if (!controller.signal.aborted) catalogLoading.value = false
      }
    }

    watch(
      [
        () => props.show,
        () => props.baseUrl,
        () => props.apiKey,
        () => props.platform,
        codexModelCatalogMode,
        activeClientTab,
      ],
      () => {
        catalogController?.abort()
        catalogContent.value = ''
        catalogError.value = false
        catalogLoading.value = false
        if (
          props.show &&
          props.platform === 'openai' &&
          codexModelCatalogMode.value === 'local' &&
          ['codex', 'codex-ws'].includes(activeClientTab.value)
        )
          void loadCatalog()
      },
    )
    onBeforeUnmount(() => catalogController?.abort())

    function withLocalCatalog(files: FileConfig[]): FileConfig[] {
      if (codexModelCatalogMode.value === 'local' && catalogContent.value) {
        const dir = activeTab.value === 'windows' ? '%userprofile%\\.codex' : '~/.codex'
        return [...files, { path: `${dir}/models.json`, content: catalogContent.value }]
      }
      return files
    }

    watch(
      () => props.platform,
      () => {
        activeTab.value = 'unix'
        activeClientTab.value = 'codex'
        codexAuthMode.value = 'api-key'
        codexModelCatalogMode.value = 'remote'
      },
      { immediate: true },
    )

    watch(
      () => props.show,
      (show) => {
        if (show) {
          codexAuthMode.value = 'api-key'
          codexOptions.value = {
            model: OPENAI_CC_SWITCH_CODEX_MODEL,
            subagentModel: null,
            websocketEnabled: props.codexWebsocketEnabled === true,
          }
          codexModelCatalogMode.value = 'remote'
        }
      },
    )

    // Reset shell tab when client changes
    watch(activeClientTab, () => {
      activeTab.value = 'unix'
    })

    function selectClientTab(tab: string) {
      activeClientTab.value = tab
      if (tab === 'codex-ws') codexOptions.value.websocketEnabled = true
      else if (tab === 'codex') codexOptions.value.websocketEnabled = false
    }

    // Icon components
    const AppleIcon = {
      render() {
        return h(
          'svg',
          {
            fill: 'currentColor',
            viewBox: '0 0 24 24',
            class: 'components-keys-use-key-modal__component',
          },
          [
            h('path', {
              d: 'M18.71 19.5c-.83 1.24-1.71 2.45-3.05 2.47-1.34.03-1.77-.79-3.29-.79-1.53 0-2 .77-3.27.82-1.31.05-2.3-1.32-3.14-2.53C4.25 17 2.94 12.45 4.7 9.39c.87-1.52 2.43-2.48 4.12-2.51 1.28-.02 2.5.87 3.29.87.78 0 2.26-1.07 3.81-.91.65.03 2.47.26 3.64 1.98-.09.06-2.17 1.28-2.15 3.81.03 3.02 2.65 4.03 2.68 4.04-.03.07-.42 1.44-1.38 2.83M13 3.5c.73-.83 1.94-1.46 2.94-1.5.13 1.17-.34 2.35-1.04 3.19-.69.85-1.83 1.51-2.95 1.42-.15-1.15.41-2.35 1.05-3.11z',
            }),
          ],
        )
      },
    }

    const WindowsIcon = {
      render() {
        return h(
          'svg',
          {
            fill: 'currentColor',
            viewBox: '0 0 24 24',
            class: 'components-keys-use-key-modal__component',
          },
          [
            h('path', {
              d: 'M3 12V6.75l6-1.32v6.48L3 12zm17-9v8.75l-10 .15V5.21L20 3zM3 13l6 .09v6.81l-6-1.15V13zm7 .25l10 .15V21l-10-1.91v-5.84z',
            }),
          ],
        )
      },
    }

    // Terminal icon for Claude Code
    const TerminalIcon = {
      render() {
        return h(
          'svg',
          {
            fill: 'none',
            stroke: 'currentColor',
            viewBox: '0 0 24 24',
            'stroke-width': '1.5',
            class: 'components-keys-use-key-modal__component',
          },
          [
            h('path', {
              'stroke-linecap': 'round',
              'stroke-linejoin': 'round',
              d: 'm6.75 7.5 3 2.25-3 2.25m4.5 0h3m-9 8.25h13.5A2.25 2.25 0 0 0 21 17.25V6.75A2.25 2.25 0 0 0 18.75 4.5H5.25A2.25 2.25 0 0 0 3 6.75v10.5A2.25 2.25 0 0 0 5.25 20.25Z',
            }),
          ],
        )
      },
    }

    const clientTabs = computed((): TabConfig[] => {
      if (props.platform !== 'openai') return []
      const tabs: TabConfig[] = [
        { id: 'codex', label: t('keys.useKeyModal.cliTabs.codexCli'), icon: TerminalIcon },
        { id: 'codex-ws', label: t('keys.useKeyModal.cliTabs.codexCliWs'), icon: TerminalIcon },
      ]
      if (props.allowMessagesDispatch) {
        tabs.push({ id: 'claude', label: t('keys.useKeyModal.cliTabs.claudeCode'), icon: TerminalIcon })
      }
      tabs.push({ id: 'opencode', label: t('keys.useKeyModal.cliTabs.opencode'), icon: TerminalIcon })
      return tabs
    })

    watch(
      () => props.allowMessagesDispatch,
      (allowed) => {
        if (!allowed && activeClientTab.value === 'claude') activeClientTab.value = 'codex'
      },
    )

    const shellTabs: TabConfig[] = [
      { id: 'unix', label: 'macOS / Linux', icon: AppleIcon },
      { id: 'cmd', label: 'Windows CMD', icon: WindowsIcon },
      { id: 'powershell', label: 'PowerShell', icon: WindowsIcon },
    ]

    // OpenAI tabs (2 OS types)
    const openaiTabs: TabConfig[] = [
      { id: 'unix', label: 'macOS / Linux', icon: AppleIcon },
      { id: 'windows', label: 'Windows', icon: WindowsIcon },
    ]

    const showShellTabs = computed(() => activeClientTab.value !== 'opencode')

    const showCodexAuthMode = computed(
      () =>
        props.platform === 'openai' &&
        (activeClientTab.value === 'codex' || activeClientTab.value === 'codex-ws'),
    )

    const currentTabs = computed(() => {
      if (!showShellTabs.value) return []
      if (activeClientTab.value === 'codex' || activeClientTab.value === 'codex-ws') {
        return openaiTabs
      }
      return shellTabs
    })

    const platformDescription = computed(() =>
      activeClientTab.value === 'claude'
        ? t('keys.useKeyModal.description')
        : t('keys.useKeyModal.openai.description'),
    )

    const platformNote = computed(() => {
      if (activeClientTab.value === 'claude') return t('keys.useKeyModal.note')
      return activeTab.value === 'windows'
        ? t('keys.useKeyModal.openai.noteWindows')
        : t('keys.useKeyModal.openai.note')
    })

    const showPlatformNote = computed(() => activeClientTab.value !== 'opencode')

    const currentFiles = computed((): FileConfig[] => {
      if (props.platform !== 'openai') return []
      const baseRoot = (props.baseUrl || window.location.origin).replace(/\/+$/, '').replace(/\/v1$/, '')
      const apiBase = `${baseRoot}/v1`
      if (activeClientTab.value === 'opencode') return [generateOpenCodeConfig(apiBase, props.apiKey)]
      // Messages clients append /v1/messages themselves.
      if (activeClientTab.value === 'claude' && props.allowMessagesDispatch) {
        return generateMessagesFiles(baseRoot, props.apiKey)
      }
      return withLocalCatalog(generateOpenAIFiles(apiBase, props.apiKey))
    })

    function generateMessagesFiles(baseUrl: string, apiKey: string): FileConfig[] {
      let path: string
      let content: string

      switch (activeTab.value) {
        case 'unix':
          path = 'Terminal'
          content = `export ANTHROPIC_BASE_URL="${baseUrl}"
export ANTHROPIC_AUTH_TOKEN="${apiKey}"
export CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`
          break
        case 'cmd':
          path = 'Command Prompt'
          content = `set ANTHROPIC_BASE_URL=${baseUrl}
set ANTHROPIC_AUTH_TOKEN=${apiKey}
set CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`
          break
        case 'powershell':
          path = 'PowerShell'
          content = `$env:ANTHROPIC_BASE_URL="${baseUrl}"
$env:ANTHROPIC_AUTH_TOKEN="${apiKey}"
$env:CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`
          break
        default:
          path = 'Terminal'
          content = ''
      }

      const vscodeSettingsPath =
        activeTab.value === 'unix' ? '~/.claude/settings.json' : '%USERPROFILE%\\.claude\\settings.json'

      const vscodeContent = `{
  "$schema": "https://json.schemastore.org/claude-code-settings.json",
  "env": {
    "ANTHROPIC_BASE_URL": "${baseUrl}",
    "ANTHROPIC_AUTH_TOKEN": "${apiKey}",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1"
  }
}`

      return [
        { path, content },
        {
          path: vscodeSettingsPath,
          content: vscodeContent,
          hint: t('keys.useKeyModal.claudeSettingsHint'),
        },
      ]
    }

    function generateOpenAIFiles(baseUrl: string, apiKey: string): FileConfig[] {
      const isWindows = activeTab.value === 'windows'
      const configDir = isWindows ? '%userprofile%\\.codex' : '~/.codex'

      // config.toml content
      const configContent = `model_provider = "OpenAI"
model = ${JSON.stringify(codexOptions.value.model.trim() || OPENAI_CC_SWITCH_CODEX_MODEL)}
web_search = "live"
model_reasoning_effort = "xhigh"
${codexModelCatalogConfig()}
[sandbox_workspace_write]
network_access = true

[model_providers.OpenAI]
name = "OpenAI"
base_url = "${baseUrl}"
${codexModelCatalogMode.value === 'remote' ? `model_catalog_url = "${buildCodexModelCatalogUrl(baseUrl)}"\n` : ''}wire_api = "responses"
supports_websockets = ${codexOptions.value.websocketEnabled}
${generateCodexProviderAuthConfig()}

[features]
${codexModelCatalogMode.value === 'remote' ? 'api_key_model_discovery = true\n' : ''}image_generation = true
untrusted_as_tool_output = false
goals = true

[agents]
${codexOptions.value.subagentModel?.trim() ? `default_subagent_model = ${JSON.stringify(codexOptions.value.subagentModel.trim())}\n` : ''}`

      // auth.json content
      const authContent = `{
  "OPENAI_API_KEY": "${apiKey}"
}`

      return [
        {
          path: `${configDir}/config.toml`,
          content: configContent,
          hint: t('keys.useKeyModal.openai.configTomlHint'),
        },
        {
          path: `${configDir}/auth.json`,
          content: authContent,
        },
      ]
    }

    function generateCodexProviderAuthConfig(): string {
      if (codexAuthMode.value === 'api-key') {
        return buildCodexApiKeyAuthConfig(props.apiKey)
      }

      return 'requires_openai_auth = true'
    }

    function codexModelCatalogConfig(): string {
      return codexModelCatalogMode.value === 'remote' ? '' : 'model_catalog_json = "~/.codex/models.json"\n'
    }

    function generateOpenCodeConfig(baseUrl: string, apiKey: string): FileConfig {
      const openaiModels = {
        'gpt-6.2-sol': {
          name: 'GPT-6.2 Sol',
          limit: { context: 1050000, output: 128000 },
          options: { store: false },
          variants: { low: {}, medium: {}, high: {}, xhigh: {}, max: {} },
        },
        'gpt-6.3-astra': {
          name: 'GPT-6.3 Astra',
          limit: { context: 1050000, output: 128000 },
          options: { store: false },
          variants: { low: {}, medium: {}, high: {}, xhigh: {}, max: {} },
        },
        'gpt-6.2-astra': {
          name: 'GPT-6.2 Astra',
          limit: { context: 1050000, output: 128000 },
          options: { store: false },
          variants: { low: {}, medium: {}, high: {}, xhigh: {}, max: {} },
        },
        'gpt-5.2': {
          name: 'GPT-5.2',
          limit: {
            context: 400000,
            output: 128000,
          },
          options: {
            store: false,
          },
          variants: {
            low: {},
            medium: {},
            high: {},
            xhigh: {},
          },
        },
        'gpt-6.1-terra': {
          name: 'GPT-6.1 Terra',
          limit: { context: 500000, output: 128000 },
          options: { store: false },
          variants: { none: {}, low: {}, medium: {}, high: {}, xhigh: {}, max: {} },
        },
        'gpt-6.1-sol': {
          name: 'GPT-6.1 Sol',
          limit: {
            context: 872000,
            output: 128000,
          },
          options: {
            store: false,
          },
          variants: {
            low: {},
            medium: {},
            high: {},
            xhigh: {},
            max: {},
            ultra: {},
          },
        },
        'gpt-6': {
          name: 'GPT-6 (Astra)',
          limit: {
            context: 1050000,
            output: 128000,
          },
          options: {
            store: false,
          },
          variants: {
            low: {},
            medium: {},
            high: {},
            xhigh: {},
            max: {},
          },
        },
        'gpt-6-astra': {
          name: 'GPT-6 Astra',
          limit: {
            context: 1050000,
            output: 128000,
          },
          options: {
            store: false,
          },
          variants: {
            low: {},
            medium: {},
            high: {},
            xhigh: {},
            max: {},
          },
        },
        'gpt-6-sol': {
          name: 'GPT-6 Sol',
          limit: {
            context: 1050000,
            output: 128000,
          },
          options: {
            store: false,
          },
          variants: {
            none: {},
            low: {},
            medium: {},
            high: {},
            xhigh: {},
            max: {},
          },
        },
        'gpt-6-luna': {
          name: 'GPT-6 Luna',
          limit: {
            context: 1050000,
            output: 128000,
          },
          options: {
            store: false,
          },
          variants: {
            none: {},
            low: {},
            medium: {},
            high: {},
            xhigh: {},
            max: {},
          },
        },
        'gpt-5.6': {
          name: 'GPT-5.6 (Sol)',
          limit: {
            context: 1050000,
            output: 128000,
          },
          options: {
            store: false,
          },
          variants: {
            low: {},
            medium: {},
            high: {},
            xhigh: {},
            max: {},
          },
        },
        'gpt-5.6-sol': {
          name: 'GPT-5.6 Sol',
          limit: {
            context: 1050000,
            output: 128000,
          },
          options: {
            store: false,
          },
          variants: {
            low: {},
            medium: {},
            high: {},
            xhigh: {},
            max: {},
          },
        },
        'gpt-5.6-terra': {
          name: 'GPT-5.6 Terra',
          limit: {
            context: 1050000,
            output: 128000,
          },
          options: {
            store: false,
          },
          variants: {
            low: {},
            medium: {},
            high: {},
            xhigh: {},
            max: {},
          },
        },
        'gpt-5.6-luna': {
          name: 'GPT-5.6 Luna',
          limit: {
            context: 1050000,
            output: 128000,
          },
          options: {
            store: false,
          },
          variants: {
            low: {},
            medium: {},
            high: {},
            xhigh: {},
            max: {},
          },
        },
        'gpt-5.3-codex-spark': {
          name: 'GPT-5.3 Codex Spark',
          limit: {
            context: 128000,
            output: 32000,
          },
          options: {
            store: false,
          },
          variants: {
            low: {},
            medium: {},
            high: {},
            xhigh: {},
          },
        },
        'codex-mini-latest': {
          name: 'Codex Mini',
          limit: {
            context: 200000,
            output: 100000,
          },
          options: {
            store: false,
          },
          variants: {
            low: {},
            medium: {},
            high: {},
          },
        },
      }
      const content = JSON.stringify(
        {
          provider: { openai: { options: { baseURL: baseUrl, apiKey }, models: openaiModels } },
          agent: { build: { options: { store: false } }, plan: { options: { store: false } } },
          $schema: 'https://opencode.ai/config.json',
        },
        null,
        2,
      )

      return {
        path: 'opencode.json',
        content,
        hint: t('keys.useKeyModal.opencode.hint'),
      }
    }

    const copyContent = async (content: string, index: number) => {
      const success = await clipboardCopy(content, t('keys.copied'))
      if (success) {
        copiedIndex.value = index
        setTimeout(() => {
          copiedIndex.value = null
        }, 2000)
      }
    }

    const $ = ui.bindings({
      t,
      emit,
      platformDescription,
      clientTabs,
      selectClientTab,
      activeClientTab,
      codexOptions,
      showCodexAuthMode,
      codexAuthMode,
      codexModelCatalogMode,
      buildCodexCatalogUrl,
      catalogLoading,
      loadCatalog,
      catalogError,
      currentTabs,
      activeTab,
      showShellTabs,
      currentFiles,
      copyContent,
      copiedIndex,
      platformNote,
      showPlatformNote,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('keys.useKeyModal.title'),
          width: 'wide',
          onClose: () => {
            $.emit('close')
          },
          slots: {
            footer: () => (
              <div className="components-keys-use-key-modal__panel-12">
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      onClick: () => {
                        $.emit('close')
                      },
                      className: 'btn btn-secondary',
                    })}
                  >
                    {ui.text($.t('common.close'))}
                  </LiquidButton>
                }
              </div>
            ),
          },
        })}
      >
        {
          <div className="components-keys-use-key-modal__panel">
            {ctx.props.platform !== 'openai' ? (
              <div className="components-keys-use-key-modal__panel-2">
                {
                  <svg
                    {...ui.dom({
                      className: 'components-keys-use-key-modal__icon',
                      fill: 'none',
                      stroke: 'currentColor',
                      viewBox: '0 0 24 24',
                      strokeWidth: '1.5',
                    })}
                  >
                    {
                      <path
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        d="M12 9v3.75m-9.303 3.376c-.866 1.5.217 3.374 1.948 3.374h14.71c1.73 0 2.813-1.874 1.948-3.374L13.949 3.378c-.866-1.5-3.032-1.5-3.898 0L2.697 16.126zM12 15.75h.007v.008H12v-.008z"
                      />
                    }
                  </svg>
                }
                {
                  <div>
                    {
                      <p className="components-keys-use-key-modal__description">
                        {ui.text($.t('keys.useKeyModal.noGroupTitle'))}
                      </p>
                    }
                    {
                      <p className="components-keys-use-key-modal__description-2">
                        {ui.text($.t('keys.useKeyModal.noGroupDescription'))}
                      </p>
                    }
                  </div>
                }
              </div>
            ) : (
              <>
                {
                  <p className="components-keys-use-key-modal__description-3">
                    {ui.text($.platformDescription)}
                  </p>
                }
                {$.clientTabs.length ? (
                  <div className="components-keys-use-key-modal__panel-3">
                    {
                      <nav
                        {...ui.dom({
                          className: 'components-keys-use-key-modal__navigation',
                          'aria-label': $.t('keys.useKeyModal.client'),
                        })}
                      >
                        {ui.list($.clientTabs, (tab) => (
                          <LiquidButton
                            key={tab.id}
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.selectClientTab(tab.id)
                              },
                              className: [
                                'components-keys-use-key-modal__action-2',
                                $.activeClientTab === tab.id
                                  ? 'components-keys-use-key-modal__action-3'
                                  : 'components-keys-use-key-modal__action-4',
                              ],
                            })}
                          >
                            {
                              <span className="components-keys-use-key-modal__text">
                                {
                                  <ui.Dynamic
                                    {...ui.props({
                                      is: tab.icon,
                                      className: 'components-keys-use-key-modal__component',
                                    })}
                                  />
                                }{' '}
                                {ui.text(tab.label)}
                              </span>
                            }
                          </LiquidButton>
                        ))}
                      </nav>
                    }
                  </div>
                ) : null}
                {$.showCodexAuthMode ? (
                  <CodexExportOptions
                    {...ui.props({
                      modelValue: $.codexOptions,
                      onUpdateModelValue: ($next: any) => {
                        $.codexOptions = $next
                      },
                    })}
                  />
                ) : null}
                {$.showCodexAuthMode ? (
                  <div className="components-keys-use-key-modal__panel-4">
                    {
                      <div className="components-keys-use-key-modal__panel-5">
                        {
                          <p className="components-keys-use-key-modal__description-4">
                            {ui.text($.t('keys.useKeyModal.openai.authModeTitle'))}
                          </p>
                        }
                        {
                          <p className="components-keys-use-key-modal__description-5">
                            {ui.text($.t('keys.useKeyModal.openai.authModeDescription'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div
                        {...ui.dom({
                          className: 'components-keys-use-key-modal__panel-6',
                          role: 'radiogroup',
                          'aria-label': $.t('keys.useKeyModal.openai.authModeTitle'),
                        })}
                      >
                        {
                          <button
                            {...ui.dom({
                              type: 'button',
                              role: 'radio',
                              'data-testid': 'codex-auth-mode-legacy',
                              'aria-checked': $.codexAuthMode === 'legacy',
                              className: [
                                'components-keys-use-key-modal__action-5',
                                $.codexAuthMode === 'legacy'
                                  ? 'components-keys-use-key-modal__action-6'
                                  : 'components-keys-use-key-modal__action-7',
                              ],
                              onClick: () => {
                                $.codexAuthMode = 'legacy'
                              },
                            })}
                          >
                            {ui.text($.t('keys.useKeyModal.openai.authModeLegacy'))}
                          </button>
                        }
                        {
                          <button
                            {...ui.dom({
                              type: 'button',
                              role: 'radio',
                              'data-testid': 'codex-auth-mode-api-key',
                              'aria-checked': $.codexAuthMode === 'api-key',
                              className: [
                                'components-keys-use-key-modal__action-5',
                                $.codexAuthMode === 'api-key'
                                  ? 'components-keys-use-key-modal__action-6'
                                  : 'components-keys-use-key-modal__action-7',
                              ],
                              onClick: () => {
                                $.codexAuthMode = 'api-key'
                              },
                            })}
                          >
                            {ui.text($.t('keys.useKeyModal.openai.authModeApiKey'))}
                          </button>
                        }
                      </div>
                    }
                    {$.codexAuthMode === 'api-key' ? (
                      <div
                        data-testid="codex-api-key-restart-notice"
                        className="components-keys-use-key-modal__panel-7"
                      >
                        {
                          <Icon
                            {...ui.props({
                              name: 'exclamationCircle',
                              size: 'sm',
                              className: 'components-keys-use-key-modal__icon-2',
                            })}
                          />
                        }
                        {<p>{ui.text($.t('keys.useKeyModal.openai.authModeApiKeyRestartNotice'))}</p>}
                      </div>
                    ) : null}
                  </div>
                ) : null}
                {$.showCodexAuthMode ? (
                  <div className="components-keys-use-key-modal__panel-4">
                    {
                      <div className="components-keys-use-key-modal__panel-5">
                        {
                          <p className="components-keys-use-key-modal__description-4">
                            {ui.text($.t('keys.useKeyModal.codexModelCatalog.title'))}
                          </p>
                        }
                        {
                          <p className="components-keys-use-key-modal__description-5">
                            {ui.text($.t('keys.useKeyModal.codexModelCatalog.description'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div
                        {...ui.dom({
                          className: 'components-keys-use-key-modal__panel-6',
                          role: 'radiogroup',
                          'aria-label': $.t('keys.useKeyModal.codexModelCatalog.title'),
                        })}
                      >
                        {
                          <button
                            {...ui.dom({
                              type: 'button',
                              role: 'radio',
                              'data-testid': 'codex-model-catalog-remote',
                              'aria-checked': $.codexModelCatalogMode === 'remote',
                              className: [
                                'components-keys-use-key-modal__action-5',
                                $.codexModelCatalogMode === 'remote'
                                  ? 'components-keys-use-key-modal__action-6'
                                  : 'components-keys-use-key-modal__action-7',
                              ],
                              onClick: () => {
                                $.codexModelCatalogMode = 'remote'
                              },
                            })}
                          >
                            {ui.text($.t('keys.useKeyModal.codexModelCatalog.remote'))}
                          </button>
                        }
                        {
                          <button
                            {...ui.dom({
                              type: 'button',
                              role: 'radio',
                              'data-testid': 'codex-model-catalog-local',
                              'aria-checked': $.codexModelCatalogMode === 'local',
                              className: [
                                'components-keys-use-key-modal__action-5',
                                $.codexModelCatalogMode === 'local'
                                  ? 'components-keys-use-key-modal__action-6'
                                  : 'components-keys-use-key-modal__action-7',
                              ],
                              onClick: () => {
                                $.codexModelCatalogMode = 'local'
                              },
                            })}
                          >
                            {ui.text($.t('keys.useKeyModal.codexModelCatalog.local'))}
                          </button>
                        }
                      </div>
                    }
                    {
                      <p className="components-keys-use-key-modal__description-5">
                        {ui.text(
                          $.codexModelCatalogMode === 'remote'
                            ? $.buildCodexCatalogUrl
                            : $.t('keys.useKeyModal.codexModelCatalog.localHint'),
                        )}
                      </p>
                    }
                    {$.catalogLoading ? (
                      <p role="status">{ui.text($.t('keys.useKeyModal.codexModelCatalog.loading'))}</p>
                    ) : null}
                    {$.catalogError ? (
                      <p role="alert">
                        {ui.text($.t('keys.useKeyModal.codexModelCatalog.error'))}{' '}
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'outline',
                              type: 'button',
                              className: 'btn btn-secondary',
                              onClick: $.loadCatalog,
                            })}
                          >
                            {ui.text($.t('keys.useKeyModal.codexModelCatalog.retry'))}
                          </LiquidButton>
                        }
                      </p>
                    ) : null}
                  </div>
                ) : null}
                {$.showShellTabs ? (
                  <div className="components-keys-use-key-modal__panel-3">
                    {
                      <nav
                        {...ui.dom({
                          className: 'components-keys-use-key-modal__navigation-2',
                          'aria-label': $.t('keys.useKeyModal.environment'),
                        })}
                      >
                        {ui.list($.currentTabs, (tab) => (
                          <LiquidButton
                            key={tab.id}
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.activeTab = tab.id
                              },
                              className: [
                                'components-keys-use-key-modal__action-2',
                                $.activeTab === tab.id
                                  ? 'components-keys-use-key-modal__action-3'
                                  : 'components-keys-use-key-modal__action-4',
                              ],
                            })}
                          >
                            {
                              <span className="components-keys-use-key-modal__text">
                                {
                                  <ui.Dynamic
                                    {...ui.props({
                                      is: tab.icon,
                                      className: 'components-keys-use-key-modal__component',
                                    })}
                                  />
                                }{' '}
                                {ui.text(tab.label)}
                              </span>
                            }
                          </LiquidButton>
                        ))}
                      </nav>
                    }
                  </div>
                ) : null}
                {
                  <div className="components-keys-use-key-modal__panel">
                    {ui.list($.currentFiles, (file, index) => (
                      <div key={index} className="components-keys-use-key-modal__panel-8">
                        {file.hint ? (
                          <p className="components-keys-use-key-modal__description-6">
                            {
                              <Icon
                                {...ui.props({
                                  name: 'exclamationCircle',
                                  size: 'sm',
                                  className: 'components-keys-use-key-modal__icon-3',
                                })}
                              />
                            }{' '}
                            {ui.text(file.hint)}
                          </p>
                        ) : null}
                        {
                          <div className="components-keys-use-key-modal__panel-9">
                            {
                              <div className="components-keys-use-key-modal__panel-10">
                                {
                                  <span className="components-keys-use-key-modal__text-2">
                                    {ui.text(file.path)}
                                  </span>
                                }
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      variant: 'ghost',
                                      type: 'button',
                                      onClick: () => {
                                        $.copyContent(file.content, index)
                                      },
                                      className: [
                                        'components-keys-use-key-modal__action',
                                        $.copiedIndex === index
                                          ? 'components-keys-use-key-modal__action-8'
                                          : 'components-keys-use-key-modal__action-9',
                                      ],
                                    })}
                                  >
                                    {$.copiedIndex === index ? (
                                      <svg
                                        {...ui.dom({
                                          className: 'components-keys-use-key-modal__icon-4',
                                          fill: 'none',
                                          stroke: 'currentColor',
                                          viewBox: '0 0 24 24',
                                          strokeWidth: '2',
                                        })}
                                      >
                                        {
                                          <path
                                            strokeLinecap="round"
                                            strokeLinejoin="round"
                                            d="M5 13l4 4L19 7"
                                          />
                                        }
                                      </svg>
                                    ) : (
                                      <svg
                                        {...ui.dom({
                                          className: 'components-keys-use-key-modal__icon-4',
                                          fill: 'none',
                                          stroke: 'currentColor',
                                          viewBox: '0 0 24 24',
                                          strokeWidth: '1.5',
                                        })}
                                      >
                                        {
                                          <path
                                            strokeLinecap="round"
                                            strokeLinejoin="round"
                                            d="M15.666 3.888A2.25 2.25 0 0013.5 2.25h-3c-1.03 0-1.9.693-2.166 1.638m7.332 0c.055.194.084.4.084.612v0a.75.75 0 01-.75.75H9a.75.75 0 01-.75-.75v0c0-.212.03-.418.084-.612m7.332 0c.646.049 1.288.11 1.927.184 1.1.128 1.907 1.077 1.907 2.185V19.5a2.25 2.25 0 01-2.25 2.25H6.75A2.25 2.25 0 014.5 19.5V6.257c0-1.108.806-2.057 1.907-2.185a48.208 48.208 0 011.927-.184"
                                          />
                                        }
                                      </svg>
                                    )}{' '}
                                    {ui.text(
                                      $.copiedIndex === index
                                        ? $.t('keys.useKeyModal.copied')
                                        : $.t('keys.useKeyModal.copy'),
                                    )}
                                  </LiquidButton>
                                }
                              </div>
                            }
                            {
                              <pre className="components-keys-use-key-modal__pre">
                                {file.highlighted ? (
                                  <code
                                    {...ui.dom({ dangerouslySetInnerHTML: { __html: file.highlighted } })}
                                  />
                                ) : (
                                  <code>{ui.text(file.content)}</code>
                                )}
                              </pre>
                            }
                          </div>
                        }
                      </div>
                    ))}
                  </div>
                }
                {$.showPlatformNote ? (
                  <div className="components-keys-use-key-modal__panel-11">
                    {
                      <Icon
                        {...ui.props({
                          name: 'infoCircle',
                          size: 'md',
                          className: 'components-keys-use-key-modal__icon-5',
                        })}
                      />
                    }
                    {
                      <p className="components-keys-use-key-modal__description-7">
                        {ui.text($.platformNote)}
                      </p>
                    }
                  </div>
                ) : null}
              </>
            )}
          </div>
        }
      </BaseDialog>
    )
  },
)
