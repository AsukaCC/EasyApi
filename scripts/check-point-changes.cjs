// Only synthetic, loopback data. Do not print tokens or response bodies.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

async function run({base,user,token,owner}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    for (const width of [1280,390]) {
      const page=await browser.newPage({viewport:{width,height:844},locale:'zh-CN',serviceWorkers:'block'});
      page.setDefaultTimeout(8000);
      try {
        await page.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
        await page.goto(base+'/login');
        await page.evaluate(({user,token})=>{
          localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));
          localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
        },{user,token});
        const response=(path)=>page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/admin/users'+path);
        const load=async(action)=>{
          const [r]=await Promise.all([response('/point-changes'),action()]);assert.equal(r.status(),200);
          return (await r.json()).data;
        };
        const [list]=await Promise.all([response(''),page.goto(base+'/admin/users')]);
        const {email}=(await list.json()).data.items.find(x=>x.id===owner);
        const row=page.locator('.data-table__row:visible, .data-table__mobile-card:visible').filter({hasText:email});
        const first=await load(()=>row.locator('.views-admin-users-view__action-4').click());
        assert.equal(new URL(page.url()).searchParams.get('user_id'),owner);
        assert.equal(first.total,33);assert(first.items.every(x=>x.user_id===owner));
        const label=page.locator('.point-changes__user');await label.getByText(email,{exact:false}).waitFor();
        const next=page.locator('.components-common-pagination__action-4:visible, .components-common-pagination__action-2:visible');
        const second=await load(()=>next.click());assert.equal(second.page,2);assert.equal(second.items.length,13);
        await page.getByText(second.items.at(-1).notes,{exact:true}).first().waitFor();
        const form=page.locator('.point-changes__filters');
        await form.getByRole('searchbox').fill(email.toUpperCase());
        for(const [i,label] of [[0,'赠送'],[1,'增加']]){
          await form.locator('.select-trigger').nth(i).click();await page.getByRole('option',{name:label,exact:true}).click();
        }
        const filtered=await load(()=>form.locator('[type=submit]').click());assert.equal(filtered.total,15);
        assert(filtered.items.every(x=>x.point_type==='bonus'&&x.amount>0&&x.user_id===owner));
        const all=await load(()=>label.locator('button').click());assert.equal(all.total,35);
        assert(!new URL(page.url()).searchParams.has('user_id'));assert.equal(all.page,1);
        await form.getByRole('searchbox').fill('wallet-row-1');
        const empty=await load(()=>form.locator('[type=submit]').click());assert.equal(empty.total,0);
        const reset=await load(()=>form.locator('.btn-secondary').click());assert.equal(reset.total,35);
        await page.getByText('wallet-row-1',{exact:true}).first().waitFor();
        assert.equal(await page.locator('.point-changes__error').count(),0);
        console.log(`PASS: users balance -> point changes, page 2, search, buckets, directions and reset at ${width}px`);
      } finally {await page.close();}
    }
  } finally {await browser.close();}
}
run(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
