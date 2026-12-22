import { LiquidButton, LiquidInput } from '@/components/liquid'
import { ref, computed, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import './AmountInput.css'

import * as ui from '@/ui/view'

export default ui.view(
  'AmountInput',
  ['amounts', 'modelValue', 'min', 'max'],
  ['onUpdateModelValue'],
  [],
  (ctx) => {
    const props = ctx.defaults<{
      amounts?: number[]
      modelValue: number | null
      min?: number
      max?: number
    }>({
      amounts: () => [10, 20, 50, 100, 200, 500, 1000, 2000, 5000],
      min: 0,
      max: 0,
    })

    const emit = ctx.events<{
      'update:modelValue': [value: number | null]
    }>()

    const { t } = useI18n()

    const customText = ref('')

    // 0 = no limit
    const filteredAmounts = computed(() =>
      props.amounts.filter((a) => (props.min <= 0 || a >= props.min) && (props.max <= 0 || a <= props.max)),
    )

    const placeholderText = computed(() => {
      if (props.min > 0 && props.max > 0) return `${props.min} - ${props.max}`
      if (props.min > 0) return `≥ ${props.min}`
      if (props.max > 0) return `≤ ${props.max}`
      return t('payment.enterAmount')
    })

    const AMOUNT_PATTERN = /^\d*(\.\d{0,2})?$/

    function selectAmount(amt: number) {
      customText.value = String(amt)
      emit('update:modelValue', amt)
    }

    function handleInput(e: Event) {
      const val = (e.target as HTMLInputElement).value
      if (!AMOUNT_PATTERN.test(val)) return
      customText.value = val
      if (val === '') {
        emit('update:modelValue', null)
        return
      }
      const num = parseFloat(val)
      if (!isNaN(num) && num > 0) {
        emit('update:modelValue', num)
      } else {
        emit('update:modelValue', null)
      }
    }

    watch(
      () => props.modelValue,
      (v) => {
        if (v !== null && String(v) !== customText.value) {
          customText.value = String(v)
        }
      },
      { immediate: true },
    )

    const $ = ui.bindings({ t, filteredAmounts, selectAmount, customText, placeholderText, handleInput })
    return () => (
      <div data-s-e3387ad29="" className="components-payment-amount-input__panel amount-input-root">
        {
          <div data-s-e3387ad29="">
            {
              <label
                data-s-e3387ad29=""
                className="components-payment-amount-input__label amount-input-label"
              >
                {ui.text($.t('payment.quickAmounts'))}
              </label>
            }
            {
              <div data-s-e3387ad29="" className="components-payment-amount-input__panel-2 amount-input-grid">
                {ui.list($.filteredAmounts, (amt) => (
                  <LiquidButton
                    key={amt}
                    {...ui.props({
                      'data-s-e3387ad29': '',
                      variant: 'ghost',
                      type: 'button',
                      className: [
                        'components-payment-amount-input__action amount-btn',
                        ctx.props.modelValue === amt
                          ? 'components-payment-amount-input__action-2 amount-btn--active'
                          : 'components-payment-amount-input__action-3',
                      ],
                      onClick: () => {
                        $.selectAmount(amt)
                      },
                    })}
                  >
                    {' ¥'}
                    {ui.text(amt)}
                  </LiquidButton>
                ))}
              </div>
            }
          </div>
        }
        {
          <div data-s-e3387ad29="">
            {
              <label
                data-s-e3387ad29=""
                className="components-payment-amount-input__label amount-input-label"
              >
                {ui.text($.t('payment.customAmount'))}
              </label>
            }
            {
              <div
                data-s-e3387ad29=""
                className="components-payment-amount-input__panel-3 amount-custom-wrap"
              >
                {
                  <span
                    data-s-e3387ad29=""
                    className="components-payment-amount-input__text amount-custom-symbol"
                  >
                    {' ¥ '}
                  </span>
                }
                {
                  <LiquidInput
                    {...ui.dom({
                      'data-s-e3387ad29': '',
                      type: 'text',
                      inputMode: 'decimal',
                      value: $.customText,
                      placeholder: $.placeholderText,
                      className: 'components-payment-amount-input__field amount-custom-field input',
                      onInput: $.handleInput,
                    })}
                  />
                }
              </div>
            }
          </div>
        }
      </div>
    )
  },
)
