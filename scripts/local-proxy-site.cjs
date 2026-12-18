const assert = require('node:assert/strict')
const { execFileSync } = require('node:child_process')
const { randomUUID } = require('node:crypto')
const docker = (...args) => execFileSync('docker', args, { encoding: 'utf8' }).trim()

async function address(id) {
  const addr = docker('port', id, '8080/tcp')
  assert.match(addr, /^127\.0\.0\.1:\d+$/)
  const base = 'http://' + addr
  for (let attempt = 0; attempt < 400; attempt++) {
    if (await fetch(base + '/health').then(r => r.ok).catch(() => false)) return base
    await new Promise(resolve => setTimeout(resolve, 150))
  }
  throw new Error('Test container failed health check')
}

async function request(base, url, method, token, body, expected = 200) {
  const headers = { 'Content-Type': 'application/json' }
  if (token) headers.Authorization = 'Bearer ' + token
  const response = await fetch(base + url, { method, headers, body: JSON.stringify(body) })
  assert.equal(response.status, expected, method + ' ' + url)
  return (await response.json()).data
}

function start(containers, image, args = ['--volume', '/data']) {
  const id = docker('run', '--detach', '--read-only', '--cap-drop=ALL', '--security-opt=no-new-privileges',
    '--publish', '127.0.0.1::8080', ...args, image)
  containers.push(id)
  return id
}

async function site(containers, image, args) {
  const id = start(containers, image, args)
  const base = await address(id)
  const admin = { email: 'browser@example.test', password: randomUUID() }
  await request(base, '/setup/install', 'POST', null, { admin })
  await address(id)
  const login = () => request(base, '/api/v1/auth/login', 'POST', null, admin)
  const auth = await login()
  const call = (route, method, body) => request(base, '/api/v1/' + route, method, auth.access_token, body)
  const status = await call('admin/compliance', 'GET')
  await call('admin/compliance/accept', 'POST', { phrase: status.ack_phrase_en })
  return { id, base, admin, auth, login, call }
}

async function open(browser, base, auth, width = 1280, hasTouch = false, serviceWorkers = 'block') {
  const page = await browser.newPage({ viewport: { width, height: 860 }, hasTouch, locale: 'en-US', serviceWorkers })
  await page.route('**/*', r => new URL(r.request().url()).origin === base ? r.continue() : r.abort())
  await page.goto(base + '/login')
  await page.evaluate(({ user, access_token }) => {
    localStorage.setItem('auth_user', JSON.stringify(user))
    localStorage.setItem('auth_token', access_token)
    localStorage.setItem('admin_guide_' + user.id + '_admin_v4_interactive', 'true')
  }, auth)
  await page.goto(base + '/admin/proxies')
  return page
}

// Import schedules a background test. Read the committed observations before
// taking a backup so that the restore checks can compare all fields exactly.
async function importedProxies(origin, count, query = '') {
  for (let attempt = 0; attempt < 100; attempt++) {
    const { items } = await origin.call('admin/proxies' + query, 'GET')
    if (items.length === count && items.every(p => ['success', 'failed'].includes(p.latency_status))) {
      return items
    }
    await new Promise(resolve => setTimeout(resolve, 200))
  }
  throw new Error('Timed out waiting for imported proxy observations')
}

module.exports = { docker, address, request, site, start, open, importedProxies }
