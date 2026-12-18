// This exercise mutates only the two designated groups in an isolated localhost fixture.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');
async function run({base,user,token,targets}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  assert.equal(targets.length,2);
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  const path='/api/v1/admin/groups';
  try {
    for (const [i,width] of [1280,390].entries()) {
      const id=targets[i], target=path+'/'+id;
      const page=await browser.newPage({viewport:{width,height:844},locale:'zh-CN',serviceWorkers:'block'});
      try {
        await page.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
        await page.goto(base+'/login');
        await page.evaluate(({user,token})=>{
          localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));
          localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
        },{user,token});
        const response=(p,m)=>page.waitForResponse(r=>new URL(r.url()).pathname===p && r.request().method()===m);
        const [initial]=await Promise.all([response(path,'GET'),page.goto(base+'/admin/groups')]);
        const src=(await initial.json()).data.items.find(g=>g.id===id);assert(src);
        assert.equal(src.subscription_type,i===0?'standard':'subscription');
        const row=width===1280?page.locator(`tr[data-row-id="${id}"]`):page.locator('.data-table__mobile-card').filter({has:page.getByText(src.name,{exact:true})});
        const del=row.locator('.views-admin-groups-view__action-7');let sent=0;
        page.on('request',r=>{if(r.method()==='DELETE' && new URL(r.url()).pathname===target)sent++;});
        await del.click();const message=await page.locator('.confirm-dialog__message:visible').innerText();
        assert(message.includes(src.name));assert.equal(/订阅|subscription/i.test(message.replace(src.name,'')),i===1);
        await page.locator('.confirm-dialog__button--cancel:visible').click();
        const headers={Authorization:`Bearer ${token}`};
        assert.equal((await page.request.get(base+target,{headers})).status(),200);assert.equal(sent,0);
        await del.click();
        const [out,refresh]=await Promise.all([response(target,'DELETE'),response(path,'GET'),page.locator('.confirm-dialog__button--danger:visible').click()]);
        assert.equal(out.status(),200);assert.deepEqual((await out.json()).data,{message:'Group deleted successfully'});assert.equal(sent,1);
        assert(!(await refresh.json()).data.items.some(g=>g.id===id));await row.waitFor({state:'detached'});
        assert.equal((await page.request.get(base+target,{headers})).status(),404);
        console.log(`PASS: original ${src.subscription_type} delete at ${width}px: cancel, confirm, refresh, archived UUID`);
      } finally {await page.close();}
    }
  } finally {await browser.close();}
}
run(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
