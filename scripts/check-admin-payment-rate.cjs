// Disposable installation only. The pinned payment routes use admin auth and
// compliance but do not participate in the main admin group's panel RPM limit.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { site, docker, request } = require('./local-proxy-site.cjs')
const containers = []
async function run(image) {
  const { base, auth, call } = await site(containers, image)
  const member = { email: 'member@example.test', password: randomUUID() }
  await call('admin/users', 'POST', member)
  const user = await request(base, '/api/v1/auth/login', 'POST', null, member)
  const config = '/api/v1/admin/payment/config'
  await request(base, config, 'GET', null, undefined, 401)
  await request(base, config, 'GET', user.access_token, undefined, 403)
  console.log('PASS payment config requires admin')
  const createKey = (name, policy) => call('admin/settings/admin-api-keys', 'POST', {
    name, enabled: true, confirm_full_access: policy.full_access === true, policy
  })
  const full = await createKey('admin', { full_access: true })
  const restricted = await createKey('reader', { global_permissions: ['models.defaults.read'] })
  const status = async (path, key) => {
    const res = await fetch(base + path, { headers: { 'x-api-key': key } })
    await res.body.cancel()
    return res.status
  }
  assert.equal(await status(config, restricted.key), 403)
  await call('admin/settings/panel-rate-limit', 'PUT', {
    enabled: true, user_rpm: 1, exempt_admin: false, heavy_rpm: 1, public_ip_rpm: 0
  })
  await call('admin/compliance', 'GET')
  await request(base, '/api/v1/admin/announcements', 'GET', auth.access_token, undefined, 429)
  await call('admin/payment/config', 'GET')
  console.log('PASS admin session retains payment access after panel limit')
  assert.equal(await status('/api/v1/admin/announcements', full.key), 429)
  assert.equal(await status(config, full.key), 200)
  assert.equal(await status(config, restricted.key), 403)
  console.log('PASS admin key respects scope and independent payment routes')
}
run(process.argv[2]).catch(error => {
  console.error('FAIL payment check', error.stack?.match(/check-admin-payment-rate.cjs:(\d+)/)?.[1], Number.isInteger(error.actual) ? error.actual : error.name)
  process.exitCode = 1
}).finally(() => { for (const id of containers) docker('rm', '-fv', id) })
