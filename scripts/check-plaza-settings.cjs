const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { site, open, request, docker } = require('./local-proxy-site.cjs')

async function main() {
  const containers = []
  let browser
  try {
    const { base, auth, call } = await site(containers, process.argv[2])
    const path = '/admin/model-plaza/settings'
    const settingsUrl = '**/api/v1/admin/settings'
    const member = { email: 'plaza-reader@example.test', password: randomUUID() }
    await call('admin/users', 'POST', member)
    const login = await request(base, '/api/v1/auth/login', 'POST', null, member)
    browser = await chromium.launch({ channel: 'chrome' })
    for (const width of [1280, 390]) {
      await call('admin/settings', 'PUT', {
        model_plaza_enabled: false, model_plaza_require_auth: false, model_plaza_description: ''
      })
      const page = await open(browser, base, auth, width)
      page.setDefaultTimeout(8000)
      await page.evaluate(() => localStorage.setItem('easysub2api_locale', 'zh'))
      const requests = []
      const errors = []
      page.on('request', req => requests.push(new URL(req.url()).pathname))
      page.on('pageerror', error => errors.push(error.message))
      await page.goto(base + '/admin/settings/features/model-plaza')
      const form = page.locator('.plaza-form')
      const note = form.getByRole('textbox')
      const save = form.locator('button[type=submit]')
      const toggle = form.getByRole('switch')
      await note.waitFor()
      assert.equal(new URL(page.url()).pathname, path)
      assert.equal(await page.locator('.app-layout__page h1').count(), 1)
      assert.equal(await page.locator('.settings-directory').count(), 0)
      assert.equal(await page.locator('.publication').innerText(), '广场未启用')
      assert.equal(await save.isDisabled(), true)
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true)
      assert.ok(!requests.some(url => /overload-cooldown|upstream-billing-probe|rate-limit-429|stream-timeout/.test(url)))
      console.log('PASS', width, 'direct layout, status, legacy link and request scope')

      const draft = '## 计费说明\n\n价格按分组倍率计算。'
      await note.fill(draft)
      await form.getByRole('button', { name: '预览', exact: true }).click()
      await form.getByRole('heading', { name: '计费说明', exact: true }).waitFor()
      await form.getByRole('button', { name: '继续编辑' }).click()
      assert.equal(await note.inputValue(), draft)
      await page.route(settingsUrl, route => route.request().method() === 'PUT'
        ? route.fulfill({ status: 503, json: { message: 'unavailable' } }) : route.continue())
      await save.click()
      await form.getByText('保存失败，修改已保留。请重试。').waitFor()
      assert.equal(await note.inputValue(), draft)
      await page.unroute(settingsUrl)
      const captureSave = async () => {
        const [res] = await Promise.all([page.waitForResponse(r =>
          r.url().endsWith('/api/v1/admin/settings') && r.request().method() === 'PUT'), save.click()])
        assert.equal(res.status(), 200)
        await form.getByText('保存成功').waitFor()
        return res.request().postDataJSON()
      }
      assert.deepEqual(await captureSave(), { model_plaza_description: draft })
      await page.reload()
      assert.equal(await note.inputValue(), draft)
      console.log('PASS', width, 'Markdown preview, failed save, retry and persisted content')

      await call('admin/settings', 'PUT', { model_plaza_enabled: true, model_plaza_user_visible: true })
      await page.reload()
      await form.getByText('已向用户开放').waitFor()
      await toggle.click()
      assert.deepEqual(await captureSave(), { model_plaza_require_auth: true })
      await page.reload()
      assert.equal(await toggle.isChecked(), true)
      await page.screenshot({ path: 'docs/evidence/plaza-settings/after-' + width + '.png' })
      assert.equal((await fetch(base + '/api/v1/model-plaza')).status, 401)
      const reader = await open(browser, base, login, width)
      await reader.goto(base + '/model-plaza')
      await reader.locator('.plaza-description h2').filter({ hasText: '计费说明' }).waitFor()
      await reader.goto(base + path)
      await reader.waitForURL('**/dashboard')
      await reader.close()
      console.log('PASS', width, 'login requirement, published note and member permissions')
      assert.deepEqual(errors, [])
      await page.close()
    }
  } finally {
    if (browser) await browser.close()
    for (const id of containers) docker('rm', '-fv', id)
  }
}
main().catch(error => { console.error(error.message); process.exitCode = 1 })
