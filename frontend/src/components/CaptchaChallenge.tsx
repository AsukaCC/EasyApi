import { shallowRef as handleRef } from '@/ui/state'
import TurnstileWidget from '@/components/TurnstileWidget'
import TencentCaptchaGate from '@/components/TencentCaptchaGate'
import AliyunCaptchaWidget from '@/components/AliyunCaptchaWidget'
export interface ActionCaptchaResult {
  token: string
  randstr: string
}

import * as ui from '@/ui/view'

export default ui.view(
  'CaptchaChallenge',
  [
    'siteKey',
    'turnstileEnabled',
    'turnstileSiteKey',
    'tencentEnabled',
    'tencentAppId',
    'tencentRegion',
    'aliyunEnabled',
    'aliyunSceneId',
    'aliyunPrefix',
    'aliyunRegion',
  ],
  ['onVerify', 'onExpire', 'onError'],
  ['turnstileEnabled', 'tencentEnabled', 'aliyunEnabled'],
  (ctx) => {
    // ActionCaptchaResult 动作触发式验证（腾讯/阿里云弹窗）的结果：
    // 腾讯 token=ticket、randstr 非空；阿里云 token=captchaVerifyParam、randstr 恒为空。

    const props = ctx.inputs<{
      siteKey?: string
      turnstileEnabled: boolean
      turnstileSiteKey: string
      tencentEnabled: boolean
      tencentAppId: string
      tencentRegion?: string
      aliyunEnabled?: boolean
      aliyunSceneId?: string
      aliyunPrefix?: string
      aliyunRegion?: string
    }>()

    const emit = ctx.events<{
      verify: [tokenOrTicket: string, randstr: string]
      expire: []
      error: []
    }>()

    const turnstileRef = handleRef<React.ComponentRef<typeof TurnstileWidget> | null>(null)
    const tencentRef = handleRef<React.ComponentRef<typeof TencentCaptchaGate> | null>(null)
    const aliyunRef = handleRef<React.ComponentRef<typeof AliyunCaptchaWidget> | null>(null)

    function reset(): void {
      turnstileRef.value?.reset()
      tencentRef.value?.reset()
      aliyunRef.value?.reset()
    }

    // verifyAction 弹出当前启用的动作触发式验证码（腾讯/阿里云）并等待结果；
    // 用户关闭弹窗返回 null，验证异常 emit('error') 并返回 null。
    async function verifyAction(): Promise<ActionCaptchaResult | null> {
      if (props.tencentEnabled && props.tencentAppId) {
        try {
          const proof = (await tencentRef.value?.verify()) ?? null
          if (!proof) return null
          return { token: proof.ticket, randstr: proof.randstr }
        } catch {
          emit('error')
          return null
        }
      }
      if (props.aliyunEnabled && props.aliyunSceneId && props.aliyunPrefix) {
        try {
          const param = (await aliyunRef.value?.verify()) ?? null
          if (!param) return null
          return { token: param, randstr: '' }
        } catch {
          emit('error')
          return null
        }
      }
      return null
    }

    const exposedHandle = ctx.expose({ reset, verifyAction })

    const $ = ui.bindings({ emit })
    return Object.assign(
      () =>
        ctx.props.turnstileEnabled && ctx.props.turnstileSiteKey ? (
          <TurnstileWidget
            {...ui.props({
              ref: ctx.attach('turnstileRef', turnstileRef),
              siteKey: ctx.props.turnstileSiteKey,
              onVerify: (token: string) => $.emit('verify', token, ''),
              onExpire: () => {
                $.emit('expire')
              },
              onError: () => {
                $.emit('error')
              },
            })}
          />
        ) : ctx.props.tencentEnabled && ctx.props.tencentAppId ? (
          <TencentCaptchaGate
            {...ui.props({
              ref: ctx.attach('tencentRef', tencentRef),
              appId: ctx.props.tencentAppId,
              region: ctx.props.tencentRegion,
            })}
          />
        ) : ctx.props.aliyunEnabled && ctx.props.aliyunSceneId && ctx.props.aliyunPrefix ? (
          <AliyunCaptchaWidget
            {...ui.props({
              ref: ctx.attach('aliyunRef', aliyunRef),
              sceneId: ctx.props.aliyunSceneId,
              prefix: ctx.props.aliyunPrefix,
              region: ctx.props.aliyunRegion === 'sgp' ? 'sgp' : 'cn',
              onVerify: (param: string) => $.emit('verify', param, ''),
              onExpire: () => {
                $.emit('expire')
              },
              onError: () => {
                $.emit('error')
              },
            })}
          />
        ) : null,
      { handle: exposedHandle },
    )
  },
)
