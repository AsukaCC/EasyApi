const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

async function verify({base,user,token,width,terms}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    const p = await browser.newPage({viewport:{width,height:844},locale:'en-US',serviceWorkers:'block'});
    p.setDefaultTimeout(15000);
    const path='/api/v1/admin/subscriptions', writes=[], seen=[];
    p.on('response',r=>{const u=new URL(r.url()); if(u.pathname.startsWith('/api/v1/')) seen.push([u.pathname,u.searchParams.get('status'),r.status()]);});
    p.on('pageerror',err=>console.error('Vue error:',err.name,err.message.slice(0,150)));
    await p.route('**/*',r=>{
      const u=new URL(r.request().url());
      if(u.origin!==base) return r.abort();
      if(u.pathname.startsWith(path) && r.request().method()!=='GET') { writes.push(r.request().method());return r.abort(); }
      return r.continue();
    });
    await p.goto(base+'/login');
    await p.evaluate(({user,token})=>{
      localStorage.setItem('auth_user',JSON.stringify(user));localStorage.setItem('auth_token',token);
      localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
    },{user,token});
    const wait=(route,status='')=>p.waitForResponse(r=>{
      const u=new URL(r.url());return u.pathname===route && (u.searchParams.get('status')||'')===status;
    }).catch(()=>{throw new Error(`${width}px expected ${route} status=${status}, page=${new URL(p.url()).pathname}, observed=${JSON.stringify(seen.slice(-20))}`);});
    const [list,pending,groups]=await Promise.all([wait(path,'active'),wait(path+'/pending'),wait('/api/v1/admin/groups/all'),p.goto(base+'/admin/subscriptions')]);
    for(const r of [list,pending,groups]) assert.equal(r.status(),200);
    assert.deepEqual((await list.json()).data.items.map(r=>r.id).sort(),terms.filter(r=>r.status==='active').map(r=>r.id).sort());
    const trigger=p.locator('.views-admin-subscriptions-view__panel-6 .select-trigger').first();
    await trigger.click();
    const [all]=await Promise.all([wait(path),p.getByRole('option',{name:/all status|全部状态/i}).click()]);
    assert.equal(all.status(),200);
    assert.deepEqual((await all.json()).data.items.map(r=>r.id).sort(),terms.map(r=>r.id).sort());
    for(const status of ['revoked','expired']) {
      const expected=terms.find(r=>r.status===status);
      await trigger.click();
      const label=status==='revoked'?/revoked|已撤销/i:/expired|已过期/i;
      const [response]=await Promise.all([wait(path,status),p.getByRole('option',{name:label}).click()]);
      assert.equal(response.status(),200);
      const data=(await response.json()).data;assert.deepEqual(data.items.map(r=>r.id),[expected.id]);
      const row=p.locator(width<768?'.data-table__mobile-card:visible':'tbody tr:visible').filter({hasText:expected.email}).filter({has:p.locator('.reset-card-summary')});
      await row.getByText(label,{exact:true}).first().waitFor();
      const count=expected.available_count;
      assert.match(await row.locator('.reset-card-summary span').first().innerText(),new RegExp(`^(?:${count} available|可用\\s*${count}\\s*张)$`,'i'));
    }
    assert.deepEqual(writes,[]);
  } finally { await browser.close(); }
}
verify(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
