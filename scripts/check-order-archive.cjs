const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {chromium}=require('playwright');

async function verify({base,user,token,id,width}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    const p=await browser.newPage({viewport:{width,height:844},serviceWorkers:'block'});
    p.setDefaultTimeout(12000);
    const path='/api/v1/admin/payment/orders';
    let deletes=0;
    await p.route('**/*',r=>{
      const u=new URL(r.request().url());
      if(u.origin!==base)return r.abort();
      if(u.pathname.startsWith('/api/v1/admin/payment/') && r.request().method()!=='GET'){
        if(u.pathname!==`${path}/${id}` || r.request().method()!=='DELETE') return r.abort();
        deletes++;
      }
      return r.continue();
    });
    await p.goto(base+'/login');
    await p.evaluate(({token,user})=>{
      localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));
      localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
    },{token,user});
    const list=()=>p.waitForResponse(r=>{const u=new URL(r.url());return u.pathname===path && u.searchParams.get('keyword')===id;});
    await p.goto(base+'/admin/orders');
    const [filtered]=await Promise.all([list(),p.locator('.views-admin-orders-admin-orders-view__panel-4 input').fill(id)]);
    const rows=(await filtered.json()).data.items;
    assert.deepEqual(rows.map(r=>r.id),[id]);
    for(const k of ['__archive_v1','wallet_hold_id','inventory_status']) assert(!(k in rows[0]));
    const del=p.locator('.btn-danger.btn-xs:visible'); await del.click();
    const dialog=p.getByRole('dialog');
    await dialog.locator('.btn-secondary').click();await dialog.waitFor({state:'hidden'});
    assert.equal(deletes,0);
    await del.click();
    const [response,fresh]=await Promise.all([p.waitForResponse(r=>r.request().method()==='DELETE' && new URL(r.url()).pathname===`${path}/${id}`),list(),dialog.locator('.btn-danger').click()]);
    assert.equal(response.status(),200);assert.deepEqual((await response.json()).data,{message:'order deleted'});
    assert.equal((await fresh.json()).data.total,0);assert.equal(deletes,1);
    await del.waitFor({state:'hidden'});
    console.log(`PASS: ${width}px cancelled dismissal sent no delete, confirmed once and original filtered list refreshed`);
  } finally {await browser.close();}
}
verify(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
