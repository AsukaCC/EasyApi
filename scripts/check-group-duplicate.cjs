// Drop only a synthetic local response after the real server has committed it.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

async function run({base, user, token, left, accounts}) {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/);
  const path='/api/v1/admin/groups', target=path+'/'+left+'/duplicate';
  const copies={}, expected=[accounts.left,accounts.shared].sort();
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    for (const width of [1280,390]) {
      const page=await browser.newPage({viewport:{width,height:844},locale:'zh-CN',hasTouch:width===390,serviceWorkers:'block'});
      try {
        page.setDefaultTimeout(10000);
        await page.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
        await page.goto(base+'/login');
        await page.evaluate(({token,user})=>{
          localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));
          localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
        },{token,user});
        const response=(p,m)=>page.waitForResponse(r=>new URL(r.url()).pathname===p && r.request().method()===m);
        const list=async()=> (await (await Promise.all([response(path,'GET'),page.goto(base+'/admin/groups')]))[0].json()).data.items;
        const before=await list(), src=before.find(g=>g.id===left); assert(src);
        const card=width===1280?page.locator(`tr[data-row-id="${left}"]`):page.locator('.data-table__mobile-card').filter({has:page.getByText(src.name,{exact:true})});
        const button=card.getByTestId('group-duplicate');
        const keyName=`easysub2api:admin:group-duplicate:${user.id}:${left}`;
        let lost, key;
        if (width===1280) {
          await page.route(base+target,async route=>{
            const r=await route.fetch(); assert.equal(r.status(),200);
            lost=(await r.json()).data.id;key=route.request().headers()['idempotency-key'];
            await route.abort('failed');
          },{times:1});
          await Promise.all([page.waitForEvent('requestfailed',r=>r.url()===base+target),button.click()]);
          assert(key && lost);assert.equal(await page.evaluate(k=>sessionStorage.getItem(k),keyName),key);
          const afterLoss=await list(); assert(afterLoss.some(g=>g.id===lost));
        }
        const [write,refresh]=await Promise.all([response(target,'POST'),response(path,'GET'),button.click()]);
        assert.equal(write.status(),200);const g=(await write.json()).data;
        assert.equal(g.name,src.name+(width===1280?' (Copy)':' (Copy 2)'));assert.equal(g.status,'inactive');assert.equal(g.sort_order,src.sort_order);
        assert.equal(g.account_count,expected.length);
        assert(write.request().headers()['idempotency-key']);assert(!write.request().postData());
        if (lost){assert.equal(g.id,lost);assert.equal(write.headers()['x-idempotency-replayed'],'true');assert.equal(write.request().headers()['idempotency-key'],key);}
        else {assert(!write.headers()['x-idempotency-replayed']);}
        const rows=(await refresh.json()).data.items; assert.deepEqual(rows.find(x=>x.id===g.id),g);assert.deepEqual(rows.find(x=>x.id===left),src);
        assert.equal(await page.evaluate(k=>sessionStorage.getItem(k),keyName),null);
        const members=await page.request.get(base+'/api/v1/admin/accounts?group='+g.id,{headers:{Authorization:`Bearer ${token}`}});
        const data=(await members.json()).data;assert.deepEqual(data.items.map(r=>r.id).sort(),expected);
        const copyRow=width===1280?page.locator(`tr[data-row-id="${g.id}"]`):page.locator('.data-table__mobile-card').filter({has:page.getByText(g.name,{exact:true})});
        await copyRow.locator('button.views-admin-groups-view__action-2').click();
        assert.equal(await page.locator('[data-tour="edit-group-form-name"]').inputValue(),g.name);
        copies[g.id]=expected;
        console.error(`PASS: original duplicate button ${width}px, inactive copy and exact members${lost?', lost response retried after reload':''}`);
      } finally {await page.close();}
    }
  } finally {await browser.close();}
  console.log(JSON.stringify(copies));
}
run(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
