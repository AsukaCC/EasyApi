// Exercise the exact retired method/path pairs from the pinned inventory.
const assert = require('node:assert/strict')
const { execFileSync } = require('node:child_process')
const { randomUUID } = require('node:crypto')
const { site, docker, request } = require('./local-proxy-site.cjs')
const containers = []
async function run(image) {
  assert.ok(image)
  const retired = JSON.parse(execFileSync('python3', ['-c', `
import json, runpy
scope = runpy.run_path('check-http-scope.py')
names = ['ANTHROPIC_ONLY', 'GROK_ACCOUNT_ADMIN', 'GEMINI_ACCOUNT_ADMIN', 'RETIRED_PROVIDER_OPERATIONS']
print(json.dumps(sorted(set().union(*(scope[name] for name in names)))))`], { cwd: __dirname, encoding: 'utf8' }))
  assert.equal(retired.length, 107)
  const { call, base, auth } = await site(containers, image)
  const group = await call('admin/groups', 'POST', { name: 'OpenAI boundary' })
  assert.equal(group.platform, 'openai')
  const account = await call('admin/accounts', 'POST', { name: 'Mock', platform: 'openai', type: 'apikey',
    group_ids: [group.id], credentials: { api_key: randomUUID(), base_url: 'https://fixture.invalid' } })
  const member = { email: 'route@example.test', password: randomUUID() }
  await call('admin/users', 'POST', { ...member, balance: 1, balance_type: 'recharge' })
  const user = await request(base, '/api/v1/auth/login', 'POST', null, member)
  const { key } = await request(base, '/api/v1/keys', 'POST', user.access_token, { name: 'Boundary', group_id: group.id })
  const headers = { authorization: 'Bearer ' + key }
  const models = await fetch(base + '/v1/models', { headers })
  assert.equal(models.status, 200)
  await models.body.cancel()
  // POST on any single account detail path goes through the admin guard and
  // GET/PUT/DELETE method router. Compare against an existing account ID.
  const before = await call('admin/accounts/' + account.id, 'GET')
  const detail = await fetch(base + '/api/v1/admin/accounts/' + account.id, {
    method: 'POST', headers: { authorization: 'Bearer ' + auth.access_token }
  })
  assert.equal(detail.status, 405)
  const allow = detail.headers.get('allow')
  assert.ok(allow && !allow.includes('POST'))
  await detail.body.cancel()
  let passed = 0
  let shadowed = 0
  for (const [method, pattern] of retired) {
    const path = pattern.replace('/groups/{}', '/groups/' + group.id)
      .replace('/accounts/{}', '/accounts/' + account.id).replace('{}', randomUUID()).replace('{*}', 'fixture:generateContent')
    const access = path.startsWith('/api/') ? auth.access_token : key
    const matchesDetail = method === 'POST' && /^\/api\/v1\/admin\/accounts\/[^/]+$/.test(path)
    if (matchesDetail) shadowed++
    let valid = true
    for (const actor of [null, access]) {
      const res = await fetch(base + path, { method, redirect: 'manual',
        headers: { accept: actor ? 'application/json' : 'text/html', 'content-type': 'application/json',
          ...(actor ? { authorization: 'Bearer ' + actor } : {}) },
        body: method === 'GET' ? undefined : '{}' })
      const expected = matchesDetail ? (actor ? 405 : 401) : 404
      const bytes = await res.arrayBuffer()
      if (res.status !== expected || (expected !== 401 && bytes.byteLength !== 0) ||
          (expected === 405 && res.headers.get('allow') !== allow)) {
        console.error('FAIL', method, pattern, res.status)
        valid = false
      }
    }
    if (valid) passed++
  }
  console.log('Checked retired operations', passed, '/', retired.length)
  assert.equal(passed, retired.length)
  assert.equal(shadowed, 7)
  const after = await call('admin/accounts/' + account.id, 'GET')
  assert.ok(require('node:util').isDeepStrictEqual(before, after))
  assert.equal((await call('admin/accounts', 'GET')).items.length, 1)
  assert.equal((await call('admin/groups/' + group.id, 'GET')).platform, 'openai')
  console.log('PASS OpenAI group and account remain accessible')
}
run(process.argv[2]).catch(error => {
  console.error('FAIL scope', error.stack?.match(/check-retired-routes-docker.cjs:(\d+)/)?.[1], Number.isInteger(error.actual) ? error.actual : error.name)
  process.exitCode = 1
}).finally(() => { for (const id of containers) docker('rm', '-fv', id) })
