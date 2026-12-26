import { defineConfig, loadEnv, Plugin } from 'vite'
import react from '@vitejs/plugin-react'
import { resolve } from 'path'
import { siteDisplayName } from './src/utils/siteName'

function escapeHtml(value: string): string {
  return value.replace(
    /[&<>"']/g,
    (character) =>
      ({
        '&': '&amp;',
        '<': '&lt;',
        '>': '&gt;',
        '"': '&quot;',
        "'": '&#39;',
      })[character] || character,
  )
}

function isSafeImageUrl(value: string): boolean {
  const trimmed = value.trim()
  if ((trimmed.startsWith('/') && !trimmed.startsWith('//')) || /^data:image\//i.test(trimmed)) {
    return true
  }
  try {
    const parsed = new URL(trimmed)
    return parsed.protocol === 'http:' || parsed.protocol === 'https:'
  } catch {
    return false
  }
}

function injectBranding(html: string, config: { site_name?: string; site_logo?: string }): string {
  let brandedHtml = html
  const siteName = siteDisplayName(config.site_name)
  brandedHtml = brandedHtml.replace(
    /<title>[^<]*<\/title>/i,
    () => `<title>${escapeHtml(siteName)} - AI API Gateway</title>`,
  )

  const siteLogo = config.site_logo?.trim()
  if (siteLogo && isSafeImageUrl(siteLogo)) {
    brandedHtml = brandedHtml.replace(
      /<link\s+rel=["']icon["'][^>]*>/i,
      `<link rel="icon" href="${escapeHtml(siteLogo)}" />`,
    )
  }
  return brandedHtml
}

/**
 * Vite 插件：开发模式下注入公开配置到 index.html
 * 与生产模式的后端注入行为保持一致，消除闪烁
 */
function injectPublicSettings(backendUrl: string): Plugin {
  return {
    name: 'inject-public-settings',
    apply: 'serve',
    transformIndexHtml: {
      order: 'pre',
      async handler(html) {
        try {
          const response = await fetch(`${backendUrl}/api/v1/settings/public`, {
            signal: AbortSignal.timeout(2000),
          })
          if (response.ok) {
            const data = await response.json()
            if (data.code === 0 && data.data) {
              const script = `<script>window.__APP_CONFIG__=${JSON.stringify(data.data)};</script>`
              return injectBranding(html, data.data).replace('</head>', `${script}\n</head>`)
            }
          }
        } catch (e) {
          console.warn('[vite] 无法获取公开配置，将回退到 API 调用:', (e as Error).message)
        }
        return html
      },
    },
  }
}

export default defineConfig(({ mode }) => {
  // 加载环境变量
  const env = loadEnv(mode, process.cwd(), '')
  const backendUrl = env.VITE_DEV_PROXY_TARGET || 'http://localhost:8080'
  const devPort = Number(env.VITE_DEV_PORT || 3000)

  return {
    plugins: [react(), injectPublicSettings(backendUrl)],
    resolve: {
      alias: {
        '@': resolve(__dirname, 'src'),
      },
    },
    build: {
      outDir: 'dist',
      emptyOutDir: true,
      rollupOptions: {
        output: {
          /**
           * 手动分包配置
           * 分离第三方库并按功能合并应用代码，避免循环依赖
           */
          manualChunks(id: string) {
            if (id.includes('node_modules')) {
              // 仅匹配运行时包，避免把依赖 React 的 @base-ui/react 等组件库打进同一包。
              if (/\/node_modules\/(react|react-dom|scheduler|react-router|react-router-dom)\//.test(id))
                return 'vendor-react'

              // UI 工具库（较大，单独分离）
              if (id.includes('/xlsx/')) {
                return 'vendor-xlsx'
              }

              // D3 charting modules
              if (id.includes('/node_modules/d3') || id.includes('/node_modules/internmap/')) {
                return 'vendor-d3'
              }

              // Stripe 仅在支付流程中按需加载，避免进入首页公共依赖。
              if (id.includes('/@stripe/stripe-js/')) {
                return 'vendor-stripe'
              }

              if (id.includes('/@airwallex/')) {
                return 'vendor-airwallex'
              }
              if (id.includes('/marked/') || id.includes('/dompurify/')) {
                return 'vendor-markdown'
              }
              if (id.includes('/gsap/')) {
                return 'vendor-gsap'
              }
              if (id.includes('/driver.js') || id.includes('/driver.js/')) {
                return 'vendor-driver'
              }
              if (id.includes('/qrcode/')) {
                return 'vendor-qrcode'
              }
              if (id.includes('/file-saver/')) {
                return 'vendor-filesaver'
              }
              if (id.includes('/sortablejs/')) {
                return 'vendor-dnd'
              }
              if (id.includes('/axios/')) {
                return 'vendor-axios'
              }
              if (id.includes('/dayjs/')) {
                return 'vendor-dayjs'
              }
            }

            // 其余依赖由 Rollup 按引用关系分包，避免 React 与公共依赖互相导入。
          },
        },
      },
    },
    server: {
      host: '0.0.0.0',
      port: devPort,
      proxy: {
        '/api': {
          target: backendUrl,
          changeOrigin: true,
        },
        '/v1': {
          target: backendUrl,
          changeOrigin: true,
        },
        '/setup/': {
          target: backendUrl,
          changeOrigin: true,
        },
      },
    },
  }
})
