// Disposable fixtures only. The verified session arrives via stdin.
const assert = require('node:assert/strict');
const {readFileSync,mkdirSync} = require('node:fs');
const path = require('node:path');
const {chromium} = require('playwright');

async function touchDrag(page, from, to, moved) {
  const cdp = await page.context().newCDPSession(page);
  const a = await from.boundingBox(), b = await to.boundingBox();
  const x = Math.round(b.x + Math.min(20,b.width/2));
  const start = a.y+a.height/2, end = b.y+b.height*0.15;
  const send = (type,y) => cdp.send('Input.dispatchTouchEvent', {type,touchPoints:y==null?[]:[{x,y}]});
  try {
    await send('touchStart',start);
    for (let i=1;i<=12;i++) await send('touchMove',start+(end-start)*i/12);
    // Sortable processes touch movement on a timer before committing the drop.
    await moved();
  } finally { await send('touchEnd'); await cdp.detach(); }
}

async function run({base,token,user}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    for (const width of [1280,390]) {
      const page = await browser.newPage({viewport:{width,height:844},hasTouch:width===390,locale:'zh-CN',serviceWorkers:'block'});
      let stage = 'open groups page';
      try {
        page.setDefaultTimeout(7000);
        await page.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
        await page.goto(base+'/login');
        await page.evaluate(({token,user})=>{
          localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));
          localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
        },{token,user});
        const wait = (method,suffix) => page.waitForResponse(r=>r.request().method()===method && new URL(r.url()).pathname==='/api/v1/admin/groups'+suffix,{timeout:12000});
        const [list] = await Promise.all([wait('GET',''),page.goto(base+'/admin/groups')]);
        assert.equal(list.status(),200);
        const dialog = page.getByRole('dialog');
        const rows = dialog.locator('.views-admin-groups-view__panel-81');
        const name = '.views-admin-groups-view__text-2';
        const open = async () => {
          const [res] = await Promise.all([wait('GET','/all'),page.getByRole('button',{name:'排序',exact:true}).click()]);
          assert.equal(res.status(),200);
          const entries = (await res.json()).data;
          assert(entries.length >= 2 && entries.every(g=>g.status==='active'));
          await rows.first().waitFor();
          assert.deepEqual((await rows.locator(name).allTextContents()).map(s=>s.trim()),entries.map(g=>g.name));
          return entries;
        };
        stage = 'open sort dialog';
        const groups = await open();
        const expected = [groups[1],groups[0],...groups.slice(2)];
        stage = `drag (${width===390?'touch':'mouse'})`;
        const from=rows.nth(1), to=rows.first();
        await from.scrollIntoViewIfNeeded();
        const moved = () => rows.first().getByText(groups[1].name,{exact:true}).waitFor();
        if(width===390) await touchDrag(page,from,to,moved);
        else await from.dragTo(to,{targetPosition:{x:20,y:8}});
        await moved();
        stage = 'save and refresh';
        const [save,refresh] = await Promise.all([wait('PUT','/sort-order'),wait('GET',''),dialog.getByRole('button',{name:'保存',exact:true}).click()]);
        const updates = expected.map((g,i)=>({id:g.id,sort_order:i*10}));
        assert.deepEqual(save.request().postDataJSON(),{updates});
        assert.equal(save.status(),200);assert.equal(refresh.status(),200);
        const displayed=(await refresh.json()).data.items.filter(g=>g.status==='active');
        assert(displayed.length>=2);
        assert.deepEqual(displayed.map(g=>[g.id,g.sort_order]),updates.slice(0,displayed.length).map(g=>[g.id,g.sort_order]));
        await dialog.waitFor({state:'hidden'});
        stage = 'reopen';
        const evidence = process.env.GROUP_SORT_EVIDENCE;
        if (evidence==='before') {
          await page.getByRole('button',{name:'排序',exact:true}).click();
          await rows.first().waitFor();
          assert.deepEqual((await rows.locator(name).allTextContents()).map(s=>s.trim()),groups.map(g=>g.name));
        } else {
          assert.deepEqual((await open()).map(g=>({id:g.id,sort_order:g.sort_order})),updates);
        }
        if (['before','after'].includes(evidence)) {
          const dir=path.join(__dirname,'../docs/evidence/group-sort'); mkdirSync(dir,{recursive:true});
          await page.waitForFunction(()=>{
            const d=document.querySelector('[role="dialog"]'), panel=d?.querySelector('.modal-content');
            return panel && getComputedStyle(d).opacity==='1' && getComputedStyle(panel).opacity==='1' && getComputedStyle(panel).transform==='none';
          });
          await dialog.locator('.modal-content').screenshot({path:path.join(dir,`${evidence}-${width}.png`),animations:'disabled'});
        }
        await dialog.getByRole('button',{name:'取消',exact:true}).click();
        console.log(evidence==='before'?`Reproduced stale sort dialog at ${width}px`:`PASS: original group order drag, save, refresh and reopen at ${width}px`);
      } catch (err) { throw Error(`${width}px ${stage}: ${err.message}`); }
      finally { await page.close(); }
    }
  } finally { await browser.close(); }
}
run(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1});
