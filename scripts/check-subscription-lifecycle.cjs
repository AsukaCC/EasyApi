const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {chromium}=require('playwright');

async function run({base,width,user,token,id}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    const p=await browser.newPage({viewport:{width,height:844},locale:'en-US',serviceWorkers:'block'});
    p.setDefaultTimeout(15000);
    const root='/api/v1/admin/subscriptions',actions=['revoke','restore'], writes=[];
    await p.route('**/*',r=>{
      const u=new URL(r.request().url());if(u.origin!==base) return r.abort();
      if(u.pathname.startsWith(root) && r.request().method()!=='GET') {
        writes.push(u.pathname);
        if(r.request().method()!=='POST'|| !actions.some(a=>u.pathname===`${root}/${id}/${a}`)) return r.abort();
      }
      return r.continue();
    });
    await p.goto(base+'/login');
    await p.evaluate(({user,token})=>{
      localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));
      localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
    },{user,token});
    const list=status=>p.waitForResponse(r=>{const u=new URL(r.url());return u.pathname===root && u.searchParams.get('status')===status;});
    const [initial]=await Promise.all([list('active'),p.goto(base+'/admin/subscriptions')]);
    const original=(await initial.json()).data.items.find(x=>x.id===id);assert(original);
    const filter=async (status,label)=>{
      await p.locator('.views-admin-subscriptions-view__panel-6 .select-trigger').first().click();
      const [resp]=await Promise.all([list(status),p.getByRole('option',{name:label}).click()]);
      return (await resp.json()).data.items;
    };
    for(const [index,action] of actions.entries()) {
      const rows=index===0?(await initial.json()).data.items:await filter('revoked',/revoked|已撤销/i);
      const i=rows.findIndex(x=>x.id===id);assert(i>=0);
      const row=width<768?p.locator('.data-table__mobile-card:visible').nth(i):p.locator(`tr[data-row-id="${id}"]`);
      const button=row.locator(index===0?'.views-admin-subscriptions-view__action-7':'.views-admin-subscriptions-view__action-8');
      const dialog=p.getByRole('dialog');await button.click();await dialog.locator('.confirm-dialog__button--cancel').click();
      await dialog.waitFor({state:'hidden'});assert.equal(writes.length,index);
      const path=`${root}/${id}/${action}`;await button.click();
      const [result,updated]=await Promise.all([p.waitForResponse(r=>new URL(r.url()).pathname===path),list(index===0?'active':'revoked'),dialog.locator(index===0?'.confirm-dialog__button--danger':'.confirm-dialog__button--confirm').click()]);
      assert.equal(result.status(),200);assert.equal(updated.status(),200);assert.equal(writes.length,index+1);
      assert(!(await updated.json()).data.items.some(s=>s.id===id));
      if(index===1) assert.equal((await result.json()).data.id,id);
    }
    const after=(await filter('active',/^(active|生效中)$/i)).find(x=>x.id===id);assert(after);
    for(const key of ['group_id','user_id','starts_at','expires_at','notes','assigned_by','reset_cards','weekly_usage_points']) assert.deepEqual(after[key],original[key],key);
    console.log(`PASS: ${width}px original revoke/restore cancelled without writes, confirmed once each, same restored term and cards`);
  } finally {await browser.close();}
}
run(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
