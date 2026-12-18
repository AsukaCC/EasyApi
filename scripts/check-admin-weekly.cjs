const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

async function exercise({base,user,token,width,active,expired}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  const path='/api/v1/admin/subscriptions', url=path+'/reset-weekly', mixed=width<768;
  try {
    const p=await browser.newPage({viewport:{width,height:844},locale:'en-US',serviceWorkers:'block'});
    p.setDefaultTimeout(15000);
    const writes=[],ids=mixed?[active,expired]:[active];
    await p.route('**/*',r=>{
      const req=r.request(),u=new URL(req.url());if(u.origin!==base)return r.abort();
      if(u.pathname.startsWith(path) && req.method()!=='GET') {
        writes.push(u.pathname);
        if(req.method()!=='POST'||u.pathname!==url||JSON.stringify(req.postDataJSON()?.subscription_ids)!==JSON.stringify(ids))return r.abort();
      }
      return r.continue();
    });
    await p.goto(base+'/login');await p.evaluate(({user,token})=>{
      localStorage.setItem('auth_user',JSON.stringify(user));localStorage.setItem('auth_token',token);
      localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
    },{user,token});
    if(user.role==='user'){
      await p.goto(base+'/admin/subscriptions');await p.waitForURL(u=>u.pathname==='/dashboard');
      assert.equal(await p.locator('.subscription-bulk-actions:visible').count(),0);
      assert.deepEqual(writes,[]);return;
    }
    const list=status=>p.waitForResponse(r=>{const u=new URL(r.url());return u.pathname===path && (u.searchParams.get('status')||'')===status;});
    let [rows]=await Promise.all([list('active'),p.goto(base+'/admin/subscriptions')]);
    let button;
    if(mixed){
      await p.locator('.views-admin-subscriptions-view__panel-6 .select-trigger').first().click();
      [rows]=await Promise.all([list(''),p.getByRole('option',{name:/all status|全部状态/i}).click()]);
      const data=(await rows.json()).data.items;
      const pending=p.locator('.admin-pending-list');
      if(await pending.isVisible()){
        const last=p.locator('.data-table__mobile-card:visible').last();
        const [end,next]=await Promise.all([last.boundingBox(),pending.boundingBox()]);
        assert(end && next && end.y+end.height<=next.y+1,'pending section overlaps subscription cards');
      }
      for(const id of ids){
        const i=data.findIndex(x=>x.id===id);assert(i>=0);
        const row=p.locator('.data-table__mobile-card:visible').nth(i), checkbox=row.getByRole('checkbox');
        await row.evaluate(el=>el.scrollIntoView({block:'center',inline:'nearest'}));
        await checkbox.check();
        if(process.env.EASYAPI_WEEKLY_CAPTURE && id===active){
          await p.locator('.data-table--refreshing:visible').waitFor({state:'hidden'});
          await p.getByRole('listbox').waitFor({state:'hidden'});
          assert(await checkbox.isChecked());
          await row.screenshot({path:process.env.EASYAPI_WEEKLY_CAPTURE,animations:'disabled'});
        }
      }
      button=p.locator('.subscription-bulk-actions').getByRole('button',{name:/^(reset weekly quota|直接重置周限额)$/i});
    }else{button=p.locator(`tr[data-row-id="${active}"] .views-admin-subscriptions-view__action-6`);}
    const d=p.getByRole('dialog');await button.click();await d.locator('.confirm-dialog__button--cancel').click();await d.waitFor({state:'hidden'});assert.deepEqual(writes,[]);
    await button.click();const [response,refreshed]=await Promise.all([p.waitForResponse(r=>new URL(r.url()).pathname===url),list(mixed?'':'active'),d.locator('.confirm-dialog__button--confirm').click()]);
    assert.equal(response.status(),200);assert.equal(refreshed.status(),200);const data=(await response.json()).data;
    assert.deepEqual(data.items.map(x=>x.subscription_id),ids);assert.equal(data.success_count,1);assert.equal(data.failed_count,Number(mixed));
    if(mixed) assert.equal(data.items[1].error_code,'SUBSCRIPTION_INACTIVE');
    await p.locator('.subscription-operation-result__item .badge-success').waitFor();if(mixed)await p.locator('.subscription-operation-result__error').filter({hasText:'SUBSCRIPTION_INACTIVE'}).waitFor();
    assert.deepEqual(writes,[url]);const key=response.request().headers()['idempotency-key'];assert(key);
    process.stdout.write(JSON.stringify({key,ids,data}));
  } finally {await browser.close();}
}
exercise(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
