import { formatDateWithOptions } from '@/utils/datetime'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import ProfileAvatarCard from '@/components/user/profile/ProfileAvatarCard'
import ProfileEditForm from '@/components/user/profile/ProfileEditForm'
import ProfileIdentityBindingsSection from '@/components/user/profile/ProfileIdentityBindingsSection'
import type { User, UserAuthBindingStatus, UserAuthProvider, UserProfileSourceContext } from '@/types'
import { formatPoints } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view(
  'ProfileInfoCard',
  [
    'user',
    'dingtalkEnabled',
    'oidcEnabled',
    'oidcProviderName',
    'wechatEnabled',
    'wechatOpenEnabled',
    'wechatMpEnabled',
  ],
  [],
  [],
  (ctx) => {
    const props = ctx.defaults<{
      user: User | null
      dingtalkEnabled?: boolean
      oidcEnabled?: boolean
      oidcProviderName?: string
      wechatEnabled?: boolean
      wechatOpenEnabled?: boolean
      wechatMpEnabled?: boolean
    }>({
      dingtalkEnabled: false,
      oidcEnabled: false,
      oidcProviderName: 'OIDC',
      wechatEnabled: false,
      wechatOpenEnabled: undefined,
      wechatMpEnabled: undefined,
    })

    const { t } = useI18n()

    function normalizeBindingStatus(binding: boolean | UserAuthBindingStatus | undefined): boolean | null {
      if (typeof binding === 'boolean') {
        return binding
      }
      if (!binding) {
        return null
      }
      if (typeof binding.bound === 'boolean') {
        return binding.bound
      }
      return Boolean(binding.provider_subject || binding.issuer || binding.provider_key)
    }

    function isEmailBound(user: User | null | undefined): boolean {
      if (typeof user?.email_bound === 'boolean') {
        return user.email_bound
      }

      const nested = user?.auth_bindings?.email ?? user?.identity_bindings?.email
      const normalized = normalizeBindingStatus(nested)
      return normalized ?? false
    }

    const avatarUrl = computed(() => props.user?.avatar_url?.trim() || '')
    const displayName = computed(
      () => props.user?.username?.trim() || props.user?.email?.trim() || t('profile.user'),
    )
    const primaryEmailDisplay = computed(() => {
      const email = props.user?.email?.trim() || ''
      if (!email) {
        return ''
      }
      if (email.endsWith('.invalid') && !isEmailBound(props.user)) {
        return ''
      }
      return email
    })
    const avatarInitial = computed(() => displayName.value.charAt(0).toUpperCase() || 'U')
    const memberSinceLabel = computed(() => {
      const raw = props.user?.created_at?.trim()
      if (!raw) {
        return '-'
      }

      const date = new Date(raw)
      if (Number.isNaN(date.getTime())) {
        return '-'
      }

      return formatDateWithOptions(
        date,
        {
          year: 'numeric',
          month: 'short',
        },
        undefined,
      )
    })

    const providerLabels = computed<Record<UserAuthProvider, string>>(() => ({
      email: t('profile.authBindings.providers.email'),
      dingtalk: t('profile.authBindings.providers.dingtalk'),
      oidc: t('profile.authBindings.providers.oidc', { providerName: props.oidcProviderName }),
      wechat: t('profile.authBindings.providers.wechat'),
      github: 'GitHub',
      google: 'Google',
    }))

    function normalizeProvider(value: string): UserAuthProvider | null {
      const normalized = value.trim().toLowerCase()
      if (
        normalized === 'email' ||
        normalized === 'wechat' ||
        normalized === 'github' ||
        normalized === 'google'
      ) {
        return normalized
      }
      if (normalized === 'oidc' || normalized.startsWith('oidc:') || normalized.startsWith('oidc/')) {
        return 'oidc'
      }
      return null
    }

    function readObjectString(source: Record<string, unknown>, ...keys: string[]): string {
      for (const key of keys) {
        const value = source[key]
        if (typeof value === 'string' && value.trim()) {
          return value.trim()
        }
      }
      return ''
    }

    function resolveThirdPartySource(
      rawSource: string | UserProfileSourceContext | null | undefined,
    ): { provider: UserAuthProvider; label: string } | null {
      if (!rawSource) {
        return null
      }

      if (typeof rawSource === 'string') {
        const provider = normalizeProvider(rawSource)
        if (!provider || provider === 'email') {
          return null
        }
        return {
          provider,
          label: providerLabels.value[provider],
        }
      }

      const sourceRecord = rawSource as Record<string, unknown>
      const provider = normalizeProvider(
        readObjectString(sourceRecord, 'provider', 'source', 'provider_type', 'auth_provider'),
      )
      if (!provider || provider === 'email') {
        return null
      }

      const explicitLabel = readObjectString(
        sourceRecord,
        'provider_label',
        'label',
        'provider_name',
        'providerName',
      )

      return {
        provider,
        label: explicitLabel || providerLabels.value[provider],
      }
    }

    const sourceHints = computed(() => {
      const currentUser = props.user
      if (!currentUser) {
        return []
      }

      const hints: Array<{ key: string; text: string }> = []
      const avatarSource = resolveThirdPartySource(
        currentUser.profile_sources?.avatar ?? currentUser.avatar_source,
      )
      const usernameSource = resolveThirdPartySource(
        currentUser.profile_sources?.username ??
          currentUser.profile_sources?.display_name ??
          currentUser.profile_sources?.nickname ??
          currentUser.display_name_source ??
          currentUser.username_source ??
          currentUser.nickname_source,
      )

      if (avatarSource) {
        hints.push({
          key: 'avatar',
          text: t('profile.authBindings.source.avatar', { providerName: avatarSource.label }),
        })
      }

      if (usernameSource) {
        hints.push({
          key: 'username',
          text: t('profile.authBindings.source.username', { providerName: usernameSource.label }),
        })
      }

      return hints
    })

    const $ = ui.bindings({
      avatarUrl,
      displayName,
      avatarInitial,
      t,
      primaryEmailDisplay,
      sourceHints,
      formatPoints,
      memberSinceLabel,
    })
    return () => (
      <div className="components-user-profile-profile-info-card__panel">
        {
          <section
            data-testid="profile-overview-hero"
            className="components-user-profile-profile-info-card__section card"
          >
            {
              <div className="components-user-profile-profile-info-card__panel-2">
                {
                  <div className="components-user-profile-profile-info-card__panel-3">
                    {
                      <div className="components-user-profile-profile-info-card__panel-4">
                        {$.avatarUrl ? (
                          <img
                            {...ui.dom({
                              src: $.avatarUrl,
                              alt: $.displayName,
                              className: 'components-user-profile-profile-info-card__image',
                            })}
                          />
                        ) : (
                          <span>{ui.text($.avatarInitial)}</span>
                        )}
                      </div>
                    }
                    {
                      <div className="components-user-profile-profile-info-card__panel-5">
                        {
                          <div className="components-user-profile-profile-info-card__panel-6">
                            {
                              <div className="components-user-profile-profile-info-card__panel-7">
                                {
                                  <h2 className="components-user-profile-profile-info-card__heading">
                                    {ui.text($.displayName)}
                                  </h2>
                                }
                                {
                                  <span
                                    {...ui.dom({
                                      className: [
                                        'badge',
                                        ctx.props.user?.role === 'admin' ? 'badge-primary' : 'badge-gray',
                                      ],
                                    })}
                                  >
                                    {ui.text(
                                      ctx.props.user?.role === 'admin'
                                        ? $.t('profile.administrator')
                                        : $.t('profile.user'),
                                    )}
                                  </span>
                                }
                                {
                                  <span
                                    {...ui.dom({
                                      className: [
                                        'badge',
                                        ctx.props.user?.status === 'active'
                                          ? 'badge-success'
                                          : 'badge-danger',
                                      ],
                                    })}
                                  >
                                    {ui.text(
                                      ctx.props.user?.status === 'active'
                                        ? $.t('common.active')
                                        : $.t('common.disabled'),
                                    )}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div className="components-user-profile-profile-info-card__panel-8">
                                {
                                  <p className="components-user-profile-profile-info-card__description">
                                    {ui.text($.primaryEmailDisplay)}
                                  </p>
                                }
                                {$.sourceHints.length ? (
                                  <div className="components-user-profile-profile-info-card__panel-9">
                                    {ui.list($.sourceHints, (hint) => (
                                      <span
                                        key={hint.key}
                                        className="components-user-profile-profile-info-card__text"
                                      >
                                        {<Icon {...ui.props({ name: 'link', size: 'sm' })} />}{' '}
                                        {ui.text(hint.text)}
                                      </span>
                                    ))}
                                  </div>
                                ) : null}
                              </div>
                            }
                          </div>
                        }
                        {
                          <div className="components-user-profile-profile-info-card__panel-10">
                            {
                              <div
                                data-testid="profile-overview-metric-balance"
                                className="components-user-profile-profile-info-card__panel-11"
                              >
                                {
                                  <p className="components-user-profile-profile-info-card__description-2">
                                    {ui.text($.t('profile.accountBalance'))}
                                  </p>
                                }
                                {
                                  <p className="components-user-profile-profile-info-card__description-3">
                                    {ui.text(
                                      $.formatPoints(
                                        (ctx.props.user?.available_balance ?? 0) -
                                          (ctx.props.user?.overdraft_amount ?? 0),
                                      ),
                                    )}
                                  </p>
                                }
                              </div>
                            }
                            {
                              <div
                                data-testid="profile-overview-metric-member-since"
                                className="components-user-profile-profile-info-card__panel-11"
                              >
                                {
                                  <p className="components-user-profile-profile-info-card__description-2">
                                    {ui.text($.t('profile.memberSince'))}
                                  </p>
                                }
                                {
                                  <p className="components-user-profile-profile-info-card__description-3">
                                    {ui.text($.memberSinceLabel)}
                                  </p>
                                }
                              </div>
                            }
                          </div>
                        }
                      </div>
                    }
                  </div>
                }
              </div>
            }
          </section>
        }
        {
          <div className="components-user-profile-profile-info-card__panel">
            {
              <div
                data-testid="profile-main-column"
                className="components-user-profile-profile-info-card__panel"
              >
                {
                  <section
                    data-testid="profile-basics-panel"
                    className="components-user-profile-profile-info-card__section-2 card-body card"
                  >
                    {
                      <div className="components-user-profile-profile-info-card__panel-12">
                        {
                          <div>
                            {
                              <h3 className="components-user-profile-profile-info-card__heading-2">
                                {ui.text($.t('profile.basicsTitle'))}
                              </h3>
                            }
                            {
                              <p className="components-user-profile-profile-info-card__description-4">
                                {ui.text($.t('profile.basicsDescription'))}
                              </p>
                            }
                          </div>
                        }
                      </div>
                    }
                    {
                      <div className="components-user-profile-profile-info-card__panel-13">
                        {
                          <div className="components-user-profile-profile-info-card__panel-14">
                            {<ProfileAvatarCard {...ui.props({ user: ctx.props.user, embedded: true })} />}
                          </div>
                        }
                        {
                          <div className="components-user-profile-profile-info-card__panel-14">
                            {
                              <ProfileEditForm
                                {...ui.props({
                                  initialUsername: ctx.props.user?.username || '',
                                  embedded: true,
                                })}
                              />
                            }
                          </div>
                        }
                      </div>
                    }
                  </section>
                }
                {
                  <section
                    data-testid="profile-auth-bindings-panel"
                    className="components-user-profile-profile-info-card__section-2 card-body card"
                  >
                    {
                      <ProfileIdentityBindingsSection
                        {...ui.props({
                          user: ctx.props.user,
                          dingtalkEnabled: ctx.props.dingtalkEnabled,
                          oidcEnabled: ctx.props.oidcEnabled,
                          oidcProviderName: ctx.props.oidcProviderName,
                          wechatEnabled: ctx.props.wechatEnabled,
                          wechatOpenEnabled: ctx.props.wechatOpenEnabled,
                          wechatMpEnabled: ctx.props.wechatMpEnabled,
                          embedded: true,
                          compact: true,
                        })}
                      />
                    }
                  </section>
                }
              </div>
            }
            {
              <div
                data-testid="profile-side-column"
                className="components-user-profile-profile-info-card__panel"
              >
                {$.sourceHints.length ? (
                  <section className="components-user-profile-profile-info-card__section-2 card-body card">
                    {
                      <h3 className="components-user-profile-profile-info-card__heading-2">
                        {ui.text($.t('profile.linkedProfileSources'))}
                      </h3>
                    }
                    {
                      <p className="components-user-profile-profile-info-card__description-4">
                        {ui.text($.t('profile.linkedProfileSourcesDescription'))}
                      </p>
                    }
                    {
                      <div className="components-user-profile-profile-info-card__panel-15">
                        {ui.list($.sourceHints, (hint) => (
                          <div key={hint.key} className="components-user-profile-profile-info-card__panel-16">
                            {
                              <Icon
                                {...ui.props({
                                  name: 'link',
                                  size: 'sm',
                                  className: 'components-user-profile-profile-info-card__icon',
                                })}
                              />
                            }
                            {<span>{ui.text(hint.text)}</span>}
                          </div>
                        ))}
                      </div>
                    }
                  </section>
                ) : null}
              </div>
            }
          </div>
        }
      </div>
    )
  },
)
