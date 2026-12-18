const assert = require('node:assert/strict')
const {readFileSync} = require('node:fs')
const path = require('node:path')
const {createRequire} = require('node:module')
const {chromium} = require('playwright')
const {TOTP} = createRequire(path.resolve(__dirname,'../frontend/package.json'))('otpauth')

async function run({base,token,user,password,member,memberToken,bulk}) {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const page = await browser.newPage({viewport:{width:1280,height:844},locale:'zh-CN'})
    page.setDefaultTimeout(8000)
    await page.route('**/*', route => new URL(route.request().url()).origin === base ? route.continue() : route.abort())
    const api = base+'/api/v1/'
    const call = async (method,route,data) => {
      const r = await page.request.fetch(api+route,{method,data,headers:{Authorization:'Bearer '+token}})
      assert.equal(r.status(),200,method+' '+route)
      return (await r.json()).data
    }
    await call('PUT','admin/settings',{totp_enabled:true})
    const setup = await call('POST','user/totp/setup',{password})
    const otp = new TOTP({secret:setup.secret})
    const code = offset => otp.generate({timestamp:Date.now()+offset*30000})
    await call('POST','user/totp/enable',{setup_token:setup.setup_token,totp_code:code(-1)})
    const login = await call('POST','auth/login',{email:user.email,password})
    assert.equal(login.requires_2fa,true)
    token = (await call('POST','auth/login/2fa',{temp_token:login.temp_token,totp_code:code(0)})).access_token
    await call('PUT','admin/settings',{step_up_enabled:true})
    await page.goto(base+'/login')
    await page.evaluate(({user,token}) => {
      localStorage.setItem('auth_user',JSON.stringify(user))
      localStorage.setItem('auth_token',token)
      localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true')
    },{user,token})
    await page.goto(base+'/admin/users')
    const row = page.locator('.data-table__row:visible,.data-table__mobile-card:visible').filter({hasText:member.email})
    const challenge = page.locator('.components-auth-totp-step-up-dialog__panel')
    const target = api+'admin/users/'+member.id
    const attempts = []
    const adminAttempts = []
    page.on('response',r => {
      if (r.url()===target && r.request().method()==='DELETE') attempts.push(r.status())
      if (r.url()===api+'admin/users/'+user.id && r.request().method()==='DELETE') adminAttempts.push(r.status())
    })
    const adminRow = page.locator('.data-table__row:visible,.data-table__mobile-card:visible').filter({hasText:user.email})
    if (bulk) {
      await row.getByRole('checkbox').check()
      await adminRow.getByRole('checkbox').check()
    }
    const attempt = () => page.waitForResponse(r=>r.url()===target && r.request().method()==='DELETE')
    const open = async () => {
      if (bulk) {
        await page.locator('[data-test=bulk-delete-users]').click()
      } else {
        await row.locator('.action-menu-trigger').click()
        await page.locator('.action-menu-content .views-admin-users-view__action-12').click()
      }
      const [r] = await Promise.all([attempt(),page.locator('.confirm-dialog__button--danger').click()])
      assert.equal(r.status(),403)
      assert.equal((await r.json()).code,'STEP_UP_REQUIRED')
    }
    await open()
    const evidence = process.env.EASYAPI_PURGE_SCREENSHOT
    if (evidence && evidence.endsWith('-before.png')) await page.screenshot({path:evidence})
    await challenge.waitFor()
    if (evidence && evidence.endsWith('-after.png')) await page.screenshot({path:evidence})
    await challenge.getByRole('button').click()
    await challenge.waitFor({state:'hidden'})
    const me = await page.request.get(api+'auth/me',{headers:{Authorization:'Bearer '+memberToken}})
    assert.equal(me.status(),200)
    assert.deepEqual(attempts,[403])
    if (bulk) {
      assert.equal(await row.getByRole('checkbox').isChecked(),true)
      assert.equal(await adminRow.getByRole('checkbox').isChecked(),true)
    }
    await page.setViewportSize({width:390,height:844})
    await open()
    const grant = page.waitForResponse(r=>r.url()===api+'user/totp/step-up')
    const deleted = attempt()
    const value = code(1)
    for (let i=0;i<6;i++) await challenge.locator('input[maxlength="1"]').nth(i).fill(value[i])
    assert.equal((await grant).status(),200)
    assert.equal((await deleted).status(),200)
    await row.waitFor({state:'detached'})
    assert.deepEqual(attempts,[403,403,200])
    if (bulk) {
      assert.deepEqual(adminAttempts,[403,403,400])
      assert.equal(await adminRow.getByRole('checkbox').isChecked(),true)
      console.log('PASS: bulk cancellation retained both selections; mobile verification deleted the member and retained the protected administrator')
    } else {
      console.log('PASS: desktop cancellation retained the member, mobile TOTP granted exactly one successful delete retry')
    }
  } finally { await browser.close() }
}

run(JSON.parse(readFileSync(0,'utf8'))).catch(error=>{console.error(error.message);process.exitCode=1})
