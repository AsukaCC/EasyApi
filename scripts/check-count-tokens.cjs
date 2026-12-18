const assert = require('node:assert/strict');
const http = require('node:http');
const crypto = require('node:crypto');
const {readFileSync} = require('node:fs');
const {setTimeout: wait} = require('node:timers/promises');
const origin='http://127.0.0.1:8080', path='/v1/messages/count_tokens';
async function run(){
  const admin=JSON.parse(readFileSync(0,'utf8'));
  for(let i=0;i<60;i++){
    try{if((await fetch(origin+'/health')).ok)break;}catch{}
    await wait(100);
  }
  async function call(method,url,status,body,token){
    const headers={'content-type':'application/json'};
    if(url===path) headers['anthropic-beta']='server-side-fallback-2026-07-01';
    if(token)headers.authorization='Bearer '+token;
    const r=await fetch(origin+url,{method,headers,body:body===undefined?undefined:JSON.stringify(body),signal:AbortSignal.timeout(5000)});
    assert.equal(r.status,status,method+' '+url);return r.json();
  }
  if(process.argv[2]==='install'){await call('POST','/setup/install',200,{admin});return;}
  const jwt=(await call('POST','/api/v1/auth/login',200,admin)).data.access_token;
  const stats=async()=>(await call('GET','/api/v1/admin/dashboard/stats',200,undefined,jwt)).data;
  if(process.argv[2]==='restart'){const s=await stats();assert.equal(s.overload_accounts,1);assert.equal(s.ratelimit_accounts,0);return;}
  const status=(await call('GET','/api/v1/admin/compliance',200,undefined,jwt)).data;
  assert.equal((await call('POST','/api/v1/admin/compliance/accept',200,{phrase:status.ack_phrase_en},jwt)).data.required,false);
  const cred=crypto.randomBytes(32).toString('hex');
  const imported=await call('POST','/api/v1/admin/accounts/data',200,{data:{accounts:[{name:'count-fixture',platform:'anthropic',type:'apikey',credentials:{api_key:cred,base_url:'http://127.0.0.1:19091',model_mapping:{'public-model':'upstream-model'},header_override_enabled:true,header_overrides:{'Anthropic-Beta':'context-management-2025-06-27','X-Fixture':' count '}}}],proxies:[]}},jwt);
  assert.equal(imported.data.account_created,1);
  await call('PUT','/api/v1/admin/settings',200,{allow_ungrouped_key_scheduling:true},jwt);
  const personal=(await call('POST','/api/v1/keys',200,{name:'count-fixture'},jwt)).data;
  const calls=[];
  let mode=200;
  const server=http.createServer(async (req,res)=>{
    calls.push(req.url);
    if(req.url!==path+'?beta=true'||req.method!=='POST'||req.headers['x-api-key']!==cred||req.headers.authorization){res.writeHead(400);res.end();return;}
    let text='';for await(const b of req)text+=b;
    const input=JSON.parse(text);
    assert.equal(req.headers['x-fixture'],'count');
    assert.equal(req.headers['anthropic-beta'],'context-management-2025-06-27');
    assert.deepEqual(input.context_management,{edits:[]});
    assert.ok(!('fallbacks' in input || 'fallback_credit_token' in input));
    if(input.model!=='upstream-model'||'max_tokens' in input){res.writeHead(400);res.end();return;}
    res.writeHead(mode,{'content-type':'application/json',...(mode===302?{location:'http://127.0.0.1:19091/never-follow'}:{})});
    res.end(mode===200?'{"input_tokens":97}':'{"error":"not for clients"}');
  });
  await new Promise((resolve,reject)=>server.once('error',reject).listen(19091,'127.0.0.1',resolve));
  try{
    const body={model:'public-model',messages:[{role:'user',content:'fixture'}],max_tokens:50,context_management:{edits:[]},fallbacks:[],fallback_credit_token:'fixture'};
    assert.deepEqual(await call('POST',path,200,body,personal.key),{input_tokens:97});
    for(const [upstream,expected] of [[302,502],[429,429],[529,529]]){
      mode=upstream;const reply=await call('POST',path,expected,body,personal.key);
      assert.equal(reply.error.type,'upstream_error');assert.ok(!JSON.stringify(reply).includes('not for clients'));
      if(upstream===429 || upstream===529){
        const field=upstream===429?'ratelimit_accounts':'overload_accounts';
        assert.equal((await stats())[field],1);await call('POST',path,503,body,personal.key);
        if(upstream===429){for(let i=0;i<35 && (await stats())[field];i++)await wait(200);assert.equal((await stats())[field],0);}
      }
    }
    await call('DELETE','/api/v1/keys/'+personal.id,200,undefined,jwt);
    await call('POST',path,401,body,personal.key);
    assert.deepEqual(calls,Array(4).fill(path+'?beta=true'));
  }finally{server.closeAllConnections();server.close();}
}
run().catch(e=>{console.error(e.message);process.exitCode=1});
