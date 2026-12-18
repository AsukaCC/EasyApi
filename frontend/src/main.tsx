import { RouterProvider } from 'react-router-dom'
import { createRoot } from 'react-dom/client'
import { Suspense } from 'react'
import App from './App'
import router from './router'
import { initI18n } from './i18n'
import { useAppStore } from '@/stores/app'
import { updateFavicon } from '@/utils/branding'
import { isIOSDevice } from '@/utils/device'
import { initCustomBackground } from '@/utils/customBackground'
import { applyResolvedThemeAccent } from '@/utils/themeAccent'
import { installPressEffect } from '@/utils/pressEffect'
import { migrateLegacyBrowserStorage } from '@/utils/migrateLegacyStorage'
import './styles/liquid.css'
import './styles/main.scss'

function initIOSViewportZoomFix() {
  // iOS Safari 在输入框字号小于 16px 时聚焦会自动放大页面，且失焦后不会恢复。
  // 限制 maximum-scale 可阻止该行为；iOS 10+ 用户仍可双指手动缩放，不影响可访问性。
  // 仅在 iOS 设备上注入，避免影响 Android Chrome 的手动缩放能力。
  if (!isIOSDevice()) return

  const viewport = document.querySelector('meta[name="viewport"]')
  if (!viewport) return

  const content = viewport.getAttribute('content') || ''
  if (/maximum-scale/i.test(content)) return
  viewport.setAttribute('content', `${content}, maximum-scale=1.0`)
}

function initThemeClass() {
  const savedTheme = localStorage.getItem('theme')
  const shouldUseDark =
    savedTheme === 'dark' || (!savedTheme && window.matchMedia('(prefers-color-scheme: dark)').matches)
  document.documentElement.classList.toggle('dark', shouldUseDark)
  applyResolvedThemeAccent()
}

async function bootstrap() {
  migrateLegacyBrowserStorage()
  // Apply theme class globally before app mount to keep all routes consistent.
  initThemeClass()
  initCustomBackground()
  initIOSViewportZoomFix()
  installPressEffect()

  const appStore = useAppStore()
  appStore.initFromInjectedConfig()

  // Set document title immediately after config is loaded
  if (appStore.siteName) {
    document.title = `${appStore.siteName} - AI API Gateway`
  }
  updateFavicon(appStore.siteLogo)

  await initI18n()

  const root = createRoot(document.getElementById('app')!)
  root.render(
    <Suspense fallback={<progress />}>
      <RouterProvider router={router.start(App)} />
    </Suspense>,
  )
}

bootstrap()
