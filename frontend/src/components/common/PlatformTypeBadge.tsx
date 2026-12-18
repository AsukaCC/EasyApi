import { computed } from '@/ui/state'
import { formatDateValue } from '@/utils/datetime'
import { useI18n } from '@/i18n'
import type { AccountPlatform, AccountType } from '@/types'
import PlatformIcon from './PlatformIcon'
import Icon from '@/components/icons/Icon'
import { normalizePlanType, openAIPlanTypeLabel } from '@/utils/planType'

import * as ui from '@/ui/view'

export default ui.view(
  'PlatformTypeBadge',
  [
    'platform',
    'type',
    'showPlatform',
    'showType',
    'authMode',
    'planType',
    'privacyMode',
    'subscriptionExpiresAt',
  ],
  [],
  [],
  (ctx) => {
    const { t } = useI18n()

    interface Props {
      platform: AccountPlatform
      type: AccountType
      showPlatform?: boolean
      showType?: boolean
      authMode?: string
      planType?: string
      privacyMode?: string
      subscriptionExpiresAt?: string
    }

    const props = ctx.defaults<Props>({
      showPlatform: true,
      showType: true,
    })

    const platformLabel = computed(() => (props.platform === 'openai' ? 'OpenAI' : props.platform))

    const normalizedAuthMode = computed(() =>
      (props.authMode || '')
        .trim()
        .toLowerCase()
        .replace(/[\s_-]+/g, ''),
    )

    const typeLabel = computed(() => {
      if (props.platform === 'openai' && props.type === 'oauth') {
        if (normalizedAuthMode.value === 'agentidentity') return 'Agent Identity'
        if (normalizedAuthMode.value === 'personalaccesstoken') return 'PAT'
      }
      switch (props.type) {
        case 'oauth':
          return 'OAuth'
        case 'setup-token':
          return 'Token'
        case 'apikey':
          return 'Key'
        case 'bedrock':
          return 'AWS'
        case 'service_account':
          return 'Vertex'
        default:
          return props.type
      }
    })

    const normalizedPlanType = computed(() => normalizePlanType(props.planType))

    const planLabel = computed(() => {
      if (props.platform !== 'openai') return ''
      if (normalizedPlanType.value === 'abnormal') return t('admin.accounts.subscriptionAbnormal')
      if (normalizedPlanType.value === 'basic') return 'Free'
      return openAIPlanTypeLabel(props.planType) || props.planType
    })

    const platformClass = computed(() =>
      props.platform === 'openai'
        ? 'components-common-platform-type-badge__state-2'
        : 'components-common-platform-type-badge__state-8',
    )
    const typeClass = computed(() =>
      props.platform === 'openai'
        ? 'components-common-platform-type-badge__state-10'
        : 'components-common-platform-type-badge__state-16',
    )

    const planBadgeClass = computed(() => {
      if (normalizedPlanType.value === 'abnormal') {
        return 'components-common-platform-type-badge__render-3'
      }
      if (['free', 'basic'].includes(normalizedPlanType.value)) {
        return 'components-common-platform-type-badge__state-17'
      }
      if (normalizedPlanType.value === 'plus') {
        return 'components-common-platform-type-badge__state-21'
      }
      if (
        normalizedPlanType.value === 'team' ||
        normalizedPlanType.value === 'selfservebusinessusagebased' ||
        normalizedPlanType.value === 'selfservebusinessprolite' ||
        (props.platform === 'openai' &&
          [
            'business',
            'enterprise',
            'ent26',
            'enterprisecbpautomation',
            'enterprisecbpusagebased',
            'edu',
            'eduplus',
            'edupro',
          ].includes(normalizedPlanType.value))
      ) {
        return 'components-common-platform-type-badge__state-22'
      }
      if (
        normalizedPlanType.value === 'pro' ||
        normalizedPlanType.value === 'chatgptpro' ||
        normalizedPlanType.value === 'prolite' ||
        normalizedPlanType.value === 'promax'
      ) {
        return 'components-common-platform-type-badge__state-23'
      }
      return typeClass.value
    })

    // Subscription expiration label (non-free only)
    const expiresLabel = computed(() => {
      if (props.platform !== 'openai' || !props.subscriptionExpiresAt || !props.planType) return ''
      if (
        normalizedPlanType.value === 'free' ||
        normalizedPlanType.value === 'basic' ||
        normalizedPlanType.value === 'xbasic'
      )
        return ''
      try {
        const d = new Date(props.subscriptionExpiresAt)
        if (isNaN(d.getTime())) return ''
        return `${t('admin.accounts.subscriptionExpires')} ${formatDateValue(d, 'YYYY-MM-DD')}`
      } catch {
        return ''
      }
    })

    // Privacy badge for OpenAI OAuth privacy settings
    const privacyBadge = computed(() => {
      if (props.type !== 'oauth' || !props.privacyMode) return null
      if (props.platform !== 'openai') return null

      const shieldCheck =
        'M9 12.75L11.25 15 15 9.75m-3-7.036A11.959 11.959 0 013.598 6 11.99 11.99 0 003 9.749c0 5.592 3.824 10.29 9 11.623 5.176-1.332 9-6.03 9-11.622 0-1.31-.21-2.571-.598-3.751h-.152c-3.196 0-6.1-1.248-8.25-3.285z'
      const shieldX =
        'M12 9v3.75m0-10.036A11.959 11.959 0 013.598 6 11.99 11.99 0 003 9.749c0 5.592 3.824 10.29 9 11.623 5.176-1.332 9-6.03 9-11.622 0-1.31-.21-2.571-.598-3.751h-.152c-3.196 0-6.1-1.248-8.25-3.285zM12 18h.008v.008H12V18z'
      switch (props.privacyMode) {
        // OpenAI states
        case 'training_off':
          return {
            label: 'Private',
            icon: shieldCheck,
            title: t('admin.accounts.privacyTrainingOff'),
            class: 'components-common-platform-type-badge__render',
          }
        case 'training_set_cf_blocked':
          return {
            label: 'CF',
            icon: shieldX,
            title: t('admin.accounts.privacyCfBlocked'),
            class: 'components-common-platform-type-badge__render-2',
          }
        case 'training_set_failed':
          return {
            label: 'Fail',
            icon: shieldX,
            title: t('admin.accounts.privacyFailed'),
            class: 'components-common-platform-type-badge__render-3',
          }
        default:
          return null
      }
    })

    const $ = ui.bindings({
      platformClass,
      platformLabel,
      typeClass,
      typeLabel,
      planBadgeClass,
      planLabel,
      privacyBadge,
      expiresLabel,
    })
    return () => (
      <div className="components-common-platform-type-badge__panel">
        {ctx.props.showPlatform || ctx.props.showType ? (
          <div className="components-common-platform-type-badge__panel-2">
            {ctx.props.showPlatform ? (
              <span
                {...ui.dom({ className: ['components-common-platform-type-badge__text', $.platformClass] })}
              >
                {ctx.props.platform === 'openai' ? (
                  <PlatformIcon {...ui.props({ platform: ctx.props.platform, size: 'xs' })} />
                ) : null}
                {<span>{ui.text($.platformLabel)}</span>}
              </span>
            ) : null}
            {ctx.props.showType ? (
              <span
                {...ui.dom({ className: ['components-common-platform-type-badge__text-2', $.typeClass] })}
              >
                {ctx.props.type === 'oauth' ? (
                  <svg
                    {...ui.dom({
                      className: 'components-common-platform-type-badge__icon',
                      fill: 'none',
                      viewBox: '0 0 24 24',
                      stroke: 'currentColor',
                      strokeWidth: '2',
                    })}
                  >
                    {
                      <path
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        d="M15 7a2 2 0 012 2m4 0a6 6 0 01-7.743 5.743L11 17H9v2H7v2H4a1 1 0 01-1-1v-2.586a1 1 0 01.293-.707l5.964-5.964A6 6 0 1121 9z"
                      />
                    }
                  </svg>
                ) : ctx.props.type === 'setup-token' ? (
                  <Icon {...ui.props({ name: 'shield', size: 'xs' })} />
                ) : ctx.props.type === 'service_account' ? (
                  <Icon {...ui.props({ name: 'cloud', size: 'xs' })} />
                ) : (
                  <Icon {...ui.props({ name: 'key', size: 'xs' })} />
                )}
                {<span>{ui.text($.typeLabel)}</span>}
              </span>
            ) : null}
          </div>
        ) : null}
        {$.planLabel || $.privacyBadge ? (
          <div className="components-common-platform-type-badge__panel-2">
            {$.planLabel ? (
              <span
                {...ui.dom({
                  className: ['components-common-platform-type-badge__text-2', $.planBadgeClass],
                })}
              >
                {<span>{ui.text($.planLabel)}</span>}
              </span>
            ) : null}
            {$.privacyBadge ? (
              <span
                {...ui.dom({
                  className: ['components-common-platform-type-badge__text-2', $.privacyBadge.class],
                  title: $.privacyBadge.title,
                })}
              >
                {
                  <svg
                    {...ui.dom({
                      className: 'components-common-platform-type-badge__icon',
                      fill: 'none',
                      viewBox: '0 0 24 24',
                      stroke: 'currentColor',
                      strokeWidth: '2',
                    })}
                  >
                    {
                      <path
                        {...ui.dom({
                          strokeLinecap: 'round',
                          strokeLinejoin: 'round',
                          d: $.privacyBadge.icon,
                        })}
                      />
                    }
                  </svg>
                }
                {<span>{ui.text($.privacyBadge.label)}</span>}
              </span>
            ) : null}
          </div>
        ) : null}
        {$.expiresLabel ? (
          <div
            {...ui.dom({
              className: 'components-common-platform-type-badge__panel-3',
              title: ctx.props.subscriptionExpiresAt,
            })}
          >
            {ui.text($.expiresLabel)}
          </div>
        ) : null}
      </div>
    )
  },
)
