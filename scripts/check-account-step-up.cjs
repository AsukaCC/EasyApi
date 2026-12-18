const assert = require('node:assert/strict');
const path = require('node:path');
const { createRequire } = require('node:module');

module.exports = async function checkProtectedDownload(page, endpoint, password) {
  const api = endpoint + '/api/v1/';
  const call = async (method, route, data) => {
    const token = await page.evaluate(() => localStorage.getItem('auth_token'));
    const res = await page.request.fetch(api + route, {method, headers:{authorization:'Bearer '+token},data});
    assert.equal(res.status(),200);return (await res.json()).data;
  };
  await call('PUT','admin/settings',{totp_enabled:true});
  const binding = await call('POST','user/totp/setup',{password});
  const {TOTP} = createRequire(path.resolve(__dirname,'../frontend/package.json'))('otpauth');
  const otp = new TOTP({secret:binding.secret});
  const code = offset => otp.generate({timestamp:Date.now()+offset*30000});
  await call('POST','user/totp/enable',{setup_token:binding.setup_token,totp_code:code(-1)});
  await page.evaluate(()=>{const u=JSON.parse(localStorage.getItem('auth_user'));localStorage.clear();localStorage.setItem(`admin_guide_${u.id}_${u.role}_v4_interactive`,'true');});
  await page.goto(endpoint+'/login');await page.locator('#email').fill('browser@example.test');await page.locator('#password').fill(password);
  await page.locator('button[type=submit]').click();
  const enter = async (panel,value) => {const digits=panel.locator('input[maxlength="1"]');for(let i=0;i<6;i++)await digits.nth(i).fill(value[i]);};
  await enter(page.locator('.components-auth-totp-login-modal__panel'),code(0));await page.waitForURL(url=>url.pathname.endsWith('/dashboard'));
  await call('PUT','admin/settings',{step_up_enabled:true});
  await page.setViewportSize({width:390,height:844});await page.goto(endpoint+'/admin/accounts');
  const gated=async()=>{
    await page.locator('.views-admin-accounts-view__action[aria-expanded]').click();
    await page.locator('.dropdown-item:has(.views-admin-accounts-view__text-5)').click();
    const refused=page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/admin/accounts/data');
    await page.locator('.confirm-dialog__button--confirm').click();const res=await refused;
    assert.equal(res.status(),403);assert.equal((await res.json()).code,'STEP_UP_REQUIRED');
  };
  let count=0;const onDownload=()=>count++;page.on('download',onDownload);
  try {
    const dialog=page.locator('.components-auth-totp-step-up-dialog__panel');
    await gated();await dialog.waitFor();
    const label=process.env.EASYAPI_EXPORT_EVIDENCE;
    if(label!=='before') await page.locator('.confirm-dialog__button--confirm').waitFor({state:'hidden'});
    if (label==='before' || label==='after') {
      const fs=require('node:fs/promises');const dir=path.resolve(__dirname,'../docs/evidence/account-export');await fs.mkdir(dir,{recursive:true});
      for(const [size,width,height] of [['desktop',1280,900],['mobile',390,844]]) {
        await page.setViewportSize({width,height});await page.screenshot({path:path.join(dir,`${label}-${size}.png`),animations:'disabled'});
      }
      if(label==='before'){console.log('Captured empty original export challenge');return;}
    }
    await dialog.locator('button').click();await dialog.waitFor({state:'hidden'});assert.equal(count,0);
    await gated();const download=page.waitForEvent('download');
    const grant=page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/user/totp/step-up');
    await enter(dialog,code(1));assert.equal((await grant).status(),200);await (await download).delete();assert.equal(count,1);
  } finally {page.off('download',onDownload);}
  console.log('PASS: mobile protected export, canceled challenge, verified session, automatic download retry');
};
