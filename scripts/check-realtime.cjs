const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {once} = require('node:events');
const inputs = JSON.parse(readFileSync(0,'utf8'));
async function provider() {
  const {WebSocketServer} = require('/ws');
  const server = new WebSocketServer({host:'127.0.0.1',port:19095,path:'/v1/responses'});
  await once(server,'listening'); process.stdout.write('READY\n');
  let sessions=0,finished=0;
  server.on('connection',(ws,req)=>{
    assert(req.headers.authorization === 'Bearer '+inputs);assert(!req.headers['x-api-key']);
    const first = ++sessions === 1;
    assert(sessions<=2);
    assert.equal(req.headers['openai-beta'],first?'responses_websockets=2026-02-06':'fixture-beta');
    assert.equal(req.headers['x-fixture-route'],first?'initial':'updated');
    assert.equal(req.headers['x-fixture-empty'],undefined);
    let turns=0;
    ws.on('message',data=>{
      assert.deepEqual(JSON.parse(data),{type:'response.create',model:'fixture',input:[],store:false,generate:false});
      ws.send(JSON.stringify({type:'response.completed',response:{id:'resp_fixture',status:'completed',output:[]}}));
      if(++turns===2)ws.close();
    });
    ws.on('close',()=>{assert.equal(turns,first?1:2);if(++finished===2)server.close();});
  });
}
async function dashboard(){
  const {base,admin,key,wsPath}=inputs;
  const {chromium}=require('playwright'),WebSocket=require(wsPath);
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try { for(const width of [1280,390]){
    const page=await browser.newPage({viewport:{width,height:844},locale:'zh-CN',serviceWorkers:'block'});
    let socket;
    try {
      await page.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
      await page.goto(base+'/login');await page.locator('#email').fill(admin.email);await page.locator('#password').fill(admin.password);
      const [login]=await Promise.all([page.waitForResponse(r=>r.url().endsWith('/api/v1/auth/login')),page.locator('button[type=submit]').click()]);
      const {user,access_token}= (await login.json()).data;await page.waitForURL(/\/dashboard(?:\?.*)?$/);
      await page.evaluate(u=>localStorage.setItem(`admin_guide_${u.id}_admin_v4_interactive`,'true'),user);
      const realtime=()=>page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/admin/dashboard/realtime',{timeout:18000});
      const reading=async(res,n)=>{
        assert.equal(res.status(),200);assert.match(res.headers()['cache-control'],/no-store/);
        const data=(await res.json()).data;assert.equal(data.ws_pool_connections,n);assert.equal(data.ws_pool_max_connections,1);
        await page.locator('.ws-pool-stat strong').filter({hasText:new RegExp(`^\\s*${n}\\s*/\\s*1\\s*$`)}).waitFor();
      };
      const [initial]=await Promise.all([realtime(),page.goto(base+'/admin/dashboard')]);await reading(initial,0);
      socket=new WebSocket(base.replace('http:','ws:')+'/v1/responses',{headers:{'x-api-key':key}});await once(socket,'open');
      async function send(){const reply=once(socket,'message');socket.send(JSON.stringify({type:'response.create',model:'fixture',input:[],generate:false}));return JSON.parse((await reply)[0]);}
      assert.equal((await send()).type,'response.completed');await reading(await realtime(),1);
      if(width===1280){
        const headers={authorization:'Bearer '+access_token,'content-type':'application/json'};
        const list=await fetch(base+'/api/v1/admin/accounts',{headers});
        assert.equal(list.status,200);
        const account=(await list.json()).data.items.find(item=>item.name==='fixture');
        const credentials={...account.credentials,header_overrides:{'x-fixture-route':'updated','openai-beta':'fixture-beta'}};
        const updated=await fetch(base+'/api/v1/admin/accounts/'+account.id,{method:'PUT',headers,body:JSON.stringify({credentials})});
        assert.equal(updated.status,200);
      }
      const closed=once(socket,'close');
      const result=await send();
      if(width===1280){assert.equal(result.type,'error');assert.equal(result.status,503);}
      else assert.equal(result.type,'response.completed');
      await closed;await reading(await realtime(),0);
    }finally{socket?.terminate();await page.close();}
  }}finally{await browser.close();}
}
(process.argv[2]==='provider'?provider():dashboard()).catch(e=>{console.error(e.name+': '+e.message);process.exitCode=1;});
