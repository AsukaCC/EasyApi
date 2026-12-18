// Disposable Docker sites only. Intercept the custom protocol before it can leave the page.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { site, request, open, docker } = require('./local-proxy-site.cjs')
const containers = []
async function run(image, evidence) {
  const { base, auth, call } = await site(containers, image)
  const user = { email: 'member@example.test', password: randomUUID() }
  await call('admin/users', 'POST', { ...user, balance: 1, balance_type: 'recharge' })
  const member = await request(base, '/api/v1/auth/login', 'POST', null, user)
  const group = await call('admin/groups', 'POST', { name: 'OpenAI' })
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    for (const [role, identity] of [['member', member], ['admin', auth]]) {
      await request(base, '/api/v1/keys', 'POST', identity.access_token, { name: 'Export demo', group_id: group.id })
      for (const width of [1280, 390]) {
        const page = await open(browser, base, identity, width, width === 390)
        page.setDefaultTimeout(10000)
        await page.addInitScript(() => {
          window.open = url => {
            const params = new URL(url).searchParams
            window.exportResult = [params.get('app') === 'codex', params.get('model') === 'local-alias',
              params.get('endpoint') === location.origin + '/v1', !!params.get('apiKey'),
              JSON.parse(atob(params.get('config'))).config.includes('wire_api = "responses"')]
            return null
          }
        })
        await page.goto(base + '/keys')
        await page.getByRole('button', { name: /Import to CCS|导入到 CCS/i }).first().click()
        const model = page.getByTestId('codex-main-model')
        assert.equal(await model.inputValue(), 'gpt-6.2-sol')
        assert.equal(await page.evaluate(() => window.exportResult), undefined)
        if (evidence && role === 'member') {
          // Only capture the options form. Never include the underlying table or key.
          await page.locator('.codex-export-options').screenshot({ path: `${evidence}-${width}.png`, animations: 'disabled' })
        }
        await model.fill('local-alias')
        await page.getByRole('button', { name: /Import into CC Switch|导入到 CC Switch/i }).first().click()
        await page.waitForFunction(() => window.exportResult !== undefined)
        assert.deepEqual(await page.evaluate(() => window.exportResult), [true, true, true, true, true])
        await page.close()
        console.log(`PASS ${role} ${width} Codex confirmation, alias and endpoint`)
      }
    }
  } finally { await browser.close() }
}
run(process.argv[2], process.argv[3]).catch(error => {
  console.error('FAIL', error.name, error.stack.split('\n').filter(line => line.includes('at run (')).join(' '))
  process.exitCode = 1
}).finally(() => { for (const id of containers.reverse()) docker('rm', '-fv', id) })
