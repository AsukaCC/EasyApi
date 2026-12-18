import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { formatDateValue } from '@/utils/datetime'
import AppLayout from '@/components/layout/AppLayout'
import Icon from '@/components/icons/Icon'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import { useAppStore } from '@/stores/app'
import { useClipboard } from '@/composables/useClipboard'
import {
  eligibleImageKeys,
  generateImage,
  submitImageTask,
  getImageTask,
  cancelImageTask,
  retryImageTask,
  deleteImageTask,
  isAsyncImageTaskUnavailable,
  imagePlatformAdapters,
  listImageModels,
  loadWorkbenchCredentials,
  type ImageGenerationParams,
  type ImageResult,
  type ImageTask,
  type ImageModel,
  type ImagePlatform,
  type ImagePlatformAdapter,
} from '@/api/imageWorkbench'
import {
  clearHistory,
  deleteHistory,
  exportHistory,
  importHistory,
  listHistory,
  putHistory,
  listTasks,
  putTask,
  deleteTask,
  type ImageHistoryItem,
  type ImageTaskItem,
} from '@/features/image-workbench/storage'
import {
  ALL_FAVORITES_COLLECTION_ID,
  createFavoriteCollection,
  ensureDefaultFavoriteCollection,
  isItemFavorite,
  itemCollectionIds,
  loadFavoriteState,
  mergeImportedFavoriteState,
  saveFavoriteState,
  type FavoriteCollection,
} from '@/features/image-workbench/favorites'
import SizePickerModal from '@/features/image-workbench/SizePickerModal'
import ManageCollectionsModal from '@/features/image-workbench/ManageCollectionsModal'
import FavoritePickerModal from '@/features/image-workbench/FavoritePickerModal'
import './ImageWorkbenchView.css'

import * as ui from '@/ui/view'

export default ui.view('ImageWorkbenchView', [], [], [], (ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const { copyToClipboard } = useClipboard()
  const enabledAdapters = computed(() => imagePlatformAdapters.filter((adapter) => adapter.enabled))
  const defaultPlatform = imagePlatformAdapters.find((item) => item.enabled)?.id || 'openai'
  const activePlatform = ref<ImagePlatform>(defaultPlatform)
  const credentials = ref<{ keys: import('@/types').ApiKey[]; groups: import('@/types').Group[] }>({
    keys: [],
    groups: [],
  })
  const loadingHistory = ref(true)
  const taskItems = ref<ImageTaskItem[]>([])
  const submitting = ref(false)
  const generating = computed(
    () =>
      submitting.value ||
      taskItems.value.some((task) => task.status === 'queued' || task.status === 'processing'),
  )
  const pollTimers = new Map<string, number>()
  const settingsOpen = ref(false)
  const settingsTab = ref<'connection' | 'preferences' | 'data'>('connection')
  const sizePickerOpen = ref(false)
  const sizePickerTarget = ref<'params' | 'preferences'>('params')
  const favoritesOnly = ref(false)
  const activeFavoriteCollectionId = ref<string | null>(null)
  const favoriteCollections = ref<FavoriteCollection[]>([])
  const defaultFavoriteCollectionId = ref<string | null>(null)
  const manageCollectionsOpen = ref(false)
  const favoritePickerItem = ref<ImageHistoryItem | null>(null)
  const modelFilter = ref('')
  const searchQuery = ref('')
  const prompt = ref('')
  const promptInput = ref<HTMLTextAreaElement | null>(null)
  const referenceFile = ref<File | null>(null)
  const models = ref<ImageModel[]>([])
  const loadingModels = ref(false)
  const modelsError = ref('')
  let modelsRequestId = 0
  const history = ref<ImageHistoryItem[]>([])
  const errorMessage = ref('')
  const previewItem = ref<ImageHistoryItem | null>(null)
  const selectedByPlatform = reactive<Record<ImagePlatform, { keyId: string; model: string }>>({
    openai: { keyId: '', model: '' },
    grok: { keyId: '', model: '' },
  })
  const preferences = reactive({ size: '1024x1024', quality: 'auto' })
  const params = reactive({
    size: preferences.size,
    quality: preferences.quality,
    output_format: 'png',
    output_compression: 100,
    background: 'opaque',
    moderation: 'auto',
    n: 1,
  })

  const adapter = computed<ImagePlatformAdapter>(
    () => imagePlatformAdapters.find((item) => item.id === activePlatform.value) || imagePlatformAdapters[0],
  )
  const eligibleKeys = computed(() =>
    eligibleImageKeys(credentials.value.keys, adapter.value, credentials.value.groups),
  )
  const selectedKeyId = computed({
    get: () => selectedByPlatform[activePlatform.value].keyId,
    set: (value: string) => {
      selectedByPlatform[activePlatform.value].keyId = value
    },
  })
  const selectedModel = computed({
    get: () => selectedByPlatform[activePlatform.value].model,
    set: (value: string) => {
      selectedByPlatform[activePlatform.value].model = value
    },
  })
  const selectedKey = computed(() => eligibleKeys.value.find((key) => key.id === selectedKeyId.value))
  const showAdvanced = ref(false)
  const hasAdvancedCapabilities = computed(() => {
    return Boolean(
      adapter.value.capabilities.outputFormat ||
      adapter.value.capabilities.transparency ||
      adapter.value.capabilities.quality,
    )
  })
  const hasCustomAdvanced = computed(() => {
    return (
      params.output_format !== 'png' ||
      params.output_compression !== 100 ||
      params.background !== 'opaque' ||
      params.moderation !== 'auto'
    )
  })
  const activeModelBadge = computed(() => {
    if (selectedModel.value) return selectedModel.value
    return adapter.value.label || activePlatform.value
  })
  const inCollectionOverview = computed(() => favoritesOnly.value && !activeFavoriteCollectionId.value)
  const favoriteButtonTitle = computed(() => {
    if (activeFavoriteCollectionId.value) return t('imageWorkbench.backToCollections')
    if (favoritesOnly.value) return t('imageWorkbench.exitFavorites')
    return t('imageWorkbench.favorites')
  })
  const historyModels = computed(() => [...new Set(history.value.map((item) => item.model).filter(Boolean))])
  const modelFilterOptions = computed(() => [
    { value: '', label: t('imageWorkbench.all') },
    ...historyModels.value.map((model) => ({ value: model, label: model })),
  ])
  const formatOptions = [
    { value: 'png', label: 'PNG' },
    { value: 'jpeg', label: 'JPEG' },
    { value: 'webp', label: 'WebP' },
  ]
  const backgroundOptions = [
    { value: 'auto', label: 'auto' },
    { value: 'transparent', label: 'transparent' },
    { value: 'opaque', label: 'opaque' },
  ]
  const moderationOptions = [
    { value: 'auto', label: 'auto' },
    { value: 'low', label: 'low' },
  ]
  const qualityOptions = [
    { value: 'auto', label: 'auto' },
    { value: 'low', label: 'low' },
    { value: 'medium', label: 'medium' },
    { value: 'high', label: 'high' },
  ]
  const keySelectOptions = computed(() =>
    eligibleKeys.value.map((key) => ({ value: key.id, label: key.name || key.id })),
  )
  const modelSelectPlaceholder = computed(() =>
    loadingModels.value
      ? t('imageWorkbench.loading')
      : modelsError.value
        ? t('imageWorkbench.modelsLoadFailed')
        : models.value.length
          ? t('imageWorkbench.model')
          : t('imageWorkbench.noModels'),
  )
  const modelSelectOptions = computed(() =>
    models.value.map((model) => ({ value: model.id, label: model.name || model.id })),
  )
  const favoriteItems = computed(() =>
    history.value.filter((item) => isItemFavorite(item, defaultFavoriteCollectionId.value)),
  )
  const collectionCards = computed(() => {
    const query = searchQuery.value.trim().toLowerCase()
    const cards = [
      {
        id: ALL_FAVORITES_COLLECTION_ID,
        name: t('imageWorkbench.allFavorites'),
        collection: null as FavoriteCollection | null,
        items: favoriteItems.value,
        cover: favoriteItems.value[0] || null,
      },
      ...favoriteCollections.value.map((collection) => {
        const items = favoriteItems.value.filter((item) =>
          itemCollectionIds(item, defaultFavoriteCollectionId.value).includes(collection.id),
        )
        return { id: collection.id, name: collection.name, collection, items, cover: items[0] || null }
      }),
    ]
    if (!query) return cards
    return cards.filter((card) => card.name.toLowerCase().includes(query))
  })
  const favoritePickerInitialIds = computed(() => {
    if (!favoritePickerItem.value)
      return defaultFavoriteCollectionId.value ? [defaultFavoriteCollectionId.value] : []
    const ids = itemCollectionIds(favoritePickerItem.value, defaultFavoriteCollectionId.value)
    return ids.length ? ids : defaultFavoriteCollectionId.value ? [defaultFavoriteCollectionId.value] : []
  })
  const filteredHistory = computed(() => {
    const query = searchQuery.value.trim().toLowerCase()
    return history.value.filter((item) => {
      if (favoritesOnly.value) {
        if (!isItemFavorite(item, defaultFavoriteCollectionId.value)) return false
        if (
          activeFavoriteCollectionId.value &&
          activeFavoriteCollectionId.value !== ALL_FAVORITES_COLLECTION_ID &&
          !itemCollectionIds(item, defaultFavoriteCollectionId.value).includes(
            activeFavoriteCollectionId.value,
          )
        )
          return false
      }
      if (modelFilter.value && item.model !== modelFilter.value) return false
      if (!query) return true
      const haystack = [
        item.prompt,
        item.model,
        item.keyName,
        item.platform,
        JSON.stringify(item.params || {}),
        resolutionLabel(item),
      ]
        .join(' ')
        .toLowerCase()
      return haystack.includes(query)
    })
  })
  const emptyMessage = computed(() => {
    if (inCollectionOverview.value) {
      if (favoriteCollections.value.length === 0) return t('imageWorkbench.emptyFavorites')
      return t('imageWorkbench.searchEmpty')
    }
    if (history.value.length === 0) return t('imageWorkbench.emptyHistory')
    if (favoritesOnly.value) return t('imageWorkbench.emptyFavorites')
    return t('imageWorkbench.searchEmpty')
  })

  function gcd(a: number, b: number): number {
    return b === 0 ? a : gcd(b, a % b)
  }

  function parseSize(value: unknown): { width: number; height: number } | null {
    const match = String(value || '').match(/^(\d+)\s*[x×]\s*(\d+)$/i)
    if (!match) return null
    const width = Number(match[1])
    const height = Number(match[2])
    if (!width || !height) return null
    return { width, height }
  }

  function itemSize(item: ImageHistoryItem): { width: number; height: number } | null {
    if (item.width && item.height) return { width: item.width, height: item.height }
    return parseSize(item.params?.size)
  }

  const COMMON_ASPECT_RATIOS = [
    { ratio: 1, label: '1:1' },
    { ratio: 16 / 9, label: '16:9' },
    { ratio: 9 / 16, label: '9:16' },
    { ratio: 4 / 3, label: '4:3' },
    { ratio: 3 / 4, label: '3:4' },
    { ratio: 3 / 2, label: '3:2' },
    { ratio: 2 / 3, label: '2:3' },
    { ratio: 21 / 9, label: '21:9' },
    { ratio: 5 / 4, label: '5:4' },
    { ratio: 4 / 5, label: '4:5' },
    { ratio: 6 / 5, label: '6:5' },
    { ratio: 5 / 6, label: '5:6' },
  ]

  function aspectLabel(item: ImageHistoryItem): string {
    const size = itemSize(item)
    if (!size || !size.width || !size.height) return ''
    const r = size.width / size.height
    for (const entry of COMMON_ASPECT_RATIOS) {
      if (Math.abs(r - entry.ratio) / entry.ratio < 0.035) {
        return entry.label
      }
    }
    const divisor = gcd(size.width, size.height)
    const sw = size.width / divisor
    const sh = size.height / divisor
    if (sw <= 20 && sh <= 20) {
      return `${sw}:${sh}`
    }
    return `${r.toFixed(2)}:1`
  }

  function resolutionLabel(item: ImageHistoryItem): string {
    const size = itemSize(item)
    if (size) return `${size.width}x${size.height}`
    const raw = String(item.params?.size || '')
    return raw && raw !== 'auto' ? raw : ''
  }

  function qualityLabel(item: ImageHistoryItem): string {
    return String(item.params?.quality || 'auto')
  }

  function imageSource(result: ImageResult, requestedFormat: unknown): string {
    if (result.url) return result.url
    if (!result.b64_json) return ''
    if (result.b64_json.startsWith('data:')) return result.b64_json
    const format = result.b64_json.startsWith('/9j/')
      ? 'jpeg'
      : result.b64_json.startsWith('UklGR')
        ? 'webp'
        : result.b64_json.startsWith('iVBOR')
          ? 'png'
          : result.output_format || requestedFormat
    const mime = format === 'jpeg' || format === 'webp' ? format : 'png'
    return `data:image/${mime};base64,${result.b64_json}`
  }

  function measureImage(src: string): Promise<{ width: number; height: number } | null> {
    return new Promise((resolve) => {
      const image = new Image()
      image.onload = () => resolve({ width: image.naturalWidth, height: image.naturalHeight })
      image.onerror = () => resolve(null)
      image.src = src
    })
  }

  async function saveImageResults(
    results: ImageResult[],
    metadata: {
      prompt: string
      model: string
      platform: string
      keyName?: string
      params: Record<string, unknown>
    },
  ) {
    for (const result of results) {
      const src = imageSource(result, metadata.params.output_format)
      if (!src) continue
      const measured = await measureImage(src)
      await putHistory({
        id: crypto.randomUUID(),
        createdAt: Date.now(),
        prompt: metadata.prompt,
        model: metadata.model,
        platform: metadata.platform,
        src,
        revisedPrompt: result.revised_prompt,
        favorite: false,
        keyName: metadata.keyName,
        width: measured?.width,
        height: measured?.height,
        params: { ...metadata.params },
      })
    }
    history.value = await listHistory()
  }

  async function refreshModels() {
    const requestId = ++modelsRequestId
    const platform = activePlatform.value
    const key = selectedKey.value?.key
    const current = selectedByPlatform[platform].model
    models.value = []
    modelsError.value = ''
    selectedByPlatform[platform].model = ''
    loadingModels.value = Boolean(key)
    if (!key) {
      return
    }
    try {
      const result = await listImageModels(key, adapter.value)
      if (requestId !== modelsRequestId) return
      models.value = result
      selectedByPlatform[platform].model = result.some((model) => model.id === current)
        ? current
        : result[0]?.id || ''
    } catch (error) {
      if (requestId !== modelsRequestId) return
      modelsError.value = error instanceof Error ? error.message : t('imageWorkbench.modelsLoadFailed')
    } finally {
      if (requestId === modelsRequestId) loadingModels.value = false
    }
  }

  function onReferenceChange(event: Event) {
    referenceFile.value = (event.target as HTMLInputElement).files?.[0] || null
  }

  function autosizePrompt(event?: Event) {
    const el = (event?.target as HTMLTextAreaElement | undefined) || promptInput.value
    if (!el) return
    el.style.height = 'auto'
    el.style.height = `${Math.min(el.scrollHeight, 112)}px`
  }

  function onPromptKeydown(event: KeyboardEvent) {
    if (event.key !== 'Enter' || event.isComposing || event.keyCode === 229) return
    if (!event.ctrlKey && !event.metaKey) return
    event.preventDefault()
    void submitGeneration()
  }

  function openSizePicker(target: 'params' | 'preferences') {
    sizePickerTarget.value = target
    sizePickerOpen.value = true
  }

  function onSizePicked(size: string) {
    if (sizePickerTarget.value === 'preferences') preferences.size = size
    params.size = size
  }

  function clearReference() {
    referenceFile.value = null
  }

  function resetComposerAfterSubmit() {
    prompt.value = ''
    clearReference()
    void nextTick(() => autosizePrompt())
  }

  function reuseItem(item: ImageHistoryItem) {
    prompt.value = item.prompt
    if (typeof item.params?.size === 'string') params.size = item.params.size
    if (typeof item.params?.quality === 'string') params.quality = item.params.quality
    if (typeof item.params?.output_format === 'string') params.output_format = item.params.output_format
    if (typeof item.params?.output_compression === 'number')
      params.output_compression = item.params.output_compression
    if (typeof item.params?.background === 'string') params.background = item.params.background
    if (typeof item.params?.moderation === 'string') params.moderation = item.params.moderation
    if (typeof item.params?.n === 'number') params.n = item.params.n
    if (item.model) selectedByPlatform[activePlatform.value].model = item.model
    void nextTick(() => autosizePrompt())
  }

  async function submitGeneration() {
    if (submitting.value) return
    const key = selectedKey.value
    const model = selectedModel.value
    const promptText = prompt.value.trim()
    if (!key?.key || !model) {
      errorMessage.value = t('imageWorkbench.configureApi')
      openSettings()
      return
    }
    if (!promptText) {
      errorMessage.value = t('imageWorkbench.promptRequired')
      return
    }

    const compression = Number(params.output_compression)
    const generationParams: ImageGenerationParams = {
      prompt: promptText,
      model,
      size: params.size,
      quality: params.quality,
      output_format: params.output_format,
      output_compression: Number.isFinite(compression)
        ? Math.min(100, Math.max(0, Math.round(compression)))
        : 100,
      background: params.background,
      moderation: params.moderation,
      n: Math.min(4, Math.max(1, Math.round(Number(params.n) || 1))),
    }
    const paramsSnapshot: Record<string, unknown> = {
      ...params,
      output_compression: generationParams.output_compression,
      n: generationParams.n,
    }
    const reference = referenceFile.value || undefined
    const platform = activePlatform.value
    errorMessage.value = ''
    submitting.value = true
    try {
      let accepted: ImageTask
      try {
        accepted = await submitImageTask(key.key, generationParams, reference)
      } catch (error) {
        if (!isAsyncImageTaskUnavailable(error)) throw error

        // Async tasks require Redis-backed task state and object storage. A
        // deployment that does not provide either can still use the original
        // synchronous image endpoint, which returns the result directly.
        const results = await generateImage(key.key, generationParams, reference)
        await saveImageResults(results, {
          prompt: promptText,
          model,
          platform,
          keyName: key.name,
          params: paramsSnapshot,
        })
        resetComposerAfterSubmit()
        return
      }

      resetComposerAfterSubmit()

      if (accepted.status === 'completed' && accepted.result?.data?.length) {
        await saveImageResults(accepted.result.data, {
          prompt: promptText,
          model,
          platform,
          keyName: key.name,
          params: paramsSnapshot,
        })
        return
      }

      const taskId = accepted.task_id || accepted.id
      if (!taskId) throw new Error(t('imageWorkbench.generateFailed'))
      const task: ImageTaskItem = {
        taskId,
        keyId: key.id,
        keyName: key.name,
        platform,
        prompt: promptText,
        model,
        params: paramsSnapshot,
        status: accepted.status || 'processing',
        createdAt: Date.now(),
      }
      taskItems.value = [task, ...taskItems.value.filter((item) => item.taskId !== task.taskId)]
      await putTask(task)
      startTaskPolling(task)
    } catch (error) {
      errorMessage.value = error instanceof Error ? error.message : t('imageWorkbench.generateFailed')
    } finally {
      submitting.value = false
    }
  }

  function startTaskPolling(task: ImageTaskItem) {
    if (pollTimers.has(task.taskId)) return
    const poll = async () => {
      pollTimers.delete(task.taskId)
      const key = credentials.value.keys.find((item) => item.id === task.keyId)?.key
      if (!key) {
        task.status = 'failed'
        task.error = { message: t('imageWorkbench.keyUnavailable') }
        await putTask(task)
        return
      }
      try {
        const remote = await getImageTask(key, task.taskId)
        task.status = remote.status
        task.completedAt = remote.completed_at
        if (remote.error) task.error = remote.error
        if (remote.status === 'completed') {
          await saveImageResults(remote.result?.data || [], {
            prompt: task.prompt,
            model: task.model,
            platform: task.platform,
            keyName: task.keyName,
            params: task.params,
          })
          await deleteTask(task.taskId)
          taskItems.value = taskItems.value.filter((item) => item.taskId !== task.taskId)
          pollTimers.delete(task.taskId)
          return
        }
        await putTask(task)
        taskItems.value = [...taskItems.value]
        if (['failed', 'canceled', 'cancelled'].includes(task.status)) return
      } catch (error) {
        task.error = { message: error instanceof Error ? error.message : t('imageWorkbench.generateFailed') }
        await putTask(task)
      }
      if (['failed', 'canceled', 'cancelled'].includes(task.status)) return
      const timer = window.setTimeout(poll, 3000)
      pollTimers.set(task.taskId, timer)
    }
    void poll()
  }

  async function cancelTask(task: ImageTaskItem) {
    const key = credentials.value.keys.find((item) => item.id === task.keyId)?.key
    if (!key) return
    stopTaskPolling(task.taskId)
    try {
      const remote = await cancelImageTask(key, task.taskId)
      if (!remote) {
        await deleteTask(task.taskId)
        taskItems.value = taskItems.value.filter((item) => item.taskId !== task.taskId)
        return
      }
      task.status = remote.status
      task.error = remote.error
      await putTask(task)
      taskItems.value = [...taskItems.value]
    } catch (error) {
      errorMessage.value = error instanceof Error ? error.message : t('imageWorkbench.generateFailed')
      if (task.status === 'queued' || task.status === 'processing') startTaskPolling(task)
    }
  }

  function stopTaskPolling(taskId: string) {
    const timer = pollTimers.get(taskId)
    if (timer !== undefined) window.clearTimeout(timer)
    pollTimers.delete(taskId)
  }

  async function retryTask(task: ImageTaskItem) {
    const key = credentials.value.keys.find((item) => item.id === task.keyId)?.key
    if (!key || submitting.value) return
    stopTaskPolling(task.taskId)
    submitting.value = true
    try {
      // The backend reuses this task's retained request artifact/body. Sending
      // the current composer values here could turn an edit retry into a new
      // request when the original multipart image is no longer selected.
      const remote = await retryImageTask(key, task.taskId)
      task.status = remote.status
      task.error = remote.error
      task.completedAt = remote.completed_at
      await putTask(task)
      taskItems.value = [...taskItems.value]
      startTaskPolling(task)
    } catch (error) {
      task.error = { message: error instanceof Error ? error.message : t('imageWorkbench.generateFailed') }
      task.status = 'failed'
      await putTask(task)
      taskItems.value = [...taskItems.value]
    } finally {
      submitting.value = false
    }
  }

  async function removeTask(task: ImageTaskItem) {
    const key = credentials.value.keys.find((item) => item.id === task.keyId)?.key
    stopTaskPolling(task.taskId)
    if (!key) {
      await deleteTask(task.taskId)
      taskItems.value = taskItems.value.filter((item) => item.taskId !== task.taskId)
      return
    }
    try {
      await deleteImageTask(key, task.taskId)
      await deleteTask(task.taskId)
      taskItems.value = taskItems.value.filter((item) => item.taskId !== task.taskId)
    } catch (error) {
      if (error && typeof error === 'object' && 'status' in error && error.status === 404) {
        await deleteTask(task.taskId)
        taskItems.value = taskItems.value.filter((item) => item.taskId !== task.taskId)
        return
      }
      errorMessage.value = error instanceof Error ? error.message : t('imageWorkbench.generateFailed')
      taskItems.value = [...taskItems.value]
    }
  }

  function persistFavorites() {
    saveFavoriteState({
      collections: favoriteCollections.value,
      defaultFavoriteCollectionId: defaultFavoriteCollectionId.value,
    })
  }

  function handleFavoriteClick() {
    if (activeFavoriteCollectionId.value) {
      activeFavoriteCollectionId.value = null
      return
    }
    favoritesOnly.value = !favoritesOnly.value
  }

  function openCollection(id: string) {
    activeFavoriteCollectionId.value = id
  }

  function isItemFavorited(item: ImageHistoryItem) {
    return isItemFavorite(item, defaultFavoriteCollectionId.value)
  }

  function createCollection(name: string) {
    const created = createFavoriteCollection(name, favoriteCollections.value)
    if (!created) {
      appStore.showError(t('imageWorkbench.collectionExists'))
      return
    }
    favoriteCollections.value = [...favoriteCollections.value, created]
    persistFavorites()
  }

  function renameCollection(id: string, name: string) {
    favoriteCollections.value = favoriteCollections.value.map((collection) =>
      collection.id === id ? { ...collection, name, updatedAt: Date.now() } : collection,
    )
    persistFavorites()
  }

  function setDefaultCollection(id: string) {
    defaultFavoriteCollectionId.value =
      defaultFavoriteCollectionId.value === id ? favoriteCollections.value[0]?.id || id : id
    persistFavorites()
  }

  async function removeCollection(id: string) {
    if (favoriteCollections.value.length <= 1) return
    const collection = favoriteCollections.value.find((item) => item.id === id)
    if (!collection) return
    if (!window.confirm(t('imageWorkbench.confirmDeleteCollection', { name: collection.name }))) return
    favoriteCollections.value = favoriteCollections.value.filter((item) => item.id !== id)
    if (defaultFavoriteCollectionId.value === id)
      defaultFavoriteCollectionId.value = favoriteCollections.value[0]?.id || null
    if (activeFavoriteCollectionId.value === id) activeFavoriteCollectionId.value = null
    const remainingIds = new Set(favoriteCollections.value.map((item) => item.id))
    for (const item of history.value) {
      const ids = itemCollectionIds(item, defaultFavoriteCollectionId.value).filter((collectionId) =>
        remainingIds.has(collectionId),
      )
      if (ids.join() === (item.favoriteCollectionIds || []).join() && item.favorite === ids.length > 0)
        continue
      await putHistory({ ...item, favorite: ids.length > 0, favoriteCollectionIds: ids })
    }
    persistFavorites()
    history.value = await listHistory()
  }

  function openFavoritePicker(item: ImageHistoryItem) {
    favoritePickerItem.value = item
  }

  async function saveFavoritePicker(ids: string[]) {
    const item = favoritePickerItem.value
    if (!item) return
    await putHistory({ ...item, favorite: ids.length > 0, favoriteCollectionIds: ids })
    favoritePickerItem.value = null
    history.value = await listHistory()
  }

  async function removeItem(item: ImageHistoryItem) {
    if (!window.confirm(t('imageWorkbench.confirmDelete'))) return
    await deleteHistory(item.id)
    if (previewItem.value?.id === item.id) previewItem.value = null
    history.value = await listHistory()
  }

  async function copyPrompt(item: ImageHistoryItem) {
    prompt.value = item.prompt
    await copyToClipboard(item.prompt)
  }

  async function downloadItem(item: ImageHistoryItem) {
    const extension =
      /^data:image\/(png|jpeg|webp);/i.exec(item.src)?.[1] || String(item.params?.output_format || 'png')
    const filename = `image-${item.id}.${extension}`
    try {
      if (item.src.startsWith('data:')) {
        const link = document.createElement('a')
        link.href = item.src
        link.download = filename
        link.click()
        return
      }
      const response = await fetch(item.src)
      const blob = await response.blob()
      const url = URL.createObjectURL(blob)
      const link = document.createElement('a')
      link.href = url
      link.download = filename
      link.click()
      URL.revokeObjectURL(url)
    } catch {
      appStore.showError(t('imageWorkbench.generateFailed'))
    }
  }

  async function exportData() {
    const blob = new Blob(
      [
        await exportHistory({
          collections: favoriteCollections.value,
          defaultFavoriteCollectionId: defaultFavoriteCollectionId.value,
        }),
      ],
      { type: 'application/json' },
    )
    const url = URL.createObjectURL(blob)
    const link = document.createElement('a')
    link.href = url
    link.download = `image-workbench-history-${formatDateValue(new Date(), 'YYYY-MM-DD', undefined, 'UTC')}.json`
    link.click()
    URL.revokeObjectURL(url)
  }

  async function importData(event: Event) {
    const file = (event.target as HTMLInputElement).files?.[0]
    if (!file) return
    try {
      const imported = await importHistory(await file.text())
      if (imported.collections) {
        const merged = mergeImportedFavoriteState(
          {
            collections: favoriteCollections.value,
            defaultFavoriteCollectionId: defaultFavoriteCollectionId.value,
          },
          imported.collections,
          imported.defaultFavoriteCollectionId,
        )
        favoriteCollections.value = merged.collections
        defaultFavoriteCollectionId.value = merged.defaultFavoriteCollectionId
        persistFavorites()
      }
      history.value = await listHistory()
      appStore.showSuccess(t('imageWorkbench.dataImported'))
    } catch {
      errorMessage.value = t('imageWorkbench.invalidImport')
    }
  }

  async function clearAllHistory() {
    if (!window.confirm(t('imageWorkbench.confirmClear'))) return
    await clearHistory()
    history.value = []
  }

  function persistConnection() {
    localStorage.setItem(
      'image-workbench-preferences',
      JSON.stringify({
        size: preferences.size,
        quality: preferences.quality,
        platform: activePlatform.value,
        selectedByPlatform,
      }),
    )
  }

  function openSettings() {
    settingsTab.value = 'connection'
    settingsOpen.value = true
  }

  function saveConnection() {
    persistConnection()
    settingsOpen.value = false
    appStore.showSuccess(t('imageWorkbench.settingsSaved'))
  }

  function savePreferences() {
    persistConnection()
    settingsOpen.value = false
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.key !== 'Escape') return
    if (sizePickerOpen.value) {
      sizePickerOpen.value = false
      return
    }
    if (favoritePickerItem.value) {
      favoritePickerItem.value = null
      return
    }
    if (manageCollectionsOpen.value) {
      manageCollectionsOpen.value = false
      return
    }
    previewItem.value = null
    settingsOpen.value = false
  }

  watch(
    eligibleKeys,
    (keys) => {
      if (!keys.some((key) => key.id === selectedKeyId.value))
        selectedByPlatform[activePlatform.value].keyId = keys[0]?.id || ''
    },
    { immediate: true },
  )
  watch([selectedKey, activePlatform], () => {
    void refreshModels()
  })
  watch(activePlatform, () => {
    errorMessage.value = ''
    persistConnection()
  })
  watch(settingsOpen, (open) => {
    if (!open) persistConnection()
  })
  // Settings are persisted on close, so confirmed defaults must also apply to
  // the current request. Sync only the changed field to retain composer edits.
  watch(
    () => preferences.size,
    (value) => {
      params.size = value
    },
    { flush: 'sync' },
  )
  watch(
    () => preferences.quality,
    (value) => {
      params.quality = value
    },
    { flush: 'sync' },
  )
  watch(
    () => params.background,
    (value) => {
      if (value === 'transparent' && params.output_format === 'jpeg') params.output_format = 'png'
    },
  )
  watch(
    () => params.output_format,
    (value) => {
      if (value === 'jpeg' && params.background === 'transparent') params.background = 'opaque'
    },
  )

  onMounted(async () => {
    window.addEventListener('keydown', onKeydown)
    try {
      const saved = JSON.parse(localStorage.getItem('image-workbench-preferences') || '{}') as {
        size?: string
        quality?: string
        platform?: ImagePlatform
        selectedByPlatform?: Record<ImagePlatform, { keyId: string; model: string }>
      }
      if (typeof saved.size === 'string') preferences.size = saved.size
      if (typeof saved.quality === 'string') preferences.quality = saved.quality
      if (
        (saved.platform === 'openai' || saved.platform === 'grok') &&
        imagePlatformAdapters.some((item) => item.id === saved.platform && item.enabled)
      ) {
        activePlatform.value = saved.platform
      }
      if (saved.selectedByPlatform) {
        if (saved.selectedByPlatform.openai)
          Object.assign(selectedByPlatform.openai, saved.selectedByPlatform.openai)
        if (saved.selectedByPlatform.grok)
          Object.assign(selectedByPlatform.grok, saved.selectedByPlatform.grok)
      }
      params.size = preferences.size
      params.quality = preferences.quality
    } catch {
      /* ignore malformed local preferences */
    }
    const favoriteState = loadFavoriteState()
    favoriteCollections.value = ensureDefaultFavoriteCollection(favoriteState.collections)
    defaultFavoriteCollectionId.value = favoriteState.defaultFavoriteCollectionId
    try {
      const [credentialsResult, historyResult, tasksResult] = await Promise.allSettled([
        loadWorkbenchCredentials(),
        listHistory(),
        listTasks(),
      ])
      if (credentialsResult.status === 'fulfilled') {
        credentials.value = credentialsResult.value
      } else {
        errorMessage.value = t('imageWorkbench.loadFailed')
      }
      if (historyResult.status === 'fulfilled') {
        history.value = historyResult.value
        let migrated = false
        for (const item of history.value) {
          const ids = itemCollectionIds(item, defaultFavoriteCollectionId.value)
          const favorite = ids.length > 0
          if (item.favorite === favorite && (item.favoriteCollectionIds || []).join() === ids.join()) continue
          await putHistory({ ...item, favorite, favoriteCollectionIds: ids })
          migrated = true
        }
        if (migrated) history.value = await listHistory()
      }
      if (tasksResult.status === 'fulfilled') {
        taskItems.value = tasksResult.value
        for (const task of taskItems.value) {
          if (task.status === 'queued' || task.status === 'processing') startTaskPolling(task)
        }
      }
    } finally {
      loadingHistory.value = false
    }
    persistFavorites()
    if (!appStore.publicSettingsLoaded) await appStore.fetchPublicSettings().catch(() => undefined)
  })

  onUnmounted(() => {
    modelsRequestId += 1
    window.removeEventListener('keydown', onKeydown)
    for (const timer of pollTimers.values()) window.clearTimeout(timer)
    pollTimers.clear()
  })

  const $ = ui.bindings({
    favoritesOnly,
    favoriteButtonTitle,
    handleFavoriteClick,
    activeFavoriteCollectionId,
    t,
    manageCollectionsOpen,
    inCollectionOverview,
    modelFilterOptions,
    modelFilter,
    searchQuery,
    loadingHistory,
    emptyMessage,
    collectionCards,
    openCollection,
    defaultFavoriteCollectionId,
    setDefaultCollection,
    favoriteCollections,
    removeCollection,
    filteredHistory,
    taskItems,
    generating,
    cancelTask,
    retryTask,
    removeTask,
    reuseItem,
    previewItem,
    aspectLabel,
    resolutionLabel,
    qualityLabel,
    isItemFavorited,
    openFavoritePicker,
    downloadItem,
    copyPrompt,
    removeItem,
    submitGeneration,
    clearReference,
    referenceFile,
    errorMessage,
    autosizePrompt,
    onPromptKeydown,
    prompt,
    formatOptions,
    params,
    adapter,
    backgroundOptions,
    moderationOptions,
    showAdvanced,
    hasAdvancedCapabilities,
    openSettings,
    activeModelBadge,
    openSizePicker,
    qualityOptions,
    hasCustomAdvanced,
    onReferenceChange,
    settingsOpen,
    settingsTab,
    enabledAdapters,
    activePlatform,
    keySelectOptions,
    eligibleKeys,
    selectedKeyId,
    modelSelectOptions,
    loadingModels,
    models,
    modelSelectPlaceholder,
    selectedModel,
    modelsError,
    saveConnection,
    preferences,
    savePreferences,
    exportData,
    importData,
    clearAllHistory,
    sizePickerOpen,
    sizePickerTarget,
    onSizePicked,
    createCollection,
    renameCollection,
    favoritePickerItem,
    favoritePickerInitialIds,
    saveFavoritePicker,
  })
  return () => (
    <AppLayout {...ui.props({ 'data-s-64d347133': '' })}>
      {
        <div data-s-64d347133="" className="image-workbench">
          {
            <div data-s-64d347133="" className="toolbar">
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-64d347133': '',
                    variant: 'ghost',
                    className: [
                      'pill-button',
                      {
                        'pill-button--active': $.favoritesOnly,
                      },
                    ],
                    type: 'button',
                    title: $.favoriteButtonTitle,
                    'aria-pressed': $.favoritesOnly,
                    onClick: $.handleFavoriteClick,
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-64d347133': '',
                        name: $.activeFavoriteCollectionId ? 'chevronLeft' : 'star',
                        size: 'sm',
                      })}
                    />
                  }
                </LiquidButton>
              }
              {$.inCollectionOverview ? (
                <LiquidButton
                  {...ui.props({
                    'data-s-64d347133': '',
                    variant: 'ghost',
                    className: 'pill-button',
                    type: 'button',
                    title: $.t('imageWorkbench.manageCollections'),
                    onClick: () => {
                      $.manageCollectionsOpen = true
                    },
                  })}
                >
                  {<Icon {...ui.props({ 'data-s-64d347133': '', name: 'folder', size: 'sm' })} />}
                </LiquidButton>
              ) : null}
              {!$.inCollectionOverview ? (
                <div data-s-64d347133="" className="pill-select">
                  {
                    <span data-s-64d347133="" className="sr-only">
                      {ui.text($.t('imageWorkbench.all'))}
                    </span>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-64d347133': '',
                        options: $.modelFilterOptions,
                        searchable: false,
                        'aria-label': $.t('imageWorkbench.all'),
                        modelValue: $.modelFilter,
                        onUpdateModelValue: ($next: any) => {
                          $.modelFilter = $next
                        },
                      })}
                    />
                  }
                </div>
              ) : null}
              {
                <label data-s-64d347133="" className="search-field">
                  {<Icon {...ui.props({ 'data-s-64d347133': '', name: 'search', size: 'sm' })} />}
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-64d347133': '',
                          type: 'search',
                          placeholder: $.inCollectionOverview
                            ? $.t('imageWorkbench.searchCollections')
                            : $.t('imageWorkbench.searchPlaceholder'),
                        },
                        ui.control(
                          'input',
                          'search',
                          $.searchQuery,
                          ($next: any) => {
                            $.searchQuery = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                </label>
              }
            </div>
          }
          {
            <section data-s-64d347133="" className="gallery" aria-live="polite">
              {$.loadingHistory ? (
                <LoadingState
                  {...ui.props({
                    'data-s-64d347133': '',
                    variant: 'section',
                    label: $.t('imageWorkbench.loading'),
                  })}
                />
              ) : $.inCollectionOverview && $.collectionCards.length === 0 ? (
                <div data-s-64d347133="" className="empty-state">
                  {<Icon {...ui.props({ 'data-s-64d347133': '', name: 'folder', size: 'xl' })} />}
                  {<strong data-s-64d347133="">{ui.text($.emptyMessage)}</strong>}
                </div>
              ) : $.inCollectionOverview ? (
                <div data-s-64d347133="" className="gallery-grid">
                  {ui.list($.collectionCards, (card) => (
                    <article
                      key={card.id}
                      {...ui.dom({
                        'data-s-64d347133': '',
                        className: 'history-card collection-card',
                        onClick: () => {
                          $.openCollection(card.id)
                        },
                      })}
                    >
                      {
                        <div data-s-64d347133="" className="history-card__thumb">
                          {card.cover ? (
                            <img
                              {...ui.dom({ 'data-s-64d347133': '', src: card.cover.src, alt: card.name })}
                            />
                          ) : (
                            <div data-s-64d347133="" className="history-card__thumb--pending">
                              {<Icon {...ui.props({ 'data-s-64d347133': '', name: 'folder', size: 'md' })} />}
                            </div>
                          )}
                        </div>
                      }
                      {
                        <div data-s-64d347133="" className="history-card__body">
                          {<h3 data-s-64d347133="">{ui.text(card.name)}</h3>}
                          {
                            <p data-s-64d347133="">
                              {ui.text(
                                $.t('imageWorkbench.collectionCount', {
                                  count: card.items.length,
                                }),
                              )}
                            </p>
                          }
                          {card.collection ? (
                            <div data-s-64d347133="" className="history-card__actions">
                              {
                                <button
                                  {...ui.dom({
                                    'data-s-64d347133': '',
                                    type: 'button',
                                    className: {
                                      active: card.id === $.defaultFavoriteCollectionId,
                                    },
                                    title: $.t('imageWorkbench.setDefaultCollection'),
                                    onClick: ui.event(['stop'], () => {
                                      $.setDefaultCollection(card.id)
                                    }),
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-64d347133': '', name: 'star', size: 'xs' })}
                                    />
                                  }
                                </button>
                              }
                              {
                                <button
                                  {...ui.dom({
                                    'data-s-64d347133': '',
                                    type: 'button',
                                    title: $.t('common.delete'),
                                    disabled: $.favoriteCollections.length <= 1,
                                    onClick: ui.event(['stop'], () => {
                                      $.removeCollection(card.id)
                                    }),
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-64d347133': '', name: 'trash', size: 'xs' })}
                                    />
                                  }
                                </button>
                              }
                            </div>
                          ) : null}
                        </div>
                      }
                    </article>
                  ))}
                </div>
              ) : $.filteredHistory.length === 0 && $.taskItems.length === 0 && !$.generating ? (
                <div data-s-64d347133="" className="empty-state">
                  {<Icon {...ui.props({ 'data-s-64d347133': '', name: 'photo', size: 'xl' })} />}
                  {<strong data-s-64d347133="">{ui.text($.emptyMessage)}</strong>}
                </div>
              ) : (
                <div data-s-64d347133="" className="gallery-grid">
                  {ui.list($.taskItems, (task) => (
                    <article
                      key={task.taskId}
                      data-s-64d347133=""
                      className="history-card history-card--pending"
                    >
                      {
                        <div data-s-64d347133="" className="history-card__thumb history-card__thumb--pending">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-64d347133': '',
                                name:
                                  task.status === 'failed'
                                    ? 'exclamationCircle'
                                    : task.status === 'canceled'
                                      ? 'x'
                                      : 'sparkles',
                                size: 'md',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div data-s-64d347133="" className="history-card__body">
                          {<h3 data-s-64d347133="">{ui.text(task.prompt)}</h3>}
                          {
                            <div data-s-64d347133="" className="history-card__tags">
                              {
                                <span data-s-64d347133="">
                                  {ui.text($.t('imageWorkbench.requestSize'))}{' '}
                                  {ui.text(task.params.size || 'auto')}
                                </span>
                              }
                              {
                                <span data-s-64d347133="">
                                  {ui.text($.t('imageWorkbench.requestQuality'))}{' '}
                                  {ui.text(task.params.quality || 'auto')}
                                </span>
                              }
                            </div>
                          }
                          {
                            <p data-s-64d347133="">
                              {ui.text(
                                task.status === 'queued'
                                  ? $.t('imageWorkbench.queued')
                                  : task.status === 'processing'
                                    ? $.t('imageWorkbench.generating')
                                    : task.status === 'failed'
                                      ? task.error?.message || $.t('imageWorkbench.generateFailed')
                                      : $.t('imageWorkbench.canceled'),
                              )}
                            </p>
                          }
                          {
                            <div data-s-64d347133="" className="history-card__actions">
                              {task.status === 'queued' || task.status === 'processing' ? (
                                <button
                                  {...ui.dom({
                                    'data-s-64d347133': '',
                                    type: 'button',
                                    title: $.t('imageWorkbench.cancelTask'),
                                    onClick: ui.event(['stop'], () => {
                                      $.cancelTask(task)
                                    }),
                                  })}
                                >
                                  {<Icon {...ui.props({ 'data-s-64d347133': '', name: 'x', size: 'xs' })} />}
                                </button>
                              ) : null}
                              {task.status === 'failed' ||
                              task.status === 'canceled' ||
                              task.status === 'cancelled' ? (
                                <button
                                  {...ui.dom({
                                    'data-s-64d347133': '',
                                    type: 'button',
                                    title: $.t('imageWorkbench.retryTask'),
                                    onClick: ui.event(['stop'], () => {
                                      $.retryTask(task)
                                    }),
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-64d347133': '', name: 'refresh', size: 'xs' })}
                                    />
                                  }
                                </button>
                              ) : null}
                              {task.status === 'failed' ||
                              task.status === 'canceled' ||
                              task.status === 'cancelled' ? (
                                <button
                                  {...ui.dom({
                                    'data-s-64d347133': '',
                                    className: 'action-btn-del',
                                    type: 'button',
                                    title: $.t('imageWorkbench.deleteTask'),
                                    onClick: ui.event(['stop'], () => {
                                      $.removeTask(task)
                                    }),
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-64d347133': '', name: 'trash', size: 'xs' })}
                                    />
                                  }
                                </button>
                              ) : null}
                            </div>
                          }
                        </div>
                      }
                    </article>
                  ))}
                  {ui.list($.filteredHistory, (item) => (
                    <article
                      key={item.id}
                      {...ui.dom({
                        'data-s-64d347133': '',
                        className: 'history-card',
                        onClick: () => {
                          $.reuseItem(item)
                        },
                      })}
                    >
                      {
                        <button
                          {...ui.dom({
                            'data-s-64d347133': '',
                            className: 'history-card__thumb',
                            type: 'button',
                            title: $.t('imageWorkbench.preview'),
                            onClick: ui.event(['stop'], () => {
                              $.previewItem = item
                            }),
                          })}
                        >
                          {
                            <img
                              {...ui.dom({
                                'data-s-64d347133': '',
                                src: item.src,
                                alt: item.prompt,
                                loading: 'lazy',
                              })}
                            />
                          }
                          {$.aspectLabel(item) || $.resolutionLabel(item) ? (
                            <div data-s-64d347133="" className="thumb-badge">
                              {$.aspectLabel(item) ? (
                                <span data-s-64d347133="" className="thumb-badge__ratio">
                                  {ui.text($.aspectLabel(item))}
                                </span>
                              ) : null}
                              {$.aspectLabel(item) && $.resolutionLabel(item) ? (
                                <span data-s-64d347133="" className="thumb-badge__divider">
                                  {'·'}
                                </span>
                              ) : null}
                              {$.resolutionLabel(item) ? (
                                <span data-s-64d347133="" className="thumb-badge__res">
                                  {ui.text($.resolutionLabel(item))}
                                </span>
                              ) : null}
                            </div>
                          ) : null}
                        </button>
                      }
                      {
                        <div data-s-64d347133="" className="history-card__body">
                          {<h3 data-s-64d347133="">{ui.text(item.prompt)}</h3>}
                          {
                            <div data-s-64d347133="" className="history-card__tags">
                              {
                                <span {...ui.dom({ 'data-s-64d347133': '', title: item.keyName })}>
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-64d347133': '', name: 'key', size: 'xs' })}
                                    />
                                  }
                                  {ui.text(item.keyName || $.t('imageWorkbench.apiKey'))}
                                </span>
                              }
                              {
                                <span {...ui.dom({ 'data-s-64d347133': '', title: item.model })}>
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-64d347133': '', name: 'sparkles', size: 'xs' })}
                                    />
                                  }
                                  {ui.text(item.model)}
                                </span>
                              }
                              {
                                <span data-s-64d347133="">
                                  {ui.text($.t('imageWorkbench.requestSize'))}{' '}
                                  {ui.text(item.params.size || 'auto')}
                                </span>
                              }
                              {
                                <span data-s-64d347133="">
                                  {ui.text($.t('imageWorkbench.requestQuality'))}{' '}
                                  {ui.text($.qualityLabel(item))}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div data-s-64d347133="" className="history-card__actions">
                              {
                                <button
                                  {...ui.dom({
                                    'data-s-64d347133': '',
                                    type: 'button',
                                    className: {
                                      active: $.isItemFavorited(item),
                                    },
                                    title: $.t('imageWorkbench.saveToCollection'),
                                    onClick: ui.event(['stop'], () => {
                                      $.openFavoritePicker(item)
                                    }),
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-64d347133': '', name: 'star', size: 'xs' })}
                                    />
                                  }
                                </button>
                              }
                              {
                                <button
                                  {...ui.dom({
                                    'data-s-64d347133': '',
                                    type: 'button',
                                    title: $.t('imageWorkbench.download'),
                                    onClick: ui.event(['stop'], () => {
                                      $.downloadItem(item)
                                    }),
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-64d347133': '', name: 'share', size: 'xs' })}
                                    />
                                  }
                                </button>
                              }
                              {
                                <button
                                  {...ui.dom({
                                    'data-s-64d347133': '',
                                    type: 'button',
                                    title: $.t('imageWorkbench.copyPrompt'),
                                    onClick: ui.event(['stop'], () => {
                                      $.copyPrompt(item)
                                    }),
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-64d347133': '', name: 'copy', size: 'xs' })}
                                    />
                                  }
                                </button>
                              }
                              {
                                <button
                                  {...ui.dom({
                                    'data-s-64d347133': '',
                                    className: 'action-btn-del',
                                    type: 'button',
                                    title: $.t('imageWorkbench.delete'),
                                    onClick: ui.event(['stop'], () => {
                                      $.removeItem(item)
                                    }),
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-64d347133': '', name: 'trash', size: 'xs' })}
                                    />
                                  }
                                </button>
                              }
                            </div>
                          }
                        </div>
                      }
                    </article>
                  ))}
                </div>
              )}
            </section>
          }
          {
            <form
              {...ui.dom({
                'data-s-64d347133': '',
                className: 'composer',
                onSubmit: ui.event(['prevent'], $.submitGeneration),
              })}
            >
              {$.referenceFile || $.errorMessage ? (
                <div data-s-64d347133="" className="composer__context">
                  {$.referenceFile ? (
                    <LiquidButton
                      {...ui.props({
                        'data-s-64d347133': '',
                        variant: 'ghost',
                        className: 'reference-chip',
                        type: 'button',
                        title: $.t('imageWorkbench.clearReference'),
                        onClick: $.clearReference,
                      })}
                    >
                      {<Icon {...ui.props({ 'data-s-64d347133': '', name: 'photo', size: 'xs' })} />}
                      {
                        <span data-s-64d347133="" className="reference-chip__name">
                          {ui.text($.referenceFile.name)}
                        </span>
                      }
                      {<Icon {...ui.props({ 'data-s-64d347133': '', name: 'x', size: 'xs' })} />}
                    </LiquidButton>
                  ) : null}
                  {$.errorMessage ? (
                    <span data-s-64d347133="" className="error-message">
                      {
                        <Icon
                          {...ui.props({ 'data-s-64d347133': '', name: 'exclamationCircle', size: 'xs' })}
                        />
                      }
                      {<span data-s-64d347133="">{ui.text($.errorMessage)}</span>}
                    </span>
                  ) : null}
                </div>
              ) : null}
              {
                <div data-s-64d347133="" className="composer__prompt">
                  {
                    <textarea
                      {...ui.dom(
                        {
                          'data-s-64d347133': '',
                          ref: ctx.attach('promptInput', promptInput),
                          rows: '1',
                          placeholder: $.t('imageWorkbench.promptPlaceholder'),
                          onInput: $.autosizePrompt,
                          onKeyDown: $.onPromptKeydown,
                        },
                        ui.control(
                          'textarea',
                          '',
                          $.prompt,
                          ($next: any) => {
                            $.prompt = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {$.prompt ? (
                    <LiquidButton
                      {...ui.props({
                        'data-s-64d347133': '',
                        variant: 'ghost',
                        className: 'composer__clear',
                        type: 'button',
                        title: $.t('imageWorkbench.clearPrompt'),
                        onClick: () => {
                          $.prompt = ''
                        },
                      })}
                    >
                      {<Icon {...ui.props({ 'data-s-64d347133': '', name: 'x', size: 'xs' })} />}
                    </LiquidButton>
                  ) : null}
                </div>
              }
              {
                <ui.Transition {...ui.props({ 'data-s-64d347133': '', name: 'advanced-slide' })}>
                  {$.showAdvanced && $.hasAdvancedCapabilities ? (
                    <div data-s-64d347133="" className="composer__advanced">
                      {$.adapter.capabilities.outputFormat ? (
                        <div
                          {...ui.dom({
                            'data-s-64d347133': '',
                            className: 'toolbar-pill toolbar-pill--select',
                            title: $.t('imageWorkbench.format'),
                          })}
                        >
                          {
                            <span data-s-64d347133="" className="toolbar-pill__prefix">
                              {ui.text($.t('imageWorkbench.format'))}
                            </span>
                          }
                          {
                            <Select
                              {...ui.props({
                                'data-s-64d347133': '',
                                options: $.formatOptions,
                                searchable: false,
                                'aria-label': $.t('imageWorkbench.format'),
                                modelValue: $.params.output_format,
                                onUpdateModelValue: ($next: any) => {
                                  $.params.output_format = $next
                                },
                              })}
                            />
                          }
                        </div>
                      ) : null}
                      {$.adapter.capabilities.outputFormat && $.params.output_format !== 'png' ? (
                        <label
                          {...ui.dom({
                            'data-s-64d347133': '',
                            className: 'toolbar-pill toolbar-pill--input',
                            title: $.t('imageWorkbench.compression'),
                          })}
                        >
                          {
                            <span data-s-64d347133="" className="toolbar-pill__prefix">
                              {ui.text($.t('imageWorkbench.compression'))}
                            </span>
                          }
                          {
                            <input
                              {...ui.dom(
                                { 'data-s-64d347133': '', type: 'number', min: '0', max: '100', step: '1' },
                                ui.control(
                                  'input',
                                  'number',
                                  $.params.output_compression,
                                  ($next: any) => {
                                    $.params.output_compression = $next
                                  },
                                  ['number'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {
                            <span data-s-64d347133="" className="toolbar-pill__suffix">
                              {'%'}
                            </span>
                          }
                        </label>
                      ) : null}
                      {$.adapter.capabilities.transparency ? (
                        <div
                          {...ui.dom({
                            'data-s-64d347133': '',
                            className: 'toolbar-pill toolbar-pill--select',
                            title: $.t('imageWorkbench.transparent'),
                          })}
                        >
                          {
                            <span data-s-64d347133="" className="toolbar-pill__prefix">
                              {ui.text($.t('imageWorkbench.transparent'))}
                            </span>
                          }
                          {
                            <Select
                              {...ui.props({
                                'data-s-64d347133': '',
                                options: $.backgroundOptions,
                                searchable: false,
                                'aria-label': $.t('imageWorkbench.transparent'),
                                modelValue: $.params.background,
                                onUpdateModelValue: ($next: any) => {
                                  $.params.background = $next
                                },
                              })}
                            />
                          }
                        </div>
                      ) : null}
                      {$.adapter.capabilities.quality ? (
                        <div
                          {...ui.dom({
                            'data-s-64d347133': '',
                            className: 'toolbar-pill toolbar-pill--select',
                            title: $.t('imageWorkbench.moderation'),
                          })}
                        >
                          {
                            <span data-s-64d347133="" className="toolbar-pill__prefix">
                              {ui.text($.t('imageWorkbench.moderation'))}
                            </span>
                          }
                          {
                            <Select
                              {...ui.props({
                                'data-s-64d347133': '',
                                options: $.moderationOptions,
                                searchable: false,
                                'aria-label': $.t('imageWorkbench.moderation'),
                                modelValue: $.params.moderation,
                                onUpdateModelValue: ($next: any) => {
                                  $.params.moderation = $next
                                },
                              })}
                            />
                          }
                        </div>
                      ) : null}
                    </div>
                  ) : null}
                </ui.Transition>
              }
              {
                <div data-s-64d347133="" className="composer__toolbar">
                  {
                    <div data-s-64d347133="" className="composer__toolbar-left">
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-64d347133': '',
                            variant: 'ghost',
                            className: 'toolbar-pill toolbar-pill--model',
                            type: 'button',
                            title: $.t('imageWorkbench.settings'),
                            onClick: $.openSettings,
                          })}
                        >
                          {<Icon {...ui.props({ 'data-s-64d347133': '', name: 'cog', size: 'xs' })} />}
                          {
                            <span data-s-64d347133="" className="toolbar-pill__label">
                              {ui.text($.activeModelBadge)}
                            </span>
                          }
                        </LiquidButton>
                      }
                      {$.adapter.capabilities.size ? (
                        <LiquidButton
                          {...ui.props({
                            'data-s-64d347133': '',
                            variant: 'ghost',
                            className: 'toolbar-pill toolbar-pill--button',
                            type: 'button',
                            title: $.t('imageWorkbench.sizePickerTitle'),
                            onClick: () => {
                              $.openSizePicker('params')
                            },
                          })}
                        >
                          {
                            <span data-s-64d347133="" className="toolbar-pill__prefix">
                              {ui.text($.t('imageWorkbench.size'))}
                            </span>
                          }
                          {
                            <span data-s-64d347133="" className="toolbar-pill__val">
                              {ui.text($.params.size || 'auto')}
                            </span>
                          }
                          {
                            <Icon
                              {...ui.props({ 'data-s-64d347133': '', name: 'chevronDown', size: 'xs' })}
                            />
                          }
                        </LiquidButton>
                      ) : null}
                      {$.adapter.capabilities.quality ? (
                        <div
                          {...ui.dom({
                            'data-s-64d347133': '',
                            className: 'toolbar-pill toolbar-pill--select',
                            title: $.t('imageWorkbench.quality'),
                          })}
                        >
                          {
                            <span data-s-64d347133="" className="toolbar-pill__prefix">
                              {ui.text($.t('imageWorkbench.quality'))}
                            </span>
                          }
                          {
                            <Select
                              {...ui.props({
                                'data-s-64d347133': '',
                                options: $.qualityOptions,
                                searchable: false,
                                'aria-label': $.t('imageWorkbench.quality'),
                                modelValue: $.params.quality,
                                onUpdateModelValue: ($next: any) => {
                                  $.params.quality = $next
                                },
                              })}
                            />
                          }
                        </div>
                      ) : null}
                      {
                        <label
                          {...ui.dom({
                            'data-s-64d347133': '',
                            className: 'toolbar-pill toolbar-pill--number',
                            title: $.t('imageWorkbench.quantity'),
                          })}
                        >
                          {
                            <span data-s-64d347133="" className="toolbar-pill__prefix">
                              {ui.text($.t('imageWorkbench.quantity'))}
                            </span>
                          }
                          {
                            <input
                              {...ui.dom(
                                { 'data-s-64d347133': '', type: 'number', min: '1', max: '4', step: '1' },
                                ui.control(
                                  'input',
                                  'number',
                                  $.params.n,
                                  ($next: any) => {
                                    $.params.n = $next
                                  },
                                  ['number'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </label>
                      }
                      {$.hasAdvancedCapabilities ? (
                        <LiquidButton
                          {...ui.props({
                            'data-s-64d347133': '',
                            variant: 'ghost',
                            className: [
                              'toolbar-pill toolbar-pill--toggle',
                              {
                                'toolbar-pill--active': $.showAdvanced,
                                'toolbar-pill--has-custom': $.hasCustomAdvanced,
                              },
                            ],
                            type: 'button',
                            title: $.t('imageWorkbench.advancedParams'),
                            onClick: () => {
                              $.showAdvanced = !$.showAdvanced
                            },
                          })}
                        >
                          {
                            <span data-s-64d347133="" className="toolbar-pill__prefix">
                              {ui.text($.t('imageWorkbench.advancedParams'))}
                            </span>
                          }
                          {$.hasCustomAdvanced ? (
                            <span data-s-64d347133="" className="toolbar-pill__dot" />
                          ) : null}
                          {
                            <Icon
                              {...ui.props({
                                'data-s-64d347133': '',
                                name: $.showAdvanced ? 'chevronUp' : 'chevronDown',
                                size: 'xs',
                              })}
                            />
                          }
                        </LiquidButton>
                      ) : null}
                    </div>
                  }
                  {
                    <div data-s-64d347133="" className="composer__toolbar-right">
                      {
                        <label
                          {...ui.dom({
                            'data-s-64d347133': '',
                            className: [
                              'action-btn',
                              {
                                'action-btn--filled': $.referenceFile,
                              },
                            ],
                            title: $.referenceFile?.name || $.t('imageWorkbench.uploadReference'),
                          })}
                        >
                          {<Icon {...ui.props({ 'data-s-64d347133': '', name: 'paperclip', size: 'sm' })} />}
                          {
                            <input
                              {...ui.dom({
                                'data-s-64d347133': '',
                                type: 'file',
                                accept: 'image/png,image/jpeg,image/webp',
                                hidden: true,
                                onNativeChange: $.onReferenceChange,
                              })}
                            />
                          }
                        </label>
                      }
                      {
                        <button
                          {...ui.dom({
                            'data-s-64d347133': '',
                            className: 'action-btn action-btn--send',
                            type: 'submit',
                            disabled: $.generating || !$.prompt.trim(),
                            title: $.generating
                              ? $.t('imageWorkbench.generating')
                              : `${$.t('imageWorkbench.generate')} (Ctrl+Enter)`,
                          })}
                        >
                          {!$.generating ? (
                            <Icon {...ui.props({ 'data-s-64d347133': '', name: 'arrowRight', size: 'sm' })} />
                          ) : (
                            <span data-s-64d347133="" className="btn-spinner" aria-hidden="true" />
                          )}
                        </button>
                      }
                    </div>
                  }
                </div>
              }
            </form>
          }
        </div>
      }
      {$.previewItem ? (
        <div
          {...ui.dom({
            'data-s-64d347133': '',
            className: 'lightbox',
            onClick: ui.event(['self'], () => {
              $.previewItem = null
            }),
          })}
        >
          {
            <LiquidButton
              {...ui.props({
                'data-s-64d347133': '',
                variant: 'ghost',
                className: 'lightbox__close',
                type: 'button',
                onClick: () => {
                  $.previewItem = null
                },
              })}
            >
              {<Icon {...ui.props({ 'data-s-64d347133': '', name: 'x', size: 'sm' })} />}
            </LiquidButton>
          }
          {<img {...ui.dom({ 'data-s-64d347133': '', src: $.previewItem.src, alt: $.previewItem.prompt })} />}
          {<p data-s-64d347133="">{ui.text($.previewItem.prompt)}</p>}
        </div>
      ) : null}
      {
        <BaseDialog
          {...ui.props({
            'data-s-64d347133': '',
            show: $.settingsOpen,
            title: $.t('imageWorkbench.settings'),
            width: 'normal',
            closeOnClickOutside: true,
            onClose: () => {
              $.settingsOpen = false
            },
          })}
        >
          {
            <div data-s-64d347133="" className="settings-tabs" role="tablist">
              {
                <button
                  {...ui.dom({
                    'data-s-64d347133': '',
                    type: 'button',
                    role: 'tab',
                    'aria-selected': $.settingsTab === 'connection',
                    className: {
                      active: $.settingsTab === 'connection',
                    },
                    onClick: () => {
                      $.settingsTab = 'connection'
                    },
                  })}
                >
                  {ui.text($.t('imageWorkbench.connection'))}
                </button>
              }
              {
                <button
                  {...ui.dom({
                    'data-s-64d347133': '',
                    type: 'button',
                    role: 'tab',
                    'aria-selected': $.settingsTab === 'preferences',
                    className: {
                      active: $.settingsTab === 'preferences',
                    },
                    onClick: () => {
                      $.settingsTab = 'preferences'
                    },
                  })}
                >
                  {ui.text($.t('imageWorkbench.preferences'))}
                </button>
              }
              {
                <button
                  {...ui.dom({
                    'data-s-64d347133': '',
                    type: 'button',
                    role: 'tab',
                    'aria-selected': $.settingsTab === 'data',
                    className: {
                      active: $.settingsTab === 'data',
                    },
                    onClick: () => {
                      $.settingsTab = 'data'
                    },
                  })}
                >
                  {ui.text($.t('imageWorkbench.dataManagement'))}
                </button>
              }
            </div>
          }
          {$.settingsTab === 'connection' ? (
            <div data-s-64d347133="" className="settings-form">
              {
                <p data-s-64d347133="" className="settings-note">
                  {ui.text($.t('imageWorkbench.platformHint'))}
                </p>
              }
              {
                <div data-s-64d347133="" className="settings-step">
                  {<span data-s-64d347133="">{ui.text($.t('imageWorkbench.platform'))}</span>}
                  {
                    <div data-s-64d347133="" className="platform-picks">
                      {ui.list($.enabledAdapters, (item) => (
                        <LiquidButton
                          key={item.id}
                          {...ui.props({
                            'data-s-64d347133': '',
                            variant: 'ghost',
                            type: 'button',
                            className: {
                              active: $.activePlatform === item.id,
                            },
                            onClick: () => {
                              $.activePlatform = item.id
                            },
                          })}
                        >
                          {ui.text(item.label)}
                        </LiquidButton>
                      ))}
                    </div>
                  }
                </div>
              }
              {
                <label data-s-64d347133="">
                  {<span data-s-64d347133="">{ui.text($.t('imageWorkbench.apiKey'))}</span>}
                  {
                    <Select
                      {...ui.props({
                        'data-s-64d347133': '',
                        'data-testid': 'workbench-key-select',
                        options: $.keySelectOptions,
                        disabled: $.eligibleKeys.length === 0,
                        placeholder: $.eligibleKeys.length
                          ? $.t('imageWorkbench.apiKey')
                          : $.t('imageWorkbench.noKeys'),
                        modelValue: $.selectedKeyId,
                        onUpdateModelValue: ($next: any) => {
                          $.selectedKeyId = $next
                        },
                      })}
                    />
                  }
                </label>
              }
              {
                <label data-s-64d347133="">
                  {<span data-s-64d347133="">{ui.text($.t('imageWorkbench.model'))}</span>}
                  {
                    <Select
                      {...ui.props({
                        'data-s-64d347133': '',
                        'data-testid': 'workbench-model-select',
                        options: $.modelSelectOptions,
                        disabled: $.loadingModels || $.models.length === 0,
                        placeholder: $.modelSelectPlaceholder,
                        modelValue: $.selectedModel,
                        onUpdateModelValue: ($next: any) => {
                          $.selectedModel = $next
                        },
                      })}
                    />
                  }
                </label>
              }
              {$.modelsError ? (
                <p data-s-64d347133="" role="alert">
                  {ui.text($.modelsError)}
                </p>
              ) : null}
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-64d347133': '',
                    variant: 'ghost',
                    className: 'primary-button',
                    type: 'button',
                    onClick: $.saveConnection,
                  })}
                >
                  {ui.text($.t('common.save'))}
                </LiquidButton>
              }
            </div>
          ) : $.settingsTab === 'preferences' ? (
            <div data-s-64d347133="" className="settings-form">
              {
                <div data-s-64d347133="" className="settings-step">
                  {<span data-s-64d347133="">{ui.text($.t('imageWorkbench.size'))}</span>}
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-64d347133': '',
                        variant: 'ghost',
                        className: 'param-field param-field--button',
                        type: 'button',
                        onClick: () => {
                          $.openSizePicker('preferences')
                        },
                      })}
                    >
                      {
                        <span data-s-64d347133="" className="param-field__value">
                          {ui.text($.preferences.size || 'auto')}
                        </span>
                      }
                    </LiquidButton>
                  }
                </div>
              }
              {
                <label data-s-64d347133="">
                  {<span data-s-64d347133="">{ui.text($.t('imageWorkbench.quality'))}</span>}
                  {
                    <Select
                      {...ui.props({
                        'data-s-64d347133': '',
                        options: $.qualityOptions,
                        searchable: false,
                        onUpdateModelValue: ui.chain(
                          ($next: any) => {
                            $.preferences.quality = $next
                          },
                          ($event: any) => {
                            $.params.quality = String($event)
                          },
                        ),
                        modelValue: $.preferences.quality,
                      })}
                    />
                  }
                </label>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-64d347133': '',
                    variant: 'ghost',
                    className: 'primary-button',
                    type: 'button',
                    onClick: $.savePreferences,
                  })}
                >
                  {ui.text($.t('common.save'))}
                </LiquidButton>
              }
            </div>
          ) : (
            <div data-s-64d347133="" className="settings-form">
              {
                <p data-s-64d347133="" className="settings-note">
                  {ui.text($.t('imageWorkbench.dataManagement'))}
                </p>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-64d347133': '',
                    variant: 'ghost',
                    className: 'secondary-button',
                    type: 'button',
                    onClick: $.exportData,
                  })}
                >
                  {<Icon {...ui.props({ 'data-s-64d347133': '', name: 'download', size: 'sm' })} />}
                  {ui.text($.t('imageWorkbench.exportData'))}
                </LiquidButton>
              }
              {
                <label data-s-64d347133="" className="secondary-button">
                  {<Icon {...ui.props({ 'data-s-64d347133': '', name: 'upload', size: 'sm' })} />}
                  {ui.text($.t('imageWorkbench.importData'))}{' '}
                  {
                    <input
                      {...ui.dom({
                        'data-s-64d347133': '',
                        type: 'file',
                        accept: 'application/json',
                        hidden: true,
                        onNativeChange: $.importData,
                      })}
                    />
                  }
                </label>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-64d347133': '',
                    variant: 'ghost',
                    className: 'danger-button',
                    type: 'button',
                    onClick: $.clearAllHistory,
                  })}
                >
                  {ui.text($.t('imageWorkbench.clearHistory'))}
                </LiquidButton>
              }
            </div>
          )}
        </BaseDialog>
      }
      {
        <SizePickerModal
          {...ui.props({
            'data-s-64d347133': '',
            show: $.sizePickerOpen,
            currentSize: $.sizePickerTarget === 'preferences' ? $.preferences.size : $.params.size,
            onSelect: $.onSizePicked,
            onClose: () => {
              $.sizePickerOpen = false
            },
          })}
        />
      }
      {
        <ManageCollectionsModal
          {...ui.props({
            'data-s-64d347133': '',
            show: $.manageCollectionsOpen,
            collections: $.favoriteCollections,
            defaultFavoriteCollectionId: $.defaultFavoriteCollectionId,
            onClose: () => {
              $.manageCollectionsOpen = false
            },
            onCreate: $.createCollection,
            onRename: $.renameCollection,
            onRemove: $.removeCollection,
            onSetDefault: $.setDefaultCollection,
          })}
        />
      }
      {
        <FavoritePickerModal
          {...ui.props({
            'data-s-64d347133': '',
            show: Boolean($.favoritePickerItem),
            collections: $.favoriteCollections,
            initialIds: $.favoritePickerInitialIds,
            onClose: () => {
              $.favoritePickerItem = null
            },
            onCreate: $.createCollection,
            onConfirm: $.saveFavoritePicker,
          })}
        />
      }
    </AppLayout>
  )
})
