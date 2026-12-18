// Exercise the unmodified profile dialog in a disposable loopback deployment.
const assert = require('node:assert/strict');
const {chromium} = require('playwright');
const {base,user,token,owner} = JSON.parse(require('node:fs').readFileSync(0,'utf8'));
async function main(){
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try { for (const width of [1280,390]) {
    const p=await browser.newPage({viewport:{width,height:844},locale:'zh-CN',serviceWorkers:'block'});
    p.setDefaultTimeout(7000);
    try {
      await p.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
      await p.goto(base+'/login');
      await p.evaluate(({user,token})=>{localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');},{user,token});
      const wait=(method,tail)=>p.waitForResponse(r=>r.request().method()===method && new URL(r.url()).pathname==='/api/v1/admin/users'+tail);
      const waitBody=(method,tail,predicate)=>p.waitForResponse(r=>{
        if (r.request().method()!==method || new URL(r.url()).pathname!=='/api/v1/admin/users'+tail) return false;
        try { return predicate(r.request().postDataJSON() || {}); } catch { return false; }
      });
      const [list]=await Promise.all([wait('GET',''),p.goto(base+'/admin/users')]);
      const person=(await list.json()).data.items.find(u=>u.id===owner);assert(person);
      const row=p.locator('.data-table__row, .data-table__mobile-card').filter({hasText:person.email});
      const edit=row.locator('.views-admin-users-view__action-9');
      const levelList=wait('GET','/level-rules');
      const levelAssigned=wait('GET',`/${owner}/level-rules`);
      await edit.click();
      const [availableRules,assignedRules]=await Promise.all([levelList,levelAssigned]);
      const available=(await availableRules.json()).data;
      const assigned=(await assignedRules.json()).data;
      assert(Array.isArray(available) && available.length>0);
      assert(Array.isArray(assigned) && assigned.length<=1);
      if (assigned.length===1) {
        assert.equal(await p.locator('input[name="user-level-rule"]:checked').inputValue(),assigned[0].id);
      }
      const f=p.locator('#edit-user-form'),name=f.locator('input[type="text"].input:not([placeholder])'),numbers=f.locator('input[type="number"]');
      await name.fill('reader-'+width);await f.locator('textarea').fill('edited-'+width);
      await numbers.nth(0).fill(width===390?'8':'7');await numbers.nth(1).fill('19');
      const mainPut=waitBody('PUT','/'+owner,data=>!Array.isArray(data.rule_ids));
      const levelPut=waitBody('PUT',`/${owner}/level-rules`,data=>Array.isArray(data.rule_ids));
      const [put,level,refresh]=await Promise.all([mainPut,levelPut,wait('GET',''),p.locator('button[form="edit-user-form"]').click()]);
      assert.equal(put.status(),200);assert.equal((await put.json()).data.role,person.role);
      assert.equal(level.status(),200);assert.equal((await level.json()).data.user_id,owner);
      const saved=(await refresh.json()).data.items.find(u=>u.id===owner);
      assert.equal(saved.username,'reader-'+width);assert.equal(saved.notes,'edited-'+width);assert.equal(saved.rpm_limit,19);
      assert.equal(saved.available_balance,person.available_balance);await f.waitFor({state:'hidden'});
      await edit.click();assert.equal(await name.inputValue(),'reader-'+width);assert.equal(await numbers.nth(0).inputValue(),width===390?'8':'7');
      await p.getByRole('dialog').getByRole('button',{name:'取消',exact:true}).click();
      console.log(`PASS: original user edit saved, list refreshed and reopened at ${width}px`);
    } finally {await p.close();}
  }} finally {await browser.close();}
}
main().catch(e=>{console.error(e.message);process.exitCode=1;});
