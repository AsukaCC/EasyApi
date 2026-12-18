const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {chromium}=require('playwright');

async function verify({base,user,token,id,width,ticket}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    const p=await browser.newPage({viewport:{width,height:844},locale:'en-US',serviceWorkers:'block'});
    p.setDefaultTimeout(12000);
    const path='/api/v1/payment/orders'; let deletes=0;
    await p.route('**/*',r=>{
      const u=new URL(r.request().url());
      if(u.origin!==base)return r.abort();
      if(u.pathname.startsWith('/api/v1/payment/') && r.request().method()!=='GET'){
        if(u.pathname!==`${path}/${id}` || r.request().method()!=='DELETE')return r.abort();
        deletes++;
      }
      return r.continue();
    });
    await p.goto(base+'/login');
    await p.evaluate(({user,token})=>{
      localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));
      localStorage.setItem(`user_guide_${user.id}_user_v4_interactive`,'true');
    },{user,token});
    const list=status=>p.waitForResponse(r=>{const u=new URL(r.url());return u.pathname===path+'/my' && u.searchParams.get('status')===status;});
    const [initial,elig]=await Promise.all([list(null),p.waitForResponse(r=>new URL(r.url()).pathname===path+'/refund-eligible-providers'),p.goto(base+'/orders')]);
    assert.equal(initial.status(),200);assert.equal(elig.status(),200);
    const rows=(await initial.json()).data.items;
    assert(rows.every(x=>x.user_id===user.id && !('user_notes' in x) && !('qr_code' in x)));
    const receipt=rows.find(x=>x.id===ticket);assert(receipt);
    const providers=(await elig.json()).data;
    assert(providers.refund_enabled_provider_instance_ids.includes(receipt.provider_instance_id));
    assert(!providers.provider_instance_ids.includes(receipt.provider_instance_id));
    const row=id=>p.locator('tr:visible,.data-table__mobile-card:visible').filter({hasText:id});
    await row(ticket).locator('.views-user-user-orders-view__action-2').waitFor();
    await p.locator('.views-user-user-orders-view__field .select-trigger').click();
    const [filtered]=await Promise.all([list('CANCELLED'),p.getByRole('option',{name:/cancelled|canceled|已取消/i}).click()]);
    const expected=(await filtered.json()).data;assert(expected.items.some(x=>x.id===id));
    const del=row(id).locator('.btn-danger.btn-xs');await del.click();
    const dialog=p.getByRole('dialog');await dialog.locator('.btn-secondary').click();
    await dialog.waitFor({state:'hidden'});assert.equal(deletes,0);
    await del.click();
    const [deleted,fresh]=await Promise.all([p.waitForResponse(r=>r.request().method()==='DELETE' && new URL(r.url()).pathname===`${path}/${id}`),list('CANCELLED'),dialog.locator('.btn-danger').click()]);
    assert.equal(deleted.status(),200);assert.deepEqual((await deleted.json()).data,{message:'order deleted'});
    assert.equal((await fresh.json()).data.total,expected.total-1);assert.equal(deletes,1);
    await row(id).waitFor({state:'hidden'});
    console.log(`PASS: ${width}px owner order filter and reviewed-refund button, dismissed and confirmed one archive on original page`);
  } finally {await browser.close();}
}
verify(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
