// Only a disposable loopback service is allowed to supply the upstream and panel.
const assert = require('node:assert/strict');
const {once} = require('node:events');
const args = JSON.parse(require('node:fs').readFileSync(0,'utf8'));
const model='gpt-4.1-mini', marker='fixture-private-error-contents';
async function provider() {
  const {WebSocketServer}=require('/ws');
  const server=new WebSocketServer({host:'127.0.0.1',port:19095,path:'/v1/responses'});
  const seen=new Set();await once(server,'listening');process.stdout.write('READY\n');
  server.on('connection',(s,req)=>{
    assert(req.headers.authorization==='Bearer '+(args.secret||args));let tip;
    assert.equal(req.headers['x-fixture-route'],'initial');
    assert.equal(req.headers['x-fixture-empty'],undefined);
    s.on('message',bytes=>{
      const q=JSON.parse(bytes);
      // v0.0.103 retains event_id when comparing consecutive payloads. The
      // distinct follow event must replay the prefix without its old anchor.
      const replay=q.event_id==='follow';
      if(replay)assert.deepEqual(q.input,['first','follow']);
      const label=replay?'follow':q.input, id='resp_'+label;
      const target=args.forwarded && label==='reset'?'gpt-4.1-mini-2025-04-14':model;
      assert.equal(q.event_id,label);
      assert.equal(q.model,target);
      if(args.accountEffort){
        assert.equal(q.reasoning.effort,label==='reset'?'medium':'high');
        if(label==='first')assert.equal(q.reasoning.summary,'auto');
      }
      assert(['first','follow','reset','limited','failed','unknown','badmeter'].includes(label));
      assert(!seen.has(label));seen.add(label);
      if(label==='follow'){assert.equal(tip,'resp_first');assert.equal(q.previous_response_id,replay?undefined:tip);}
      else assert(!Object.hasOwn(q,'previous_response_id'));
      const send=frame=>s.send(JSON.stringify(frame));
      if(label==='limited'){
        send({type:'error',status:429,error:{type:'rate_limit_error',code:'rate_limit_exceeded',message:marker,param:marker}});
        assert.equal(seen.size,7);
        // The retry dials before checking its durable receipt. Keep accepting
        // connections during its 4s deadline. A second dispatch fails seen above.
        setTimeout(()=>{
          server.close();
          for(const client of server.clients)client.terminate();
        },5000);
        return;
      }
      send({type:'response.created',response:{id,model:target,status:'in_progress',metadata:{note:marker}}});
      if(label==='failed')send({type:'response.output_text.delta',delta:''});
      const failed=['failed','unknown','badmeter'].includes(label);
      const input={first:100,follow:20,reset:8,failed:30,badmeter:10}[label];
      const usage=input===undefined?null:{input_tokens:input,output_tokens:2,input_tokens_details:{cached_tokens:label==='follow'?10:label==='badmeter'?11:0},[marker]:0};
      send({type:failed?'response.failed':'response.completed',response:{id,model:target,status:failed?'failed':'completed',usage,output:[],error:failed?{type:'server_error',status_code:503,code:'server_error',message:marker}:null}});
      tip=id;
    });
  });
}
async function api(base,path,token,data,method) {
  const res=await fetch(base+'/api/v1/'+path,{method:method||(data?'POST':'GET'),headers:{'content-type':'application/json',...(token?{authorization:'Bearer '+token}:{})},body:data&&JSON.stringify(data)});
  const doc=await res.json();return [res.status,doc.data];
}
async function exercise() {
  const {base,key,admin,wsPath}=args, WS=require(wsPath);
  const [,login]=await api(base,'auth/login',null,admin);const jwt=login.access_token;
  async function open(){const s=new WS(base.replace('http:','ws:')+'/v1/responses',{headers:{'x-api-key':key}});await once(s,'open');return s;}
  const create=(s,label,prev)=>new Promise((ok,fail)=>{
    const source=args.forwarded && label==='reset'?'legacy-reset':args.publicModel||model;
    const timer=setTimeout(()=>{done(Error('timed out: '+label));s.terminate();},label==='foreign'?25000:4000);
    function done(err,frame){clearTimeout(timer);s.off('message',message);s.off('close',closed);err?fail(err):ok(frame);}
    function closed(code,reason){
      // A second socket cannot take the live upstream slot from the first.
      if(label==='foreign')return done(null,{code,reason:reason.toString()});
      done(Error('early close: '+label+' '+code));
    }
    function message(bytes){
      const frame=JSON.parse(bytes);assert(!bytes.toString().includes(marker));
      if(args.forwarded && frame.response)assert.equal(frame.response.model,source);
      if(frame.type==='response.output_text.delta'){
        assert.equal(label,'failed');assert.equal(frame.delta,'');return;
      }
      if(frame.type!=='response.created')done(null,frame);
    }
    const reasoning=args.accountEffort && label==='first'?{effort:'low',summary:'auto'}:undefined;
    s.on('message',message);s.once('close',closed);s.send(JSON.stringify({type:'response.create',model:source,input:label,max_output_tokens:8,event_id:label,previous_response_id:prev,reasoning}));
  });
  async function closeSocket(s){
    if(s.readyState===WS.CLOSED)return;
    const closed=once(s,'close');
    s.close();
    await closed;
  }
  async function one(label,prev){const s=await open();try{return await create(s,label,prev);}finally{await closeSocket(s);}}
  const s=await open();try{
    assert.equal((await create(s,'first')).response?.id,'resp_first');
    assert.equal((await api(base,'admin/settings',jwt,{openai_ttft_mode:'semantic'},'PUT'))[0],200);
    assert.deepEqual(await one('foreign','resp_first'),{
      code:1013,reason:'upstream websocket is busy, please retry later'
    });
    assert.equal((await create(s,'follow','resp_first')).response?.id,'resp_follow');
    assert.equal((await create(s,'reset')).response?.id,'resp_reset');
    const enable=flag=>args.group
      ?api(base,`admin/groups/${args.group}`,jwt,{status:flag?'active':'inactive'},'PUT')
      :api(base,'admin/settings',jwt,{allow_ungrouped_key_scheduling:flag},'PUT');
    assert.equal((await enable(false))[0],200);
    assert.equal((await create(s,'revoked','resp_reset')).status,403);
    assert.equal((await enable(true))[0],200);
  }finally{await closeSocket(s);}
  // The only eligible model cools down for 10s after two transient failures
  // and 45s after three. Do not clear its health or replay a dispatched turn.
  for(const [label,cooldown] of [['failed',0],['badmeter',10],['unknown',45]]){
    const f=await one(label);
    assert.equal(f.type,'response.failed',label+' status '+f.status+' '+f.error?.code);
    assert.equal(f.response.status,'failed');
    assert.equal(f.response.id,'resp_'+label);
    assert.equal(f.response.error.code,'server_error');
    assert.equal(f.response.usage?.input_tokens,label==='failed'?30:undefined);
    if(cooldown)await new Promise(resolve=>setTimeout(resolve,cooldown*1000+250));
  }
  // A 429 may put the only account on cooldown. Run it after the other turns.
  const limited=await one('limited');assert.equal(limited.status,429);assert.equal(limited.error.code,'rate_limit_exceeded');assert.equal((await one('limited')).status,409);
  const [,usage]=await api(base,'usage?request_type=ws_v2',jwt);
  assert.equal(usage.total,4);
  for(const row of usage.items){
    if(args.accountEffort){
      const effective=row.input_tokens===8?'medium':'high';
      assert.equal(row.reasoning_effort,effective);
      assert.equal(row.requested_reasoning_effort,row.input_tokens===100?'low':effective);
    }
    if(row.input_tokens===30){
      assert(Number.isInteger(row.first_token_ms) && row.first_token_ms>=0 && row.first_token_ms<=row.duration_ms);
    }else{
      assert.equal(row.first_token_ms,null);
    }
  }
  assert(usage.items.some(row=>row.input_tokens===30));
  assert.equal((await api(base,'usage/errors',jwt))[0],403);
  assert.equal((await api(base,'admin/settings',jwt,{allow_user_view_error_requests:true},'PUT'))[0],200);
  const [,rows]=await api(base,'usage/errors?category=upstream',jwt);assert.equal(rows.total,4);
  // Attempt::responses records only billable model names. A forwarded retired alias stays private.
  assert(rows.items.every(r=>r.inbound_endpoint==='/v1/responses'&&r.platform==='openai'&&r.request_type===3&&r.stream&&r.model===(args.group?'':model)));
  const [,other]=await api(base,'auth/login',null,{...admin,email:'reader@example.test'});
  assert.equal((await api(base,'usage/errors',other.access_token))[1].total,0);
  assert.equal((await api(base,'usage/errors/'+rows.items[0].id,other.access_token))[0],404);
  process.stdout.write('EXERCISED\n');
}
async function browser(){
  const {base,admin}=args,{chromium}=require('playwright');const b=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try{for(const width of [1280,390]){
    const p=await b.newPage({viewport:{width,height:844},locale:'zh-CN',serviceWorkers:'block'});
    const on=path=>p.waitForResponse(r=>new URL(r.url()).pathname===path);
    await p.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
    await p.goto(base+'/login');await p.locator('#email').fill(admin.email);await p.locator('#password').fill(admin.password);
    const [r]=await Promise.all([on('/api/v1/auth/login'),p.locator('button[type=submit]').click()]);const u=(await r.json()).data.user;
    await p.waitForURL(/\/dashboard(?:\?.*)?$/);await p.evaluate(u=>localStorage.setItem(`admin_guide_${u.id}_admin_v4_interactive`,'true'),u);
    await p.goto(base+'/usage');const [list]=await Promise.all([on('/api/v1/usage/errors'),p.getByRole('button',{name:/^(错误请求|Error Requests)$/}).click()]);
    const rows=(await list.json()).data.items;const limited=rows.find(v=>v.category==='upstream'&&v.status_code===429);assert(limited);
    const [detail]=await Promise.all([on('/api/v1/usage/errors/'+limited.id),p.locator('.components-user-user-error-requests-table__text-7').filter({hasText:/^429$/}).click()]);
    assert(!JSON.stringify(await detail.json()).includes(marker));const pre=p.locator('.components-user-user-error-detail-modal__pre');await pre.waitFor();assert.deepEqual(JSON.parse(await pre.innerText()),{error:{type:'rate_limit_error'}});await p.close();
  }}finally{await b.close();}
}
if(process.argv[2]!=='provider')assert.match(args.base,/^http:\/\/127\.0\.0\.1:\d+$/);
(process.argv[2]==='provider'?provider():process.argv[2]==='browser'?browser():exercise()).catch(e=>{console.error(e.name+': '+e.message);process.exitCode=1;});
