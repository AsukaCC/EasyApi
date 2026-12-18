const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

async function verify({base,user,token,width,scheduled}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    const p=await browser.newPage({viewport:{width,height:844},locale:'en-US',serviceWorkers:'block'});
    p.setDefaultTimeout(12000);
    let writes=0;
    await p.route('**/*',r=>{
      const u=new URL(r.request().url());
      if(u.origin!==base) return r.abort();
      if(u.pathname.startsWith('/api/v1/subscriptions') && r.request().method()!=='GET'){writes++;return r.abort();}
      return r.continue();
    });
    await p.goto(base+'/login');
    await p.evaluate(({user,token})=>{
      localStorage.setItem('auth_user',JSON.stringify(user));localStorage.setItem('auth_token',token);
      localStorage.setItem(`user_guide_${user.id}_user_v4_interactive`,'true');
    },{user,token});
    const response=suffix=>p.waitForResponse(r=>new URL(r.url()).pathname===`/api/v1/subscriptions${suffix}`);
    const [all,queued]=await Promise.all([response(''),response('/pending'),p.goto(base+'/subscriptions')]);
    assert.equal(all.status(),200);assert.equal(queued.status(),200);
    const rows=(await all.json()).data, pending=(await queued.json()).data;
    assert(rows.length>0 && rows.every(x=>x.user_id===user.id));
    if(scheduled){
      assert.deepEqual(pending,[]);
      const index=rows.findIndex(x=>x.id===scheduled.term);assert(index>=0);
      assert.equal(rows[index].status,'active');assert.equal(rows[index].reset_cards.available_count,scheduled.cards);
      const card=p.locator('.subscription-reset-cards').nth(index);await card.waitFor();
      const group=rows[index].group,weekly=group?.weekly_limit_points??group?.weekly_limit_usd??0;
      assert.equal(await card.getByRole('button').isEnabled(),scheduled.cards>0 && group?.status==='active' && weekly>0);
      assert.deepEqual((await card.locator('.subscription-reset-cards__header p').innerText()).match(/\d+/g),[String(scheduled.cards),'0']);
      assert.equal(await card.locator('.subscription-reset-cards__breakdown li').count(),scheduled.cards>0?1:0);
      assert.equal(await p.locator('.pending-subscriptions').count(),0);assert.equal(writes,0);
      console.log(`PASS: ${width}px ${user.role} original subscriptions page shows scheduled grant, ${scheduled.cards} cards, no queue or writes`);return;
    }
    assert.equal(pending.length,1);assert.equal(pending[0].user_id,user.id);
    const index=rows.findIndex(x=>x.reset_cards.available_count>0);assert(index>=0);
    const summary=rows[index].reset_cards; assert.deepEqual([summary.available_count,summary.expired_count,summary.consumed_count],[3,2,1]);
    assert.deepEqual(summary.expiry_breakdown.map(x=>x.count),[2,1]);
    const card=p.locator('.subscription-reset-cards').nth(index);
    await card.waitFor();assert.equal(await card.locator('.subscription-reset-cards__breakdown li').count(),2);
    const waiting=p.locator('.pending-subscriptions');await waiting.waitFor();
    assert.equal(await waiting.locator('.pending-sub-card__title').innerText(),pending[0].group.name);
    await waiting.locator('.pending-sub-card__activate').click();const dialog=p.getByRole('dialog');
    await dialog.locator('.confirm-dialog__button--cancel').click();await dialog.waitFor({state:'hidden'});assert.equal(writes,0);
    console.log(`PASS: ${width}px original owner subscriptions, two real reads, two expiry buckets, one pending record and dismissed activation without writes`);
  } finally {await browser.close();}
}
verify(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
