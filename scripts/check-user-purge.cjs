const assert = require('node:assert/strict')
const {readFileSync} = require('node:fs')
const {chromium} = require('playwright')

async function checkBatch(page, base, token, batch) {
  const row = member => page.locator('.data-table__row:visible,.data-table__mobile-card:visible').filter({hasText:member.email})
  const action = page.locator('[data-test=bulk-delete-users]')
  const attempts = []
  page.on('request', request => {
    const path = new URL(request.url()).pathname
    if (request.method()==='DELETE' && path.startsWith('/api/v1/admin/users/')) {
      attempts.push(path.split('/').pop())
    }
  })
  for (const member of batch) await row(member).getByRole('checkbox').check()
  const submit = async () => {
    await action.click()
    const refresh = page.waitForResponse(r => r.request().method()==='GET' && new URL(r.url()).pathname==='/api/v1/admin/users')
    await page.getByRole('dialog').locator('.confirm-dialog__button--danger').click()
    assert.equal((await refresh).status(),200)
  }
  const protectedUser = batch[1]
  const refusal = page.waitForResponse(r => r.request().method()==='DELETE' && new URL(r.url()).pathname==='/api/v1/admin/users/'+protectedUser.id)
  await submit()
  const response = await refusal
  assert.equal(response.status(),400)
  assert.equal((await response.json()).reason,'ADMIN_DELETE_FORBIDDEN')
  assert.deepEqual(attempts.slice().sort(),batch.map(m=>m.id).sort())
  for (const member of batch.filter(m=>m!==protectedUser)) await row(member).waitFor({state:'detached'})
  assert.equal(await row(protectedUser).getByRole('checkbox').isChecked(),true)
  const changed = await page.request.put(base+'/api/v1/admin/users/'+protectedUser.id,{
    headers:{Authorization:'Bearer '+token},data:{role:'user'},
  })
  assert.equal(changed.status(),200)
  attempts.length = 0
  await submit()
  await row(protectedUser).waitFor({state:'detached'})
  await action.waitFor({state:'hidden'})
  assert.deepEqual(attempts,[protectedUser.id])
}

async function run({base, user, token, members, batches}) {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    for (const [index,width] of [1280,390].entries()) {
      const member = members[index]
      const page = await browser.newPage({viewport:{width,height:844},locale:'zh-CN'})
      page.setDefaultTimeout(10000)
      await page.route('**/*', route => new URL(route.request().url()).origin === base ? route.continue() : route.abort())
      await page.goto(base+'/login')
      await page.evaluate(({user,token}) => {
        localStorage.setItem('auth_user',JSON.stringify(user))
        localStorage.setItem('auth_token',token)
        localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`, 'true')
      },{user,token})
      await page.goto(base+'/admin/users')
      const row = page.locator('.data-table__row:visible,.data-table__mobile-card:visible').filter({hasText:member.email})
      const menu = row.locator('.action-menu-trigger')
      await menu.scrollIntoViewIfNeeded()
      await menu.click()
      await page.locator('.action-menu-content .views-admin-users-view__action-12').click()
      const dialog = page.getByRole('dialog')
      assert.ok((await dialog.innerText()).includes(member.email))
      const [res] = await Promise.all([
        page.waitForResponse(r => r.request().method()==='DELETE' && new URL(r.url()).pathname==='/api/v1/admin/users/'+member.id),
        dialog.locator('.confirm-dialog__button--danger').click(),
      ])
      const body = await res.json()
      assert.equal(res.status(),200, `delete returned ${res.status()} ${body.reason || body.code}`)
      assert.equal(body.data.mode,'permanently_deleted')
      await row.waitFor({state:'detached'})
      console.log(`PASS: ${width}px original single-user delete confirmation and list refresh`)
      await checkBatch(page, base, token, batches[index])
      console.log(`PASS: ${width}px four-user batch retained only the refused user and retried once`)
      await page.close()
    }
  } finally { await browser.close() }
}
run(JSON.parse(readFileSync(0,'utf8'))).catch(error => {console.error(error.message); process.exitCode=1})
