// From the repository root: node scripts/check-account-bulk-rate.cjs <local Docker image>
// Requires Playwright with Chromium, or CHROME_BIN pointing to Chrome.
const { randomUUID } = require('node:crypto')
const { isDeepStrictEqual } = require('node:util')
const { chromium } = require('playwright')
const { address, docker, open, request, start } = require('./local-proxy-site.cjs')

const accounts = '/api/v1/admin/accounts'
const bulk = accounts + '/bulk-update'
const search = 'rate-' + randomUUID()
const button = (scope, name) => scope.getByRole('button', { name, exact: true })
const login = (base, user) => request(base, '/api/v1/auth/login', 'POST', null, user)
const user = () => ({ email: randomUUID() + '@example.test', password: randomUUID() })
let stage = 'startup'

// Only these messages are printed. Assertion diffs, Playwright call logs and export bodies
// can contain credentials, even when the test fails because a response has the wrong shape.
class CheckFailure extends Error {}
function check(ok, message) {
  if (!ok) throw new CheckFailure(message)
}

async function seed(base, auth) {
  const fixtures = ['manual', search + ' B', search + ' C', 'outside'].map((label, i) => ({
    name: label + ' ' + randomUUID().slice(0, 8),
    type: 'apikey', platform: 'openai', credentials: { api_key: randomUUID() },
    rate_multiplier: [1.11, 1.22, 1.33, 1.44][i], concurrency: i + 2, priority: i + 7,
    auto_pause_on_expired: false
  }))
  const token = auth.access_token
  const imported = await request(base, accounts + '/data', 'POST', token, {
    data: { accounts: fixtures, proxies: [] }, skip_default_group_bind: true
  })
  check(imported.account_created === fixtures.length && imported.account_failed === 0, 'fixture import')
  const list = await request(base, accounts, 'GET', token)
  for (const fixture of fixtures) {
    fixture.id = list.items.find(row => row.name === fixture.name)?.id
    check(typeof fixture.id === 'string', 'imported UUID missing')
  }
  return fixtures
}

function checkExport(data, expected) {
  check(data.accounts.length === expected.length, 'export account count')
  for (const { id, ...config } of expected) {
    const row = data.accounts.find(a => a.name === config.name)
    check(row && Object.keys(config).every(k => isDeepStrictEqual(row[k], config[k])),
      'exported account configuration differs from expected')
  }
}

async function checkState(base, token, expected) {
  for (const fixture of expected) {
    const row = await request(base, accounts + '/' + fixture.id, 'GET', token)
    check(['id', 'name', 'concurrency', 'priority', 'rate_multiplier'].every(k => row[k] === fixture[k])
      && row.status === 'active' && row.schedulable === true, 'account detail or selection isolation')
  }
  checkExport(await request(base, accounts + '/data', 'GET', token), expected)
}

async function checkDownload(page, expected) {
  await page.getByTitle('More Actions', { exact: true }).click()
  await button(page, 'Export').click()
  const [download] = await Promise.all([
    page.waitForEvent('download'),
    button(page.getByRole('dialog'), 'Confirm Export').click()
  ])
  try {
    const chunks = []
    for await (const chunk of await download.createReadStream()) chunks.push(chunk)
    checkExport(JSON.parse(Buffer.concat(chunks).toString('utf8')), expected)
  } finally {
    await download.delete()
  }
}

async function edit(browser, base, auth, fixtures, width, mode, rate) {
  const selected = mode === 'selected'
  const targets = selected ? fixtures.slice(0, 2) : fixtures.slice(1, 3)
  const visible = selected ? fixtures : targets
  const ids = targets.map(a => a.id).sort()
  const page = await open(browser, base, auth, width)
  const scenario = width + 'px ' + mode
  try {
    await page.goto(base + '/admin/accounts')
    if (!selected) await page.getByPlaceholder('Search accounts...').fill(search)
    await button(page, 'Select all results (' + visible.length + ')').waitFor()
    const row = a => page.locator(width === 390 ? '.data-table__mobile-card' : 'tbody tr')
      .filter({ has: page.getByText(a.name, { exact: true }) })
    const more = page.getByTitle('More Actions', { exact: true })
    await more.click()
    await button(page, 'Billing Rate').click()
    await more.click()
    const checkRows = async () => {
      for (const a of visible) {
        const display = a.rate_multiplier === 0 ? '0.0' : a.rate_multiplier.toFixed(2)
        await row(a).getByText(display + 'x', { exact: true }).waitFor()
      }
    }
    await checkRows()
    if (selected) {
      for (const a of targets) await row(a).getByRole('checkbox').check()
    }
    const show = button(page, selected ? 'Bulk Edit' : 'Update Accounts')
    const dialog = page.getByRole('dialog')
    const enabled = dialog.locator('#bulk-edit-rate-multiplier-enabled')
    const field = dialog.locator('#bulk-edit-rate-multiplier')
    const warning = dialog.getByTestId('bulk-rate-sync-warning')
    const isSubmit = req => req.method() === 'POST' && new URL(req.url()).pathname === bulk
    let writes = 0
    page.on('request', req => { if (isSubmit(req)) writes++ })

    stage = scenario + ' cancel'
    await show.click()
    await enabled.check()
    await warning.waitFor()
    await field.fill('9.87')
    await button(dialog, 'Cancel').click()
    await dialog.waitFor({ state: 'hidden' })
    await checkState(base, auth.access_token, fixtures)
    await show.click()
    check(!await enabled.isChecked() && await field.isDisabled() && await field.inputValue() === '1'
      && await warning.isHidden() && writes === 0, 'cancel did not discard the draft')

    stage = scenario + ' submit'
    await enabled.check()
    await field.fill(String(rate))
    const [reply] = await Promise.all([
      page.waitForResponse(r => isSubmit(r.request())),
      button(dialog, 'Update Accounts').click()
    ])
    const sent = reply.request().postDataJSON()
    const scope = selected ? 'account_ids' : 'filters'
    check(isDeepStrictEqual(Object.keys(sent).sort(), [scope, 'rate_multiplier'].sort())
      && sent.rate_multiplier === rate, 'expected only scope and numeric rate_multiplier')
    check(selected ? isDeepStrictEqual([...sent.account_ids].sort(), ids) : sent.filters.search === search,
      'wrong submitted selection')
    check(writes === 1, 'expected exactly one bulk POST')
    if (reply.status() !== 200) {
      const known = reply.status() === 400 && (await reply.json()).message === 'Unsupported bulk account update fields'
      if (!known) throw new CheckFailure('bulk-update HTTP ' + reply.status())
      await dialog.waitFor()
      check(await field.inputValue() === String(rate), 'rejected draft was lost')
      await checkState(base, auth.access_token, fixtures)
      console.error('FAIL ' + scenario + ' POST bulk-update HTTP 400 (Unsupported bulk account update fields)')
      return false
    }
    const result = (await reply.json()).data
    check(result.success === ids.length && result.failed === 0
      && isDeepStrictEqual([...result.success_ids].sort(), ids) && isDeepStrictEqual(result.failed_ids, []),
      'wrong bulk-update receipt')
    await dialog.waitFor({ state: 'hidden' })
    for (const a of targets) a.rate_multiplier = rate
    stage = scenario + ' refreshed rows and export'
    await checkRows()
    await checkState(base, auth.access_token, fixtures)
    await checkDownload(page, visible)
    console.log('PASS ' + scenario + ' cancel, submit ' + rate + ', refreshed rates, scope and export')
    return true
  } finally {
    await page.close()
  }
}

async function restore(image, source, admin, expected) {
  // Only the restore job mounts the source volume, read-only. The new server mounts its own volume.
  const sourceVolume = docker('inspect', '-f', '{{range .Mounts}}{{if eq .Destination "/data"}}{{.Name}}{{end}}{{end}}', source)
  const containers = []
  const volume = docker('volume', 'create')
  const key = 'EASYAPI_SIGNING_KEY_FILE=/data/signing-key'
  try {
    docker('run', '--rm', '--network', 'none', '--read-only', '--volume', sourceVolume + ':/source:ro',
      '--volume', volume + ':/data', '-e', key, '--entrypoint', '/bin/sh', image, '-ec',
      'cp -p /source/easyapi.sqlite.session-key /data/signing-key\nexec easyapi restore /source/rate.sqlite /data/restored')
    const id = start(containers, image, ['--volume', volume + ':/data', '-e', key, '-e', 'EASYAPI_DATA_DIR=/data/restored'])
    const base = await address(id)
    const auth = await login(base, admin)
    await checkState(base, auth.access_token, expected)
  } finally {
    for (const id of containers) docker('rm', '-f', id)
    docker('volume', 'rm', volume)
  }
}

async function main() {
  const [image] = process.argv.slice(2)
  check(image && process.argv.length === 3, 'Usage: node scripts/check-account-bulk-rate.cjs <local Docker image>')
  const containers = []
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    stage = 'install and seed disposable site'
    const server = start(containers, image)
    let base = await address(server)
    const admin = user()
    await request(base, '/setup/install', 'POST', null, { admin })
    base = await address(server)
    const auth = await login(base, admin)
    const token = auth.access_token
    const compliance = '/api/v1/admin/compliance'
    const status = await request(base, compliance, 'GET', token)
    await request(base, compliance + '/accept', 'POST', token, { phrase: status.ack_phrase_en })
    const fixtures = await seed(base, auth)
    const member = user()
    await request(base, '/api/v1/admin/users', 'POST', token, member)
    const ordinary = await login(base, member)
    await request(base, bulk, 'POST', ordinary.access_token, { account_ids: [fixtures[0].id], rate_multiplier: 8.76 }, 403)
    await checkState(base, token, fixtures)

    let rejected = 0
    let snapshot
    for (const [width, mode, rate] of [
      [1280, 'selected', 1.25], [1280, 'filtered', 0.37],
      [390, 'selected', 2.75], [390, 'filtered', 0]
    ]) {
      stage = width + 'px ' + mode + ' account list'
      if (!await edit(browser, base, auth, fixtures, width, mode, rate)) rejected++
      if (width === 390 && mode === 'selected' && rejected === 0) {
        stage = 'snapshot before zero rate'
        docker('exec', server, 'easyapi', 'backup', '/data/rate.sqlite')
        snapshot = structuredClone(fixtures)
      }
    }
    stage = 'bulk rate acceptance'
    check(rejected === 0, rejected + ' bulk submissions rejected')
    stage = 'SIGKILL and restart'
    docker('kill', '--signal=KILL', server)
    docker('start', server)
    base = await address(server)
    await checkState(base, token, fixtures)
    stage = 'independent snapshot restore'
    await restore(image, server, admin, snapshot)
    await checkState(base, token, fixtures)
    console.log('PASS restart retained zero, independent restore retained earlier rates and exported configuration')
  } finally {
    try { await browser.close() } finally {
      for (const id of containers.reverse()) docker('rm', '-fv', id)
    }
  }
}

main().catch(err => {
  const line = err.stack?.match(/check-account-bulk-rate\.cjs:(\d+)/)?.[1]
  const reason = err instanceof CheckFailure ? err.message : 'check failed' + (line ? ' at script line ' + line : '')
  console.error('FAIL ' + stage + ' — ' + reason)
  process.exitCode = 1
})
