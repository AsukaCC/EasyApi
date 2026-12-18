// Run with a local EasyApi image. Both databases and all browser downloads are disposable.
const assert = require('node:assert/strict')
const { spawnSync } = require('node:child_process')
const { randomBytes, randomUUID } = require('node:crypto')
const { mkdir } = require('node:fs/promises')
const path = require('node:path')
const { createRequire } = require('node:module')
const { chromium } = require('playwright')
const { TOTP } = createRequire(path.resolve(__dirname, '../frontend/package.json'))('otpauth')

const { docker, address, request, site, open } = require('./local-proxy-site.cjs')

const image = process.argv[2]
const before = process.argv.includes('--before')
const evidence = process.argv.includes('--screenshots')
const containers = []
const route = '/api/v1/admin/proxies/data'
async function confirm(page, selected) {
  await page.getByRole('button', { name: selected ? 'Export Selected' : 'Export', exact: true }).click()
  const [response] = await Promise.all([
    page.waitForResponse(r => new URL(r.url()).pathname === route && r.request().method() === 'GET'),
    page.locator('.confirm-dialog__button--confirm').click()
  ])
  return response
}

async function file(download) {
  assert.match(download.suggestedFilename(), /^easysub2api-proxy-\d{14}\.json$/)
  const chunks = []
  try {
    for await (const part of await download.createReadStream()) chunks.push(part)
    return Buffer.concat(chunks)
  } finally {
    await download.delete()
  }
}

async function upload(page, bytes, created, reused) {
  await page.getByRole('button', { name: 'Import', exact: true }).click()
  const form = page.locator('#import-proxy-data-form')
  await form.locator('input[type=file]').setInputFiles({ name: 'proxy.json', mimeType: 'application/json', buffer: bytes })
  const [reply] = await Promise.all([
    page.waitForResponse(r => new URL(r.url()).pathname === route && r.request().method() === 'POST'),
    page.locator('button[form=import-proxy-data-form]').click()
  ])
  const receipt = (await reply.json()).data
  assert.equal(receipt.proxy_created, created)
  assert.equal(receipt.proxy_reused, reused)
  assert.equal(receipt.proxy_failed, 0)
  assert.ok(!receipt.errors?.length)
  await form.waitFor({ state: 'hidden' })
}

async function main() {
  assert.ok(image, 'Pass a local EasyApi image tag')
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    process.env.TOTP_ENCRYPTION_KEY = randomBytes(32).toString('hex')
    const src = await site(containers, image, ['--volume', '/data', '--env', 'TOTP_ENCRYPTION_KEY'])
    const secret = randomUUID()
    const rows = [
      { name: 'Pair Backup', protocol: 'http', host: 'backup.invalid', port: 80 },
      { name: 'Pair Primary', protocol: 'http', host: 'primary.invalid', port: 81, password: secret,
        fallback_mode: 'proxy', backup_proxy_name: 'Pair Backup' },
      { name: 'Outside', protocol: 'http', host: 'outside.invalid', port: 82 }
    ]
    const imported = await src.call('admin/proxies/data', 'POST', { data: { proxies: rows, accounts: [] } })
    assert.equal(imported.proxy_created, 3)
    const linked = await src.call('admin/accounts/data', 'POST', { data: {
      proxies: [], accounts: [{ name: 'Attached', platform: 'openai', type: 'apikey',
        credentials: { api_key: randomUUID() }, proxy_key: 'http|primary.invalid|81||' + secret }]
    } })
    assert.equal(linked.account_created, 1)
    const member = { email: 'member@example.test', password: randomUUID() }
    await src.call('admin/users', 'POST', member)
    const ordinary = await request(src.base, '/api/v1/auth/login', 'POST', null, member)
    await request(src.base, route, 'GET', ordinary.access_token, undefined, 403)
    for (const width of [1280, 390]) {
      const memberPage = await open(browser, src.base, ordinary, width)
      await memberPage.waitForURL(u => !u.pathname.startsWith('/admin'))
      await memberPage.close()
    }

    await src.call('admin/settings', 'PUT', { totp_enabled: true })
    const binding = await src.call('user/totp/setup', 'POST', { password: src.admin.password })
    const otp = new TOTP({ secret: binding.secret })
    const code = offset => otp.generate({ timestamp: Date.now() + offset * 30000 })
    await src.call('user/totp/enable', 'POST', { setup_token: binding.setup_token, totp_code: code(-1) })
    const challenge = await src.login()
    const verified = await request(src.base, '/api/v1/auth/login/2fa', 'POST', null,
      { temp_token: challenge.temp_token, totp_code: code(0) })
    await request(src.base, '/api/v1/admin/settings', 'PUT', verified.access_token, { step_up_enabled: true })
    const page = await open(browser, src.base, verified)
    await page.getByRole('row').filter({ hasText: 'Pair Backup' }).getByRole('checkbox').check()
    const dialog = page.locator('.components-auth-totp-step-up-dialog__panel')
    const confirmHidden = () => page.locator('.confirm-dialog__button--confirm').waitFor({ state: 'hidden' })
    let downloads = 0
    page.on('download', () => downloads++)
    for (const width of [1280, 390]) {
      await page.setViewportSize({ width, height: 860 })
      const refused = await confirm(page, true)
      assert.equal(refused.status(), 403)
      assert.equal((await refused.json()).code, 'STEP_UP_REQUIRED')
      await confirmHidden()
      if (before) {
        await page.getByText('This operation requires recent two-factor verification', { exact: true }).first().waitFor()
      } else {
        await dialog.waitFor()
      }
      if (evidence) {
        const dir = path.resolve(__dirname, '../docs/evidence/proxy-export')
        await mkdir(dir, { recursive: true })
        await page.screenshot({ path: path.join(dir, (before ? 'before-' : 'after-') + width + '.png'), animations: 'disabled' })
      }
      if (!before) {
        await dialog.getByRole('button', { name: 'Cancel' }).click()
        await dialog.waitFor({ state: 'hidden' })
      }
      assert.equal(downloads, 0)
    }
    if (before) return
    const gated = await confirm(page, true)
    await dialog.waitFor()
    const download = page.waitForEvent('download')
    const retry = page.waitForResponse(r => new URL(r.url()).pathname === route && r.status() === 200)
    const digits = code(1)
    for (let i = 0; i < digits.length; i++) await dialog.locator('input[maxlength="1"]').nth(i).fill(digits[i])
    assert.equal(new URL((await retry).url()).searchParams.get('ids'), new URL(gated.url()).searchParams.get('ids'))
    const selected = JSON.parse(await file(await download))
    assert.deepEqual(selected.proxies.map(p => p.name), ['Pair Backup'])
    assert.equal(downloads, 1)

    await page.setViewportSize({ width: 1280, height: 860 })
    await page.getByRole('row').filter({ hasText: 'Pair Backup' }).getByRole('checkbox').uncheck()
    await page.getByPlaceholder('Search proxies...').fill('Pair')
    await page.getByText('Outside', { exact: true }).waitFor({ state: 'hidden' })
    const sorted = page.waitForResponse(r => {
      const url = new URL(r.url())
      return url.pathname === '/api/v1/admin/proxies' && url.searchParams.get('sort_by') === 'name' && r.status() === 200
    })
    await page.locator('th .data-table__header-content').getByText('Name', { exact: true }).click()
    await sorted
    const next = page.waitForEvent('download')
    const filtered = await confirm(page, false)
    assert.equal(filtered.status(), 200)
    const bytes = await file(await next)
    const pack = JSON.parse(bytes)
    assert.deepEqual(pack.proxies.map(p => p.name), ['Pair Backup', 'Pair Primary'])
    assert.deepEqual(pack.accounts, [])
    assert.ok(pack.proxies[1].password === secret && pack.proxies[1].backup_proxy_name === 'Pair Backup')

    const counted = await request(src.base, route + '?sort_by=account_count&sort_order=desc', 'GET', verified.access_token)
    assert.equal(counted.proxies[0].name, 'Pair Primary')
    assert.deepEqual(counted.accounts, [])
    let importBytes = bytes
    let accountFile
    if (process.env.EASYAPI_PROXY_GO_TEST) {
      const go = spawnSync(process.env.EASYAPI_PROXY_GO_TEST, ['-test.run=^TestEasyApiProxyWire$'], {
        input: bytes, stdio: ['pipe', 'ignore', 'ignore', 'pipe'], timeout: 30000,
        env: { ...process.env, EASYAPI_TIER_WIRE: '1' }
      })
      assert.equal(go.status, 0, 'legacy import/export handler failed')
      const files = JSON.parse(go.output[3])
      const legacy = files.proxyFile
      importBytes = Buffer.from(JSON.stringify(legacy))
      accountFile = files.accountFile
      assert.equal(accountFile.skipped_shadows, 1)
      assert.equal(accountFile.accounts.length, 2)
      const parent = accountFile.accounts.find(row => row.type === 'oauth')
      assert.equal(parent.credentials.plan_type, ' Team / Plus ')
      assert.equal(parent.extra.subscription_tier, 'fallback-tier')
      assert.ok(!Object.hasOwn(parent, 'subscription_tier'))
      assert.ok(require('node:util').isDeepStrictEqual(legacy.proxies, pack.proxies))
      assert.deepEqual(legacy.accounts, [])
    }
    const dest = await site(containers, image)
    const target = await open(browser, dest.base, dest.auth, 390)
    await upload(target, importBytes, 2, 0)
    await upload(target, importBytes, 0, 2)
    if (accountFile) {
      await target.goto(dest.base + '/admin/accounts')
      await target.locator('.views-admin-accounts-view__action[aria-expanded]').click()
      await target.locator('.dropdown-item:has(.views-admin-accounts-view__text-4)').click()
      await target.locator('#import-data-form input[type=file]').setInputFiles({
        name: 'account.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(accountFile))
      })
      const [imported] = await Promise.all([
        target.waitForResponse(r => new URL(r.url()).pathname === '/api/v1/admin/accounts/data' && r.request().method() === 'POST'),
        target.locator('button[form=import-data-form]').click()
      ])
      const result = (await imported.json()).data
      assert.ok(result.account_created === 2 && result.proxy_reused === 1 && !result.account_failed && !result.proxy_failed)
      await target.getByText('Legacy attached account', { exact: true }).first().waitFor()
      for (const width of [390, 1280]) {
        await target.setViewportSize({width, height: 844})
        await target.reload()
        const picker = target.locator('.components-admin-account-account-table-filters__field').nth(1)
        await picker.click()
        const [filtered] = await Promise.all([
          target.waitForResponse(r => {
            const url = new URL(r.url())
            return url.pathname === '/api/v1/admin/accounts' && url.searchParams.get('subscription_tier') === 'team_plus'
          }),
          target.getByRole('option', {name: 'Team Plus (1)', exact: true}).click()
        ])
        assert.equal((await filtered.json()).data.total, 1)
        await target.getByText('Synthetic tier parent', {exact: true}).first().waitFor()
        await target.getByText('Legacy attached account', {exact: true}).first().waitFor({state:'hidden'})
      }
    }
    docker('restart', dest.id)
    const recovered = await address(dest.id)
    const restored = await request(recovered, route + '?sort_by=name&sort_order=asc', 'GET', dest.auth.access_token)
    assert.ok(JSON.stringify(restored.proxies) === JSON.stringify(pack.proxies))
    if (accountFile) {
      const accountPack = await request(recovered, '/api/v1/admin/accounts/data', 'GET', dest.auth.access_token)
      assert.equal(accountPack.accounts.length, 2)
      for (const original of accountFile.accounts) {
        const row = accountPack.accounts.find(r => r.name === original.name)
        // Compare in memory; failed assertions must not print the credential bundle.
        assert.ok(row)
        const expected = { rate_multiplier: 1, ...original }
        const fields = new Set([...Object.keys(expected), ...Object.keys(row)])
        for (const key of fields) {
          assert.ok(require('node:util').isDeepStrictEqual(row[key], expected[key]), 'account export field: ' + key)
        }
      }
      assert.ok(!Object.hasOwn(accountPack, 'skipped_shadows'))
      console.log('PASS original Go proxy import/export and account export to separate Rust Docker volume, account credentials and proxy link after restart')
    }
    console.log('PASS protected selected export, desktop/mobile cancellation, filtered download, separate-volume UI import, replay and restart')
  } finally {
    try { await browser.close() } finally {
      for (const id of containers.reverse()) docker('rm', '-f', '-v', id)
    }
  }
}

main().catch(e => { console.error(e.message); process.exitCode = 1 })
