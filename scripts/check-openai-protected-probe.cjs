// Exercise the manual subscription test with synthetic data. No traffic to ChatGPT.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { site, docker, request, open } = require('./local-proxy-site.cjs')
const containers = []
let stage = 'setup'

async function run(image) {
  assert.ok(image)
  const { base, auth, call } = await site(containers, image, ['--volume', '/data',
    '--add-host', 'chatgpt.com:127.0.0.1', '--add-host', 'auth.openai.com:127.0.0.1',
    '-e', 'TOKEN_REFRESH_ENABLED=false'])
  const name = 'Protected fixture'
  const credentials = { access_token: randomUUID(), plan_type: 'plus' }
  const extra = { codex_fingerprint_mode: 'session', request_integrity_mode: 'enforce' }
  const receipt = await call('admin/accounts/data', 'POST', { data: { proxies: [], accounts: [
    { name, platform: 'openai', type: 'oauth', credentials, extra }
  ] } })
  assert.equal(receipt.account_created, 1)
  const account = (await call('admin/accounts', 'GET')).items.find(a => a.name === name)
  const path = `/api/v1/admin/accounts/${account.id}/test`
  const checkPolicy = async () => {
    const preview = await call(`admin/accounts/${account.id}/anti-degrade?mode=mode1`, 'GET')
    assert.equal(preview.runtime.identity_mode, 'session')
    assert.equal(preview.runtime.integrity_mode, 'enforce')
    assert.ok(!preview.identity_ready)
  }
  await checkPolicy()
  const body = { mode: 'default', model_id: 'gpt-6.2-sol', reasoning_effort: 'low' }
  const parse = text => {
    assert.ok(!text.includes(credentials.access_token))
    return text.split(/\r?\n/).filter(line => line.startsWith('data:')).map(line => JSON.parse(line.slice(5)))
  }
  const probe = async update => {
    const res = await fetch(base + path, { method: 'POST', headers: { 'content-type': 'application/json',
      authorization: 'Bearer ' + auth.access_token }, body: JSON.stringify({ ...body, ...update }),
      signal: AbortSignal.timeout(15000) })
    assert.equal(res.status, 200)
    return parse(await res.text())
  }
  stage = 'member'
  const user = { email: 'reader@example.test', password: randomUUID() }
  await call('admin/users', 'POST', user)
  const member = await request(base, '/api/v1/auth/login', 'POST', null, user)
  await request(base, path, 'POST', member.access_token, body, 403)
  console.log('PASS member cannot trigger an admin probe')
  stage = 'modes'
  for (const params of [{ mode: 'compact' }, { model_id: 'gpt-image-2' }, { mode: 'other' }]) {
    const events = await probe(params)
    assert.equal(events.length, 1)
    assert.equal(events[0].error, 'This account protection mode is not yet supported for connection tests')
  }
  assert.equal((await probe({ reasoning_effort: 1 }))[0].error, 'Invalid reasoning effort')
  console.log('PASS unsupported modes and malformed effort rejected before dispatch')
  const checkFailure = events => {
    assert.deepEqual(events.map(e => e.type), ['test_start', 'error'])
    assert.ok(['Invalid upstream destination', 'Request failed'].includes(events[1].error))
  }
  stage = 'low'
  const events = await probe({})
  assert.equal(events[0].model, body.model_id)
  checkFailure(events)
  console.log('PASS protected low probe starts, unreachable destination never reports success')
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    for (const width of [1280, 390]) {
      stage = String(width)
      const page = await open(browser, base, auth, width, width === 390)
      try {
        await page.goto(base + '/admin/accounts')
        const row = page.locator(width === 1280 ? 'tbody tr' : '.data-table__mobile-card')
          .filter({ has: page.getByText(name, { exact: true }) })
        const activate = control => width === 390 ? control.tap() : control.click()
        const menu = row.locator('.views-admin-accounts-view__action-9')
        await menu.evaluate(el => el.scrollIntoView({ block: 'center', behavior: 'instant' }))
        await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
        await activate(menu)
        await activate(page.locator('.action-menu-content').getByRole('button', { name: 'Test Connection', exact: true }))
        const dialog = page.getByRole('dialog')
        const phase = process.argv[3]
        if (phase === 'before' || phase === 'after') {
          await dialog.getByRole('button', { name: 'Start Test', exact: true }).waitFor()
          await dialog.getByRole('button', { name: 'Start Test', exact: true }).click({ trial: true })
          await page.evaluate(async () => {
            await document.fonts.ready
            await Promise.allSettled(document.getAnimations()
              .filter(a => a.effect?.getTiming().iterations !== Infinity).map(a => a.finished))
          })
          if (phase === 'after') {
            const contrast = await dialog.getByRole('button', { name: 'Start Test', exact: true }).evaluate(button => {
              const luminance = color => {
                const channels = color.match(/[\d.]+/g).map(Number)
                if (channels.length !== 3) throw new Error('Expected an opaque button')
                return channels.reduce((sum, channel, i) => {
                  const c = channel / 255
                  return sum + [0.2126, 0.7152, 0.0722][i] * (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4)
                }, 0)
              }
              const style = getComputedStyle(button)
              const a = luminance(style.color), b = luminance(style.backgroundColor)
              return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)
            })
            console.log('Button contrast', width, contrast.toFixed(2))
            assert.ok(contrast >= 4.5)
          }
          await page.screenshot({ path: `docs/evidence/openai-probe/${phase}-${width}.png`, animations: 'disabled' })
        }
        const [res] = await Promise.all([
          page.waitForResponse(r => new URL(r.url()).pathname === path && r.request().method() === 'POST'),
          dialog.getByRole('button', { name: 'Start Test', exact: true }).click()
        ])
        assert.equal(res.status(), 200)
        assert.equal(res.request().postDataJSON().mode, 'default')
        // The UI consumes the streaming body. Assert its rendered start and terminal error.
        await dialog.getByText('Connected to API', { exact: true }).waitFor()
        await dialog.getByText(/Invalid upstream destination|Request failed/).first().waitFor()
        assert.ok(!(await dialog.innerText()).includes(credentials.access_token))
        await dialog.getByRole('button', { name: 'Retry', exact: true }).waitFor()
        await checkPolicy()
        console.log('PASS manual test failure and retry control, protection preserved', width)

        // Replay only the retry in the browser. The first call used the actual Docker backend.
        stage = `retry-${width}`
        const retry = dialog.getByRole('button', { name: 'Retry', exact: true })
        const original = res.request().postDataJSON()
        const stream = [
          { type: 'test_start', model: original.model_id },
          { type: 'content', text: 'fixture-' }, { type: 'content', text: 'OK' },
          { type: 'test_complete', success: true }
        ].map(event => `data: ${JSON.stringify(event)}\n\n`).join('')
        await page.route(base + path, route => route.fulfill({
          status: 200, contentType: 'text/event-stream', body: stream
        }), { times: 1 })
        const [replay] = await Promise.all([
          page.waitForRequest(r => r.url() === base + path && r.method() === 'POST'),
          activate(retry)
        ])
        assert.deepEqual(replay.postDataJSON(), original)
        await dialog.getByText('Test completed successfully!', { exact: true }).waitFor()
        await dialog.getByText('fixture-OK', { exact: true }).waitFor()
        assert.equal(await dialog.getByText(/Invalid upstream destination|Request failed/).count(), 0)
        assert.equal(await dialog.getByText('Connected to API', { exact: true }).count(), 1)
        assert.ok(!(await dialog.innerText()).includes(credentials.access_token))
        await checkPolicy()
        console.log('PASS retry replays synthetic SSE, clears failure and joins both fragments', width)
      } finally { await page.close() }
    }
  } finally { await browser.close() }
}
run(process.argv[2]).catch(error => {
  console.error('FAIL', stage, error.name, error.stack?.match(/check-openai-protected-probe.cjs:(\d+)/)?.[1])
  process.exitCode = 1
}).finally(() => { for (const id of containers.reverse()) docker('rm', '-fv', id) })
