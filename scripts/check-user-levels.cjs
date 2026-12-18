// Original Vue, real HTTP, disposable loopback installation only.
const assert = require('node:assert/strict');
const {chromium} = require('playwright');
const {base,user,token} = JSON.parse(require('node:fs').readFileSync(0,'utf8'));
const root='/api/v1/admin/users', rules=root+'/level-rules';
async function main() {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {for(const width of [1280,390]) {
    const p=await browser.newPage({viewport:{width,height:844},locale:'zh-CN',serviceWorkers:'block'});
    p.setDefaultTimeout(8000);
    try {
      await p.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
      p.on('dialog',d=>d.accept());
      await p.goto(base+'/login');
      await p.evaluate(({user,token})=>{localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');},{user,token});
      const wait=(method,path)=>p.waitForResponse(r=>r.request().method()===method && new URL(r.url()).pathname===path);
      const data=async response=>{assert.equal(response.status(),200);return (await response.json()).data;};
      const [initial]=await Promise.all([wait('GET',rules),p.goto(base+'/admin/users/levels')]);
      const original=(await data(initial)).find(r=>r.is_default);assert(original);
      const table=p.locator('.user-level-rules-view__table');const row=name=>table.locator('tr').filter({has: p.getByText(name,{exact:true})});
      const name=`fixture-level-${width}`, f=p.locator('.user-level-rule-editor');
      await p.getByRole('button',{name:'新建规则',exact:true}).click();
      await f.locator('.user-level-rule-editor__meta input[type=text]').fill(name);
      await f.locator('.user-level-rule-editor__tiers-header button').click();
      const tier=f.locator('article').nth(1);await tier.locator('input[type=text]').fill('Gold');
      await tier.locator('input[type=number]').first().fill('12.34');
      const [created,updated]=await Promise.all([wait('POST',rules),p.waitForResponse(r=>r.request().method()==='PUT' && new URL(r.url()).pathname.startsWith(rules+'/')),wait('GET',rules),f.locator('[type=submit]').click()]);
      const c=await data(created),u=await data(updated);assert.equal(c.tiers[0].id,u.tiers[0].id);assert.equal(u.tiers[1].min_spend,12.34);
      const path=rules+'/'+c.id,buttons=row(name).locator('.user-level-rules-view__row-actions button');
      await buttons.nth(2).click();await tier.locator('input[type=number]').last().fill('0.8765');
      const [edited]=await Promise.all([wait('PUT',path),wait('GET',rules),f.locator('[type=submit]').click()]);assert.equal((await data(edited)).tiers[1].default_multiplier,0.8765);
      const dialog=p.getByRole('dialog'),m=p.locator('.level-members');
      const openMembers=async()=>Promise.all([wait('GET',path+'/members'),buttons.first().click()]);
      const [empty]=await openMembers();assert.equal((await data(empty)).total,0);
      await Promise.all([wait('GET',root),m.getByRole('tab').nth(1).click()]);
      await m.locator('form input').fill(user.email);await Promise.all([wait('GET',root),m.locator('form button').click()]);
      const memberRow=m.locator('tbody tr').filter({hasText:user.email});
      const [added]=await Promise.all([wait('POST',rules+'/assignments/batch'),wait('GET',rules),memberRow.locator('button').click()]);assert.equal((await data(added)).affected,1);
      await dialog.getByRole('button',{name:'关闭',exact:true}).click();
      assert(await buttons.last().isDisabled());
      const [members]=await openMembers();assert.equal((await data(members)).items[0].id,user.id);
      await memberRow.locator('input[type=checkbox]').check();
      const [reset]=await Promise.all([wait('POST',rules+'/assignments/batch'),wait('GET',path+'/members'),wait('GET',rules),m.getByRole('button',{name:'转回默认规则',exact:true}).click()]);assert.equal((await data(reset)).affected,1);
      await dialog.getByRole('button',{name:'关闭',exact:true}).click();
      await Promise.all([wait('PUT',path+'/default'),wait('GET',rules),buttons.nth(1).click()]);assert(await buttons.last().isDisabled());
      await Promise.all([wait('PUT',rules+'/'+original.id+'/default'),wait('GET',rules),row(original.name).locator('.user-level-rules-view__row-actions button').nth(1).click()]);
      if(width===390){const [deleted]=await Promise.all([wait('DELETE',path),wait('GET',rules),buttons.last().click()]);assert.equal((await data(deleted)).deleted,true);}
      console.log(`PASS: original rule editor, default protection and member transfers at ${width}px`);
    } finally {await p.close();}
  }} finally {await browser.close();}
}
main().catch(e=>{console.error(e.message);process.exitCode=1;});
