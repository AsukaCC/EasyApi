import { LiquidCheckboxField } from '@/components/liquid'
import { useI18n } from '@/i18n'
import {
  OPENAI_IMAGE_SIZE_TIERS,
  normalizeOpenAIImageSizeTiers,
  type OpenAIImageSizeTier,
} from './openaiImageSizeTiers'

import * as ui from '@/ui/view'

export default ui.view(
  'OpenAIImageSizeTiersField',
  ['modelValue', 'disabled', 'hideLabel', 'testIdPrefix'],
  ['onUpdateModelValue'],
  ['disabled', 'hideLabel'],
  (ctx) => {
    const props = ctx.inputs<{
      disabled?: boolean
      hideLabel?: boolean
      testIdPrefix?: string
    }>()
    const model = ctx.model<OpenAIImageSizeTier[]>('modelValue', {
      default: () => [...OPENAI_IMAGE_SIZE_TIERS],
    })
    const { t } = useI18n()

    const isLastSelected = (tier: OpenAIImageSizeTier) => model.value.length === 1 && model.value[0] === tier

    const toggleTier = (tier: OpenAIImageSizeTier, event: Event) => {
      const input = event.target as HTMLInputElement
      if (!input.checked && isLastSelected(tier)) {
        input.checked = true
        return
      }
      const next = input.checked ? [...model.value, tier] : model.value.filter((item) => item !== tier)
      model.value = normalizeOpenAIImageSizeTiers(next)
    }

    const testId = (tier: OpenAIImageSizeTier) => `${props.testIdPrefix ?? 'openai-image-size-tier'}-${tier}`

    const $ = ui.bindings({ t, OPENAI_IMAGE_SIZE_TIERS, isLastSelected, testId, model, toggleTier })
    return () => (
      <div>
        {!ctx.props.hideLabel ? (
          <label className="input-label mb-2 block">
            {ui.text($.t('admin.accounts.openai.imageSizeTiers'))}
          </label>
        ) : null}
        {
          <div className="grid grid-cols-3 gap-2">
            {ui.list($.OPENAI_IMAGE_SIZE_TIERS, (tier) => (
              <label
                key={tier}
                {...ui.dom({
                  className: [
                    'flex items-center gap-2 rounded-lg border border-gray-200 px-3 py-2 text-sm dark:border-dark-600',
                    ctx.props.disabled ? 'cursor-not-allowed' : 'cursor-pointer',
                  ],
                  title: $.isLastSelected(tier)
                    ? $.t('admin.accounts.openai.imageSizeTiersAtLeastOne')
                    : undefined,
                })}
              >
                {
                  <LiquidCheckboxField
                    {...ui.props({
                      type: 'checkbox',
                      className:
                        'rounded border-gray-300 text-primary-600 focus:ring-primary-500 dark:border-dark-500',
                      'data-testid': $.testId(tier),
                      checked: $.model.includes(tier),
                      disabled: ctx.props.disabled,
                      onNativeChange: ($event: any) => {
                        $.toggleTier(tier, $event)
                      },
                    })}
                  />
                }
                {<span className="text-gray-700 dark:text-gray-200">{ui.text(tier)}</span>}
              </label>
            ))}
          </div>
        }
        {<p className="input-hint">{ui.text($.t('admin.accounts.openai.imageSizeTiersDesc'))}</p>}
      </div>
    )
  },
)
