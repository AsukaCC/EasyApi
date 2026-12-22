// Only called with synthetic administrators in isolated loopback rehearsals.
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { chromium } = require('playwright');

async function checkDirectAccess(page) {
  await page.waitForLoadState('networkidle');
  assert.equal(await page.locator('#admin-compliance-phrase').count(), 0);
}
module.exports = checkDirectAccess;

async function check({base,token,user,width}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  assert([390,1280].includes(width));
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    const page=await browser.newPage({viewport:{width,height:844},locale:width===390?'en-US':'zh-CN',serviceWorkers:'block'});
    page.setDefaultTimeout(10000);
    await page.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
    await page.goto(base+'/login');
    await page.evaluate(({token,user})=>{
      localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));
      localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
    },{token,user});
    const requests = [];
    page.on('request', request => {
      const path = new URL(request.url()).pathname;
      if (path.startsWith('/api/v1/admin/compliance')) requests.push(path);
    });
    for (const navigate of [() => page.goto(base+'/admin/users'), () => page.reload()]) {
      const [users] = await Promise.all([
        page.waitForResponse(r => new URL(r.url()).pathname === '/api/v1/admin/users'),
        navigate(),
      ]);
      assert.equal(users.status(), 200);
      await checkDirectAccess(page);
    }
    assert.deepEqual(requests, []);
    console.log(`PASS: ${width}px direct access to the protected user list without acknowledgement`);
  } finally { await browser.close(); }
}
if (require.main===module) check(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
