const fs = require('node:fs')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { site, open, docker, request, start, address } = require('./local-proxy-site.cjs')

// Exercise the registered page entries against an isolated installation with synthetic users.
async function main() {
  const [image, phase = 'after'] = process.argv.slice(2)
  const folder = '.cache/layout-' + phase
  fs.mkdirSync(folder, { recursive: true })
  const source = fs.readFileSync('frontend/src/router/index.ts', 'utf8')
  const entries = source.split(/(?=^    path: )/m).filter(block => block.includes('component: () => import('))
  const containers = []
  const results = []
  let browser
  try {
    const { base, auth, call } = await site(containers, image, ['--volume', '/data', '-e', 'OPS_ENABLED=true'])
    const settings = {
      ops_monitoring_enabled: true, model_plaza_require_auth: false, usage_guide_enabled: true,
      risk_control_enabled: true
    }
    for (const name of ['model_plaza', 'channel_monitor', 'available_channels', 'affiliate', 'payment', 'support_tickets']) {
      settings[name + '_enabled'] = true
      settings[name + '_user_visible'] = true
    }
    await call('admin/settings', 'PUT', settings)
    const member = { email: 'layout@example.test', password: randomUUID() }
    await call('admin/users', 'POST', member)
    const login = await request(base, '/api/v1/auth/login', 'POST', null, member)
    const setupBase = await address(start(containers, image))
    browser = await chromium.launch({ channel: 'chrome' })
    for (const width of [1280, 390]) {
      const publicPage = await browser.newPage({ viewport: { width, height: 860 } })
      await publicPage.route('**/*', r => new URL(r.request().url()).origin === base ? r.continue() : r.abort())
      // Playwright's serviceWorkers: 'block' injects navigator.serviceWorker
      // access into the opaque-origin email preview. Keep its sandbox intact.
      const admin = await open(browser, base, auth, width, false, 'allow')
      const user = await open(browser, base, login, width)
      const setupPage = await browser.newPage({ viewport: { width, height: 860 } })
      await setupPage.route('**/*', r => new URL(r.request().url()).origin === setupBase ? r.continue() : r.abort())
      for (const meta of entries) {
        const route = meta.match(/^    path: '([^']+)'/)[1]
        const path = route.replace(':documentId', 'terms').replace(':id', 'layout').replace(':pathMatch(.*)*', 'layout-missing')
        const useMember = meta.includes('requiresAuth: true') || ['/layout-missing', '/feature-unavailable', '/model-plaza', '/payment/stripe', '/payment/airwallex'].includes(path)
        let page = useMember ? user : publicPage
        if (path.startsWith('/admin/')) page = admin
        if (path === '/setup') page = setupPage
        const errors = []
        const onError = e => errors.push(e.name + ': ' + e.message.slice(0, 200))
        page.on('pageerror', onError)
        try {
          await page.goto((page === setupPage ? setupBase : base) + path, { waitUntil: 'domcontentloaded' })
          await page.waitForFunction(() => document.querySelector('#app')?.innerText.trim().length > 5, { }, { timeout: 6000 })
          await page.evaluate(() => document.fonts.ready)
          await page.waitForTimeout(250)
          const actual = new URL(page.url()).pathname
          const overflow = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)
          const status = errors.length ? 'error' : actual !== path ? 'redirect' : overflow > 1 ? 'overflow' : 'rendered'
          results.push({ route, width, actual, status, overflow, errors })
          if (actual === path && ['/login', '/admin/channels/pricing', '/model-plaza', '/dashboard', '/admin/settings/platform'].includes(path)) {
            await page.screenshot({ path: folder + '/' + path.slice(1).replaceAll('/', '-') + '-' + width + '.png' })
          }
        } catch (error) {
          results.push({ route, width, status: 'error', errors: [...errors, error.message.slice(0, 200)] })
        } finally {
          page.off('pageerror', onError)
        }
      }
      for (const page of [admin, user, publicPage, setupPage]) await page.close()
    }
  } finally {
    if (browser) await browser.close()
    for (const id of containers) docker('rm', '-fv', id)
    fs.writeFileSync(folder + '/routes.json', JSON.stringify(results, null, 2))
  }
  console.log(results.reduce((counts, row) => ({ ...counts, [row.status]: (counts[row.status] || 0) + 1 }), {}))
  if (results.some(r => ['overflow', 'error'].includes(r.status))) process.exitCode = 1
}
main().catch(error => { console.error(error.message); process.exitCode = 1 })
