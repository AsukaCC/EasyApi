import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import {
  RATIO_PRESETS,
  SIZE_TIERS,
  calculateImageSize,
  findPresetForSize,
  imageBillingTier,
  normalizeImageSize,
  parseRatio,
  parseSize,
  ratioOrientation,
  type SizeMode,
  type SizeTier,
} from './size'
import './SizePickerModal.css'

import * as ui from '@/ui/view'

export default ui.view(
  'SizePickerModal',
  ['show', 'currentSize'],
  ['onSelect', 'onClose'],
  ['show'],
  (ctx) => {
    const props = ctx.inputs<{
      show: boolean
      currentSize: string
    }>()

    const emit = ctx.events<{
      select: [size: string]
      close: []
    }>()

    const { t } = useI18n()
    const modes = computed(() => [
      { id: 'auto' as const, label: t('imageWorkbench.sizeModeAuto') },
      { id: 'ratio' as const, label: t('imageWorkbench.sizeModeRatio') },
      { id: 'resolution' as const, label: t('imageWorkbench.sizeModeCustom') },
    ])

    const mode = ref<SizeMode>('auto')
    const tier = ref<SizeTier>('1K')
    const ratio = ref('1:1')
    const customRatio = ref('16:9')
    const customW = ref('1024')
    const customH = ref('1024')

    const activeRatio = computed(() => (ratio.value === 'custom' ? customRatio.value : ratio.value))
    const parsedCustomRatio = computed(() => parseRatio(customRatio.value))
    const customRatioValid = computed(() => ratio.value !== 'custom' || Boolean(parsedCustomRatio.value))
    const customRatioClamped = computed(() => {
      if (ratio.value !== 'custom' || !parsedCustomRatio.value) return false
      const { width, height } = parsedCustomRatio.value
      return Math.max(width, height) / Math.min(width, height) > 3
    })

    const previewSize = computed(() => {
      if (mode.value === 'auto') return 'auto'
      if (mode.value === 'ratio') {
        const size = calculateImageSize(tier.value, activeRatio.value)
        return size ? normalizeImageSize(size) : ''
      }
      const width = Number.parseInt(customW.value, 10)
      const height = Number.parseInt(customH.value, 10)
      if (!Number.isFinite(width) || !Number.isFinite(height) || width <= 0 || height <= 0) return ''
      return normalizeImageSize(`${width}x${height}`)
    })

    const previewBillingTier = computed(() => imageBillingTier(previewSize.value))

    const isClamped = computed(() => {
      if (!previewSize.value || previewSize.value === 'auto') return false
      if (mode.value === 'ratio') {
        if (previewBillingTier.value !== tier.value) return true
        if (ratio.value === 'custom') return customRatioClamped.value
        return false
      }
      if (mode.value === 'resolution') {
        const width = Number.parseInt(customW.value, 10)
        const height = Number.parseInt(customH.value, 10)
        if (!Number.isFinite(width) || !Number.isFinite(height) || width <= 0 || height <= 0) return false
        return `${width}x${height}` !== previewSize.value
      }
      return false
    })

    function hydrate() {
      const preset = findPresetForSize(props.currentSize)
      const parsed = parseSize(props.currentSize)
      mode.value =
        !props.currentSize || props.currentSize === 'auto' ? 'auto' : preset ? 'ratio' : 'resolution'
      tier.value = preset?.tier ?? '1K'
      ratio.value = preset?.ratio ?? '1:1'
      customRatio.value = '16:9'
      customW.value = String(parsed?.width || 1024)
      customH.value = String(parsed?.height || 1024)
    }

    function applySize() {
      if (!previewSize.value) return
      emit('select', previewSize.value)
      emit('close')
    }

    watch(
      () => props.show,
      (open) => {
        if (open) hydrate()
      },
      { immediate: true },
    )

    const $ = ui.bindings({
      t,
      emit,
      previewSize,
      applySize,
      modes,
      mode,
      SIZE_TIERS,
      tier,
      RATIO_PRESETS,
      ratio,
      ratioOrientation,
      customRatioValid,
      customRatio,
      customW,
      customH,
      previewBillingTier,
      isClamped,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          'data-s-49e943011': '',
          show: ctx.props.show,
          title: $.t('imageWorkbench.sizePickerTitle'),
          width: 'normal',
          closeOnClickOutside: true,
          zIndex: 60,
          onClose: () => {
            $.emit('close')
          },
          slots: {
            footer: () => (
              <>
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-49e943011': '',
                      variant: 'outline',
                      type: 'button',
                      className: 'btn btn-secondary',
                      onClick: () => {
                        $.emit('close')
                      },
                    })}
                  >
                    {ui.text($.t('common.cancel'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-49e943011': '',
                      type: 'button',
                      className: 'btn btn-primary',
                      disabled: !$.previewSize,
                      onClick: $.applySize,
                    })}
                  >
                    {ui.text($.t('common.confirm'))}
                  </LiquidButton>
                }
              </>
            ),
          },
        })}
      >
        {
          <p data-s-49e943011="" className="input-hint size-picker__current">
            {ui.text(
              $.t('imageWorkbench.sizeCurrent', {
                size: ctx.props.currentSize || 'auto',
              }),
            )}
          </p>
        }
        {
          <div data-s-49e943011="" className="size-picker-tabs" role="tablist">
            {ui.list($.modes, (item) => (
              <button
                key={item.id}
                {...ui.dom({
                  'data-s-49e943011': '',
                  type: 'button',
                  role: 'tab',
                  className: {
                    active: $.mode === item.id,
                  },
                  'aria-selected': $.mode === item.id,
                  onClick: () => {
                    $.mode = item.id
                  },
                })}
              >
                {ui.text(item.label)}
              </button>
            ))}
          </div>
        }
        {$.mode === 'auto' ? (
          <div data-s-49e943011="" className="size-picker-note">
            {<strong data-s-49e943011="">{ui.text($.t('imageWorkbench.sizeAutoTitle'))}</strong>}
            {<p data-s-49e943011="">{ui.text($.t('imageWorkbench.sizeAutoHint'))}</p>}
            {<p data-s-49e943011="">{ui.text($.t('imageWorkbench.sizeAutoHint2'))}</p>}
          </div>
        ) : $.mode === 'ratio' ? (
          <div data-s-49e943011="" className="size-picker-form">
            {
              <div data-s-49e943011="">
                {
                  <span data-s-49e943011="" className="input-label">
                    {ui.text($.t('imageWorkbench.sizeBaseResolution'))}
                  </span>
                }
                {
                  <div data-s-49e943011="" className="size-picker-chips">
                    {ui.list($.SIZE_TIERS, (item) => (
                      <LiquidButton
                        key={item}
                        {...ui.props({
                          'data-s-49e943011': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'size-picker-chip',
                            {
                              active: $.tier === item,
                            },
                          ],
                          onClick: () => {
                            $.tier = item
                          },
                        })}
                      >
                        {ui.text(item)}
                      </LiquidButton>
                    ))}
                  </div>
                }
              </div>
            }
            {
              <div data-s-49e943011="">
                {
                  <span data-s-49e943011="" className="input-label">
                    {ui.text($.t('imageWorkbench.sizeImageRatio'))}
                  </span>
                }
                {
                  <div data-s-49e943011="" className="size-picker-chips">
                    {ui.list($.RATIO_PRESETS, (item) => (
                      <LiquidButton
                        key={item.value}
                        {...ui.props({
                          'data-s-49e943011': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'size-picker-chip',
                            {
                              active: $.ratio === item.value,
                            },
                          ],
                          onClick: () => {
                            $.ratio = item.value
                          },
                        })}
                      >
                        {
                          <span
                            {...ui.dom({
                              'data-s-49e943011': '',
                              className: ['ratio-shape', `ratio-shape--${$.ratioOrientation(item.value)}`],
                            })}
                          />
                        }{' '}
                        {ui.text(item.label)}
                      </LiquidButton>
                    ))}
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-49e943011': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'size-picker-chip',
                            {
                              active: $.ratio === 'custom',
                            },
                          ],
                          onClick: () => {
                            $.ratio = 'custom'
                          },
                        })}
                      >
                        {<span data-s-49e943011="" className="ratio-shape ratio-shape--custom" />}{' '}
                        {ui.text($.t('imageWorkbench.sizeCustomRatio'))}
                      </LiquidButton>
                    }
                  </div>
                }
              </div>
            }
            {$.ratio === 'custom' ? (
              <label data-s-49e943011="">
                {
                  <span data-s-49e943011="" className="input-label">
                    {ui.text($.t('imageWorkbench.sizeCustomRatioLabel'))}
                  </span>
                }
                {
                  <input
                    {...ui.dom(
                      {
                        'data-s-49e943011': '',
                        className: [
                          'input',
                          {
                            'input-error': !$.customRatioValid,
                          },
                        ],
                        placeholder: $.t('imageWorkbench.sizeCustomRatioPlaceholder'),
                      },
                      ui.control(
                        'input',
                        '',
                        $.customRatio,
                        ($next: any) => {
                          $.customRatio = $next
                        },
                        [],
                        undefined,
                      ),
                    )}
                  />
                }
              </label>
            ) : null}
          </div>
        ) : (
          <div data-s-49e943011="" className="size-picker-form">
            {
              <span data-s-49e943011="" className="input-label">
                {ui.text($.t('imageWorkbench.sizeCustomPixels'))}
              </span>
            }
            {
              <div data-s-49e943011="" className="size-picker-xy">
                {
                  <label data-s-49e943011="">
                    {
                      <span data-s-49e943011="" className="input-label">
                        {ui.text($.t('imageWorkbench.sizeWidth'))}
                      </span>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            'data-s-49e943011': '',
                            className: 'input',
                            inputMode: 'numeric',
                            placeholder: '1024',
                          },
                          ui.control(
                            'input',
                            '',
                            $.customW,
                            ($next: any) => {
                              $.customW = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                  </label>
                }
                {
                  <span data-s-49e943011="" className="size-picker-xy-sep" aria-hidden="true">
                    {'×'}
                  </span>
                }
                {
                  <label data-s-49e943011="">
                    {
                      <span data-s-49e943011="" className="input-label">
                        {ui.text($.t('imageWorkbench.sizeHeight'))}
                      </span>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            'data-s-49e943011': '',
                            className: 'input',
                            inputMode: 'numeric',
                            placeholder: '1024',
                          },
                          ui.control(
                            'input',
                            '',
                            $.customH,
                            ($next: any) => {
                              $.customH = $next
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
              <p data-s-49e943011="" className="input-hint">
                {ui.text($.t('imageWorkbench.sizeLimitHint'))}
              </p>
            }
          </div>
        )}
        {
          <div data-s-49e943011="" className="size-picker-preview">
            {
              <span data-s-49e943011="" className="input-label">
                {ui.text($.t('imageWorkbench.sizeWillUse'))}
              </span>
            }
            {
              <strong data-s-49e943011="">
                {ui.text($.previewSize || $.t('imageWorkbench.sizeInvalid'))}
              </strong>
            }
            {$.previewSize && $.previewSize !== 'auto' ? (
              <p data-s-49e943011="" className="input-hint">
                {ui.text(
                  $.t('imageWorkbench.sizeBillingTier', {
                    tier: $.previewBillingTier,
                  }),
                )}
              </p>
            ) : null}
            {$.isClamped ? (
              <p data-s-49e943011="" className="input-hint">
                {ui.text($.t('imageWorkbench.sizeClamped'))}
              </p>
            ) : null}
          </div>
        }
      </BaseDialog>
    )
  },
)
