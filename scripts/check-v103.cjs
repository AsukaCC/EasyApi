// Disposable Docker sites with artificial identities. Pass current and optional previous image.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { site, request, docker, open } = require('./local-proxy-site.cjs')
const containers = []
const [current, previous] = process.argv.slice(2)
async function exercise(image, before) {
  const { auth, base, call } = await site(containers, image)
  const group = await call('admin/groups', 'POST', { name: 'North', platform: 'openai', rate_multiplier: 1 })
  const path = `admin/groups/${group.id}`
  const candidates = path + '/models-list-candidates'
  const rule = { name: 'Winter', enabled: true, model: 'alias', start_at: '2020-01-01T00:00:00Z',
    end_at: '2099-01-01T00:00:00Z', discount_coefficient: 0.5 }
  await call(path, 'PUT', { dynamic_rate_rules: [rule], model_forwarding: { alias: 'hop', 'gpt-image-*': 'image-final' } })
  await call('admin/channels', 'POST', { name: 'Relay', group_ids: [group.id], model_mapping: { openai: { HOP: 'internal' } } })
  await call('admin/accounts', 'POST', { name: 'First', platform: 'openai', type: 'apikey', priority: 1, concurrency: 2,
    credentials: { api_key: randomUUID(), base_url: 'https://relay.example.test/v1', model_mapping: { alias: 'final', 'intern*': 'final', final: 'second' },
      model_forwarding: { other: 'via-account' }, compact_model_mapping: { compact: 'compact-final' } }, group_ids: [group.id] })
  const query = '?purpose=dynamic_rate&platform=typesafe'
  const member = { email: 'reader@example.test', password: randomUUID() }
  await call('admin/users', 'POST', member)
  const user = await request(base, '/api/v1/auth/login', 'POST', null, member)
  if (!before) {
    const { models } = await call(candidates + query, 'GET')
    assert.deepEqual(models, [...new Set(models)].sort())
    for (const name of ['final', 'second', 'via-account', 'compact-final', 'image-final']) assert.ok(models.includes(name), name)
    for (const name of ['alias', 'hop', 'internal', 'gpt-image-1', 'jev-latest']) assert.ok(!models.includes(name), name)
    assert.ok(!models.some(m => m.includes('*')))
    assert.ok((await call(candidates, 'GET')).models.includes('alias'))
    console.log('PASS group, channel, account, compact, public names and wildcard isolation')
    await request(base, '/api/v1/' + candidates + query, 'GET', user.access_token, undefined, 403)
    const scoped = await call('admin/settings/admin-api-keys', 'POST', { name: randomUUID(), enabled: true, policy: {
      rules: [{ platforms: ['openai'], group_ids: [group.id], account_types: ['apikey'], permissions: ['groups.models.read'] }] } })
    const scopedGet = route => fetch(base + '/api/v1/' + route + query, { headers: { 'x-api-key': scoped.key } })
    assert.deepEqual((await (await scopedGet(candidates)).json()).data.models, models)
    const other = await call('admin/groups', 'POST', { name: 'South', platform: 'openai' })
    assert.equal((await scopedGet(`admin/groups/${other.id}/models-list-candidates`)).status, 404)
    console.log('PASS member denial and scoped key group boundary')
    await request(base, '/api/v1/admin/groups', 'POST', auth.access_token, { name: 'Composite', platform: 'composite' }, 400)
    const result = await fetch(base + '/api/v1/' + path + '/composite-routes', {method:'POST', headers:{Authorization:`Bearer ${auth.access_token}`}})
    assert.ok([404, 405].includes(result.status))
    console.log('PASS composite groups rejected and route removed')
  }
  if (!process.env.CHROME_BIN) return
  const browser = await require('playwright').chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    for (const width of [1280, 390]) {
      const page = await open(browser, base, auth, width)
      page.setDefaultTimeout(12000)
      await page.goto(base + '/admin/groups')
      const row = page.locator('tr, .data-table__mobile-card').filter({ has: page.getByText('North', { exact: true }) }).first()
      await row.locator('.views-admin-groups-view__action-5').click()
      const select = page.locator('.level-rates-modal__rule select').first()
      if (!before) await select.locator('option[value="final"]').waitFor({state: 'attached', timeout: 10000})
      await page.waitForLoadState('networkidle')
      await select.evaluate(el => el.scrollIntoView({ block: 'center', behavior: 'instant' }))
      assert.equal(await select.inputValue(), 'alias')
      if (!before) assert.match(await select.locator('option[hidden][disabled]').innerText(), /select a target model/)
      await page.screenshot({ path: `docs/evidence/v103/rates-${before ? 'before' : 'after'}-${width}.png`, animations: 'disabled' })
      if (!before) {
        await select.selectOption('final')
        assert.equal(await select.inputValue(), 'final')
        if (width === 390) {
          await page.locator('.level-rates-modal__footer .btn-primary').click()
          await select.waitFor({ state: 'detached' })
          assert.equal((await call(path, 'GET')).dynamic_rate_rules[0].model, 'final')
        }
      }
      await page.close()
      const regular = await open(browser, base, user, width)
      await regular.goto(base + '/admin/groups')
      await regular.waitForURL(url => url.pathname !== '/admin/groups')
      await regular.close()
      console.log('PASS', before ? 'before' : 'after', width, 'member guard and admin selection')
    }
  } finally { await browser.close() }
}
async function run() {
  if (previous) await exercise(previous, true)
  if (current !== '-') await exercise(current, false)
}
run().catch(e => { console.error(e.message.slice(0, 600), e.stack.split('\n').filter(s => s.includes('at exercise')).join(' ')); process.exitCode = 1 })
  .finally(() => { for (const id of containers.reverse()) docker('rm', '-fv', id) })
