// Only disposable Docker sites and synthetic fixtures. Use the 0460 build as the second image.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { site, request, docker, open, address, start } = require('./local-proxy-site.cjs')
const containers = []
const [current, previous] = process.argv.slice(2)

async function exercise(browser, { base, auth, call }, before) {
  const member = { email: 'reader@example.test', password: randomUUID() }
  await call('admin/users', 'POST', member)
  const login = await request(base, '/api/v1/auth/login', 'POST', null, member)
  for (const width of [1280, 390]) {
    const page = await open(browser, base, auth, width)
    await page.goto(base + '/admin/groups')
    await page.locator('[data-tour="groups-create-btn"]').click()
    const name = page.locator('[data-tour="group-form-name"]')
    await name.waitFor()
    await page.evaluate(async () => {
      await document.fonts.ready
      await Promise.allSettled(document.getAnimations().filter(animation =>
        Number.isFinite(animation.effect?.getComputedTiming().endTime)).map(animation => animation.finished))
    })
    await page.screenshot({ path: `.cache/group-${before ? 'before' : 'after'}-${width}.png`, animations: 'disabled' })
    const picker = page.locator('[data-tour="group-form-platform"]')
    if (before) {
      assert.match(await picker.innerText(), /Composite/i)
      await page.close()
      continue
    }
    assert.equal(await picker.count(), 0)
    assert.doesNotMatch(await page.locator('body').innerText(), /composite/i)
    const submit = async (form, method) => {
      const result = page.waitForResponse(r => r.request().method() === method && r.url().includes('/api/v1/admin/groups'))
      await page.locator(`button[form="${form}-group-form"]`).click()
      const response = await result
      assert.equal(response.status(), 200)
      const group = (await response.json()).data
      assert.equal(group.platform, 'openai')
      return group
    }
    await name.fill(`Team ${width}`)
    const created = await submit('create', 'POST')
    const row = page.locator('tr, .data-table__mobile-card').filter({ hasText: created.name }).first()
    await row.locator('.views-admin-groups-view__action-2').click()
    await page.locator('[data-tour="edit-group-form-name"]').fill(`Updated ${width}`)
    assert.equal(await picker.count(), 0)
    const edited = await submit('edit', 'PUT')
    assert.equal(edited.id, created.id)
    assert.equal(edited.name, `Updated ${width}`)
    assert.equal((await call(`admin/groups/${created.id}`, 'GET')).name, edited.name)
    await page.close()
    console.log('PASS create and edit', width)
    const regular = await open(browser, base, login, width)
    await regular.goto(base + '/admin/groups')
    await regular.waitForURL(url => url.pathname !== '/admin/groups')
    await regular.close()
    console.log('PASS member guard', width)
  }
}

async function checkUpgrade(old) {
  const active = await old.call('admin/groups', 'POST', { name: 'Keep' })
  const group = await old.call('admin/groups', 'POST', { name: 'Archive', platform: 'composite' })
  const path = `/api/v1/admin/groups/${group.id}`
  await request(old.base, path + '/composite-routes', 'POST', old.auth.access_token,
    { public_model: 'alias', target_platform: 'openai', upstream_model: 'gpt-6.2-sol', endpoint: 'responses' }, 201)
  const legacy = await old.call('keys', 'POST', { name: 'Archive', group_id: group.id })
  docker('stop', old.id)
  const upgraded = start(containers, current, ['--volumes-from', old.id])
  const base = await address(upgraded)
  const auth = await request(base, '/api/v1/auth/login', 'POST', null, old.admin)
  const list = await request(base, '/api/v1/admin/groups', 'GET', auth.access_token)
  assert.deepEqual(list.items.map(g => g.id), [active.id])
  for (const method of ['GET', 'PUT', 'DELETE']) {
    await request(base, path, method, auth.access_token, method === 'PUT' ? {name: 'Reuse'} : undefined, 404)
  }
  assert.equal((await fetch(base + '/v1/models', { headers: { 'x-api-key': legacy.key } })).status, 403)
  console.log('PASS 0460 upgrade, archived group isolation, legacy Key denied')
}

async function main() {
  const browser = await chromium.launch({ channel: 'chrome', headless: true })
  try {
    if (previous) {
      const old = await site(containers, previous)
      await exercise(browser, old, true)
      await checkUpgrade(old)
    }
    const fresh = await site(containers, current)
    const candidates = 'admin/groups/models-list-candidates'
    const defaults = (await fresh.call(candidates, 'GET')).models
    assert.equal(defaults.length, 23)
    assert(defaults.includes('gpt-6.2-sol'))
    assert.deepEqual((await fresh.call(candidates + '?platform=openai', 'GET')).models, defaults)
    assert.deepEqual((await fresh.call(candidates + '?platform=%20', 'GET')).models, defaults)
    for (const retired of ['composite', 'anthropic', 'grok']) {
      assert.deepEqual((await fresh.call(candidates + '?platform=' + retired, 'GET')).models, [])
    }
    console.log('PASS implicit OpenAI candidates and retired platform isolation')
    await exercise(browser, fresh, false)
    await request(fresh.base, '/api/v1/admin/groups', 'POST', fresh.auth.access_token, { name: 'Rejected', platform: 'composite' }, 400)
    const group = await fresh.call('admin/groups', 'POST', { name: 'Default' })
    assert.equal(group.platform, 'openai')
    await request(fresh.base, `/api/v1/admin/groups/${group.id}`, 'PUT', fresh.auth.access_token, { platform: 'composite' }, 400)
    console.log('PASS default and explicit platform constraints')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm', '-fv', id)
  }
}
main().catch(e => { console.error(e.message); process.exitCode = 1 })
