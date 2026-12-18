const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const http = require('node:http');
const {setTimeout: delay} = require('node:timers/promises');
const base='http://127.0.0.1:8080', model='claude-haiku-4-5-20251001';
async function run() {
  const {admin, key, upstream, composite, forwarded, fallback, fallbackCompositeTarget}=JSON.parse(readFileSync(0,'utf8'));
  const publicModel=composite?'team/text':model;
  const routedModel=forwarded?'route/haiku':publicModel;
  const fallbackAlias=fallbackCompositeTarget && !composite?'fixture/owned-haiku':null;
  const invalidRequestGroup=fallback && !composite;
  const routingFixture=invalidRequestGroup && !fallbackCompositeTarget;
  const haikuAlias='claude-haiku-4-5';
  const phase=process.argv[2];
  for(let i=0;i<70;i++){try{if((await fetch(base+'/health')).ok)break;}catch{} await delay(100);}
  async function api(path,method,body,jwt,status=200){
    const r=await fetch(base+path,{method,body:JSON.stringify(body),headers:{'content-type':'application/json',...(jwt?{authorization:'Bearer '+jwt}:{})}});
    assert.equal(r.status,status,path);return r.json();
  }
  if(phase==='install'){
    await api('/setup/install','POST',{admin});
    const jwt=(await api('/api/v1/auth/login','POST',admin)).data.access_token;
    const status=(await api('/api/v1/admin/compliance','GET',undefined,jwt)).data;
    assert.equal((await api('/api/v1/admin/compliance/accept','POST',{phrase:status.ack_phrase_en},jwt)).data.required,false);
    const mapping=fallbackAlias?{model_mapping:{'fixture/schedule':'fixture/not-on-wire',[fallbackAlias]:model,'fixture/unknown-price':'fixture/not-priced'}}:{};
    const imp=await api('/api/v1/admin/accounts/data','POST',{data:{proxies:[],accounts:[{name:'fixture',platform:'anthropic',type:'apikey',concurrency:5,extra:{upstream_request_id_header:'X-Fixture-Trace'},credentials:{api_key:upstream,base_url:'http://127.0.0.1:19092',intercept_warmup_requests:true,header_override_enabled:true,header_overrides:{'X-Fixture-Route':' paid ','X-Fixture-Empty':''},...mapping}}]}},jwt);assert.equal(imp.data.account_created,1);
    await api('/api/v1/admin/settings','PUT',{allow_ungrouped_key_scheduling:true,allow_user_view_error_requests:true},jwt);
    let group;
    if(fallback || composite){
      const create=async(name,platform,rate,extra={})=>(await api('/api/v1/admin/groups','POST',{name,platform,rate_multiplier:rate,long_context_pricing_enabled:true,...extra},jwt)).data.id;
      const platform=composite?'composite':'anthropic';
      const policies={model_forwarding:forwarded?{'team/*':routedModel,'gpt-5.4':routedModel}:{}};
      if(fallback){
        const targetPlatform=forwarded || fallbackCompositeTarget?'composite':'anthropic';
        const target=await create('fallback-target',targetPlatform,3);
        if(routingFixture){
          const routedAccount={name:'routed-count',platform:'anthropic',type:'apikey',priority:1000,concurrency:1,
            credentials:{api_key:upstream+'-count',base_url:'http://127.0.0.1:19092',model_mapping:{'fixture/count-priority':model,[haikuAlias]:model}}};
          const imported=await api('/api/v1/admin/accounts/data','POST',{data:{proxies:[],accounts:[routedAccount]}},jwt);
          assert.equal(imported.data.account_created,1);
          const accounts=(await api('/api/v1/admin/accounts?search=routed-count','GET',undefined,jwt)).data.items;
          assert.equal(accounts.length,1);
          await api(`/api/v1/admin/groups/${target}`,'PUT',{model_routing_enabled:true,model_routing:{'fixture/count-*':[accounts[0].id],[haikuAlias]:[accounts[0].id]}},jwt);
        }
        if(targetPlatform==='composite' && !composite){
          await api(`/api/v1/admin/groups/${target}/composite-routes`,'POST',{public_model:model,target_platform:'anthropic',upstream_model:'fixture/schedule',endpoint:'any'},jwt,201);
          await api(`/api/v1/admin/groups/${target}/composite-routes`,'POST',{public_model:model,target_platform:'openai',upstream_model:'gpt-4o',endpoint:'messages'},jwt,201);
        }else if(targetPlatform==='composite'){
          for(const alias of new Set([routedModel,model])){
            await api(`/api/v1/admin/groups/${target}/composite-routes`,'POST',{public_model:alias,target_platform:'openai',upstream_model:'gpt-4o',endpoint:'any'},jwt,201);
          }
        }
        Object.assign(policies,{claude_code_only:true,fallback_group_id:target});
        if(invalidRequestGroup){
          policies.fallback_group_id_on_invalid_request=await create('invalid-request-target','anthropic',2);
        }
      }
      group=await create(fallback?'fallback-source':'composite-fixture',platform,1,policies);
      if(composite){
        for(const endpoint of forwarded || fallback?['messages','count_tokens']:['messages']){
          await api(`/api/v1/admin/groups/${group}/composite-routes`,'POST',{public_model:routedModel,target_platform:'anthropic',upstream_model:model,endpoint},jwt,201);
        }
      }
    }
    const k=await api('/api/v1/keys','POST',{name:'fixture',quota:3.2508,rate_limit_5h:3,group_id:group},jwt);
    process.stdout.write(JSON.stringify(k.data.key));return;
  }
  let hits=0;
  let releaseHeld, notifyHeld;
  const held=new Promise(resolve=>{notifyHeld=resolve;});
  const release=new Promise(resolve=>{releaseHeld=resolve;});
  const server=http.createServer(async(req,res)=>{
    if((forwarded || fallback) && req.url==='/v1/messages/count_tokens?beta=true'){
      let body='';for await(const b of req)body+=b;
      const sent=JSON.parse(body);
      const lru=sent.messages[0].content==='last-use-check';
      const preferred=sent.messages[0].content==='priority-check' || (lru && phase==='soonest');
      assert.equal(req.headers['x-api-key'],preferred?upstream+'-count':upstream);
      assert.equal(sent.model,lru && !preferred?haikuAlias:model);
      res.setHeader('content-type','application/json');res.end('{"input_tokens":17}');return;
    }
    if(phase==='soonest' || phase==='expired'){
      hits++;
      assert.equal(req.url,'/v1/messages?beta=true');
      assert.equal(req.headers['x-api-key'],phase==='soonest'?upstream:upstream+'-count');
      let body='';for await(const chunk of req)body+=chunk;
      assert.equal(JSON.parse(body).model,phase==='soonest'?haikuAlias:model);
      res.writeHead(400,{'content-type':'application/json'});
      res.end(JSON.stringify({type:'error',error:{type:'invalid_request_error',message:'fixture'}}));
      return;
    }
    if(phase==='busy' || phase==='load'){
      let raw='';for await(const chunk of req)raw+=chunk;
      const sent=JSON.parse(raw);
      assert.equal(req.url,'/v1/messages?beta=true');
      const first=sent.messages[0].content==='hold';
      assert.equal(req.headers['x-api-key'],first?upstream+'-count':upstream);
      assert.equal(sent.model,first?model:haikuAlias);
      hits++;
      if(first){notifyHeld();await release;}
      res.writeHead(400,{'content-type':'application/json'});
      res.end(JSON.stringify({type:'error',error:{type:'invalid_request_error',message:'fixture'}}));
      return;
    }
    hits++; assert.equal(req.url,'/v1/messages?beta=true');assert.equal(req.headers.authorization,undefined);assert.equal(req.headers['x-api-key'],upstream);assert.equal(req.headers['idempotency-key'],undefined);
    assert.equal(req.headers['x-fixture-route'],'paid');
    assert.equal(req.headers['x-fixture-empty'],undefined);
    let s='';for await(const b of req)s+=b;const sent=JSON.parse(s);assert.equal(sent.model,model);const m=sent.messages[0].content;
    if(m==='crash'){process.stdout.write('RECEIVED\n');return;}
    if(m==='bad-input'){
      res.writeHead(400,{'content-type':'application/json'});
      res.end(JSON.stringify({type:'error',error:{type:'invalid_request_error',message:'fixture invalid message'}}));
      return;
    }
    if(m==='refused'){res.writeHead(429,{'anthropic-ratelimit-unified-reset':'1'});res.end(JSON.stringify({error:{type:'rate_limit_error',message:'private provider message',debug:upstream}}));return;}
    res.setHeader('request-id','unused-default');
    if(m==='first') res.setHeader('x-fixture-trace','fixture.provider:01');
    if(m==='first'){
      assert.equal(sent.output_config.effort,'MAX');
      res.setHeader('anthropic-ratelimit-unified-7d-utilization','0.25');
      res.setHeader('anthropic-ratelimit-unified-7d-reset',String(Date.now()+86400000));
    }
    res.setHeader('content-type','application/json');res.end(JSON.stringify({id:'fixture',model,type:'message',role:'assistant',content:[{type:'text',text:'hello'}],usage:{input_tokens:50,output_tokens:70}}));
  });
  await new Promise((ok,err)=>server.once('error',err).listen(19092,'127.0.0.1',ok));
  const requestIds=new Map();
  async function msg(id,expected,extra={},content=id){
    const r=await fetch(base+'/v1/messages',{method:'POST',headers:{'x-api-key':key,'content-type':'application/json','idempotency-key':id},body:JSON.stringify({model:publicModel,messages:[{role:'user',content}],max_tokens:80,...extra}),signal:AbortSignal.timeout(20000)});
    assert.equal(r.status,expected);
    if([200,429,500].includes(expected)){
      const requestId=r.headers.get('x-client-request-id')??'';
      assert.match(requestId,/^[a-f0-9]{8}-[a-f0-9]{4}-7[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/);
      requestIds.set(id,requestId);
    }
    return r.json();
  }
  try{
    if(phase==='forward'){
      for (const stream of [false,true]) {
        const reply=await fetch(base+'/v1/messages',{method:'POST',headers:{'x-api-key':key,'content-type':'application/json'},body:JSON.stringify({model:publicModel,max_tokens:20,stream,messages:[{role:'user',content:[{type:'text',text:'Warmup'}]}]})});
        assert.equal(reply.status,200);
        if (stream) {
          const events=(await reply.text()).trim().split(/\r?\n\r?\n/).map(block=>JSON.parse(block.split(/\r?\n/).find(line=>line.startsWith('data:')).slice(5)));
          assert.deepEqual(events.map(e=>e.type),['message_start','content_block_start','content_block_delta','content_block_delta','content_block_stop','message_delta','message_stop']);
          assert.equal(events[2].delta.text+events[3].delta.text,'New Conversation');
        } else {
          const message=await reply.json();
          assert.equal(message.content[0].text,'New Conversation');
          assert.equal(message.usage.output_tokens,2);
          assert.match(message.id,/^msg_01[a-zA-Z0-9]{22}$/);
        }
        assert.equal(hits,0);
      }
      const suggestionReply=await fetch(base+'/v1/messages',{method:'POST',headers:{'x-api-key':key,'content-type':'application/json'},body:JSON.stringify({model:publicModel,max_tokens:20,messages:[{role:'user',content:[{type:'text',text:'[SUGGESTION MODE: fixture]'}]}]})});
      assert.equal(suggestionReply.status,200);
      const suggestion=await suggestionReply.json();
      assert.equal(suggestion.content[0].text,'');
      assert.equal(suggestion.usage.output_tokens,1);
      const probe=await fetch(base+'/v1/messages',{method:'POST',headers:{'x-api-key':key,'content-type':'application/json','user-agent':'claude-cli/2.1.193'},body:JSON.stringify({model:publicModel,max_tokens:1,messages:[{role:'user',content:'probe'}]})});
      if(fallback){
        assert.equal(probe.status,503);
        if(routingFixture){
          const reply=await fetch(base+'/v1/messages/count_tokens',{method:'POST',headers:{'x-api-key':key,'content-type':'application/json'},body:JSON.stringify({model:'fixture/count-priority',messages:[{role:'user',content:'priority-check'}]})});
          assert.equal(reply.status,200);
          assert.equal((await reply.json()).input_tokens,17);
        }
        for(const cli of [false,true]){
          const count=await fetch(base+'/v1/messages/count_tokens',{method:'POST',headers:{'x-api-key':key,'content-type':'application/json',...(cli?{'user-agent':'claude-cli/2.1.193'}:{})},body:JSON.stringify({model:publicModel,messages:[{role:'user',content:'count'}]})});
          assert.equal(count.status,cli?503:200);
          if(!cli) assert.equal((await count.json()).input_tokens,17);
        }
      }else{
        assert.equal(probe.status,200);
        const answer=await probe.json();
        assert.equal(answer.content[0].text,'#');
        assert.equal(answer.stop_reason,'max_tokens');
      }
      assert.equal(hits,0);
      if(forwarded){
        const counted=await fetch(base+'/v1/messages/count_tokens',{method:'POST',headers:{'x-api-key':key,'content-type':'application/json'},body:JSON.stringify({model:'gpt-5.4',messages:[{role:'user',content:'count'}]})});
        assert.equal(counted.status,200);assert.equal((await counted.json()).input_tokens,17);
      }
      await msg('stream',400,{stream:'invalid'});await msg('tools',503,{tools:[{type:'web_search_20250305',name:'web_search'}]});await msg('unknown',composite?400:503,{model:'unpriced'});
      const done=await msg('first',200,{output_config:{effort:'MAX'}});assert.equal(done.model,routedModel);assert.equal(done.usage.output_tokens,70);
      await msg('first',409);await msg('first',409,{},'changed');
      const no=await msg('refused',429);assert.ok(!JSON.stringify(no).includes('private provider'));
      if(fallbackAlias) await msg('unknown-price',503,{model:'fixture/unknown-price'});
      if(invalidRequestGroup){
        const rejected=await msg('bad-input',400);
        assert.equal(rejected.error.type,'invalid_request_error');
        assert.equal(hits,3);
      }
      const expectedHits=invalidRequestGroup?4:3;
      await msg('second',500,{model:fallbackAlias??publicModel,thinking:{type:'adaptive'}});assert.equal(hits,expectedHits);
      const jwt=(await api('/api/v1/auth/login','POST',admin)).data.access_token;
      const review=async(filter='')=>(await api('/api/v1/admin/usage/reconciliation'+filter,'GET',undefined,jwt)).data.items;
      const [pending]=await review();assert.equal(pending.request_id,requestIds.get('second'));
      assert.equal(pending.assessment,'awaiting_settlement');assert.equal(pending.actual_cost,'0.00040000');
      assert.equal(pending.event_cost,null);assert.equal(pending.wallet_debit,null);
      assert.deepEqual(await review('?request_id='+pending.request_id),[pending]);
      const [paid]=await review('?state=settled');assert.equal(paid.request_id,requestIds.get('first'));
      assert.equal(paid.assessment,'matched');assert.equal(paid.wallet_debit,'-0.00040000');
      assert.deepEqual(await review(),[pending]);assert.equal(hits,expectedHits);
    }else if(phase==='soonest' || phase==='expired'){
      const count=await fetch(base+'/v1/messages/count_tokens',{method:'POST',headers:{'x-api-key':key,'content-type':'application/json'},body:JSON.stringify({model:haikuAlias,messages:[{role:'user',content:'last-use-check'}]})});
      assert.equal(count.status,200);
      assert.equal((await count.json()).input_tokens,17);
      await msg('reset-'+phase,400,{model:haikuAlias});
      assert.equal(hits,1);
    }else if(phase==='busy' || phase==='load'){
      const first=msg('hold',400,{model:haikuAlias});
      try{
        await Promise.race([held,first.then(()=>{throw Error('request ended before reaching preferred account');})]);
        if(phase==='busy'){
          const count=await fetch(base+'/v1/messages/count_tokens',{method:'POST',headers:{'x-api-key':key,'content-type':'application/json'},body:JSON.stringify({model:haikuAlias,messages:[{role:'user',content:'priority-check'}]})});
          assert.equal(count.status,200);
          assert.equal((await count.json()).input_tokens,17);
        }
        await msg('overflow',400,{model:haikuAlias});
      }finally{releaseHeld();await first;}
      assert.equal(hits,2);
    }else if(phase==='interrupt'){
      await assert.rejects(msg('crash',200),/fetch failed|socket|terminated/);assert.equal(hits,1);
    }else if(phase==='recover' || phase==='disabled'){
      if(phase==='disabled'){
        const closed=await fetch(base+'/v1/messages',{method:'POST',headers:{'x-api-key':key},body:'{}'});assert.equal(closed.status,404);
      }else for(const id of ['first','second','crash'])await msg(id,409);
      assert.equal(hits,0);
      const r=await fetch(base+'/v1/usage',{headers:{'x-api-key':key}});const u=await r.json();assert.equal(u.quota.used,0.0008);assert.equal(u.quota.remaining,3.25);
      const jwt=(await api('/api/v1/auth/login','POST',admin)).data.access_token;
      const receiptPath='/api/v1/admin/usage/reconciliation';
      const pending=(await api(receiptPath,'GET',undefined,jwt)).data.items;
      assert.equal(pending.length,1);assert.equal(pending[0].assessment,'unconfirmed');assert.equal(pending[0].actual_cost,null);
      const settled=(await api(receiptPath+'?state=settled','GET',undefined,jwt)).data.items;
      assert.equal(settled.length,2);assert(settled.every(r=>r.assessment==='matched'&&r.wallet_debit==='-0.00040000'));assert.equal(hits,0);
      const list=(await api('/api/v1/usage','GET',undefined,jwt)).data;
      assert.deepEqual(list.items.filter(x=>'reasoning_effort' in x).map(x=>x.reasoning_effort),['max']);
      assert.deepEqual(list.items.filter(x=>'requested_reasoning_effort' in x).map(x=>x.requested_reasoning_effort),['max']);
      const owner=(await api('/api/v1/auth/me','GET',undefined,jwt)).data.id;
      const history=(await api(`/api/v1/admin/users/${owner}/balance-history`,'GET',undefined,jwt)).data;
      assert.equal(history.total,2);assert.equal(new Set(history.items.map(x=>x.id)).size,2);
      assert(history.items.every(x=>x.type==='debit'&&x.value===-0.0004&&x.used_by===owner&&list.items.some(m=>m.request_id===x.code)));
      const points=(await api(`/api/v1/admin/users/point-changes?user_id=${owner}&direction=decrease`,'GET',undefined,jwt)).data;
      assert.equal(points.total,2);assert.deepEqual(points.items.map(x=>x.id),history.items.map(x=>x.id+':recharge'));
      assert.deepEqual(points.items.map(x=>[x.balance_before,x.balance_after]),[[0.9996,0.9992],[1,0.9996]]);
      assert(points.items.every((x,i)=>x.amount===history.items[i].value&&x.frozen_amount===0&&x.source_type==='api_usage'&&x.source_id===history.items[i].code));
      assert(list.items.every(x=>!('upstream_request_id' in x)&&!('upstream_response_model' in x)));
      const ops=(await api('/api/v1/admin/accounts/admin-usage','GET',undefined,jwt)).data;
      assert.equal(ops.total,2);assert(ops.items.every(x=>x.upstream_response_model===model&&x.upstream_model_mismatch===false));
      assert.deepEqual(ops.items.flatMap(x=>x.upstream_request_id?[x.upstream_request_id]:[]),['fixture.provider:01']);
      const errs=(await api('/api/v1/usage/errors?category=upstream','GET',undefined,jwt)).data;
      assert.equal(errs.total,invalidRequestGroup?2:1);
      if(invalidRequestGroup) assert(errs.items.some(item=>item.status_code===400));
      const err=errs.items.find(item=>item.status_code===429);assert(err);assert.equal(err.key_name,'fixture');assert.ok(!('error_body' in err));
      const detail=(await api('/api/v1/usage/errors/'+err.id,'GET',undefined,jwt)).data;
      assert.equal(detail.upstream_status_code,429);assert.deepEqual(JSON.parse(detail.error_body),{error:{type:'rate_limit_error'}});
      assert(!JSON.stringify(detail).includes(upstream) && !JSON.stringify(detail).includes('private provider'));
      const stats=(await api('/api/v1/usage/stats','GET',undefined,jwt)).data;
      assert.equal(list.total,2); assert.equal(stats.total_requests,2); assert.equal(stats.total_tokens,240);
      assert.equal(stats.total_actual_cost,.0008); assert.equal(list.items.reduce((n,v)=>n+v.actual_cost,0),stats.total_actual_cost);
      const snap=(await api('/api/v1/usage/dashboard/snapshot-v2?include_group_stats=true','GET',undefined,jwt)).data;
      const distribution=(await api('/api/v1/usage/dashboard/models?model_source=requested','GET',undefined,jwt)).data;
      for(const scope of ['all','regular','admin']){
        const home='/api/v1/admin/dashboard/', suffix='?scope='+scope+'&limit=1';
        const r=(await api(home+'users-ranking'+suffix,'GET',undefined,jwt)).data;
        const t=(await api(home+'users-trend'+suffix+'&metric=actual_cost','GET',undefined,jwt)).data.trend;
        const present=scope!=='regular';
        assert.equal(r.total_tokens,present?240:0);assert.equal(r.total_actual_cost,present ? 0.0008 : 0);assert.equal(r.total_requests,present?2:0);
        assert.equal(r.ranking.length,present?1:0);assert.equal(t.reduce((s,x)=>s+x.tokens,0),r.total_tokens);
        assert.equal(t.reduce((s,x)=>s+x.requests,0),r.total_requests);
      }
      assert.deepEqual(snap.models,distribution.models);
      const expectedModels=[publicModel,fallbackAlias??publicModel].sort();
      assert.deepEqual(list.items.map(x=>x.model).sort(),expectedModels);
      assert.deepEqual(snap.models.map(x=>x.model).sort(),[...new Set(expectedModels)]);
      if(composite || fallback){assert(snap.groups[0].group_id);assert(list.items.every(x=>x.group_id===snap.groups[0].group_id));}else assert.equal(snap.groups[0].group_id,'');
      for (const dim of [snap.models,snap.groups,snap.trend]) {
        assert.equal(dim.reduce((n,r)=>n+r.requests,0),list.total);
        assert.equal(dim.reduce((n,r)=>n+r.total_tokens,0),stats.total_tokens);
        assert.equal(dim.reduce((n,r)=>n+r.actual_cost,0),stats.total_actual_cost);
      }
    }else{throw Error('unknown phase');}
  }finally{server.closeAllConnections();server.close();}
}
run().catch(e=>{console.error(e.name+': '+e.message);process.exitCode=1});
