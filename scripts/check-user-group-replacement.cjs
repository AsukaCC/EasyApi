const assert = require('node:assert/strict')
const {readFileSync} = require('node:fs')
const {chromium} = require('playwright')

async function run({base, token, user, member, groups}) {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
  const browser = await chromium.launch({executablePath: process.env.CHROME_BIN})
  try {
    for (const [index, width] of [1280, 390].entries()) {
      const source = groups[index], target = groups[1-index]
      const page = await browser.newPage({viewport: {width, height: 844}, locale: 'zh-CN'})
      page.setDefaultTimeout(9000)
      await page.route('**/*', route => new URL(route.request().url()).origin === base ? route.continue() : route.abort())
      await page.goto(base+'/login')
      await page.evaluate(({token, user}) => {
        localStorage.setItem('auth_token', token)
        localStorage.setItem('auth_user', JSON.stringify(user))
        localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`, 'true')
        localStorage.setItem('user-hidden-columns', JSON.stringify(['notes','subscriptions','usage','concurrency','usage_anthropic','usage_openai','balance_platform_quota']))
        localStorage.setItem('user-column-settings-version','3')
      }, {token, user})
      await page.goto(base+'/admin/users')
      const row = page.locator('.data-table__row:visible, .data-table__mobile-card:visible').filter({hasText: member.email})
      await row.locator('.views-admin-users-view__text-8').click()
      if (process.env.GROUP_MENU_SCREENSHOT && width === 1280) {
        await page.screenshot({path: process.env.GROUP_MENU_SCREENSHOT})
      }
      await row.locator('.views-admin-users-view__panel-22').filter({hasText:source.name}).click()
      const dialog = page.getByRole('dialog')
      await dialog.locator('label').filter({hasText:target.name}).click()
      const [result, refreshed] = await Promise.all([
        page.waitForResponse(r => r.request().method() === 'POST' && new URL(r.url()).pathname === '/api/v1/admin/users/'+member.id+'/replace-group'),
        page.waitForResponse(r => r.request().method() === 'GET' && new URL(r.url()).pathname === '/api/v1/admin/users'),
        dialog.locator('button.btn-primary').click(),
      ])
      assert.equal(result.status(),200)
      assert.deepEqual((await result.json()).data, {migrated_keys:1})
      const saved = (await refreshed.json()).data.items.find(x => x.id === member.id)
      assert.deepEqual(saved.allowed_groups,[target.id])
      await dialog.waitFor({state:'hidden'})
      console.log(`PASS: ${width}px original user group replacement dialog moved one Key`)
      await page.close()
    }
  } finally {
    await browser.close()
  }
}

run(JSON.parse(readFileSync(0,'utf8'))).catch(error => {console.error(error.message); process.exitCode=1})
