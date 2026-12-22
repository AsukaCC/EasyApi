import { LiquidButton, LiquidInput, LiquidTextarea } from '@/components/liquid'
import { reactive, computed, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import HelpTooltip from '@/components/common/HelpTooltip'
import Select from '@/components/common/Select'
import type { SelectOption } from '@/components/common/Select'
import ToggleSwitch from './ToggleSwitch'
import type { ProviderInstance } from '@/types/payment'
import type { EasyPayCustomMethod, TypeOption } from './providerConfig'
import {
  PROVIDER_CONFIG_FIELDS,
  PROVIDER_SUPPORTED_TYPES,
  PROVIDER_CALLBACK_PATHS,
  WEBHOOK_PATHS,
  PAYMENT_MODE_QRCODE,
  PAYMENT_MODE_POPUP,
  PAYMENT_MODE_REDIRECT,
  STRIPE_SDK_API_VERSION,
  getAvailableTypes,
  extractBaseUrl,
  parseEasyPayCustomMethods,
  serializeEasyPayCustomMethods,
} from './providerConfig'

import * as ui from '@/ui/view'

export default ui.view(
  'PaymentProviderDialog',
  ['show', 'saving', 'editing', 'allKeyOptions', 'enabledKeyOptions', 'allPaymentTypes', 'redirectLabel'],
  ['onClose', 'onSave'],
  ['show', 'saving'],
  (ctx) => {
    /** Default payment_mode per provider key — "" means "no preference, use
     * provider's built-in default behavior". */
    function defaultPaymentMode(providerKey: string): string {
      if (providerKey === 'easypay') return PAYMENT_MODE_QRCODE
      return ''
    }

    /** Provider keys whose admin UI exposes a payment_mode selector.
     * Other providers always send payment_mode = ''. */
    function providerSupportsPaymentMode(providerKey: string): boolean {
      return providerKey === 'easypay' || providerKey === 'alipay'
    }

    /** Allowed payment_mode values per provider. Used to coerce DB values
     * from a different provider (or stale data) back to the default. */
    function isValidPaymentMode(providerKey: string, mode: string): boolean {
      if (providerKey === 'easypay') {
        return mode === PAYMENT_MODE_QRCODE || mode === PAYMENT_MODE_POPUP
      }
      if (providerKey === 'alipay') {
        return mode === '' || mode === PAYMENT_MODE_REDIRECT
      }
      return mode === ''
    }

    const props = ctx.inputs<{
      show: boolean
      saving: boolean
      editing: ProviderInstance | null
      allKeyOptions: TypeOption[]
      enabledKeyOptions: TypeOption[]
      allPaymentTypes: TypeOption[]
      redirectLabel: string
    }>()

    const emit = ctx.events<{
      close: []
      save: [
        payload: {
          provider_key: string
          name: string
          supported_types: string[]
          enabled: boolean
          payment_mode: string
          refund_enabled: boolean
          allow_user_refund: boolean
          config: Record<string, string>
          limits: string
        },
      ]
    }>()

    const { t } = useI18n()

    interface PaymentGuideItem {
      title: string
      open: string
      call: string
      fallback: string
    }

    interface PaymentGuide {
      summary: string
      items: PaymentGuideItem[]
      note?: string
    }

    // --- Form state ---
    const form = reactive({
      name: '',
      provider_key: 'easypay',
      supported_types: [] as string[],
      enabled: true,
      payment_mode: PAYMENT_MODE_QRCODE,
      refund_enabled: false,
      allow_user_refund: false,
    })
    const config = reactive<Record<string, string>>({})
    const limits = reactive<Record<string, Record<string, number>>>({})
    const notifyBaseUrl = ref('')
    const returnBaseUrl = ref('')
    const limitsExpanded = ref(false)
    const visibleFields = reactive<Record<string, boolean>>({})
    const easyPayCustomMethods = reactive<EasyPayCustomMethod[]>([])

    // --- Computed ---
    const defaultBaseUrl = typeof window !== 'undefined' ? window.location.origin : ''

    const providerWebhookHintMap: Record<string, string> = {
      stripe: 'admin.settings.payment.stripeWebhookHint',
      airwallex: 'admin.settings.payment.airwallexWebhookHint',
    }

    const providerWebhookUrl = computed(() => {
      const path = WEBHOOK_PATHS[form.provider_key]
      return providerWebhookHintMap[form.provider_key] && path ? defaultBaseUrl + path : ''
    })

    const providerWebhookHint = computed(
      () => providerWebhookHintMap[form.provider_key] || 'admin.settings.payment.stripeWebhookHint',
    )

    const callbackPaths = computed(() => PROVIDER_CALLBACK_PATHS[form.provider_key] || null)

    const supportsPaymentMode = computed(() => providerSupportsPaymentMode(form.provider_key))

    const paymentModeOptions = computed(() => {
      if (form.provider_key === 'alipay') {
        // For Alipay official: "" = default (precreate → page.pay fallback);
        // "redirect" = always open the Alipay checkout page in a new tab.
        return [
          { value: '', label: t('admin.settings.payment.modeQRCode') },
          { value: PAYMENT_MODE_REDIRECT, label: t('admin.settings.payment.modeRedirect') },
        ]
      }
      return [
        { value: PAYMENT_MODE_QRCODE, label: t('admin.settings.payment.modeQRCode') },
        { value: PAYMENT_MODE_POPUP, label: t('admin.settings.payment.modePopup') },
      ]
    })

    const availableTypes = computed(() => {
      const base = getAvailableTypes(form.provider_key, props.allPaymentTypes, props.redirectLabel)
      if (form.provider_key === 'easypay') {
        for (const method of normalizedEasyPayCustomMethods()) {
          if (!base.some((opt) => opt.value === method.type)) {
            base.push({
              value: method.type,
              label: method.displayName || method.type,
            })
          }
        }
      }
      // Resolve i18n labels for types not in allPaymentTypes (e.g. card, link inside stripe)
      return base.map((opt) =>
        opt.label === opt.value ? { ...opt, label: t(`payment.methods.${opt.value}`, opt.value) } : opt,
      )
    })

    const resolvedFields = computed(() => {
      const fields = PROVIDER_CONFIG_FIELDS[form.provider_key] || []
      return fields.map((f) => ({
        ...f,
        label: f.label || t(`admin.settings.payment.field_${f.key}`),
      }))
    })

    const paymentGuide = computed<PaymentGuide | null>(() => {
      if (form.provider_key === 'alipay') {
        return {
          summary: t('admin.settings.payment.alipayGuideSummary'),
          items: [
            {
              title: t('admin.settings.payment.alipayGuideFaceToFaceTitle'),
              open: t('admin.settings.payment.alipayGuideFaceToFaceOpen'),
              call: t('admin.settings.payment.alipayGuideFaceToFaceCall'),
              fallback: t('admin.settings.payment.alipayGuideFaceToFaceFallback'),
            },
            {
              title: t('admin.settings.payment.alipayGuidePagePayTitle'),
              open: t('admin.settings.payment.alipayGuidePagePayOpen'),
              call: t('admin.settings.payment.alipayGuidePagePayCall'),
              fallback: t('admin.settings.payment.alipayGuidePagePayFallback'),
            },
            {
              title: t('admin.settings.payment.alipayGuideWapTitle'),
              open: t('admin.settings.payment.alipayGuideWapOpen'),
              call: t('admin.settings.payment.alipayGuideWapCall'),
              fallback: t('admin.settings.payment.alipayGuideWapFallback'),
            },
          ],
        }
      }

      if (form.provider_key === 'wxpay') {
        return {
          summary: t('admin.settings.payment.wxpayGuideSummary'),
          note: t('admin.settings.payment.wxpayGuideNote'),
          items: [
            {
              title: t('admin.settings.payment.wxpayGuideNativeTitle'),
              open: t('admin.settings.payment.wxpayGuideNativeOpen'),
              call: t('admin.settings.payment.wxpayGuideNativeCall'),
              fallback: t('admin.settings.payment.wxpayGuideNativeFallback'),
            },
            {
              title: t('admin.settings.payment.wxpayGuideJsapiTitle'),
              open: t('admin.settings.payment.wxpayGuideJsapiOpen'),
              call: t('admin.settings.payment.wxpayGuideJsapiCall'),
              fallback: t('admin.settings.payment.wxpayGuideJsapiFallback'),
            },
            {
              title: t('admin.settings.payment.wxpayGuideH5Title'),
              open: t('admin.settings.payment.wxpayGuideH5Open'),
              call: t('admin.settings.payment.wxpayGuideH5Call'),
              fallback: t('admin.settings.payment.wxpayGuideH5Fallback'),
            },
          ],
        }
      }

      if (form.provider_key === 'airwallex') {
        return {
          summary: t('admin.settings.payment.airwallexGuideSummary'),
          note: t('admin.settings.payment.airwallexGuideNote'),
          items: [],
        }
      }

      return null
    })

    const limitableTypes = computed(() => {
      // Stripe: single "stripe" entry (one set of shared limits)
      if (form.provider_key === 'stripe') {
        return [{ value: 'stripe', label: 'Stripe' }]
      }
      const selected = form.supported_types.filter((t) => t !== 'easypay')
      return selected.map((v) => {
        const found = props.allPaymentTypes.find((pt) => pt.value === v)
        return found || { value: v, label: v }
      })
    })

    // --- Methods ---
    function isTypeSelected(type: string): boolean {
      return form.supported_types.includes(type)
    }

    function toggleType(type: string) {
      if (form.supported_types.includes(type)) {
        form.supported_types = form.supported_types.filter((t) => t !== type)
      } else {
        form.supported_types = [...form.supported_types, type]
      }
    }

    function normalizedEasyPayCustomMethods(): EasyPayCustomMethod[] {
      return easyPayCustomMethods
        .map((method) => ({
          type: normalizeEasyPayCustomMethodCode(method.type),
          upstreamType: normalizeEasyPayCustomMethodCode(method.upstreamType),
          displayName: method.displayName.trim(),
        }))
        .filter((method) => method.type || method.upstreamType || method.displayName)
    }

    function normalizeEasyPayCustomMethodCode(value: string): string {
      return value.trim().toLowerCase()
    }

    function addEasyPayCustomMethod() {
      easyPayCustomMethods.push({ type: '', upstreamType: '', displayName: '' })
    }

    function removeEasyPayCustomMethod(index: number) {
      easyPayCustomMethods.splice(index, 1)
    }

    function onKeyChange() {
      form.supported_types = [...(PROVIDER_SUPPORTED_TYPES[form.provider_key] || [])]
      form.payment_mode = defaultPaymentMode(form.provider_key)
      clearConfig()
      applyDefaults()
    }

    function clearConfig() {
      Object.keys(config).forEach((k) => delete config[k])
      Object.keys(limits).forEach((k) => delete limits[k])
      Object.keys(visibleFields).forEach((k) => delete visibleFields[k])
      notifyBaseUrl.value = ''
      returnBaseUrl.value = ''
      limitsExpanded.value = false
      easyPayCustomMethods.splice(0, easyPayCustomMethods.length)
    }

    function applyDefaults() {
      for (const f of PROVIDER_CONFIG_FIELDS[form.provider_key] || []) {
        if (f.defaultValue && !config[f.key]) config[f.key] = f.defaultValue
      }
    }

    function getLimitVal(paymentType: string, field: string): string {
      const val = limits[paymentType]?.[field]
      return val && val > 0 ? String(val) : ''
    }

    /** Returns true if any limit field for this payment type has a value */
    function hasAnyLimit(paymentType: string): boolean {
      const l = limits[paymentType]
      if (!l) return false
      return l.singleMin > 0 || l.singleMax > 0 || l.dailyLimit > 0
    }

    /** Dynamic placeholder: "不限制" if sibling has value, "使用全局配置" if all empty */
    function limitPlaceholder(paymentType: string): string {
      return hasAnyLimit(paymentType)
        ? t('admin.settings.payment.limitsNoLimit')
        : t('admin.settings.payment.limitsUseGlobal')
    }

    function setLimitVal(paymentType: string, field: string, val: string) {
      if (!limits[paymentType]) limits[paymentType] = {}
      const num = Number(val)
      // Empty → clear the field (use global); reject ≤0
      if (val === '' || isNaN(num)) {
        delete limits[paymentType][field]
        return
      }
      if (num <= 0) return
      limits[paymentType][field] = num
    }

    function serializeLimits(): string {
      const result: Record<string, Record<string, number>> = {}
      for (const [pt, fields] of Object.entries(limits)) {
        const clean: Record<string, number> = {}
        for (const [k, v] of Object.entries(fields)) {
          if (v > 0) clean[k] = v
        }
        if (Object.keys(clean).length > 0) result[pt] = clean
      }
      return Object.keys(result).length > 0 ? JSON.stringify(result) : ''
    }

    function handleSave() {
      // Validate required fields
      if (!form.name.trim()) {
        emitValidationError(t('admin.settings.payment.validationNameRequired'))
        return
      }
      if (form.provider_key === 'easypay') {
        const validationError = validateEasyPayCustomMethods()
        if (validationError) {
          emitValidationError(validationError)
          return
        }
        syncEasyPayCustomMethods()
      }
      // Validate required config fields — all non-optional fields must be filled.
      // In edit mode, sensitive fields may be left blank to preserve the stored
      // value (backend merges blanks by preserving the existing secret).
      for (const f of PROVIDER_CONFIG_FIELDS[form.provider_key] || []) {
        if (f.optional) continue
        if (props.editing && f.sensitive) continue
        const val = (config[f.key] || '').trim()
        if (!val) {
          const label = f.label || t(`admin.settings.payment.field_${f.key}`)
          emitValidationError(t('admin.settings.payment.validationFieldRequired', { field: label }))
          return
        }
      }

      const clearableConfigKeys = new Set(
        (PROVIDER_CONFIG_FIELDS[form.provider_key] || [])
          .filter((field) => field.clearable)
          .map((field) => field.key),
      )
      const filteredConfig: Record<string, string> = {}
      for (const [k, v] of Object.entries(config)) {
        if (!v || !v.trim()) {
          if (clearableConfigKeys.has(k)) {
            filteredConfig[k] = ''
          }
          continue
        }
        filteredConfig[k] = v
      }
      if (form.provider_key === 'easypay') {
        filteredConfig.customMethods = serializeEasyPayCustomMethods(normalizedEasyPayCustomMethods())
      }

      // Inject computed callback URLs (each URL = independent base + fixed path)
      // If base URL is empty, auto-fill with current domain
      const paths = PROVIDER_CALLBACK_PATHS[form.provider_key]
      if (paths) {
        const notifyBase = (notifyBaseUrl.value.trim() || defaultBaseUrl).replace(/\/+$/, '')
        const returnBase = (returnBaseUrl.value.trim() || defaultBaseUrl).replace(/\/+$/, '')
        notifyBaseUrl.value = notifyBase
        returnBaseUrl.value = returnBase
        if (paths.notifyUrl) filteredConfig['notifyUrl'] = notifyBase + paths.notifyUrl
        if (paths.returnUrl) filteredConfig['returnUrl'] = returnBase + paths.returnUrl
      }

      emit('save', {
        provider_key: form.provider_key,
        name: form.name,
        supported_types: form.supported_types,
        enabled: form.enabled,
        payment_mode: supportsPaymentMode.value ? form.payment_mode : '',
        refund_enabled: form.refund_enabled,
        allow_user_refund: form.refund_enabled ? form.allow_user_refund : false,
        config: filteredConfig,
        limits: serializeLimits(),
      })
    }

    function syncEasyPayCustomMethods(): string[] {
      if (form.provider_key !== 'easypay') return []
      const baseTypes = new Set(PROVIDER_SUPPORTED_TYPES.easypay || [])
      const customTypes: string[] = []
      const seen = new Set<string>()
      for (const method of normalizedEasyPayCustomMethods()) {
        if (!method.type || !method.upstreamType) continue
        if (seen.has(method.type)) continue
        seen.add(method.type)
        customTypes.push(method.type)
      }
      form.supported_types = form.supported_types
        .map((type) => normalizeEasyPayCustomMethodCode(type))
        .filter((type) => baseTypes.has(type) || customTypes.includes(type))
      for (const customType of customTypes) {
        if (!form.supported_types.includes(customType)) {
          form.supported_types.push(customType)
        }
      }
      return customTypes
    }

    function validateEasyPayCustomMethods(): string | null {
      const seen = new Set<string>()
      for (const method of normalizedEasyPayCustomMethods()) {
        const hasAnyValue = Boolean(method.type || method.upstreamType || method.displayName)
        if (!hasAnyValue) continue
        if (!method.type || !method.upstreamType) {
          return t('admin.settings.payment.validationEasyPayCustomMethodRequired')
        }
        if (!/^[a-z0-9_-]+$/.test(method.type)) {
          return t('admin.settings.payment.validationEasyPayCustomMethodTypeInvalid')
        }
        if (!/^[a-z0-9_.-]+$/.test(method.upstreamType)) {
          return t('admin.settings.payment.validationEasyPayCustomMethodUpstreamTypeInvalid')
        }
        if ((PROVIDER_SUPPORTED_TYPES.easypay || []).includes(method.type)) {
          return t('admin.settings.payment.validationEasyPayCustomMethodReserved')
        }
        if (method.type.startsWith('alipay') || method.type.startsWith('wxpay')) {
          return t('admin.settings.payment.validationEasyPayCustomMethodPrefixReserved')
        }
        if (seen.has(method.type)) {
          return t('admin.settings.payment.validationEasyPayCustomMethodDuplicate')
        }
        seen.add(method.type)
      }
      return null
    }

    function emitValidationError(msg: string) {
      // Use a custom event or inject appStore — for now use window alert fallback
      // The parent handles this via the save event validation
      import('@/stores').then((m) => m.useAppStore().showError(msg))
    }

    // --- Public API for parent to call ---
    function reset(defaultKey: string) {
      form.name = ''
      form.provider_key = defaultKey
      form.supported_types = [...(PROVIDER_SUPPORTED_TYPES[defaultKey] || [])]
      form.enabled = true
      form.payment_mode = defaultPaymentMode(defaultKey)
      form.refund_enabled = false
      form.allow_user_refund = false
      clearConfig()
      applyDefaults()
    }

    function loadProvider(provider: ProviderInstance) {
      form.name = provider.name
      form.provider_key = provider.provider_key
      form.supported_types = Array.isArray(provider.supported_types) ? [...provider.supported_types] : []
      form.enabled = provider.enabled
      // Coerce to a valid value for this provider. Guards against stale data
      // (e.g. "popup" written by an older client) showing up as an unselected
      // button in the dialog.
      form.payment_mode = isValidPaymentMode(provider.provider_key, provider.payment_mode || '')
        ? provider.payment_mode || ''
        : defaultPaymentMode(provider.provider_key)
      form.refund_enabled = provider.refund_enabled
      form.allow_user_refund = provider.allow_user_refund
      clearConfig()
      // Pre-fill config from API response. Backend omits sensitive fields entirely,
      // so those inputs stay blank — submitting blank preserves the stored secret.
      if (provider.config) {
        for (const [k, v] of Object.entries(provider.config)) {
          // Skip notifyUrl/returnUrl — they are derived from callbackBaseUrl
          if (k === 'notifyUrl' || k === 'returnUrl') continue
          if (k === 'customMethods' && provider.provider_key === 'easypay') {
            easyPayCustomMethods.push(...parseEasyPayCustomMethods(v))
            continue
          }
          config[k] = v
        }
        // Extract base URLs from existing callback URLs
        const paths = PROVIDER_CALLBACK_PATHS[provider.provider_key]
        if (paths?.notifyUrl && provider.config['notifyUrl']) {
          notifyBaseUrl.value = extractBaseUrl(provider.config['notifyUrl'], paths.notifyUrl)
        }
        if (paths?.returnUrl && provider.config['returnUrl']) {
          returnBaseUrl.value = extractBaseUrl(provider.config['returnUrl'], paths.returnUrl)
        }
      }
      applyDefaults()
      // Parse existing limits
      if (provider.limits) {
        try {
          const parsed = JSON.parse(provider.limits)
          for (const [pt, fields] of Object.entries(parsed as Record<string, Record<string, number>>)) {
            limits[pt] = { ...fields }
          }
          limitsExpanded.value = Object.keys(limits).length > 0
        } catch {
          /* ignore */
        }
      }
    }

    const exposedHandle = ctx.expose({ reset, loadProvider })

    const $ = ui.bindings({
      t,
      emit,
      handleSave,
      form,
      onKeyChange,
      paymentModeOptions,
      supportsPaymentMode,
      availableTypes,
      toggleType,
      isTypeSelected,
      addEasyPayCustomMethod,
      easyPayCustomMethods,
      removeEasyPayCustomMethod,
      paymentGuide,
      resolvedFields,
      config,
      visibleFields,
      defaultBaseUrl,
      notifyBaseUrl,
      callbackPaths,
      returnBaseUrl,
      providerWebhookHint,
      providerWebhookUrl,
      STRIPE_SDK_API_VERSION,
      limitsExpanded,
      limitableTypes,
      getLimitVal,
      setLimitVal,
      limitPlaceholder,
    })
    return Object.assign(
      () => (
        <BaseDialog
          {...ui.props({
            show: ctx.props.show,
            title: ctx.props.editing
              ? $.t('admin.settings.payment.editProvider')
              : $.t('admin.settings.payment.createProvider'),
            width: 'wide',
            onClose: () => {
              $.emit('close')
            },
            slots: {
              footer: () => (
                <div className="components-payment-payment-provider-dialog__panel-21">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        onClick: () => {
                          $.emit('close')
                        },
                        className: '',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        type: 'submit',
                        form: 'provider-form',
                        disabled: ctx.props.saving,
                        className: '',
                      })}
                    >
                      {ui.text(ctx.props.saving ? $.t('common.saving') : $.t('common.save'))}
                    </LiquidButton>
                  }
                </div>
              ),
            },
          })}
        >
          {
            <form
              {...ui.dom({
                id: 'provider-form',
                onSubmit: ui.event(['prevent'], $.handleSave),
                className: 'components-payment-payment-provider-dialog__form',
              })}
            >
              {
                <div className="components-payment-payment-provider-dialog__panel">
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.settings.payment.providerName'))}{' '}
                          {<span className="components-payment-payment-provider-dialog__text">{'*'}</span>}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { type: 'text', className: 'input', required: true },
                            ui.control(
                              'input',
                              'text',
                              $.form.name,
                              ($next: any) => {
                                $.form.name = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.settings.payment.providerKey'))}{' '}
                          {<span className="components-payment-payment-provider-dialog__text">{'*'}</span>}
                        </label>
                      }
                      {
                        <Select
                          {...ui.props({
                            options: (!!ctx.props.editing
                              ? ctx.props.allKeyOptions
                              : ctx.props.enabledKeyOptions) as SelectOption[],
                            disabled: !!ctx.props.editing,
                            onChange: $.onKeyChange,
                            modelValue: $.form.provider_key,
                            onUpdateModelValue: ($next: any) => {
                              $.form.provider_key = $next
                            },
                          })}
                        />
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="components-payment-payment-provider-dialog__panel-2">
                  {
                    <ToggleSwitch
                      {...ui.props({
                        label: $.t('common.enabled'),
                        checked: $.form.enabled,
                        onToggle: () => {
                          $.form.enabled = !$.form.enabled
                        },
                      })}
                    />
                  }
                  {
                    <ToggleSwitch
                      {...ui.props({
                        label: $.t('admin.settings.payment.refundEnabled'),
                        checked: $.form.refund_enabled,
                        onToggle: () => {
                          $.form.refund_enabled = !$.form.refund_enabled
                          if (!$.form.refund_enabled) $.form.allow_user_refund = false
                        },
                      })}
                    />
                  }
                  {$.form.refund_enabled ? (
                    <ToggleSwitch
                      {...ui.props({
                        label: $.t('admin.settings.payment.allowUserRefund'),
                        checked: $.form.allow_user_refund,
                        onToggle: () => {
                          $.form.allow_user_refund = !$.form.allow_user_refund
                        },
                      })}
                    />
                  ) : null}
                  {$.supportsPaymentMode ? (
                    <div className="components-payment-payment-provider-dialog__panel-3">
                      {
                        <span className="components-payment-payment-provider-dialog__text-2">
                          {ui.text($.t('admin.settings.payment.paymentMode'))}
                        </span>
                      }
                      {
                        <div className="components-payment-payment-provider-dialog__panel-4">
                          {ui.list($.paymentModeOptions, (mode) => (
                            <LiquidButton
                              key={mode.value}
                              {...ui.props({
                                variant: 'ghost',
                                type: 'button',
                                onClick: () => {
                                  $.form.payment_mode = mode.value
                                },
                                className: [
                                  'components-payment-payment-provider-dialog__action-5',
                                  $.form.payment_mode === mode.value
                                    ? 'components-payment-payment-provider-dialog__action-6'
                                    : 'components-payment-payment-provider-dialog__action-7',
                                ],
                              })}
                            >
                              {ui.text(mode.label)}
                            </LiquidButton>
                          ))}
                        </div>
                      }
                    </div>
                  ) : null}
                  {$.availableTypes.length > 1 ? (
                    <div className="components-payment-payment-provider-dialog__panel-3">
                      {
                        <span className="components-payment-payment-provider-dialog__text-2">
                          {ui.text($.t('admin.settings.payment.supportedTypes'))}
                        </span>
                      }
                      {
                        <div className="components-payment-payment-provider-dialog__panel-5">
                          {ui.list($.availableTypes, (pt) => (
                            <LiquidButton
                              key={pt.value}
                              {...ui.props({
                                variant: 'ghost',
                                type: 'button',
                                onClick: () => {
                                  $.toggleType(pt.value)
                                },
                                className: [
                                  'components-payment-payment-provider-dialog__action-5',
                                  $.isTypeSelected(pt.value)
                                    ? 'components-payment-payment-provider-dialog__action-6'
                                    : 'components-payment-payment-provider-dialog__action-7',
                                ],
                              })}
                            >
                              {ui.text(pt.label)}
                            </LiquidButton>
                          ))}
                        </div>
                      }
                    </div>
                  ) : null}
                </div>
              }
              {$.form.provider_key === 'easypay' ? (
                <div className="components-payment-payment-provider-dialog__panel-6">
                  {
                    <div className="components-payment-payment-provider-dialog__panel-7">
                      {
                        <div>
                          {
                            <h5 className="components-payment-payment-provider-dialog__h5">
                              {ui.text($.t('admin.settings.payment.easypayCustomMethods'))}
                            </h5>
                          }
                          {
                            <p className="components-payment-payment-provider-dialog__description">
                              {ui.text($.t('admin.settings.payment.easypayCustomMethodsHint'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'outline',
                            size: 'sm',
                            type: 'button',
                            className: '',
                            onClick: $.addEasyPayCustomMethod,
                          })}
                        >
                          {ui.text($.t('admin.settings.payment.addCustomMethod'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                  {$.easyPayCustomMethods.length ? (
                    <div className="components-payment-payment-provider-dialog__panel-8">
                      {ui.list($.easyPayCustomMethods, (method, index) => (
                        <div key={index} className="components-payment-payment-provider-dialog__panel-9">
                          {
                            <div>
                              {
                                <label className="components-payment-payment-provider-dialog__label">
                                  {ui.text($.t('admin.settings.payment.customMethodType'))}
                                </label>
                              }
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      type: 'text',
                                      className: 'components-payment-payment-provider-dialog__field input',
                                      placeholder: 'credit_card',
                                    },
                                    ui.control(
                                      'input',
                                      'text',
                                      method.type,
                                      ($next: any) => {
                                        method.type = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          }
                          {
                            <div>
                              {
                                <label className="components-payment-payment-provider-dialog__label">
                                  {ui.text($.t('admin.settings.payment.customMethodUpstreamType'))}
                                </label>
                              }
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      type: 'text',
                                      className: 'components-payment-payment-provider-dialog__field input',
                                      placeholder: 'credit_card',
                                    },
                                    ui.control(
                                      'input',
                                      'text',
                                      method.upstreamType,
                                      ($next: any) => {
                                        method.upstreamType = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          }
                          {
                            <div>
                              {
                                <label className="components-payment-payment-provider-dialog__label">
                                  {ui.text($.t('admin.settings.payment.customMethodDisplayName'))}
                                </label>
                              }
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      type: 'text',
                                      className: 'components-payment-payment-provider-dialog__field input',
                                      placeholder: $.t(
                                        'admin.settings.payment.customMethodDisplayNamePlaceholder',
                                      ),
                                    },
                                    ui.control(
                                      'input',
                                      'text',
                                      method.displayName,
                                      ($next: any) => {
                                        method.displayName = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                type: 'button',
                                className: 'components-payment-payment-provider-dialog__action',
                                onClick: () => {
                                  $.removeEasyPayCustomMethod(index)
                                },
                              })}
                            >
                              {ui.text($.t('common.delete'))}
                            </LiquidButton>
                          }
                        </div>
                      ))}
                    </div>
                  ) : null}
                </div>
              ) : null}
              {
                <div className="components-payment-payment-provider-dialog__panel-10">
                  {
                    <div className="components-payment-payment-provider-dialog__panel-11">
                      {
                        <h4 className="components-payment-payment-provider-dialog__heading">
                          {ui.text($.t('admin.settings.payment.providerConfig'))}
                        </h4>
                      }
                      {$.paymentGuide ? (
                        <HelpTooltip
                          {...ui.props({
                            trigger: 'click',
                            widthClass: 'w-80',
                            slots: {
                              trigger: () => (
                                <button
                                  {...ui.dom({
                                    type: 'button',
                                    className: 'components-payment-payment-provider-dialog__action-2',
                                    'aria-label': $.t('admin.settings.payment.paymentGuideTrigger'),
                                    title: $.t('admin.settings.payment.paymentGuideTrigger'),
                                  })}
                                >
                                  {' ? '}
                                </button>
                              ),
                            },
                          })}
                        >
                          {
                            <div className="components-payment-payment-provider-dialog__panel-12">
                              {
                                <p className="components-payment-payment-provider-dialog__description-2">
                                  {ui.text($.paymentGuide.summary)}
                                </p>
                              }
                              {ui.list($.paymentGuide.items, (item) => (
                                <div
                                  key={item.title}
                                  className="components-payment-payment-provider-dialog__panel-13"
                                >
                                  {
                                    <p className="components-payment-payment-provider-dialog__description-2">
                                      {ui.text(item.title)}
                                    </p>
                                  }
                                  {
                                    <p>
                                      {
                                        <span className="components-payment-payment-provider-dialog__text-3">
                                          {ui.text($.t('admin.settings.payment.guideOpenLabel'))}
                                        </span>
                                      }
                                      {ui.text(item.open)}
                                    </p>
                                  }
                                  {
                                    <p>
                                      {
                                        <span className="components-payment-payment-provider-dialog__text-3">
                                          {ui.text($.t('admin.settings.payment.guideCallLabel'))}
                                        </span>
                                      }
                                      {ui.text(item.call)}
                                    </p>
                                  }
                                  {
                                    <p>
                                      {
                                        <span className="components-payment-payment-provider-dialog__text-3">
                                          {ui.text($.t('admin.settings.payment.guideFallbackLabel'))}
                                        </span>
                                      }
                                      {ui.text(item.fallback)}
                                    </p>
                                  }
                                </div>
                              ))}
                              {$.paymentGuide.note ? (
                                <p className="components-payment-payment-provider-dialog__description-3">
                                  {ui.text($.paymentGuide.note)}
                                </p>
                              ) : null}
                            </div>
                          }
                        </HelpTooltip>
                      ) : null}
                    </div>
                  }
                  {$.paymentGuide ? (
                    <p className="components-payment-payment-provider-dialog__description-4">
                      {ui.text($.paymentGuide.summary)}
                    </p>
                  ) : null}
                  {
                    <div className="components-payment-payment-provider-dialog__panel-12">
                      {ui.list($.resolvedFields, (field) => (
                        <div key={field.key}>
                          {
                            <label className="input-label">
                              {ui.text(field.label)}{' '}
                              {field.optional ? (
                                <span className="components-payment-payment-provider-dialog__text-4">
                                  {'('}
                                  {ui.text($.t('common.optional'))}
                                  {')'}
                                </span>
                              ) : (
                                <span className="components-payment-payment-provider-dialog__text">
                                  {' *'}
                                </span>
                              )}
                            </label>
                          }
                          {field.sensitive &&
                          field.key.toLowerCase().includes('key') &&
                          field.key !== 'pkey' ? (
                            <LiquidTextarea
                              {...ui.dom(
                                {
                                  rows: '3',
                                  className: 'components-payment-payment-provider-dialog__field-2 input',
                                  autoComplete: 'new-password',
                                  'data-1p-ignore': true,
                                  'data-lpignore': 'true',
                                  'data-bwignore': 'true',
                                  spellCheck: 'false',
                                  placeholder: ctx.props.editing
                                    ? $.t('admin.accounts.leaveEmptyToKeep')
                                    : '',
                                },
                                ui.control(
                                  'textarea',
                                  '',
                                  $.config[field.key],
                                  ($next: any) => {
                                    $.config[field.key] = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          ) : field.sensitive ? (
                            <div className="components-payment-payment-provider-dialog__panel-14">
                              {
                                <LiquidInput passwordToggle={false}
                                  {...ui.dom(
                                    {
                                      type: $.visibleFields[field.key] ? 'text' : 'password',
                                      className: 'components-payment-payment-provider-dialog__field-3 input',
                                      autoComplete: 'new-password',
                                      'data-1p-ignore': true,
                                      'data-lpignore': 'true',
                                      'data-bwignore': 'true',
                                      spellCheck: 'false',
                                      placeholder: ctx.props.editing
                                        ? $.t('admin.accounts.leaveEmptyToKeep')
                                        : field.defaultValue || '',
                                    },
                                    ui.control(
                                      'input',
                                      $.visibleFields[field.key] ? 'text' : 'password',
                                      $.config[field.key],
                                      ($next: any) => {
                                        $.config[field.key] = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'ghost',
                                    type: 'button',
                                    onClick: () => {
                                      $.visibleFields[field.key] = !$.visibleFields[field.key]
                                    },
                                    className: 'components-payment-payment-provider-dialog__action-3',
                                  })}
                                >
                                  {$.visibleFields[field.key] ? (
                                    <svg
                                      className="components-payment-payment-provider-dialog__icon"
                                      fill="none"
                                      stroke="currentColor"
                                      viewBox="0 0 24 24"
                                    >
                                      {
                                        <path
                                          {...ui.dom({
                                            strokeLinecap: 'round',
                                            strokeLinejoin: 'round',
                                            strokeWidth: '2',
                                            d: 'M13.875 18.825A10.05 10.05 0 0112 19c-4.478 0-8.268-2.943-9.543-7a9.97 9.97 0 011.563-3.029m5.858.908a3 3 0 114.243 4.243M9.878 9.878l4.242 4.242M9.878 9.878L3 3m6.878 6.878L21 21',
                                          })}
                                        />
                                      }
                                    </svg>
                                  ) : (
                                    <svg
                                      className="components-payment-payment-provider-dialog__icon"
                                      fill="none"
                                      stroke="currentColor"
                                      viewBox="0 0 24 24"
                                    >
                                      {
                                        <path
                                          {...ui.dom({
                                            strokeLinecap: 'round',
                                            strokeLinejoin: 'round',
                                            strokeWidth: '2',
                                            d: 'M15 12a3 3 0 11-6 0 3 3 0 016 0z',
                                          })}
                                        />
                                      }
                                      {
                                        <path
                                          {...ui.dom({
                                            strokeLinecap: 'round',
                                            strokeLinejoin: 'round',
                                            strokeWidth: '2',
                                            d: 'M2.458 12C3.732 7.943 7.523 5 12 5c4.478 0 8.268 2.943 9.542 7-1.274 4.057-5.064 7-9.542 7-4.477 0-8.268-2.943-9.542-7z',
                                          })}
                                        />
                                      }
                                    </svg>
                                  )}
                                </LiquidButton>
                              }
                            </div>
                          ) : field.options?.length ? (
                            <Select
                              {...ui.props({
                                options: field.options,
                                searchable: field.options.length > 5,
                                modelValue: $.config[field.key],
                                onUpdateModelValue: ($next: any) => {
                                  $.config[field.key] = $next
                                },
                              })}
                            />
                          ) : (
                            <LiquidInput
                              {...ui.dom(
                                { type: 'text', className: 'input', placeholder: field.defaultValue || '' },
                                ui.control(
                                  'input',
                                  'text',
                                  $.config[field.key],
                                  ($next: any) => {
                                    $.config[field.key] = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          )}
                          {field.hintKey ? (
                            <p className="components-payment-payment-provider-dialog__description-5">
                              {ui.text($.t(field.hintKey))}
                            </p>
                          ) : null}
                        </div>
                      ))}
                    </div>
                  }
                  {$.callbackPaths ? (
                    <div className="components-payment-payment-provider-dialog__panel-15">
                      {$.callbackPaths.notifyUrl ? (
                        <div>
                          {
                            <label className="input-label">
                              {ui.text($.t('admin.settings.payment.field_notifyUrl'))}{' '}
                              {
                                <span className="components-payment-payment-provider-dialog__text">
                                  {'*'}
                                </span>
                              }
                            </label>
                          }
                          {
                            <div className="components-payment-payment-provider-dialog__panel-16">
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      type: 'text',
                                      className: 'components-payment-payment-provider-dialog__field-4 input',
                                      placeholder: $.defaultBaseUrl,
                                    },
                                    ui.control(
                                      'input',
                                      'text',
                                      $.notifyBaseUrl,
                                      ($next: any) => {
                                        $.notifyBaseUrl = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <span className="components-payment-payment-provider-dialog__text-5">
                                  {ui.text($.callbackPaths.notifyUrl)}
                                </span>
                              }
                            </div>
                          }
                        </div>
                      ) : null}
                      {$.callbackPaths.returnUrl ? (
                        <div>
                          {
                            <label className="input-label">
                              {ui.text($.t('admin.settings.payment.field_returnUrl'))}{' '}
                              {
                                <span className="components-payment-payment-provider-dialog__text">
                                  {'*'}
                                </span>
                              }
                            </label>
                          }
                          {
                            <div className="components-payment-payment-provider-dialog__panel-16">
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      type: 'text',
                                      className: 'components-payment-payment-provider-dialog__field-4 input',
                                      placeholder: $.defaultBaseUrl,
                                    },
                                    ui.control(
                                      'input',
                                      'text',
                                      $.returnBaseUrl,
                                      ($next: any) => {
                                        $.returnBaseUrl = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <span className="components-payment-payment-provider-dialog__text-5">
                                  {ui.text($.callbackPaths.returnUrl)}
                                </span>
                              }
                            </div>
                          }
                        </div>
                      ) : null}
                    </div>
                  ) : null}
                  {$.providerWebhookUrl ? (
                    <div className="components-payment-payment-provider-dialog__panel-17">
                      {
                        <p className="components-payment-payment-provider-dialog__description-6">
                          {ui.text($.t($.providerWebhookHint))}
                        </p>
                      }
                      {
                        <code className="components-payment-payment-provider-dialog__code">
                          {ui.text($.providerWebhookUrl)}
                        </code>
                      }
                      {$.form.provider_key === 'stripe' ? (
                        <p className="components-payment-payment-provider-dialog__description-7">
                          {ui.text(
                            $.t('admin.settings.payment.stripeWebhookApiVersionHint', {
                              version: $.STRIPE_SDK_API_VERSION,
                            }),
                          )}
                        </p>
                      ) : null}
                    </div>
                  ) : null}
                </div>
              }
              {$.limitableTypes.length ? (
                <div className="components-payment-payment-provider-dialog__panel-10">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'ghost',
                        type: 'button',
                        onClick: () => {
                          $.limitsExpanded = !$.limitsExpanded
                        },
                        className: 'components-payment-payment-provider-dialog__action-4',
                      })}
                    >
                      {
                        <h4 className="components-payment-payment-provider-dialog__heading">
                          {ui.text($.t('admin.settings.payment.limitsTitle'))}
                        </h4>
                      }
                      {
                        <svg
                          {...ui.dom({
                            className: [
                              'components-payment-payment-provider-dialog__icon-2',
                              $.limitsExpanded && 'components-payment-payment-provider-dialog__icon-3',
                            ],
                            fill: 'none',
                            stroke: 'currentColor',
                            viewBox: '0 0 24 24',
                          })}
                        >
                          {
                            <path
                              {...ui.dom({
                                strokeLinecap: 'round',
                                strokeLinejoin: 'round',
                                strokeWidth: '2',
                                d: 'M19 9l-7 7-7-7',
                              })}
                            />
                          }
                        </svg>
                      }
                    </LiquidButton>
                  }
                  {
                    <div
                      {...ui.dom({
                        hidden: !$.limitsExpanded,
                        className: 'components-payment-payment-provider-dialog__panel-18',
                      })}
                    >
                      {ui.list($.limitableTypes, (lt) => (
                        <div key={lt.value} className="components-payment-payment-provider-dialog__panel-19">
                          {
                            <p className="components-payment-payment-provider-dialog__description-8">
                              {ui.text(lt.label)}
                            </p>
                          }
                          {
                            <div className="components-payment-payment-provider-dialog__panel-20">
                              {
                                <div>
                                  {
                                    <label className="components-payment-payment-provider-dialog__label">
                                      {ui.text($.t('admin.settings.payment.limitSingleMin'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom({
                                        type: 'number',
                                        value: $.getLimitVal(lt.value, 'singleMin'),
                                        onInput: ($event: any) => {
                                          $.setLimitVal(
                                            lt.value,
                                            'singleMin',
                                            ($event.target as HTMLInputElement).value,
                                          )
                                        },
                                        className: 'components-payment-payment-provider-dialog__field input',
                                        min: '1',
                                        step: '0.01',
                                        placeholder: $.limitPlaceholder(lt.value),
                                      })}
                                    />
                                  }
                                </div>
                              }
                              {
                                <div>
                                  {
                                    <label className="components-payment-payment-provider-dialog__label">
                                      {ui.text($.t('admin.settings.payment.limitSingleMax'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom({
                                        type: 'number',
                                        value: $.getLimitVal(lt.value, 'singleMax'),
                                        onInput: ($event: any) => {
                                          $.setLimitVal(
                                            lt.value,
                                            'singleMax',
                                            ($event.target as HTMLInputElement).value,
                                          )
                                        },
                                        className: 'components-payment-payment-provider-dialog__field input',
                                        min: '1',
                                        step: '0.01',
                                        placeholder: $.limitPlaceholder(lt.value),
                                      })}
                                    />
                                  }
                                </div>
                              }
                              {
                                <div>
                                  {
                                    <label className="components-payment-payment-provider-dialog__label">
                                      {ui.text($.t('admin.settings.payment.limitDaily'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom({
                                        type: 'number',
                                        value: $.getLimitVal(lt.value, 'dailyLimit'),
                                        onInput: ($event: any) => {
                                          $.setLimitVal(
                                            lt.value,
                                            'dailyLimit',
                                            ($event.target as HTMLInputElement).value,
                                          )
                                        },
                                        className: 'components-payment-payment-provider-dialog__field input',
                                        min: '1',
                                        step: '0.01',
                                        placeholder: $.limitPlaceholder(lt.value),
                                      })}
                                    />
                                  }
                                </div>
                              }
                            </div>
                          }
                        </div>
                      ))}
                      {
                        <p className="components-payment-payment-provider-dialog__description-9">
                          {ui.text($.t('admin.settings.payment.limitsHint'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              ) : null}
            </form>
          }
        </BaseDialog>
      ),
      { handle: exposedHandle },
    )
  },
)
