const assert = require('node:assert/strict')
const { chromium } = require('playwright')
const { docker, open, request, site, address, start } = require('./local-proxy-site.cjs')

async function main() {
  const [image, mode = 'after'] = process.argv.slice(2)
  const supported = ['openai']
  const removed = ['antigravity', 'deepseek', 'typesafe', 'anthropic', 'gemini', 'grok', 'kimi', 'zhipu', 'minimax', 'opencode_go']
  const containers = []
  let browser
  try {
    const { base, auth, call } = await site(containers, image)
    browser = await chromium.launch({ channel: 'chrome', headless: true })
    for (const width of [1280, 390]) {
      const page = await open(browser, base, auth, width)
      await page.goto(base + '/admin/accounts')
      await page.getByRole('button', { name: /create account|添加账号|创建账号/i }).first().click()
      const choices = page.locator('[data-tour="account-form-platform"]')
      await choices.waitFor()
      if (mode !== 'before') {
        assert.deepEqual((await choices.locator('button').allTextContents()).map(s => s.trim()),
          ['OpenAI'])
        for (const button of await choices.locator('button').all()) {
          await button.click()
          assert.equal(await button.getAttribute('aria-pressed'), 'true')
        }
      }
      await page.screenshot({ path: `.cache/account-platforms-${mode}-${width}.png` })
      await page.close()
      console.log('PASS platform picker', mode, width)
    }
    if (mode === 'before' || mode === 'ui') return
    const path = 'admin/accounts'
    const draft = platform => ({
      name: platform, platform, type: platform === 'antigravity' ? 'oauth' : 'apikey',
      credentials: { api_key: 'synthetic-' + platform }, concurrency: 0,
    })
    for (const platform of supported) {
      const row = await call(path, 'POST', draft(platform))
      assert.equal(row.platform, platform)
    }
    console.log('PASS create OpenAI account')
    for (const platform of [...removed, 'unknown']) {
      await request(base, '/api/v1/' + path, 'POST', auth.access_token, draft(platform), 400)
    }
    console.log('PASS reject removed and unknown platforms')
    const history = await call(path + '/data', 'POST', { data: { proxies: [], accounts: removed.map(draft) } })
    assert.equal(history.account_created, removed.length)
    const list = await call(path + '?page_size=2&page=2', 'GET')
    assert.equal(list.total, 1)
    assert.equal(list.items.length, 0)
    assert.equal((await call(path + '?platform=grok', 'GET')).total, 0)
    console.log('PASS mixed-platform import and operational pagination')
    const backup = await call(path + '/data', 'GET')
    assert.deepEqual(backup.accounts.map(a => a.platform).sort(), [...removed, ...supported].sort())
    console.log('PASS backup includes historical accounts')
    const group = await call('admin/groups', 'POST', { name: 'OpenAI default' })
    assert.equal(group.platform, 'openai')
    for (const platform of [...removed, 'composite']) {
      await request(base, '/api/v1/admin/groups', 'POST', auth.access_token, { name: platform, platform }, 400)
      await request(base, '/api/v1/admin/channels', 'POST', auth.access_token,
        { name: platform, model_mapping: { [platform]: { sample: 'internal' } } }, 400)
    }
    const { models } = await call(`admin/groups/${group.id}/models-list-candidates`, 'GET')
    assert.ok(models.includes('gpt-6.2-sol') && !models.some(id => /^(claude|grok|deepseek|jev|gemini)/.test(id)))
    console.log('PASS group defaults, reject composite, candidate models and channels')
    for (const route of ['/api/v1/admin/antigravity/oauth/auth-url', '/antigravity/v1/messages', '/v1/systemone', '/v1/videos', '/v1/tts', '/v1beta/models/test:generateContent']) {
      const result = await fetch(base + route, { method: 'POST', headers: { Authorization: `Bearer ${auth.access_token}` } })
      assert.ok([404, 405].includes(result.status), `unexpected status ${result.status} on ${route}`)
    }
    console.log('PASS retired provider endpoints')
    const previous = process.argv[4]
    if (!previous) return
    const old = await site(containers, previous)
    const prior = await old.call('admin/groups', 'POST', { name: 'Old', platform: 'deepseek' })
    const keep = await old.call('admin/groups', 'POST', { name: 'Keep', platform: 'openai' })
    const legacyKey = await old.call('keys', 'POST', { name: 'Legacy', group_id: prior.id })
    await old.call('admin/accounts', 'POST', { ...draft('deepseek'), group_ids: [prior.id] })
    await old.call('admin/accounts', 'POST', { ...draft('openai'), group_ids: [keep.id] })
    docker('stop', old.id)
    const upgraded = start(containers, image, ['--volumes-from', old.id])
    const root = await address(upgraded)
    const login = await request(root, '/api/v1/auth/login', 'POST', null, old.admin)
    const read = route => request(root, '/api/v1/' + route, 'GET', login.access_token)
    assert.deepEqual((await read('admin/groups')).items.map(g => g.id), [keep.id])
    assert.deepEqual((await read('admin/accounts')).items.map(a => a.platform), ['openai'])
    assert.deepEqual((await read('admin/accounts/data')).accounts.map(a => a.platform).sort(), ['deepseek', 'openai'])
    const blocked = await fetch(root + '/v1/models', { headers: { 'x-api-key': legacyKey.key } })
    assert.equal(blocked.status, 403)
    console.log('PASS upgrade from 0459 preserves mixed backup, isolates old group and denies legacy Key')
  } finally {
    if (browser) await browser.close()
    for (const id of containers.reverse()) docker('rm', '-fv', id)
  }
}

main().catch(e => { console.error(e.message); process.exitCode = 1 })
