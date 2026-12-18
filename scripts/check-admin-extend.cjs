// Drive the original single-subscription modal against a disposable loopback instance.
const assert = require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {chromium}=require('playwright');
async function run({base,width,user,token,id,days,rejectedDays}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    const p=await browser.newPage({viewport:{width,height:844},locale:'en-US',serviceWorkers:'block'});
    p.setDefaultTimeout(15000);
    const path='/api/v1/admin/subscriptions', op=`${path}/${id}/extend`,writes=[];
    await p.route('**/*',r=>{
      const req=r.request(),u=new URL(req.url()); if(u.origin!==base)return r.abort();
      if(u.pathname.startsWith(path)&&req.method()!=='GET') {
        writes.push(u.pathname);if(req.method()!=='POST'||u.pathname!==op)return r.abort();
        assert.deepEqual(req.postDataJSON(),{days});
      }
      return r.continue();
    });
    await p.goto(base+'/login');await p.evaluate(({token,user})=>{
      localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));
      localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
    },{token,user});
    const list=()=>p.waitForResponse(r=>new URL(r.url()).pathname===path && r.request().method()==='GET');
    const [res]=await Promise.all([list(),p.goto(base+'/admin/subscriptions')]);
    const rows=(await res.json()).data.items,i=rows.findIndex(r=>r.id===id);assert(i>=0);
    const row=width<768?p.locator('.data-table__mobile-card:visible').nth(i):p.locator(`tr[data-row-id="${id}"]`);
    const open=row.locator('.views-admin-subscriptions-view__action-5'),form=p.locator('#extend-subscription-form'),dialog=p.getByRole('dialog');
    await open.click();await dialog.getByRole('button',{name:/^cancel$|^取消$/i}).click();await form.waitFor({state:'hidden'});assert.deepEqual(writes,[]);
    await open.click();
    if(rejectedDays!=null){
      await form.getByRole('spinbutton').fill(String(rejectedDays));
      await dialog.locator('[type="submit"]').click();
      await p.getByText(/Remaining days after adjustment must be greater than 0|调整后剩余天数必须大于0/).first().waitFor();
      assert.deepEqual(writes,[]);
    }
    await form.getByRole('spinbutton').fill(String(days));
    const [posted,refresh]=await Promise.all([p.waitForResponse(r=>new URL(r.url()).pathname===op),list(),dialog.locator('[type="submit"]').click()]);
    assert.deepEqual(writes,[op]);assert.equal(posted.status(),200);
    const data=(await posted.json()).data,after=(await refresh.json()).data.items.find(s=>s.id===id);
    assert.equal(data.expires_at,after.expires_at);assert.equal(Date.parse(after.expires_at),Math.min(Date.parse('2099-12-31T23:59:59Z'),Date.parse(rows[i].expires_at)+days*86400000));
    assert.deepEqual(rows[i].reset_cards,after.reset_cards);
    assert.equal(posted.request().headers()['idempotency-key'],undefined);process.stdout.write(JSON.stringify({days,expires_at:after.expires_at}));
  }finally{await browser.close();}
}
run(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
