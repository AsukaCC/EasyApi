const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

async function verify({base,user,token,width,id,remaining}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    const p=await browser.newPage({viewport:{width,height:844},locale:'en-US',serviceWorkers:'block'});
    p.setDefaultTimeout(12000);
    const mine='/api/v1/subscriptions', action=`${mine}/${id}/reset-card`;
    let writes=0, stage='enter';
    const seen=[];
    p.on('response',r=>{const path=new URL(r.url()).pathname;if(path.startsWith(mine)) seen.push([path===action?'reset':path.slice(mine.length)||'list',r.status()]);});
    await p.route('**/*',r=>{
      const u=new URL(r.request().url());
      if(u.origin!==base) return r.abort();
      if(u.pathname===action && r.request().method()==='POST') writes++;
      return r.continue();
    });
    await p.goto(base+'/login');
    await p.evaluate(({user,token})=>{
      localStorage.setItem('auth_user',JSON.stringify(user));localStorage.setItem('auth_token',token);
      localStorage.setItem(`user_guide_${user.id}_user_v4_interactive`,'true');
      localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
    },{user,token});
    const wait=path=>p.waitForResponse(r=>new URL(r.url()).pathname===path,{timeout:18000}).catch(()=>{throw new Error(`${width}px ${stage} timed out: page=${new URL(p.url()).pathname} expected=${path===action?'reset':path.slice(mine.length)||'list'} observed=${JSON.stringify(seen)}`)});
    const [all]=await Promise.all([wait(mine),wait(mine+'/pending'),p.goto(base+'/subscriptions')]);
    const rows=(await all.json()).data, i=rows.findIndex(s=>s.id===id);
    assert(i>=0 && rows[i].reset_cards.available_count===remaining);
    const button=p.locator('.subscription-reset-cards__header button').nth(i),dialog=p.getByRole('dialog');
    stage='cancel';await button.click();await dialog.locator('.confirm-dialog__button--cancel').click();
    await dialog.waitFor({state:'hidden'});assert.equal(writes,0);
    await button.click();stage='confirm and refresh';
    const [receipt,list,pending,active]=await Promise.all([wait(action).then(r=>{assert.equal(r.status(),200,'confirm POST');return r;}),wait(mine),wait(mine+'/pending'),wait(mine+'/active'),dialog.locator('.confirm-dialog__button--danger').click()]);
    for(const r of [receipt,list,pending,active]) assert.equal(r.status(),200);
    const data=(await receipt.json()).data, key=receipt.request().headers()['idempotency-key'];
    assert(key.startsWith(`subscription-reset-card-${id}-`));assert.equal(writes,1);
    assert.equal(data.subscription.id,id);assert.equal(data.subscription.user_id,user.id);
    assert.equal(data.subscription.weekly_window_start,data.reset_at);assert.equal(data.subscription.weekly_usage_points,0);
    assert.equal(data.reset_cards.available_count,remaining-1);
    for(const r of [list,active]) {
      const fresh=(await r.json()).data.find(s=>s.id===id);assert.deepEqual(fresh.reset_cards,data.reset_cards);
      assert.equal(fresh.weekly_window_start,data.reset_at);
    }
    const repeat=await p.request.post(base+action,{headers:{Authorization:`Bearer ${token}`,'Idempotency-Key':key},data:{}});
    assert.equal(repeat.status(),200);assert.equal(repeat.headers()['x-idempotency-replayed'],'true');
    assert.deepEqual((await repeat.json()).data,data);
    // Captured only by the local synthetic fixture, never written to the test report.
    process.stdout.write(JSON.stringify(key));
  } finally {await browser.close();}
}
verify(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
