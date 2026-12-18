const assert = require('node:assert/strict')
const { readFileSync } = require('node:fs')
const { chromium } = require('playwright')

async function run({ base, user, token }) {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    for (const width of [1280, 390]) {
      const page = await browser.newPage({ viewport: { width, height: 844 }, hasTouch: width === 390, locale: 'zh-CN', serviceWorkers: 'block' })
      const press = locator => width === 390 ? locator.tap() : locator.click()
      await page.route('**/*', route => new URL(route.request().url()).origin === base ? route.continue() : route.abort())
      await page.goto(base + '/login')
      await page.evaluate(({ user, token }) => {
        localStorage.setItem('auth_user', JSON.stringify(user))
        localStorage.setItem('auth_token', token)
        localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`, 'true')
      }, { user, token })
      let writes = 0
      page.on('request', req => {
        if (new URL(req.url()).pathname.startsWith('/api/v1/admin/groups') && req.method() !== 'GET') writes++
      })
      const [capability] = await Promise.all([
        page.waitForResponse(r => new URL(r.url()).pathname === '/api/v1/admin/groups/live-capability'),
        page.goto(base + '/admin/groups'),
      ])
      assert.equal(capability.status(), 200)
      assert.deepEqual((await capability.json()).data, { supported: false, reason: 'live attestation is only supported when EasySub2api runs on macOS; Windows support is not implemented yet' })
      await press(page.locator('[data-tour="groups-create-btn"]:visible'))
      assert.equal(await page.getByRole('tab', { name: 'OpenAI', exact: true }).count(), 0)
      const toggle = page.getByText('允许访问 Live', { exact: true }).locator('..').getByRole('button')
      const warning = page.getByText('当前服务端不支持 Live', { exact: true })
      await press(toggle)
      await warning.waitFor()
      await press(page.getByRole('button', { name: '取消', exact: true }).last())
      await warning.waitFor({ state: 'hidden' })
      assert.equal(await toggle.locator('.toggle-thumb--off').count(), 1)
      await press(toggle)
      await press(page.getByRole('button', { name: '仍然开启', exact: true }))
      await warning.waitFor({ state: 'hidden' })
      assert.equal(await toggle.locator('.toggle-thumb--on').count(), 1)
      assert.equal(writes, 0)
      console.log(`PASS: ${width}px unsupported Live warning, cancel and confirm on unsaved group`)
      await page.close()
    }
  } finally {
    await browser.close()
  }
}

run(JSON.parse(readFileSync(0, 'utf8'))).catch(error => { console.error(error.message); process.exitCode = 1 })
