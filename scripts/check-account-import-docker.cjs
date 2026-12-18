// Validate backup import and protected download without touching a running site.
const { chromium } = require('playwright')
const { randomBytes } = require('node:crypto')
const { site, docker, request } = require('./local-proxy-site.cjs')
const containers = []
async function run(image) {
  const { base, auth, admin, call } = await site(containers, image, [
    '--volume', '/data', '--env', 'TOTP_ENCRYPTION_KEY=' + randomBytes(32).toString('hex')
  ])
  const member = {email:'ordinary@example.test', password:randomBytes(20).toString('hex')}
  await call('admin/users','POST',member)
  const user = await request(base, '/api/v1/auth/login', 'POST', null, member)
  const path = '/api/v1/admin/accounts/data'
  await request(base,path,'GET',user.access_token,undefined,403)
  await request(base,path,'POST',user.access_token,{data:{accounts:[],proxies:[]}},403)
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const page = await browser.newPage({locale:'zh-CN', serviceWorkers:'block'})
    await page.route('**/*', route => new URL(route.request().url()).origin === base ? route.continue() : route.abort())
    await page.goto(base+'/login')
    await page.evaluate(({ user, access_token }) => {
      localStorage.setItem('auth_user', JSON.stringify(user))
      localStorage.setItem('auth_token', access_token)
    },auth)
    await require('./check-account-import.cjs')(page,base,admin.password)
  } finally { await browser.close() }
}
run(process.argv[2]).catch(error => {
  const location = error.stack?.match(/check-account-[\w-]+\.cjs:\d+/)?.[0]
  console.error('FAIL account backup',location,Number.isInteger(error.actual) ? error.actual : error.name)
  process.exitCode = 1
}).finally(() => { for (const id of containers) docker('rm', '-fv',id) })
