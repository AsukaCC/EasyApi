// Linux Docker checks for Live admission only. No upstream identity or external calls.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { docker, site, request } = require('./local-proxy-site.cjs')
const containers = []
async function run(image) {
  const { base, call } = await site(containers, image, ['--volume', '/data', '-e', 'EASYAPI_PAID_MESSAGES=1'])
  const user = { email: 'member@example.test', password: randomUUID() }
  await call('admin/users', 'POST', { ...user, balance: 1, balance_type: 'recharge' })
  const member = await request(base, '/api/v1/auth/login', 'POST', null, user)
  const owned = (path, method = 'GET', body) => request(base, '/api/v1/' + path, method, member.access_token, body)
  const group = await call('admin/groups', 'POST', { name: 'Live boundary' })
  const key = await owned('keys', 'POST', { name: 'Live', group_id: group.id, quota: 5, rate_limit_5h: 1 })
  const capability = await call('admin/groups/live-capability', 'GET')
  assert.equal(capability.supported, false)
  assert.ok(capability.reason)
  const paths = ['/v1/live', '/backend-api/codex/realtime/calls']
  const controls = ['/v1/live/missing-call', '/backend-api/codex/missing-call']
  const session = { model: 'gpt-live' }
  const body = JSON.stringify({ sdp: 'v=0', session })
  async function expect(path, payload, status, message) {
    const headers = { 'x-api-key': key.key, accept: 'application/json' }
    if (typeof payload === 'string') headers['content-type'] = 'application/json'
    const res = await fetch(base + path, { method: payload ? 'POST' : 'GET', headers, body: payload,
      redirect: 'manual', signal: AbortSignal.timeout(10000) })
    assert.equal(res.status, status, path)
    assert.equal((await res.json()).error.message, message, path)
  }
  const disabled = 'Live is not enabled for this group'
  for (const path of paths) await expect(path, body, 403, disabled)
  for (const path of controls) await expect(path, undefined, 403, disabled)
  console.log('PASS disabled group denies both offers and controls')
  const updated = await call('admin/groups/' + group.id, 'PUT', { allow_live: true })
  assert.equal(updated.allow_live, true)
  for (const path of paths) {
    const reason = `Live attestation is unavailable: ${capability.reason}`
    await expect(path, body, 503, reason)
    const form = new FormData()
    form.set('sdp', 'v=0')
    form.set('session', JSON.stringify(session))
    await expect(path, form, 503, reason)
    console.log('PASS JSON and multipart offers agree with capability', path)
  }
  for (const path of controls) await expect(path, undefined, 404, 'Live call not found')
  console.log('PASS no control connection for missing calls')
  const detail = await owned('keys/' + key.id)
  assert.equal(detail.quota_used, 0)
  assert.equal(detail.usage_5h, 0)
  assert.equal((await owned('usage')).total, 0)
  assert.equal((await owned('auth/me')).recharge_balance, 1)
  console.log('PASS no usage, wallet or quota charge')
}
run(process.argv[2]).catch(error => {
  console.error('FAIL Live admission', error.stack?.match(/check-openai-live-admission.cjs:(\d+)/)?.[1],
    Number.isInteger(error.actual) ? error.actual : error.name)
  process.exitCode = 1
}).finally(() => { for (const id of containers.reverse()) docker('rm', '-fv', id) })
