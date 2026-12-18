// Disposable Docker smoke. Only synthetic credentials via stdin and loopback WS.
const assert=require('node:assert/strict'),{once}=require('node:events');
const delay=ms=>new Promise(ok=>setTimeout(ok,ms));
const args=JSON.parse(require('node:fs').readFileSync(0,'utf8')), model='gpt-4.1-mini';
async function provider(){
  const {WebSocketServer}=require('/ws'),server=new WebSocketServer({host:'127.0.0.1',port:19095,path:'/v1/responses'});
  const seen=new Map();await once(server,'listening');process.stdout.write('READY\n');
  server.on('connection',(ws,req)=>{
    assert(req.headers.authorization==='Bearer '+args);assert.equal(req.headers['x-api-key'],undefined);
    assert.equal(req.headers['x-fixture-route'],'initial');
    assert.equal(req.headers['x-fixture-empty'],undefined);
    let pending=null;
    ws.on('message',async data=>{
      const p=JSON.parse(data),label=p.input;
      if(p.type==='response.cancel'){
        assert(pending,'unexpected or repeated cancellation');const id='resp_'+pending;
        assert.deepEqual(p,{type:'response.cancel',response_id:id});
        const usage=pending==='cancel'?{input_tokens:20,output_tokens:0,input_tokens_details:{cached_tokens:10}}:null;
        pending=null;await delay(50);ws.send(JSON.stringify({type:'response.cancelled',response:{id,model,status:'cancelled',usage,output:[]}}));return;
      }
      assert(['race','disconnect','fault','interrupt','cancel','unmetered','noid'].includes(label));
      const count=(seen.get(label)||0)+1;seen.set(label,count);
      assert(count<=(label==='noid'?2:1),'repeated dispatch');
      assert.deepEqual(p,{type:'response.create',...(label==='noid'?{}:{event_id:'fixture_'+label}),model,input:label,stream:true,store:false,max_output_tokens:16});
      if(['cancel','unmetered'].includes(label)){
        pending=label;ws.send(JSON.stringify({type:'response.created',response:{id:'resp_'+label,model,status:'in_progress'}}));return;
      }
      ws.send(JSON.stringify({type:'response.output_text.delta',delta:'fixture',sequence_number:1}));
      if(label==='interrupt'){assert.equal(seen.size,7);assert.equal(seen.get('noid'),2);server.close();return;}
      await delay(200);ws.send(JSON.stringify({type:'response.completed',sequence_number:2,response:{id:'resp_'+label+(label==='noid'?count:''),object:'response',model,status:'completed',output:[{type:'message',role:'assistant',id:'msg_1',status:'completed',content:[{type:'output_text',text:'fixture',annotations:[]}]}],usage:{input_tokens:100,output_tokens:10,total_tokens:110,input_tokens_details:{cached_tokens:20},output_tokens_details:{reasoning_tokens:0}},metadata:{private:'not-for-client'}}}));
    });
  });
}
async function exercise(){
  const {base,key,wsPath,admin}=args;assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);const WebSocket=require(wsPath);
  const jwt=(await (await fetch(base+'/api/v1/auth/login',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify(admin)})).json()).data.access_token;
  const rows=async()=> (await (await fetch(base+'/api/v1/usage?request_type=ws_v2',{headers:{authorization:'Bearer '+jwt}})).json()).data.items;
  function run(label){return new Promise((resolve,reject)=>{
    const ws=new WebSocket(base.replace('http:','ws:')+'/responses',{headers:{'x-api-key':key}});
    const timer=setTimeout(()=>{reject(Error(`no result for ${label}`));ws.terminate();},6000);
    ws.on('close',code=>{clearTimeout(timer);reject(Error(`socket closed before result (${label}, ${code})`));});
    ws.on('error',reject);ws.on('open',()=>ws.send(JSON.stringify({type:'response.create',event_id:label==='noid'?undefined:'fixture_'+label,model:args.publicModel||model,input:label,max_output_tokens:16})));
    ws.on('message',raw=>{
      const v=JSON.parse(raw);
      if(v.type==='response.created'&&['cancel','unmetered'].includes(label)){
        assert.equal(v.response.id,'resp_'+label);const cancel=JSON.stringify({type:'response.cancel',response_id:v.response.id});ws.send(cancel);ws.send(cancel);
      }else if(v.type==='response.cancelled'){assert.equal(v.response.usage.input_tokens,20);ws.close();resolve('cancelled');}
      else if(v.type==='response.output_text.delta'){assert.equal(v.delta,'fixture');if(['disconnect','interrupt'].includes(label)){ws.terminate();resolve('detached');}}
      else if(v.type==='response.completed'){assert.equal(v.response.output[0].content[0].text,'fixture');assert(!('metadata' in v.response));ws.close();resolve('settled');}
      else if(v.type==='error'){ws.close();resolve(v.status);}else reject(Error('unexpected frame'));
    });
  });}
  const race=await Promise.all([run('race'),run('race')]);assert.deepEqual(race.sort(),[409,'settled']);
  assert.equal(await run('race'),409);
  assert.equal(await run('disconnect'),'detached');
  for(let i=0;i<60&&(await rows()).length!==2;i++)await delay(50);
  const list=await rows();assert.equal(list.length,2);assert(list.every(r=>r.request_type==='ws_v2'&&r.actual_cost===.00005&&r.input_tokens===80&&r.cache_read_tokens===20));
  for(const row of list){
    assert(Number.isInteger(row.first_token_ms) && row.first_token_ms>=0 && row.first_token_ms<=row.duration_ms);
  }
  assert.equal(await run('cancel'),'cancelled');assert.equal(await run('unmetered'),502);
  const cancelled=(await rows()).find(r=>r.output_tokens===0);
  assert.equal(cancelled.first_token_ms,null);
  assert.equal(await run('noid'),'settled');assert.equal(await run('noid'),'settled');
  assert.equal(await run('fault'),500);assert.equal(await run('interrupt'),'detached');
  process.stdout.write('EXERCISED\n');
}
async function browser(){
  const {base,admin}=args,{chromium}=require('playwright');assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const b=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try{for(const width of [1280,390]){
    const p=await b.newPage({viewport:{width,height:844},locale:'zh-CN',serviceWorkers:'block'});
    await p.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
    await p.goto(base+'/login');await p.locator('#email').fill(admin.email);await p.locator('#password').fill(admin.password);
    const [login]=await Promise.all([p.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/auth/login'),p.locator('button[type=submit]').click()]);
    const u=(await login.json()).data.user;await p.waitForURL(/\/dashboard(?:\?.*)?$/);await p.evaluate(u=>localStorage.setItem(`admin_guide_${u.id}_admin_v4_interactive`,'true'),u);
    const [res]=await Promise.all([p.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/usage'),p.goto(base+'/usage')]);const data=(await res.json()).data;assert.equal(data.total,6);assert(data.items.every(r=>r.request_type==='ws_v2'));assert.equal(data.items.filter(r=>r.actual_cost===.00005).length,5);assert.equal(data.items.filter(r=>r.actual_cost===.000005).length,1);
    await p.getByText(args.publicModel||model,{exact:true}).first().waitFor();await p.getByText('WS',{exact:true}).first().waitFor();await p.close();
  }}finally{await b.close()}
}
(process.argv[2]==='provider'?provider():process.argv[2]==='browser'?browser():exercise()).catch(e=>{console.error(e.name+': '+e.message);process.exitCode=1});
