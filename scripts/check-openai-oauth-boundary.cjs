// Fresh installation only. No external OAuth exchange or real credentials.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { site, docker, request } = require('./local-proxy-site.cjs')
const containers = []
async function run(image) {
  assert.ok(image)
  const { base, auth, call } = await site(containers, image)
  const member = { email: 'member@example.test', password: randomUUID() }
  await call('admin/users', 'POST', member)
  const user = await request(base, '/api/v1/auth/login', 'POST', null, member)
  const full = await call('admin/settings/admin-api-keys', 'POST', {
    name: 'fixture', enabled: true, confirm_full_access: true, policy: { full_access: true }
  })
  const actors = [{}, { authorization: 'Bearer ' + user.access_token },
    { authorization: 'Bearer ' + auth.access_token }, { 'x-api-key': full.key }]
  const api = base + '/api/v1/admin/'
  for (const [provider, paths] of [
    ['antigravity', ['auth-url', 'exchange-code', 'refresh-token']],
    ['gemini', ['capabilities', 'auth-url', 'exchange-code']]
  ]) {
    for (const action of paths) {
      const method = action === 'capabilities' ? 'GET' : 'POST'
      for (const headers of actors) {
        const result = await fetch(`${api}${provider}/oauth/${action}`, {
          method, headers: { ...headers, 'content-type': 'application/json' }, redirect: 'manual',
          body: method === 'GET' ? undefined : '{}'
        })
        assert.equal(result.status, 404)
        assert.equal((await result.arrayBuffer()).byteLength, 0)
      }
    }
    console.log('PASS retired OAuth routes absent', provider)
  }
  const path = '/api/v1/admin/openai/generate-auth-url'
  await request(base, path, 'POST', null, {}, 401)
  await request(base, path, 'POST', user.access_token, {}, 403)
  const start = await request(base, path, 'POST', auth.access_token, {})
  const url = new URL(start.auth_url)
  assert.equal(url.origin, 'https://auth.openai.com')
  assert.equal(url.pathname, '/oauth/authorize')
  assert.equal(url.searchParams.get('code_challenge_method'), 'S256')
  assert.equal(url.searchParams.get('state')?.length, 64)
  assert.equal(url.searchParams.get('code_challenge')?.length, 43)
  assert.equal(start.session_id?.length, 32)
  assert.equal((await call('admin/accounts', 'GET')).items.length, 0)
  console.log('PASS OpenAI admin authorization URL, no account created')
}
run(process.argv[2]).catch(error => {
  console.error('FAIL OAuth check', error.stack?.match(/check-openai-oauth-boundary.cjs:(\d+)/)?.[1], Number.isInteger(error.actual) ? error.actual : error.name)
  process.exitCode = 1
}).finally(() => { for (const id of containers) docker('rm', '-fv', id) })
