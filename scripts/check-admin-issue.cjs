// Operate the original dialog on a disposable loopback installation only.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

async function exercise({base,user,token,width,active,revoked}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    const p=await browser.newPage({viewport:{width,height:844},locale:'en-US',serviceWorkers:'block'});
    p.setDefaultTimeout(15000);
    const path='/api/v1/admin/subscriptions',op=path+'/reset-cards/issue',mobile=width<768;
    const ids=mobile?[active,revoked]:[active],quantity=mobile?3:2,days=mobile?17:7;
    const payload={subscription_ids:ids,quantity,validity_days:days},writes=[];
    await p.route('**/*',r=>{
      const req=r.request(),u=new URL(req.url());if(u.origin!==base)return r.abort();
      if(u.pathname.startsWith(path) && req.method()!=='GET'){
        writes.push(u.pathname);
        if(u.pathname!==op || req.method()!=='POST')return r.abort();
        assert.deepEqual(req.postDataJSON(),payload);
      }
      return r.continue();
    });
    await p.goto(base+'/login');await p.evaluate(({user,token})=>{
      localStorage.setItem('auth_user',JSON.stringify(user));localStorage.setItem('auth_token',token);
      localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
    },{user,token});
    const list=status=>p.waitForResponse(r=>{const u=new URL(r.url());return u.pathname===path && (u.searchParams.get('status')||'')===status;});
    let [response]=await Promise.all([list('active'),p.goto(base+'/admin/subscriptions')]);
    if(mobile){
      await p.locator('.views-admin-subscriptions-view__panel-6 .select-trigger').first().click();
      [response]=await Promise.all([list(''),p.getByRole('option',{name:/all status|全部状态/i}).click()]);
    }
    const rows=(await response.json()).data.items;
    for(const id of ids){
      const i=rows.findIndex(r=>r.id===id);assert(i>=0);
      const row=mobile?p.locator('.data-table__mobile-card:visible').nth(i):p.locator(`tr[data-row-id="${id}"]`);
      await row.evaluate(el=>el.scrollIntoView({block:'center',inline:'nearest'}));await row.getByRole('checkbox').check();
    }
    const button=p.locator('.subscription-bulk-actions').getByRole('button',{name:/issue reset cards|发放重置卡/i});
    const dialog=p.getByRole('dialog'),form=p.locator('#issue-reset-cards-form');
    await button.click();await dialog.getByRole('button',{name:/^cancel$|^取消$/i}).click();await form.waitFor({state:'hidden'});assert.deepEqual(writes,[]);
    await button.click();const inputs=form.getByRole('spinbutton');
    await inputs.nth(0).fill(String(quantity));await inputs.nth(1).fill(String(days));
    assert.match(await form.locator('.input-hint').innerText(),new RegExp(`${ids.length*quantity}$`));
    const [posted,refreshed]=await Promise.all([p.waitForResponse(r=>new URL(r.url()).pathname===op),list(mobile?'':'active'),dialog.locator('button[type="submit"]').click()]);
    assert.equal(posted.status(),200);assert.equal(refreshed.status(),200);assert.deepEqual(writes,[op]);
    const data=(await posted.json()).data;assert.deepEqual(data.items.map(x=>x.subscription_id),ids);
    assert.equal(data.total_issued,quantity);assert.equal(data.success_count,1);assert.equal(data.failed_count,Number(mobile));
    const before=rows.find(r=>r.id===active),after=(await refreshed.json()).data.items.find(r=>r.id===active);
    assert.equal(after.reset_cards.available_count,before.reset_cards.available_count+quantity);
    await p.locator('.subscription-operation-result__item .badge-success').waitFor();
    if(mobile){assert.equal(data.items[1].issued_count,0);await p.locator('.subscription-operation-result__error').filter({hasText:'RESET_CARD_FORBIDDEN'}).waitFor();}
    const key=posted.request().headers()['idempotency-key'];assert(key);process.stdout.write(JSON.stringify({key,payload,data}));
  } finally {await browser.close();}
}
exercise(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
