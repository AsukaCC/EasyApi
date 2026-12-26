import { describe, expect, it, vi } from 'vitest'
import { resolveDocumentTitle, resolveRouteDocumentTitle, resolveRouteMetaKeys } from '@/router/title'

// 语言包在测试环境是懒加载的，这里只提供本文件用到的几个 key，其余原样返回 key（触发 meta.title 回退）。
vi.mock('@/i18n', () => {
  const messages: Record<string, string> = {
    'nav.recharge': '充值',
    'nav.gatewayModels': '模型管理',
  }
  return { i18n: { global: { t: (key: string) => messages[key] ?? key } } }
})

describe('resolveDocumentTitle', () => {
  it('路由存在标题时，使用“路由标题 - 站点名”格式', () => {
    expect(resolveDocumentTitle('Usage Records', 'My Site')).toBe('Usage Records - My Site')
  })

  it('路由无标题时，回退到站点名', () => {
    expect(resolveDocumentTitle(undefined, 'My Site')).toBe('My Site')
  })

  it('空值和旧默认站名使用当前品牌，保留自定义名称', () => {
    expect(resolveDocumentTitle('Dashboard', '')).toBe('Dashboard - EasyApi')
    expect(resolveDocumentTitle(undefined, '   ')).toBe('EasyApi')
    expect(resolveDocumentTitle('登录', ' EasySub2api ')).toBe('登录 - EasyApi')
    expect(resolveDocumentTitle('登录', ' My EasySub2api ')).toBe('登录 - My EasySub2api')
  })

  it('站点名变更时仅影响后续路由标题计算', () => {
    const before = resolveDocumentTitle('Admin Dashboard', 'Alpha')
    const after = resolveDocumentTitle('Admin Dashboard', 'Beta')

    expect(before).toBe('Admin Dashboard - Alpha')
    expect(after).toBe('Admin Dashboard - Beta')
  })
})

describe('resolveRouteDocumentTitle', () => {
  it('自定义页面菜单加载后，使用菜单名称作为标题', () => {
    const route = {
      name: 'CustomPage',
      params: { id: 'scheduler' },
      meta: {
        title: 'Custom Page'
      }
    }

    expect(resolveRouteDocumentTitle(route, 'EzouAPI')).toBe('Custom Page - EzouAPI')
    expect(resolveRouteDocumentTitle(route, 'EzouAPI', [
      {
        id: 'scheduler',
        label: '账号调度器',
        icon_svg: '',
        url: 'https://example.com',
        visibility: 'admin',
        sort_order: 0
      }
    ])).toBe('账号调度器 - EzouAPI')
  })
})

describe('route metadata', () => {
  it.each([
    ['Recharge', 'nav.recharge', 'purchase.rechargeDescription', '充值'],
    ['AdminGatewayModels', 'nav.gatewayModels', undefined, '模型管理'],
  ])('uses the localized route title for %s', (name, titleKey, descriptionKey, title) => {
    const route = { name, params: {}, meta: { titleKey, descriptionKey } }
    expect(resolveRouteMetaKeys(route)).toEqual({ titleKey, descriptionKey })
    expect(resolveRouteDocumentTitle(route, 'Example')).toBe(title + ' - Example')
  })

  it('falls back to the static title for an unknown translation', () => {
    const route = { name: 'Unknown', params: {}, meta: { titleKey: 'missing', title: 'Usage' } }
    expect(resolveRouteDocumentTitle(route, 'Example')).toBe('Usage - Example')
  })
})
