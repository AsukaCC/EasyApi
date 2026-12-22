import { LiquidButton, buttonVariants } from '@/components/liquid'
import { ref, computed, onBeforeUnmount } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { sanitizeSvg } from '@/utils/sanitize'

import * as ui from '@/ui/view'

export default ui.view(
  'ImageUpload',
  ['modelValue', 'mode', 'size', 'uploadLabel', 'removeLabel', 'hint', 'maxSize'],
  ['onUpdateModelValue'],
  [],
  (ctx) => {
    const { t } = useI18n()

    const props = ctx.defaults<{
      modelValue: string
      mode?: 'image' | 'svg'
      size?: 'sm' | 'md'
      uploadLabel?: string
      removeLabel?: string
      hint?: string
      maxSize?: number // bytes
    }>({
      mode: 'image',
      size: 'md',
      uploadLabel: '',
      removeLabel: '',
      hint: '',
      maxSize: 300 * 1024,
    })

    const emit = ctx.events<{
      'update:modelValue': [value: string]
    }>()

    const error = ref('')
    let reader: FileReader | null = null

    onBeforeUnmount(() => reader?.abort())

    function removeImage() {
      reader?.abort()
      emit('update:modelValue', '')
    }

    const resolvedUploadLabel = computed(() => props.uploadLabel || t('common.upload'))
    const resolvedRemoveLabel = computed(() => props.removeLabel || t('common.remove'))

    const acceptTypes = computed(() => (props.mode === 'svg' ? '.svg' : 'image/*'))

    const sanitizedValue = computed(() => (props.mode === 'svg' ? sanitizeSvg(props.modelValue ?? '') : ''))

    const previewSizeClass = computed(() =>
      props.size === 'sm'
        ? 'components-common-image-upload__state'
        : 'components-common-image-upload__state-2',
    )
    const innerSizeClass = computed(() =>
      props.size === 'sm'
        ? 'components-common-image-upload__state-3'
        : 'components-common-image-upload__state-4',
    )
    const placeholderSizeClass = computed(() =>
      props.size === 'sm'
        ? 'components-common-image-upload__state-5'
        : 'components-common-image-upload__state-6',
    )

    function handleUpload(event: Event) {
      const input = event.target as HTMLInputElement
      const file = input.files?.[0]
      error.value = ''

      if (!file) return
      reader?.abort()

      if (props.maxSize && file.size > props.maxSize) {
        error.value = t('common.fileTooLargeKb', {
          size: (file.size / 1024).toFixed(1),
          max: (props.maxSize / 1024).toFixed(0),
        })
        input.value = ''
        return
      }

      reader = new FileReader()
      if (props.mode === 'svg') {
        reader.onload = (e) => {
          const text = e.target?.result as string
          if (text) emit('update:modelValue', text.trim())
        }
        reader.readAsText(file)
      } else {
        if (!file.type.startsWith('image/')) {
          error.value = t('common.selectImageFile')
          input.value = ''
          return
        }
        reader.onload = (e) => {
          emit('update:modelValue', e.target?.result as string)
        }
        reader.readAsDataURL(file)
      }

      reader.onerror = () => {
        error.value = t('common.fileReadFailed')
      }
      input.value = ''
    }

    const $ = ui.bindings({
      previewSizeClass,
      innerSizeClass,
      sanitizedValue,
      placeholderSizeClass,
      acceptTypes,
      handleUpload,
      resolvedUploadLabel,
      removeImage,
      resolvedRemoveLabel,
      error,
    })
    return () => (
      <div className="components-common-image-upload__panel">
        {
          <div className="components-common-image-upload__panel-2">
            {
              <div
                {...ui.dom({
                  className: [
                    'components-common-image-upload__panel-3',
                    [
                      $.previewSizeClass,
                      {
                        'components-common-image-upload__panel-6': !!ctx.props.modelValue,
                      },
                    ],
                  ],
                })}
              >
                {ctx.props.mode === 'svg' && ctx.props.modelValue ? (
                  <span
                    {...ui.dom({
                      className: ['components-common-image-upload__text', $.innerSizeClass],
                      dangerouslySetInnerHTML: { __html: $.sanitizedValue },
                    })}
                  />
                ) : ctx.props.mode === 'image' && ctx.props.modelValue ? (
                  <img
                    {...ui.dom({
                      src: ctx.props.modelValue,
                      alt: '',
                      className: 'components-common-image-upload__image',
                    })}
                  />
                ) : (
                  <svg
                    {...ui.dom({
                      className: ['components-common-image-upload__icon', $.placeholderSizeClass],
                      fill: 'none',
                      viewBox: '0 0 24 24',
                      stroke: 'currentColor',
                    })}
                  >
                    {
                      <path
                        {...ui.dom({
                          strokeLinecap: 'round',
                          strokeLinejoin: 'round',
                          strokeWidth: '1.5',
                          d: 'M4 16l4.586-4.586a2 2 0 012.828 0L16 16m-2-2l1.586-1.586a2 2 0 012.828 0L20 14m-6-6h.01M6 20h12a2 2 0 002-2V6a2 2 0 00-2-2H6a2 2 0 00-2 2v12a2 2 0 002 2z',
                        })}
                      />
                    }
                  </svg>
                )}
              </div>
            }
          </div>
        }
        {
          <div className="components-common-image-upload__panel-4">
            {
              <div className="components-common-image-upload__panel-5">
                {
                  <label className={buttonVariants({ variant: 'outline', size: 'sm', className: 'components-common-image-upload__label cursor-pointer' })}>
                    {
                      <input
                        {...ui.dom({
                          type: 'file',
                          accept: $.acceptTypes,
                          className: 'components-common-image-upload__field',
                          onNativeChange: $.handleUpload,
                        })}
                      />
                    }
                    {
                      <Icon
                        {...ui.props({
                          name: 'upload',
                          size: 'sm',
                          className: 'components-common-image-upload__icon-2',
                          strokeWidth: 2,
                        })}
                      />
                    }{' '}
                    {ui.text($.resolvedUploadLabel)}
                  </label>
                }
                {ctx.props.modelValue ? (
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      size: 'sm',
                      type: 'button',
                      className: 'components-common-image-upload__action',
                      onClick: $.removeImage,
                    })}
                  >
                    {
                      <Icon
                        {...ui.props({
                          name: 'trash',
                          size: 'sm',
                          className: 'components-common-image-upload__icon-2',
                          strokeWidth: 2,
                        })}
                      />
                    }{' '}
                    {ui.text($.resolvedRemoveLabel)}
                  </LiquidButton>
                ) : null}
              </div>
            }
            {ctx.props.hint ? (
              <p className="components-common-image-upload__description">{ui.text(ctx.props.hint)}</p>
            ) : null}
            {$.error ? (
              <p className="components-common-image-upload__description-2">{ui.text($.error)}</p>
            ) : null}
          </div>
        }
      </div>
    )
  },
)
