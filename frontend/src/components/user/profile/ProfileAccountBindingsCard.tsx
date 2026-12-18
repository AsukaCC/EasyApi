import ProfileIdentityBindingsSection from '@/components/user/profile/ProfileIdentityBindingsSection'
import type { User } from '@/types'

import * as ui from '@/ui/view'

export default ui.view(
  'ProfileAccountBindingsCard',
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
    ctx.defaults<{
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

    return () => (
      <ProfileIdentityBindingsSection
        {...ui.props({
          user: ctx.props.user,
          dingtalkEnabled: ctx.props.dingtalkEnabled,
          oidcEnabled: ctx.props.oidcEnabled,
          oidcProviderName: ctx.props.oidcProviderName,
          wechatEnabled: ctx.props.wechatEnabled,
          wechatOpenEnabled: ctx.props.wechatOpenEnabled,
          wechatMpEnabled: ctx.props.wechatMpEnabled,
        })}
      />
    )
  },
)
