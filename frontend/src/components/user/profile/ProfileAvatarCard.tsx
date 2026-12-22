import { LiquidButton, buttonVariants } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { userAPI } from '@/api'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import type { User } from '@/types'
import { extractApiErrorMessage } from '@/utils/apiError'

import * as ui from '@/ui/view'

export default ui.view('ProfileAvatarCard', ['user', 'embedded'], [], [], (ctx) => {
  const props = ctx.defaults<{
    user: User | null
    embedded?: boolean
  }>({
    embedded: false,
  })

  const { t } = useI18n()
  const authStore = useAuthStore()
  const appStore = useAppStore()

  const targetAvatarUploadBytes = 20 * 1024
  const avatarScaleSteps = [1, 0.92, 0.84, 0.76, 0.68, 0.6, 0.52, 0.44, 0.36]
  const avatarQualitySteps = [0.92, 0.84, 0.76, 0.68, 0.6, 0.52, 0.44, 0.36]
  const avatarDraft = ref('')
  const avatarSaving = ref(false)

  const displayName = computed(
    () => props.user?.username?.trim() || props.user?.email?.trim() || t('profile.user'),
  )
  const avatarInitial = computed(() => displayName.value.charAt(0).toUpperCase() || 'U')
  const avatarPreviewUrl = computed(() => avatarDraft.value.trim() || props.user?.avatar_url?.trim() || '')

  watch(
    () => props.user?.avatar_url,
    () => {
      avatarDraft.value = ''
    },
  )

  function normalizeUploadedAvatar(value: string): string | null {
    const normalized = value.trim()
    if (!normalized) {
      return null
    }

    if (!/^data:image\/[a-zA-Z0-9.+-]+;base64,/i.test(normalized)) {
      appStore.showError(t('profile.avatar.uploadRequired'))
      return null
    }

    return normalized
  }

  function readFileAsDataURL(file: File): Promise<string> {
    return new Promise((resolve, reject) => {
      const reader = new FileReader()
      reader.onload = () => resolve(typeof reader.result === 'string' ? reader.result : '')
      reader.onerror = () => reject(reader.error ?? new Error('avatar_read_failed'))
      reader.readAsDataURL(file)
    })
  }

  function loadImage(dataURL: string): Promise<HTMLImageElement> {
    return new Promise((resolve, reject) => {
      const image = new Image()
      image.onload = () => resolve(image)
      image.onerror = () => reject(new Error(t('profile.avatar.readFailed')))
      image.src = dataURL
    })
  }

  function canvasToBlob(canvas: HTMLCanvasElement, type: string, quality: number): Promise<Blob> {
    return new Promise((resolve, reject) => {
      canvas.toBlob(
        (blob) => {
          if (!blob) {
            reject(new Error(t('profile.avatar.compressFailed')))
            return
          }
          resolve(blob)
        },
        type,
        quality,
      )
    })
  }

  async function compressAvatarFile(file: File): Promise<File> {
    const sourceDataURL = await readFileAsDataURL(file)
    const image = await loadImage(sourceDataURL)
    const canvas = document.createElement('canvas')
    const ctx = canvas.getContext('2d')
    if (!ctx) {
      throw new Error(t('profile.avatar.compressFailed'))
    }

    for (const scale of avatarScaleSteps) {
      const width = Math.max(1, Math.round(image.naturalWidth * scale))
      const height = Math.max(1, Math.round(image.naturalHeight * scale))
      canvas.width = width
      canvas.height = height
      ctx.clearRect(0, 0, width, height)
      ctx.drawImage(image, 0, 0, width, height)

      for (const quality of avatarQualitySteps) {
        const blob = await canvasToBlob(canvas, 'image/webp', quality)
        if (blob.size <= targetAvatarUploadBytes) {
          const fileName = file.name.replace(/\.[^.]+$/, '') || 'avatar'
          return new File([blob], `${fileName}.webp`, { type: 'image/webp' })
        }
      }
    }

    throw new Error(t('profile.avatar.compressTooLarge'))
  }

  async function prepareAvatarUpload(file: File): Promise<File> {
    if (!file.type.startsWith('image/')) {
      throw new Error(t('profile.avatar.invalidType'))
    }
    if (file.type === 'image/gif') {
      if (file.size > targetAvatarUploadBytes) {
        throw new Error(t('profile.avatar.gifTooLarge'))
      }
      return file
    }
    if (file.size <= targetAvatarUploadBytes) {
      return file
    }
    return compressAvatarFile(file)
  }

  async function handleAvatarFileChange(event: Event) {
    const input = event.target as HTMLInputElement | null
    const file = input?.files?.[0]
    if (input) {
      input.value = ''
    }
    if (!file) {
      return
    }

    try {
      const preparedFile = await prepareAvatarUpload(file)
      const dataURL = await readFileAsDataURL(preparedFile)
      const normalized = normalizeUploadedAvatar(dataURL)
      if (!normalized) {
        return
      }
      avatarDraft.value = normalized
    } catch (error: unknown) {
      appStore.showError(extractApiErrorMessage(error, t('common.error')))
    }
  }

  async function handleAvatarSave() {
    const normalized = normalizeUploadedAvatar(avatarDraft.value)
    if (!normalized) {
      return
    }

    avatarSaving.value = true
    try {
      const updated = await userAPI.updateProfile({ avatar_url: normalized })
      authStore.user = updated
      avatarDraft.value = updated.avatar_url?.trim() || ''
      appStore.showSuccess(t('profile.avatar.saveSuccess'))
    } catch (error: unknown) {
      appStore.showError(extractApiErrorMessage(error, t('common.error')))
    } finally {
      avatarSaving.value = false
    }
  }

  async function handleAvatarDelete() {
    if (avatarSaving.value) {
      return
    }
    if (!avatarDraft.value.trim() && !props.user?.avatar_url?.trim()) {
      appStore.showError(t('profile.avatar.emptyDeleteHint'))
      return
    }

    avatarSaving.value = true
    try {
      const updated = await userAPI.updateProfile({ avatar_url: '' })
      authStore.user = updated
      avatarDraft.value = ''
      appStore.showSuccess(t('profile.avatar.deleteSuccess'))
    } catch (error: unknown) {
      appStore.showError(extractApiErrorMessage(error, t('common.error')))
    } finally {
      avatarSaving.value = false
    }
  }

  const $ = ui.bindings({
    props,
    t,
    avatarPreviewUrl,
    displayName,
    avatarInitial,
    handleAvatarFileChange,
    avatarSaving,
    avatarDraft,
    handleAvatarSave,
    handleAvatarDelete,
  })
  return () => (
    <div
      {...ui.dom({
        className: $.props.embedded ? 'components-user-profile-profile-avatar-card__panel-4' : 'card',
      })}
    >
      {!$.props.embedded ? (
        <div className="components-user-profile-profile-avatar-card__panel">
          {
            <h2 className="components-user-profile-profile-avatar-card__heading">
              {ui.text($.t('profile.avatar.title'))}
            </h2>
          }
          {
            <p className="components-user-profile-profile-avatar-card__description">
              {ui.text($.t('profile.avatar.description'))}
            </p>
          }
        </div>
      ) : null}
      {
        <div
          {...ui.dom({
            className: $.props.embedded
              ? 'components-user-profile-profile-avatar-card__panel-5'
              : 'components-user-profile-profile-avatar-card__panel-6',
          })}
        >
          {
            <div
              {...ui.dom({
                className: $.props.embedded
                  ? 'components-user-profile-profile-avatar-card__panel-7'
                  : 'components-user-profile-profile-avatar-card__panel-8',
              })}
            >
              {$.avatarPreviewUrl ? (
                <img
                  {...ui.dom({
                    'data-testid': 'profile-avatar-preview',
                    src: $.avatarPreviewUrl,
                    alt: $.displayName,
                    className: 'components-user-profile-profile-avatar-card__image',
                  })}
                />
              ) : (
                <span>{ui.text($.avatarInitial)}</span>
              )}
            </div>
          }
          {
            <div
              {...ui.dom({
                className: $.props.embedded
                  ? 'components-user-profile-profile-avatar-card__panel-5'
                  : 'components-user-profile-profile-avatar-card__panel-9',
              })}
            >
              {
                <div className="components-user-profile-profile-avatar-card__panel-2">
                  {$.props.embedded ? (
                    <p className="components-user-profile-profile-avatar-card__description-2">
                      {ui.text($.t('profile.avatar.title'))}
                    </p>
                  ) : (
                    <p className="components-user-profile-profile-avatar-card__description-3">
                      {ui.text($.displayName)}
                    </p>
                  )}
                  {
                    <p className="components-user-profile-profile-avatar-card__description-4">
                      {ui.text($.t('profile.avatar.uploadHint'))}
                    </p>
                  }
                </div>
              }
              {
                <div className="components-user-profile-profile-avatar-card__panel-3">
                  {
                    <label className={buttonVariants({ variant: 'outline', size: 'sm', className: 'components-user-profile-profile-avatar-card__label cursor-pointer' })}>
                      {
                        <input
                          {...ui.dom({
                            'data-testid': 'profile-avatar-file-input',
                            type: 'file',
                            accept: 'image/*',
                            className: 'components-user-profile-profile-avatar-card__field',
                            onNativeChange: $.handleAvatarFileChange,
                          })}
                        />
                      }{' '}
                      {ui.text($.t('profile.avatar.uploadAction'))}
                    </label>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        size: 'sm',
                        'data-testid': 'profile-avatar-save',
                        type: 'button',
                        className: '',
                        disabled: $.avatarSaving || !$.avatarDraft,
                        onClick: $.handleAvatarSave,
                      })}
                    >
                      {ui.text($.t('common.save'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        size: 'sm',
                        'data-testid': 'profile-avatar-delete',
                        type: 'button',
                        className: '',
                        disabled: $.avatarSaving,
                        onClick: $.handleAvatarDelete,
                      })}
                    >
                      {ui.text($.t('common.delete'))}
                    </LiquidButton>
                  }
                </div>
              }
            </div>
          }
        </div>
      }
    </div>
  )
})
