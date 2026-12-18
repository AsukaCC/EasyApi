// Run only against a disposable loopback installation; no requests to providers.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

async function run({base, user, token, width, active, expired}) {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({executablePath: process.env.CHROME_BIN});
  try {
    const p = await browser.newPage({viewport: {width,height:844}, locale:'en-US', serviceWorkers:'block'});
    p.setDefaultTimeout(15000);
    const list='/api/v1/admin/subscriptions', op=list+'/bulk-action';
    const wait=path=>p.waitForResponse(r=>new URL(r.url()).pathname===path);
    const writes=[], receipts=[], lost=width===1280;
    let loseNext=lost, committed;
    await p.route('**/*',async route=>{
      const req=route.request(), u=new URL(req.url());
      if(u.origin!==base)return route.abort();
      if(u.pathname.startsWith(list) && req.method()!=='GET') {
        if(u.pathname!==op || req.method()!=='POST')return route.abort();
        const body=req.postDataJSON(), key=req.headers()['idempotency-key'];
        assert(key && body.subscription_ids.every(id=>id===active || id===expired));
        writes.push({body,key});
        if(loseNext){
          loseNext=false;
          const response=await route.fetch({maxRedirects:0});
          assert.equal(response.status(),200);
          committed=(await response.json()).data;
          await response.dispose();
          return route.abort('failed');
        }
      }
      return route.continue();
    });
    await p.goto(base+'/login');
    await p.evaluate(({user,token})=>{
      localStorage.setItem('auth_user',JSON.stringify(user));localStorage.setItem('auth_token',token);
      localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
    },{user,token});
    await Promise.all([wait(list),wait(list+'/pending'),p.goto(base+'/admin/subscriptions')]);
    await p.locator('.data-table--refreshing:visible').waitFor({state:'hidden'});
    const table=p.locator('.subscriptions-table-layout'), queued=p.locator('.admin-pending-list');
    if(await queued.isVisible()){
      if(process.env.EASYAPI_SUBSCRIPTION_CAPTURE){
        await p.screenshot({path:`${process.env.EASYAPI_SUBSCRIPTION_CAPTURE}-${width}.png`,animations:'disabled'});
      }
      const [area,pending]=await Promise.all([table.boundingBox(),queued.boundingBox()]);
      assert(area && pending && area.y+area.height<=pending.y+1,'pending section overlaps subscription table');
    }
    await p.locator('.views-admin-subscriptions-view__panel-6 .select-trigger').first().click();
    const [all]=await Promise.all([wait(list),p.getByRole('option',{name:/all status|全部状态/i}).click()]);
    let rows=(await all.json()).data.items;
    const box=id=>{
      const n=rows.findIndex(r=>r.id===id);assert(n>=0,'target must be visible in selected filter');
      const row=width<768?p.locator('.data-table__mobile-card:visible').nth(n):p.locator(`tr[data-row-id="${id}"]`);
      return row.getByRole('checkbox');
    };
    async function selectRow(id, checked = true) {
      const target=box(id);
      assert.equal(await target.isChecked(), !checked);
      await target.evaluate(el=>el.scrollIntoView({block:'center',inline:'nearest',behavior:'instant'}));
      await target.setChecked(checked);
      assert.equal(await target.isChecked(), checked);
    }
    const toolbar=p.locator('.subscription-bulk-actions');
    const names={extend:/^(adjust terms|批量调整期限)/i,reset_quota:/^(reset quotas|批量重置配额)/i,
      revoke:/^(revoke selected|批量撤销)/i,restore:/^(restore selected|批量恢复)/i};
    const open=action=>toolbar.getByRole('button',{name:names[action]}).click();
    const dialog=p.getByRole('dialog'), form=dialog.locator('#bulk-subscription-action-form');
    const submit=dialog.locator('[type=submit]');
    const close=()=>dialog.getByRole('button',{name:/^close$|^关闭$/i}).last().click();
    await selectRow(active);await selectRow(expired);await open('extend');
    await dialog.getByRole('button',{name:/^cancel$|^取消$/i}).click();await form.waitFor({state:'hidden'});
    assert.deepEqual(writes,[]);
    for(const action of ['extend','reset_quota','revoke','restore']) {
      if(action!=='extend')await selectRow(active);
      await open(action);
      const ids=(action==='extend'?[active,expired]:[active]).sort((a,b)=>a.localeCompare(b));
      await form.locator('li').first().waitFor();assert.equal(await form.locator('li').count(),ids.length);
      const expected={subscription_ids:ids,action};
      if(action==='extend') {
        const days=form.locator('#bulk-subscription-days');
        await days.fill('0');assert(await submit.isDisabled());await days.fill('-1');expected.days=-1;
        if(lost){
          await submit.click();await form.getByRole('alert').waitFor();
          assert(await days.isDisabled());assert.equal(writes.length,1);assert.equal(committed.success_count,1);
        }
      } else if(action==='reset_quota') {
        for(const window of ['daily','weekly','monthly'])await form.locator(`[name=${window}]`).uncheck();
        assert(await submit.isDisabled());await form.locator('[name=weekly]').check();
        Object.assign(expected,{daily:false,weekly:true,monthly:false});
      }
      const [post,terms,pending]=await Promise.all([wait(op),wait(list),wait(list+'/pending'),submit.click()]);
      assert.equal(post.status(),200);assert.equal(pending.status(),200);
      const data=(await post.json()).data, last=writes.at(-1);
      assert.deepEqual(last.body,expected);rows=(await terms.json()).data.items;
      assert.deepEqual(data.results.map(r=>r.subscription_id),ids);
      assert.equal(data.success_count,1);assert.equal(data.failed_count,Number(action==='extend'));
      assert.deepEqual(data.results.find(r=>r.success),{subscription_id:active,success:true});
      if(action==='extend'){
        const failure=data.results.find(r=>!r.success);
        assert.equal(failure.subscription_id,expired);await form.getByText(failure.error,{exact:true}).waitFor();
        if(lost){assert.deepEqual(writes[0],last);assert.deepEqual(data,committed);assert.equal(post.headers()['x-idempotency-replayed'],'true');}
      }
      await close();await form.waitFor({state:'hidden'});
      if(action==='extend'){assert(await box(expired).isChecked());await selectRow(expired,false);}
      assert(!(await box(active).isChecked()));
      assert.equal(rows.find(r=>r.id===active).status,action==='revoke'?'revoked':'active');
      receipts.push({...last,data});
    }
    assert.equal(new Set(receipts.map(r=>r.key)).size,4);assert.equal(writes.length,4+Number(lost));
    process.stdout.write(JSON.stringify(receipts));
  } finally {await browser.close();}
}
run(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
