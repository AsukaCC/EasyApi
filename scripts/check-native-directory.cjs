// Disposable native install only. No credentials in argv, logs, or external requests.
const assert=require('node:assert/strict');
const {chromium}=require('playwright');
const {readFileSync}=require('node:fs');
async function run(){
  const {base,user,token}=JSON.parse(readFileSync(0,'utf8'));
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);assert.equal(user.role,'admin');
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try{for(const width of [1280,390]){
    const p=await browser.newPage({viewport:{width,height:844},locale:'zh-CN',serviceWorkers:'block'});
    try{
      await p.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
      await p.goto(base+'/login');
      await p.evaluate(({user,token})=>{localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');},{user,token});
      const wait=tail=>p.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/admin/users'+tail);
      const [list]=await Promise.all([wait(''),p.goto(base+'/admin/users')]);assert.equal(list.status(),200);assert((await list.json()).data.items.some(u=>u.id===user.id));
      await p.locator('.views-admin-users-view__text-3').getByText(user.email,{exact:true}).or(p.locator('.views-admin-users-view__text-3').filter({hasText:user.email})).first().waitFor();
      const [archive]=await Promise.all([wait('/archived'),p.locator('[data-test="open-archived-users"]').click()]);
      if(process.argv.includes('--restore')){
        const email=`restore-${width}@example.test`, u=(await archive.json()).data.items.find(u=>u.email===email); assert(u);
        const row=p.locator('.archived-users__table tr').filter({hasText:email});
        const [result,current,archived]=await Promise.all([wait(`/${u.id}/restore`),wait(''),wait('/archived'),row.getByRole('button').click()]);
        assert.equal(result.status(),200);assert.equal((await result.json()).data.id,u.id);
        assert((await current.json()).data.items.some(v=>v.id===u.id&&v.status==='disabled'));
        assert(!(await archived.json()).data.items.some(v=>v.id===u.id));await row.waitFor({state:'hidden'});
        await p.locator('.views-admin-users-view__text-3').filter({hasText:email}).first().waitFor({state:'attached'});
        continue;
      }
      assert.equal((await archive.json()).data.total,0);
      await p.locator('.archived-users__state').filter({hasText:/暂无|没有|No archived/i}).waitFor();
    }finally{await p.close();}
  }}finally{await browser.close();}
  console.log(process.argv.includes('--restore')?'PASS: original desktop and mobile restore archived disabled users; current and archived lists refreshed':'PASS: original desktop and mobile native user directory and archived empty state');
}
run().catch(e=>{console.error(e.message);process.exitCode=1});
