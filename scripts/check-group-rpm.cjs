const assert = require('node:assert/strict')
const { readFileSync } = require('node:fs')
const { chromium } = require('playwright')

async function run({base, token, user, gid}) {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
  const browser = await chromium.launch({executablePath: process.env.CHROME_BIN})
  try {
    for (const width of [1280, 390]) {
      const page = await browser.newPage({viewport:{width,height:844},hasTouch:width===390,locale:'zh-CN'})
      page.setDefaultTimeout(9000)
      await page.route('**/*', r => new URL(r.request().url()).origin===base ? r.continue() : r.abort())
      await page.goto(base+'/login')
      await page.evaluate(({token,user}) => {
        localStorage.setItem('auth_user',JSON.stringify(user))
        localStorage.setItem('auth_token',token)
        localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true')
      },{token,user})
      await page.goto(base+'/admin/groups')
      const open = page.locator('.views-admin-groups-view__action-6:visible')
      const dialog = page.getByRole('dialog')
      const input = dialog.locator('tbody input[type=number]')
      const path = '/api/v1/admin/groups/'+gid
      const response = (suffix,method) => page.waitForResponse(r =>
        new URL(r.url()).pathname===path+suffix && r.request().method()===method)
      const activate = button => width===390 ? button.tap() : button.click()
      const show = async () => {
        const [res] = await Promise.all([response('/rate-multipliers','GET'),activate(open)])
        assert.equal(res.status(),200)
        const [row] = (await res.json()).data
        assert.equal(row.rate_multiplier,0.1234)
        return input.inputValue()
      }
      assert.equal(await show(),width===390 ? '17' : '8')
      const next = width===390 ? '0' : '17'
      await input.fill(next)
      await input.press('Tab')
      const [saved] = await Promise.all([response('/rpm-overrides','PUT'),activate(dialog.getByRole('button',{name:/保存|save/i}))])
      assert.equal(saved.status(),200)
      assert.equal(await show(),next)
      console.log(`PASS: ${width}px original RPM dialog saved and reloaded ${next}`)
      await page.close()
    }
  } finally {
    await browser.close()
  }
}

async function exerciseMembership({base, token, user, gid, member}) {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
  const path = '/api/v1/admin/groups/'+gid
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    for (const width of [1280,390]) {
      const page = await browser.newPage({viewport:{width,height:844},hasTouch:width===390,locale:'zh-CN'})
      page.setDefaultTimeout(9000)
      await page.route('**/*', route => new URL(route.request().url()).origin===base ? route.continue() : route.abort())
      await page.goto(base+'/login')
      await page.evaluate(({user,token}) => {
        localStorage.setItem('auth_user', JSON.stringify(user))
        localStorage.setItem('auth_token',token)
        localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true')
      },{user,token})
      await page.goto(base+'/admin/groups')
      const click = button => width===390 ? button.tap() : button.click()
      const dialog = page.getByRole('dialog')
      const writes = []
      page.on('request', req => {
        if (new URL(req.url()).pathname===path+'/rpm-overrides') writes.push(req.method())
      })
      const response = (url, method) => page.waitForResponse(r => new URL(r.url()).pathname===url && r.request().method()===method)
      const open = async () => {
        const [res] = await Promise.all([response(path+'/rate-multipliers','GET'),click(page.locator('.views-admin-groups-view__action-6:visible'))])
        assert.equal(res.status(),200)
        return (await res.json()).data
      }
      const draft = async () => {
        const [res] = await Promise.all([response('/api/v1/admin/users','GET'),dialog.locator('input[type=text]').fill(member.email)])
        assert.equal(res.status(),200)
        assert.deepEqual((await res.json()).data.items.map(u=>u.id),[member.id])
        await click(dialog.getByRole('button').filter({hasText:member.email}))
        await dialog.getByPlaceholder('100').fill('23')
        await click(dialog.locator('button.components-admin-group-group-rpmoverrides-modal__action-2'))
        await dialog.locator('tbody tr').filter({hasText:member.email}).waitFor()
      }
      const before = await open()
      assert.equal(before.length,1)
      assert.equal(before[0].rate_multiplier,0.1234)
      await draft()
      await click(dialog.locator('button.components-admin-group-group-rpmoverrides-modal__action-5'))
      assert.equal(await dialog.locator('tbody tr').filter({hasText:member.email}).count(),0)
      assert.deepEqual(writes,[])
      await draft()
      const [saved] = await Promise.all([response(path+'/rpm-overrides','PUT'),click(dialog.getByRole('button',{name:/保存|save/i}))])
      assert.equal(saved.status(),200)
      const after = await open()
      assert.equal(after.find(row=>row.user_id===member.id).rpm_override,23)
      const [cleared] = await Promise.all([response(path+'/rpm-overrides','DELETE'),click(dialog.locator('button.components-admin-group-group-rpmoverrides-modal__action-3'))])
      assert.equal(cleared.status(),200)
      await dialog.locator('.components-admin-group-group-rpmoverrides-modal__panel-10').waitFor()
      await click(dialog.locator('button.components-admin-group-group-rpmoverrides-modal__action-6.btn-sm'))
      const remaining = await open()
      assert.equal(remaining.length,1)
      assert.equal(remaining[0].user_id,user.id)
      assert.equal(remaining[0].rate_multiplier,0.1234)
      assert.equal(remaining[0].rpm_override,undefined)
      assert.deepEqual(writes,['PUT','DELETE'])
      console.log(`PASS: ${width}px user search, draft revert, save, clear and reopen`)
      await page.close()
    }
  } finally { await browser.close() }
}
const input = JSON.parse(readFileSync(0,'utf8'))
const check = input.member ? exerciseMembership : run
check(input).catch(err => { console.error(err.message);process.exitCode=1 })
