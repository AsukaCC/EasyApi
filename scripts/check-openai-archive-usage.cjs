// A forced refresh must never activate a provider from a historical backup.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { site, docker, request } = require('./local-proxy-site.cjs')
const containers = []
async function run(image) {
  assert.ok(image)
  const { call, id, base, auth } = await site(containers, image)
  const root = 'admin/accounts'
  const entries = ['anthropic', 'gemini', 'grok', 'antigravity', 'openai'].map(platform => ({
    name: platform, platform, type: platform === 'openai' ? 'setup-token' : 'oauth',
    credentials: { access_token: randomUUID(), base_url: 'https://fixture.invalid' },
    extra: { passive_usage_7d_utilization: 0.2 }
  }))
  const receipt = await call(root + '/data', 'POST', { data: { proxies: [], accounts: entries } })
  assert.equal(receipt.account_created, entries.length)
  const node = 'node@sha256:e9f565d32859f0cbfb52125eafe8be39390f24dac302dc3cdf566e8ba3ab21ee'
  const read = () => JSON.parse(docker('run', '--rm', '--network', 'none', '--user', '10001:10001', '--volumes-from', id + ':ro',
    node, 'node', '--disable-warning=ExperimentalWarning', '-e', `
      const db = new (require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite', { readOnly: true })
      const rows = db.prepare('SELECT platform,id,envelope,status,updated_at FROM upstream_accounts JOIN upstream_account_data ON id=account_id ORDER BY platform').all()
      const hash = require('node:crypto').createHash('sha256').update(JSON.stringify(rows)).digest('hex')
      const calls = db.prepare('SELECT COUNT(*) n FROM message_calls').get().n
      console.log(JSON.stringify({ ids:Object.fromEntries(rows.map(r=>[r.platform,r.id])),hash,calls }))
      db.close()`))
  const before = read()
  const { ids } = before
  assert.equal(Object.keys(ids).length, entries.length)
  assert.deepEqual((await call(root, 'GET')).items.map(a=>a.id), [ids.openai])
  for (const platform of ['anthropic','gemini','grok','antigravity']) {
    await request(base, `/api/v1/${root}/${ids[platform]}/refresh`, 'POST', auth.access_token, {}, 404)
  }
  console.log('PASS archived accounts hidden and token refresh denied')
  const batch = await call(root + '/usage/batch', 'POST', { account_ids: Object.values(ids), force: true })
  assert.equal(batch.usage[ids.anthropic].seven_day.utilization, 20)
  assert.equal(batch.usage[ids.openai].five_hour.utilization, 0)
  assert.deepEqual(Object.keys(batch.errors),[ids.antigravity])
  for (const platform of ['anthropic','gemini','grok']) {
    const info = await call(`${root}/${ids[platform]}/usage?source=active&force=true`, 'GET')
    assert.ok(info && batch.usage[ids[platform]])
    if (platform === 'anthropic') assert.equal(info.seven_day.utilization, 20)
    if (platform === 'gemini') assert.equal(info.gemini_shared_daily?.limit_requests, batch.usage[ids.gemini].gemini_shared_daily?.limit_requests)
    if (platform === 'grok') assert.equal(info.source,'passive')
  }
  await request(base,`/api/v1/${root}/${ids.antigravity}/usage?force=true`, 'GET', auth.access_token, undefined, 501)
  console.log('PASS forced single and batch read local data or report unavailable')
  assert.equal(before.calls, 0)
  assert.ok(JSON.stringify(before) === JSON.stringify(read()))
  console.log('PASS sealed rows, status, timestamps and call count unchanged')
}
run(process.argv[2]).catch(error => {
  console.error('FAIL archive usage', error.stack?.match(/check-openai-archive-usage.cjs:(\d+)/)?.[1], Number.isInteger(error.actual) ? error.actual : error.name)
  process.exitCode = 1
}).finally(() => { for (const id of containers) docker('rm','-fv',id) })
