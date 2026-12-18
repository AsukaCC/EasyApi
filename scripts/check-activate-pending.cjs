const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

async function verify({base,user,token,width,id}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    const p=await browser.newPage({viewport:{width,height:844},locale:'en-US',serviceWorkers:'block'});
    p.setDefaultTimeout(15000);
    const mine='/api/v1/subscriptions', action=`${mine}/pending/${id}/activate-now`;
    let writes=0;
    await p.route('**/*',r=>{
      const u=new URL(r.request().url());
      if(u.origin!==base) return r.abort();
      if(u.pathname.startsWith(mine) && r.request().method()!=='GET') writes++;
      return r.continue();
    });
    await p.goto(base+'/login');
    await p.evaluate(({user,token})=>{
      localStorage.setItem('auth_user',JSON.stringify(user)); localStorage.setItem('auth_token',token);
      for(const role of ['admin','user']) localStorage.setItem(`${role}_guide_${user.id}_${role}_v4_interactive`,'true');
    },{user,token});
    const wait=path=>p.waitForResponse(r=>new URL(r.url()).pathname===path);
    const [,,before]=await Promise.all([p.goto(base+'/subscriptions'),wait(mine),wait(mine+'/pending')]);
    const pending=(await before.json()).data;
    assert.equal(pending.length,1); assert.equal(pending[0].id,id); assert.equal(pending[0].user_id,user.id);
    const button=p.locator('.pending-sub-card__activate'), dialog=p.getByRole('dialog');
    await button.click(); await dialog.locator('.confirm-dialog__button--cancel').click();
    await dialog.waitFor({state:'hidden'}); assert.equal(writes,0);
    await button.click();
    const [receipt,list,active,queue]=await Promise.all([wait(action),wait(mine),wait(mine+'/active'),wait(mine+'/pending'),dialog.locator('.confirm-dialog__button--danger').click()]);
    for(const r of [receipt,list,active,queue]) assert.equal(r.status(),200);
    assert.deepEqual(receipt.request().postDataJSON(),{confirm_forfeit_current:true}); assert.equal(writes,1);
    const result=(await receipt.json()).data; assert.equal(result.pending_subscription.id,id);
    assert.equal(result.subscription.id,result.subscription.ID); assert.equal(result.subscription.user_id,user.id);
    assert.equal(result.activation_status,'active'); assert.equal(result.pending_subscription.activation_mode,'immediate');
    for(const r of [list,active]) {
      const term=(await r.json()).data.find(s=>s.id===result.subscription.id);
      assert.equal(term.group_id,pending[0].group_id); assert.equal(term.reset_cards.available_count,pending[0].reset_card_count);
    }
    assert.deepEqual((await queue.json()).data,[]); await button.waitFor({state:'detached'});
    console.log(`PASS: ${width}px ${user.role} original activation dialog cancelled without a write, confirmed once, refreshed three subscription lists`);
  } finally {await browser.close();}
}
verify(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
