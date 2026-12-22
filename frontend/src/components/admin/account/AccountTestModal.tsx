import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch, nextTick, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import TextArea from '@/components/common/TextArea'
import { Icon } from '@/components/icons'
import { useClipboard } from '@/composables/useClipboard'
import { buildApiUrl } from '@/api/client'
import { ADMIN_UI_REQUEST_HEADER } from '@/api/adminUIRequest'
import { adminAPI } from '@/api/admin'
import type { Account } from '@/types'
import './AccountTestModal.css'

import * as ui from '@/ui/view'

const TEXT_PROMPT_KEY = 'account-test:text-prompt'
const IMAGE_PROMPT_KEY = 'account-test:image-prompt'
const DEFAULT_TEXT_PROMPT = `在一个黑色的袋子里放有三种口味的糖果，每种糖果有两种不同的形状（圆形和五角星形，不同的形状靠手感可以分辨）。现已知不同口味的糖和不同形状的数量统计如下表。参赛者需要在活动前决定摸出的糖果数目，那么，最少取出多少个糖果才能保证手中同时拥有不同形状的苹果味和桃子味的糖？（同时手中有圆形苹果味匹配五角星桃子味糖果，或者有圆形桃子味匹配五角星苹果味糖果都满足要求）
苹果味 桃子味 西瓜味
圆形 7 9 8
五角星形 7 6 4

只输出最终结果的整数数值，不要附加单位、解释或标点。`

export default ui.view('AccountTestModal', ['show', 'account'], ['onClose'], ['show'], (ctx) => {
  const { t } = useI18n()
  const { copyToClipboard } = useClipboard()

  interface OutputLine {
    text: string
    class: string
  }

  interface PreviewMedia {
    url: string
    mimeType?: string
  }

  const props = ctx.inputs<{
    show: boolean
    account: Account | null
  }>()

  const emit = ctx.events<{
    (e: 'close'): void
  }>()

  const terminalRef = ref<HTMLElement | null>(null)
  const status = ref<'idle' | 'connecting' | 'success' | 'error'>('idle')
  const outputLines = ref<OutputLine[]>([])
  const streamingContent = ref('')
  const errorMessage = ref('')
  const availableModels = ref<Awaited<ReturnType<typeof adminAPI.accounts.getAvailableModels>>>([])
  const selectedModelId = ref('')
  const textPrompt = ref(DEFAULT_TEXT_PROMPT)
  const imagePrompt = ref('')
  function restoreTestPrompt(key: string) {
    try {
      return localStorage.getItem(key) || ''
    } catch {
      return ''
    }
  }
  function rememberTestPrompt() {
    const key = supportsImageTest.value ? IMAGE_PROMPT_KEY : TEXT_PROMPT_KEY
    const prompt = testPrompt.value.trim()
    try {
      if (prompt && prompt !== DEFAULT_TEXT_PROMPT) localStorage.setItem(key, prompt)
      else localStorage.removeItem(key)
    } catch {
      /* Storage may be disabled by the browser. */
    }
  }
  const loadingModels = ref(false)
  let modelLoadGeneration = 0
  let abortController: AbortController | null = null
  const generatedImages = ref<PreviewMedia[]>([])
  const generatedAudios = ref<PreviewMedia[]>([])
  const generatedVideos = ref<PreviewMedia[]>([])
  const previewImageUrl = ref('')
  const testMode = ref<'default' | 'compact'>('default')
  const openAITestModeOptions = computed(() => [
    { value: 'default', label: t('admin.accounts.openai.testModeDefault') },
    { value: 'compact', label: t('admin.accounts.openai.testModeCompact') },
  ])
  const supportsImageTest = computed(() => selectedModelId.value.toLowerCase().startsWith('gpt-image-'))
  const testPrompt = computed({
    get: () => supportsImageTest.value ? imagePrompt.value : textPrompt.value,
    set: (value: string) => {
      if (supportsImageTest.value) imagePrompt.value = value
      else textPrompt.value = value
    },
  })
  const promptInputLabel = computed(() =>
    supportsImageTest.value ? t('admin.accounts.imagePromptLabel') : t('admin.accounts.connectionTestPrompt'),
  )
  const promptInputPlaceholder = computed(() =>
    supportsImageTest.value
      ? t('admin.accounts.imagePromptPlaceholder')
      : DEFAULT_TEXT_PROMPT,
  )
  const promptInputHint = computed(() => (supportsImageTest.value ? t('admin.accounts.imageTestHint') : ''))
  const testModeSummary = computed(() =>
    supportsImageTest.value ? t('admin.accounts.imageTestMode') : t('admin.accounts.testPrompt'),
  )
  const canStartTest = computed(
    () =>
      props.account?.platform === 'openai' &&
      status.value !== 'connecting' &&
      !loadingModels.value &&
      Boolean(selectedModelId.value),
  )

  watch(
    () => [props.show, props.account?.id, props.account?.platform] as const,
    async ([show]) => {
      abortStream()
      const generation = ++modelLoadGeneration
      availableModels.value = []
      selectedModelId.value = ''
      loadingModels.value = false
      resetState()
      if (!show || props.account?.platform !== 'openai') return
      textPrompt.value = restoreTestPrompt(TEXT_PROMPT_KEY) || DEFAULT_TEXT_PROMPT
      imagePrompt.value = restoreTestPrompt(IMAGE_PROMPT_KEY)
      testMode.value = 'default'
      loadingModels.value = true
      try {
        const models = await adminAPI.accounts.getAvailableModels(props.account.id)
        if (generation !== modelLoadGeneration) return
        availableModels.value = models
        // The OpenAI directory already includes the account's ordered custom aliases.
        selectedModelId.value = models[0]?.id ?? ''
      } catch {
        if (generation !== modelLoadGeneration) return
        status.value = 'error'
        errorMessage.value = t('admin.accounts.testModelLoadFailed')
      } finally {
        if (generation === modelLoadGeneration) loadingModels.value = false
      }
    },
  )

  const resetState = () => {
    status.value = 'idle'
    outputLines.value = []
    streamingContent.value = ''
    errorMessage.value = ''
    generatedImages.value = []
    generatedAudios.value = []
    generatedVideos.value = []
    previewImageUrl.value = ''
  }

  const handleClose = () => {
    abortStream()
    emit('close')
  }

  const abortStream = () => {
    if (abortController) {
      abortController.abort()
      abortController = null
    }
  }
  onUnmounted(abortStream)

  const addLine = (text: string, className: string = 'status-text--neutral') => {
    outputLines.value.push({ text, class: className })
    scrollToBottom()
  }

  const scrollToBottom = async () => {
    await nextTick()
    if (terminalRef.value) {
      terminalRef.value.scrollTop = terminalRef.value.scrollHeight
    }
  }

  const startTest = async () => {
    if (!props.account || !canStartTest.value) return

    resetState()
    status.value = 'connecting'
    addLine(t('admin.accounts.startingTestForAccount', { name: props.account.name }), 'status-text--info')
    addLine(t('admin.accounts.testAccountTypeLabel', { type: props.account.type }), 'status-text--neutral')
    addLine('', 'status-text--neutral')

    abortStream()

    const controller = new AbortController()
    abortController = controller
    let timedOut = false
    const timeout = setTimeout(() => {
      timedOut = true
      controller.abort()
    }, 180_000)
    rememberTestPrompt()

    try {
      const requestBody = {
        model_id: selectedModelId.value,
        prompt: testPrompt.value.trim() || (supportsImageTest.value ? '' : DEFAULT_TEXT_PROMPT),
        mode: testMode.value,
      }

      // Use the configured API base; EventSource does not support POST.
      const url = buildApiUrl(`/admin/accounts/${props.account.id}/test`)

      // Use fetch with streaming for SSE since EventSource doesn't support POST
      const response = await fetch(url, {
        method: 'POST',
        headers: {
          Authorization: `Bearer ${localStorage.getItem('auth_token')}`,
          'Content-Type': 'application/json',
          [ADMIN_UI_REQUEST_HEADER]: '1',
        },
        body: JSON.stringify(requestBody),
        signal: controller.signal,
      })

      if (!response.ok) {
        throw new Error(`HTTP error! status: ${response.status}`)
      }

      const reader = response.body?.getReader()
      if (!reader) {
        throw new Error(t('admin.accounts.testStreamInterrupted'))
      }

      const decoder = new TextDecoder()
      let buffer = ''

      while (status.value === 'connecting') {
        const { done, value } = await reader.read()
        if (abortController !== controller) return
        if (done) break

        buffer += decoder.decode(value, { stream: true })
        const lines = buffer.split('\n')
        buffer = lines.pop() || ''

        for (const line of lines) {
          if (line.startsWith('data: ')) {
            const jsonStr = line.slice(6).trim()
            if (jsonStr) {
              try {
                const event = JSON.parse(jsonStr)
                handleEvent(event)
              } catch (e) {
                console.error('Failed to parse SSE event:', e)
              }
            }
          }
        }
      }
      if (status.value === 'connecting') throw new Error(t('admin.accounts.testStreamInterrupted'))
    } catch (error: unknown) {
      if (abortController !== controller) return
      if (controller.signal.aborted && !timedOut) {
        status.value = 'idle'
        return
      }
      status.value = 'error'
      const msg = timedOut
        ? t('admin.accounts.testTimedOut')
        : error instanceof Error
          ? error.message
          : t('common.unknownError')
      errorMessage.value = msg
      addLine(t('admin.accounts.errorPrefix', { message: msg }), 'status-text--danger')
    } finally {
      clearTimeout(timeout)
      controller.abort()
      if (abortController === controller) abortController = null
    }
  }

  const handleEvent = (event: {
    type: string
    text?: string
    model?: string
    success?: boolean
    error?: string
    image_url?: string
    audio_url?: string
    video_url?: string
    mime_type?: string
  }) => {
    switch (event.type) {
      case 'test_start':
        addLine(t('admin.accounts.connectedToApi'), 'status-text--success')
        if (event.model) {
          addLine(t('admin.accounts.usingModel', { model: event.model }), 'status-text--info')
        }
        addLine(
          supportsImageTest.value
            ? t('admin.accounts.sendingImageRequest')
            : t('admin.accounts.sendingTestMessage'),
          'status-text--neutral',
        )
        addLine('', 'status-text--neutral')
        addLine(t('admin.accounts.response'), 'status-text--warning')
        break

      case 'content':
        if (event.text) {
          streamingContent.value += event.text
          scrollToBottom()
        }
        break

      case 'image':
        if (event.image_url) {
          generatedImages.value.push({
            url: event.image_url,
            mimeType: event.mime_type,
          })
          addLine(
            t('admin.accounts.imageReceived', { count: generatedImages.value.length }),
            'status-text--accent',
          )
        }
        break

      case 'audio':
        if (event.audio_url) {
          generatedAudios.value.push({
            url: event.audio_url,
            mimeType: event.mime_type,
          })
          addLine(
            t('admin.accounts.audioReceived', { count: generatedAudios.value.length }),
            'status-text--accent',
          )
        }
        break

      case 'video':
        if (event.video_url) {
          generatedVideos.value.push({
            url: event.video_url,
            mimeType: event.mime_type,
          })
          addLine(
            t('admin.accounts.videoReceived', { count: generatedVideos.value.length }),
            'status-text--accent',
          )
        }
        break

      case 'status':
        if (event.text) {
          addLine(event.text, 'status-text--info')
        }
        break

      case 'test_complete':
        // Move streaming content to output lines
        if (streamingContent.value) {
          addLine(streamingContent.value, 'status-text--success')
          streamingContent.value = ''
        }
        if (event.success) {
          status.value = 'success'
        } else {
          status.value = 'error'
          errorMessage.value = event.error || t('admin.accounts.testFailed')
        }
        break

      case 'error':
        status.value = 'error'
        errorMessage.value =
          event.error === 'ACCOUNT_TEST_TIMEOUT'
            ? t('admin.accounts.testTimedOut')
            : event.error || t('common.unknownError')
        if (streamingContent.value) {
          addLine(streamingContent.value, 'status-text--success')
          streamingContent.value = ''
        }
        break
    }
  }

  const copyOutput = () => {
    const text = outputLines.value.map((l) => l.text).join('\n')
    copyToClipboard(text, t('admin.accounts.outputCopied'))
  }

  const $ = ui.bindings({
    t,
    handleClose,
    startTest,
    canStartTest,
    status,
    availableModels,
    loadingModels,
    selectedModelId,
    openAITestModeOptions,
    testMode,
    promptInputLabel,
    promptInputPlaceholder,
    promptInputHint,
    testPrompt,
    outputLines,
    streamingContent,
    errorMessage,
    copyOutput,
    generatedImages,
    previewImageUrl,
    generatedAudios,
    generatedVideos,
    testModeSummary,
  })
  return () => (
    <BaseDialog
      {...ui.props({
        show: ctx.props.show,
        title: $.t('admin.accounts.testAccountConnection'),
        width: 'normal',
        onClose: $.handleClose,
        slots: {
          footer: () => (
            <div className="components-admin-account-account-test-modal__panel-28">
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'ghost',
                    onClick: $.handleClose,
                    className: 'components-admin-account-account-test-modal__action-4',
                  })}
                >
                  {ui.text($.t('common.close'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    className: 'account-probe-submit',
                    onClick: $.startTest,
                    disabled: !$.canStartTest,
                  })}
                >
                  {$.status === 'connecting' ? (
                    <Icon
                      {...ui.props({
                        name: 'refresh',
                        size: 'sm',
                        className: 'components-admin-account-account-test-modal__icon-2',
                        strokeWidth: 2,
                      })}
                    />
                  ) : $.status === 'idle' ? (
                    <Icon {...ui.props({ name: 'play', size: 'sm', strokeWidth: 2 })} />
                  ) : (
                    <Icon {...ui.props({ name: 'refresh', size: 'sm', strokeWidth: 2 })} />
                  )}
                  {
                    <span>
                      {ui.text(
                        $.status === 'connecting'
                          ? $.t('admin.accounts.testing')
                          : $.status === 'idle'
                            ? $.t('admin.accounts.startTest')
                            : $.t('admin.accounts.retry'),
                      )}
                    </span>
                  }
                </LiquidButton>
              }
            </div>
          ),
        },
      })}
    >
      {
        <div className="components-admin-account-account-test-modal__panel">
          {ctx.props.account ? (
            <div className="components-admin-account-account-test-modal__panel-2">
              {
                <div className="components-admin-account-account-test-modal__panel-3">
                  {
                    <div className="components-admin-account-account-test-modal__panel-4">
                      {
                        <Icon
                          {...ui.props({
                            name: 'play',
                            size: 'md',
                            className: 'components-admin-account-account-test-modal__icon',
                            strokeWidth: 2,
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <div className="components-admin-account-account-test-modal__panel-5">
                          {ui.text(ctx.props.account.name)}
                        </div>
                      }
                      {
                        <div className="components-admin-account-account-test-modal__panel-6">
                          {
                            <span className="components-admin-account-account-test-modal__text">
                              {ui.text(ctx.props.account.type)}
                            </span>
                          }
                          {<span>{ui.text($.t('admin.accounts.account'))}</span>}
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <span
                  {...ui.dom({
                    className: [
                      'components-admin-account-account-test-modal__text-5',
                      ctx.props.account.status === 'active'
                        ? 'components-admin-account-account-test-modal__text-7'
                        : 'components-admin-account-account-test-modal__text-8',
                    ],
                  })}
                >
                  {ui.text(ctx.props.account.status)}
                </span>
              }
            </div>
          ) : null}
          {
            <div className="components-admin-account-account-test-modal__panel-7">
              {
                <label className="components-admin-account-account-test-modal__label">
                  {ui.text($.t('admin.accounts.selectTestModel'))}
                </label>
              }
              {
                <Select
                  {...ui.props({
                    options: $.availableModels,
                    disabled: $.loadingModels || $.status === 'connecting',
                    valueKey: 'id',
                    labelKey: 'display_name',
                    placeholder: $.loadingModels
                      ? $.t('common.loading') + '...'
                      : $.t('admin.accounts.selectTestModel'),
                    modelValue: $.selectedModelId,
                    onUpdateModelValue: ($next: any) => {
                      $.selectedModelId = $next
                    },
                  })}
                />
              }
            </div>
          }
          {
            <div className="components-admin-account-account-test-modal__panel-7">
              {
                <label className="components-admin-account-account-test-modal__label">
                  {ui.text($.t('admin.accounts.openai.testMode'))}
                </label>
              }
              {
                <Select
                  {...ui.props({
                    options: $.openAITestModeOptions,
                    disabled: $.status === 'connecting',
                    modelValue: $.testMode,
                    onUpdateModelValue: ($next: any) => {
                      $.testMode = $next
                    },
                  })}
                />
              }
            </div>
          }
          {
            <div className="components-admin-account-account-test-modal__panel-7">
              {
                <TextArea
                  {...ui.props({
                    label: $.promptInputLabel,
                    placeholder: $.promptInputPlaceholder,
                    hint: $.promptInputHint,
                    disabled: $.status === 'connecting',
                    rows: '7',
                    modelValue: $.testPrompt,
                    onUpdateModelValue: ($next: any) => {
                      $.testPrompt = $next
                    },
                  })}
                />
              }
            </div>
          }
          {
            <div className="components-admin-account-account-test-modal__panel-9">
              {
                <div
                  {...ui.dom({
                    ref: ctx.attach('terminalRef', terminalRef),
                    className: 'components-admin-account-account-test-modal__panel-10',
                  })}
                >
                  {$.status === 'idle' ? (
                    <div className="components-admin-account-account-test-modal__panel-11">
                      {<Icon {...ui.props({ name: 'play', size: 'sm', strokeWidth: 2 })} />}
                      {<span>{ui.text($.t('admin.accounts.readyToTest'))}</span>}
                    </div>
                  ) : $.status === 'connecting' ? (
                    <div className="components-admin-account-account-test-modal__panel-12">
                      {
                        <Icon
                          {...ui.props({
                            name: 'refresh',
                            size: 'sm',
                            className: 'components-admin-account-account-test-modal__icon-2',
                            strokeWidth: 2,
                          })}
                        />
                      }
                      {<span>{ui.text($.t('admin.accounts.connectingToApi'))}</span>}
                    </div>
                  ) : null}
                  {ui.list($.outputLines, (line, index) => (
                    <div key={index} {...ui.dom({ className: line.class })}>
                      {ui.text(line.text)}
                    </div>
                  ))}
                  {$.streamingContent ? (
                    <div className="components-admin-account-account-test-modal__panel-13">
                      {ui.text($.streamingContent)}
                      {<span className="components-admin-account-account-test-modal__text-3">{'_'}</span>}
                    </div>
                  ) : null}
                  {$.status === 'success' ? (
                    <div className="components-admin-account-account-test-modal__panel-14">
                      {<Icon {...ui.props({ name: 'check', size: 'sm', strokeWidth: 2 })} />}
                      {<span>{ui.text($.t('admin.accounts.testCompleted'))}</span>}
                    </div>
                  ) : $.status === 'error' ? (
                    <div className="components-admin-account-account-test-modal__panel-15">
                      {<Icon {...ui.props({ name: 'x', size: 'sm', strokeWidth: 2 })} />}
                      {<span>{ui.text($.errorMessage)}</span>}
                    </div>
                  ) : null}
                </div>
              }
              {$.outputLines.length > 0 ? (
                <LiquidButton
                  {...ui.props({
                    variant: 'ghost',
                    onClick: $.copyOutput,
                    className: 'components-admin-account-account-test-modal__action-2',
                    title: $.t('admin.accounts.copyOutput'),
                  })}
                >
                  {<Icon {...ui.props({ name: 'link', size: 'sm', strokeWidth: 2 })} />}
                </LiquidButton>
              ) : null}
            </div>
          }
          {$.generatedImages.length > 0 ? (
            <div className="components-admin-account-account-test-modal__panel-16">
              {
                <div className="components-admin-account-account-test-modal__panel-17">
                  {ui.text($.t('admin.accounts.imagePreview'))}
                </div>
              }
              {
                <div className="components-admin-account-account-test-modal__panel-18">
                  {ui.list($.generatedImages, (image, index) => (
                    <div
                      key={`${image.url}-${index}`}
                      {...ui.dom({
                        className: 'components-admin-account-account-test-modal__panel-19',
                        onClick: () => {
                          $.previewImageUrl = image.url
                        },
                      })}
                    >
                      {
                        <img
                          {...ui.dom({
                            src: image.url,
                            alt: $.t('admin.accounts.imagePreviewAlt', {
                              index: index + 1,
                            }),
                            className: 'components-admin-account-account-test-modal__image-2',
                          })}
                        />
                      }
                      {
                        <div className="components-admin-account-account-test-modal__panel-20">
                          {
                            <Icon
                              {...ui.props({
                                name: 'eye',
                                size: 'lg',
                                className: 'components-admin-account-account-test-modal__icon-3',
                                strokeWidth: 2,
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div className="components-admin-account-account-test-modal__panel-21">
                          {ui.text(image.mimeType || 'image/*')}
                        </div>
                      }
                    </div>
                  ))}
                </div>
              }
            </div>
          ) : null}
          {$.generatedAudios.length > 0 ? (
            <div className="components-admin-account-account-test-modal__panel-16">
              {
                <div className="components-admin-account-account-test-modal__panel-17">
                  {ui.text($.t('admin.accounts.audioPreview'))}
                </div>
              }
              {ui.list($.generatedAudios, (audio, index) => (
                <div key={`audio-${index}`} className="components-admin-account-account-test-modal__panel-22">
                  {
                    <audio
                      {...ui.dom({
                        src: audio.url,
                        controls: true,
                        className: 'components-admin-account-account-test-modal__audio',
                        type: audio.mimeType,
                      })}
                    />
                  }
                  {
                    <div className="components-admin-account-account-test-modal__panel-23">
                      {ui.text(audio.mimeType || 'audio/*')}
                    </div>
                  }
                </div>
              ))}
            </div>
          ) : null}
          {$.generatedVideos.length > 0 ? (
            <div className="components-admin-account-account-test-modal__panel-16">
              {
                <div className="components-admin-account-account-test-modal__panel-17">
                  {ui.text($.t('admin.accounts.videoPreview'))}
                </div>
              }
              {ui.list($.generatedVideos, (video, index) => (
                <div key={`video-${index}`} className="components-admin-account-account-test-modal__panel-24">
                  {
                    <video
                      {...ui.dom({
                        src: video.url,
                        controls: true,
                        className: 'components-admin-account-account-test-modal__video',
                        type: video.mimeType,
                      })}
                    />
                  }
                  {
                    <div className="components-admin-account-account-test-modal__panel-25">
                      {ui.text(video.mimeType || 'video/*')}
                    </div>
                  }
                </div>
              ))}
            </div>
          ) : null}
          {
            <ui.Portal {...ui.props({ to: 'body' })}>
              {
                <ui.Transition {...ui.props({ name: 'fade' })}>
                  {$.previewImageUrl ? (
                    <div
                      {...ui.dom({
                        className: 'components-admin-account-account-test-modal__panel-26',
                        onClick: ui.event(['self'], () => {
                          $.previewImageUrl = ''
                        }),
                      })}
                    >
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            className: 'components-admin-account-account-test-modal__action-3',
                            onClick: () => {
                              $.previewImageUrl = ''
                            },
                          })}
                        >
                          {<Icon {...ui.props({ name: 'x', size: 'lg', strokeWidth: 2 })} />}
                        </LiquidButton>
                      }
                      {
                        <img
                          {...ui.dom({
                            src: $.previewImageUrl,
                            alt: $.t('admin.accounts.imageLightboxAlt'),
                            className: 'components-admin-account-account-test-modal__image-3',
                          })}
                        />
                      }
                    </div>
                  ) : null}
                </ui.Transition>
              }
            </ui.Portal>
          }
          {
            <div className="components-admin-account-account-test-modal__panel-27">
              {
                <div className="components-admin-account-account-test-modal__panel-3">
                  {
                    <span className="components-admin-account-account-test-modal__text-4">
                      {<Icon {...ui.props({ name: 'grid', size: 'sm', strokeWidth: 2 })} />}{' '}
                      {ui.text($.t('admin.accounts.testModel'))}
                    </span>
                  }
                </div>
              }
              {
                <span className="components-admin-account-account-test-modal__text-4">
                  {<Icon {...ui.props({ name: 'chat', size: 'sm', strokeWidth: 2 })} />}{' '}
                  {ui.text($.testModeSummary)}
                </span>
              }
            </div>
          }
        </div>
      }
    </BaseDialog>
  )
})
