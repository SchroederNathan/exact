import {beforeAll,afterAll,describe,test,expect} from 'bun:test';
import {readFileSync,mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {cdpBrowser} from '../../tools/browser/launch.mjs';
import {fixtureReady} from './support/browser.mjs';
import {seedChunk} from './route-loading/literal-browser.mjs';
import {routeScripts} from './support/route-scripts.mjs';
describe('turn correctness',()=>{
let temp;
const published=process.env.EXACT_TURN_CASES;
function once(s,a,b){if(s.split(a).length!==2)throw Error('seed needs one anchor: '+a);return s.replace(a,b)}
beforeAll(async()=>{
 temp=published??mkdtempSync(resolve(tmpdir(),'exact-turn-cases-'));
 if(!published){
  const child=Bun.spawn(['cargo','test','-q','-p','exact-static-web','--test','turn-correctness'],{env:{...process.env,CARGO_INCREMENTAL:'0',EXACT_TURN_CASES:temp},stdout:'inherit',stderr:'inherit'});
  expect(await child.exited).toBe(0);
 }
},120000);
afterAll(()=>{if(temp&&!published)rmSync(temp,{recursive:true,force:true})});

function serveCase(name,mutate){
 const source=readFileSync(resolve(temp,name+'.html'),'utf8');
 const scripts=routeScripts();
 const site=name.startsWith('blur-')?resolve(temp,name):null;
 let html,boot;
 if(name==='blur-shell-release'){
  const path=source.match(/<script src="(\/assets\/session\.[a-f0-9]+\.js)">/)[1];
  boot={path,body:mutate(readFileSync(resolve(site,path.slice(1)),'utf8'))};
  html=source;
 }else if(name==='blur-store'){
  const map=JSON.parse(source.match(/<script type="importmap">([^<]+)<\/script>/)[1]);
  const paths=Object.keys(map.integrity);
  expect(paths).toHaveLength(1);
  boot=seedChunk(site,paths[0],mutate);
  html=boot.seal(source);
 }else html=site?scripts.edit(site,source,mutate):mutate(source);
 return Bun.serve({hostname:'127.0.0.1',port:0,fetch(request){
  const {pathname}=new URL(request.url);
  if(pathname===boot?.path)return new Response(boot.body,{headers:{'content-type':'text/javascript'}});
  if(site&&pathname.startsWith('/regions/'))return scripts.region(site,pathname);
  if(site&&/^\/assets\/app\.[a-f0-9]+\.mjs$/.test(pathname)){
   return new Response(readFileSync(resolve(site,pathname.slice(1))),{headers:{'content-type':'text/javascript'}});
  }
  return new Response(html,{headers:{'content-type':'text/html'}});
 }});
}

async function page(name,check,mutate=s=>s,ready=`!!document.body?.sessionHost`,init=''){
 const server=serveCase(name,mutate);
 let browser;
 try{
  browser=await cdpBrowser();
  const {sessionId}=await browser.page();
  const send=(m,p={})=>browser.cdp.send(m,p,sessionId);
  const evaluate=async expression=>{const r=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});if(r.exceptionDetails)throw Error(JSON.stringify(r.exceptionDetails));return r.result.value};
  await send('Page.enable');
  await send('Page.addScriptToEvaluateOnNewDocument',{source:"globalThis.pageErrors=[];addEventListener('error',e=>pageErrors.push(e.message));"+init});
  await send('Page.navigate',{url:server.url.href});
  await fixtureReady({evaluate},name,ready);
  await evaluate(`globalThis.get=id=>document.querySelector('[data-testid="'+id+'"]');globalThis.click=id=>get(id).click();`);
  return await check(evaluate,send);
 }finally{
  server.stop(true);
  await browser?.close();
 }
}

async function controls(evaluate){
 return evaluate(`(()=>{const outcomes=[];for(const id of ['single','multi']){const n=get(id);n.value=' ';n.dispatchEvent(new InputEvent('input',{bubbles:true,data:' '}));outcomes.push([id,n.value,get('accepted').textContent]);n.dispatchEvent(new CompositionEvent('compositionstart',{bubbles:true}));n.value=' x ';n.dispatchEvent(new InputEvent('input',{bubbles:true,isComposing:true,data:' x '}));outcomes.push([id,n.value,get('accepted').textContent]);n.dispatchEvent(new CompositionEvent('compositionend',{bubbles:true,data:' x '}));outcomes.push([id,n.value,get('accepted').textContent]);n.dispatchEvent(new InputEvent('input',{bubbles:true,data:' x '}));n.value='';n.dispatchEvent(new InputEvent('input',{bubbles:true,data:''}));}return outcomes;})()`);
}
// Composition defers rewrites while the input reader receives the marked text.
const wantedControls=[['single','',''],['single',' x ','x'],['single','x','x'],['multi','',''],['multi',' x ','x'],['multi','x','x']];
test('every controlled event path repairs the accepted value and respects composition',async()=>{
 expect(await page('controls',controls)).toEqual(wantedControls);
});
test('omitting the multiple-listener repair is refused by the control outcome check',async()=>{
 const seen=await page('controls',controls,s=>once(s,'if(r.contains(n))controlRepair(n);',
   "if(r.contains(n)&&n.dataset.testid!=='multi')controlRepair(n);"));
 const seed=structuredClone(wantedControls);
 seed[3]=['multi',' ',''];
 expect(seen).toEqual(seed);
});

function cacheProbe(s){return once(s,'function kept(',`r.cacheCounts=()=>({bindings:bindingCache.size,regions:regionCache.size,derives:typeof deriveCache==='undefined'?0:deriveCache.size});function kept(`)}
async function churn(evaluate,n){
 return evaluate(`(()=>{const start=performance.now();for(let i=0;i<${n};i++){click('next');document.body.routeCheck.move('push','/detail');document.body.routeCheck.move('back','');}const counts=document.body.cacheCounts();return {n:${n},mounted:document.querySelectorAll('[data-testid=row]').length,text:get('row').textContent,ms:performance.now()-start,...counts};})()`);
}
function lifetimeFailures(rows){return rows.filter(r=>r.mounted!==1||r.text!=='Row '+r.n||r.bindings+r.regions+r.derives>16+8*r.mounted)}
test('stateless cache entries are bounded by mounted rows after eightfold distinct lifetimes',async()=>{
 const rows=[];for(const n of [8,64])rows.push(await page('lifetime',e=>churn(e,n),cacheProbe));
 console.info('TURN_LIFETIMES='+JSON.stringify(rows));expect(lifetimeFailures(rows)).toEqual([]);
});

test('unreleased cache entries fail the same mounted-row bound',async()=>{
 const rows=[];for(const n of [8,64])rows.push(await page('lifetime',e=>churn(e,n),s=>cacheProbe(once(s,'cache.delete(key.slice(2));','void 0;'))));
 expect(lifetimeFailures(rows).length).toBe(2);console.info('TURN_SEED_REFUSED=unreleased stateless cache entries');
});

async function enclosed(evaluate,send){
 const read=()=>evaluate(`['first','second'].map(name=>{const n=get('press-'+name);return n?[!!n.closest('[inert]'),getComputedStyle(n).visibility,n.textContent]:null;})`);
 const states=[await read()];
 for(const name of ['second','first']){
  await evaluate(`document.body.routeCheck.move('select','${name}')`);states.push(await read());
  const point=await evaluate(`(()=>{const b=get('press-${name}')?.getBoundingClientRect();return b?{x:b.x+b.width/2,y:b.y+b.height/2}:null;})()`);
  if(point)for(const type of ['mousePressed','mouseReleased'])await send('Input.dispatchMouseEvent',{type,...point,button:'left',clickCount:1});
 }
 return {states,last:await read()};
}
const wantedEnclosed={states:[[[false,'visible','0'],null],[[true,'hidden','0'],[false,'visible','0']],[[false,'visible','1'],[true,'hidden','1']]],last:[[false,'visible','2'],[true,'hidden','1']]};
test('navigation dependencies cross enclosing tab containers in both directions',async()=>{
 expect(await page('enclosed',enclosed)).toEqual(wantedEnclosed);
});

test('omitting the enclosing container navigation input fails the same tab check',async()=>{
 const from="kept('n6',k,[s0,nav,items]";
 expect(await page('enclosed',enclosed,s=>once(s,from,"kept('n6',k,[s0,items]"))).not.toEqual(wantedEnclosed);
});

async function refusal(evaluate){return evaluate(`(()=>{const states=[[get('count').textContent,document.body.exact.verdict]];click('refuse');states.push([get('count').textContent,document.body.exact.verdict]);click('accept');states.push([get('count').textContent,document.body.exact.verdict]);return states;})()`)}
const wantedRefusal=[['0','Accepted'],['0','CommitRefused'],['2','Accepted']];
test('a refused local preparation cannot supply a later accepted version',async()=>{
 expect(await page('refusal',refusal)).toEqual(wantedRefusal);
});
test('keeping speculative entries is refused by the same retry outcome check',async()=>{
 expect(await page('refusal',refusal,s=>once(s,'function putBack(saved){cacheRefuse();',"function putBack(saved){if(typeof cacheUndo!=='undefined')cacheUndo=null;"))).not.toEqual(wantedRefusal);
});

async function covered(evaluate){return evaluate(`(()=>{for(const id of [0,1]){const n=get('draft-'+id);n.value='edited'+id;n.dispatchEvent(new InputEvent('input',{bubbles:true,data:n.value}));}click('other');click('remove');click('restore');click('home');return [0,1].map(id=>get('draft-'+id).value);})()`)}
async function coveredModes(name, mutate=s=>s){
 return [
  await page(name,covered,mutate),
  await page(name+'-release',covered,mutate,`!!document.querySelector('[data-testid=other]')?.onclick`),
 ];
}
const retiredDrafts=[['','edited1'],['','edited1']];
test('covered removal retires only the removed owner before equal reinsertion',async()=>{
 expect(await coveredModes('covered')).toEqual(retiredDrafts);
});
test('ignoring covered membership is refused by the same retirement check',async()=>{
 expect(await coveredModes('covered',s=>once(s,'function scopeCovered(identity,old,version,members,site,key){','function scopeCovered(identity,old,version,members,site,key){return old;'))).toEqual([['edited0','edited1'],['edited0','edited1']]);
});

test('covered conditional removal retires local state without removing its row key',async()=>{
 expect(await coveredModes('covered-arm')).toEqual(retiredDrafts);
});

async function releaseLiteral(evaluate){return evaluate(`(()=>{const n=get('draft');n.value='12';n.dispatchEvent(new InputEvent('input',{bubbles:true,data:'12'}));return [n.value,get('number').textContent,pageErrors];})()`)}
test('authored development marker text cannot instrument a release number helper',async()=>{
 expect(await page('release-literal',releaseLiteral,s=>s,`document.readyState==='complete'`)).toEqual(['12','12',[]]);
});
test('instrumenting a release helper is refused by the same authored-marker page',async()=>{
 const result=await page('release-literal',releaseLiteral,s=>once(s,'$num=s=>{','$num=s=>{$work.parses++;'),`document.readyState==='complete'`);
 expect(result).not.toEqual(['12','12',[]]);expect(result[2].join()).toContain('$work is not defined');
});

async function numericStyle(evaluate){return evaluate(`(()=>{const widths=[getComputedStyle(get('choice')).width];click('next');widths.push(getComputedStyle(get('choice')).width);click('next');widths.push(getComputedStyle(get('choice')).width);return widths;})()`)}
test('numeric derives retain finite style alternatives through publication',async()=>{
 expect(await page('numeric-style',numericStyle,s=>s,`document.readyState==='complete'`)).toEqual(['20px','40px','40px']);
});
test('a wrong numeric style alternative fails the same presented-width check',async()=>{
 expect(await page('numeric-style',numericStyle,s=>once(s,'width:40px;','width:41px;'),`document.readyState==='complete'`)).not.toEqual(['20px','40px','40px']);
});

async function nestedFocus(evaluate,n=8){return evaluate(`(async()=>{click('load-${n}');get('focus').focus();const before=navigation.entries().length;document.body.turnWork.turns=0;document.body.routeCheck.move('push','/detail');await new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)));return {turns:document.body.turnWork.turns,entries:navigation.entries().length-before,path:location.pathname,saves:get('saves').textContent,focused:document.activeElement.textContent==='detail'&&document.activeElement.tabIndex===-1,errors:pageErrors,retained:document.querySelectorAll('[data-testid=retained]').length};})()`)}
const wantedFocus={turns:2,entries:1,path:'/detail',saves:'1',focused:true,errors:[],retained:8};
test('native blur during history publication stays inside the nested commit depth',async()=>{
 for(const n of [8,64]){const actual=await page('focus',e=>nestedFocus(e,n));console.info('TURN_NESTED_FOCUS='+JSON.stringify(actual));expect(actual).toEqual({...wantedFocus,retained:n});}
});
test('non-reentrant publication is refused by the same native blur check',async()=>{
 const mutate=s=>{
  s=once(once(once(s,',publishing=0',',publishing=false'),'publishing++;try{if(publishing>1)return;','publishing=true;try{'),'published=nav;}finally{publishing--;}','published=nav;}finally{publishing=false;}');
  s=once(s,`if(published&&published.stack.at(-1)!==routeTop()&&(traversing===true||nav.stack.length<published.stack.length&&nav.tab===published.tab||document.activeElement._retireBlur))routeFocus();`,'');
  const hold = 'if(target||pending&&!traversing&&!changed&&prev===top){';
  return once(s,hold,'if(changed)routeFocus();'+hold);
 };
 const actual=await page('focus',e=>nestedFocus(e,8),mutate);
 expect(actual.entries).toBe(2);
});

async function signup(evaluate){
 const ready=signal=>fixtureReady({evaluate},'storefront',signal);
 await evaluate(`{
  const send=window.fetch;
  window.posts=[];
  let blurred=false;
  window.fetch=async function(url,options){
   if(url!=='https://storefront.example/api/vip')return send.call(this,url,options);
   posts.push([options.method,location.pathname,blurred]);
   return Response.json({ok:true,message:'Joined '+posts.length});
  };
  window.join=(depart=false)=>{
   const field=get('vip-input');
   field.value='guest@storefront.example';
   field.dispatchEvent(new Event('input',{bubbles:true}));
   if(!depart)return click('vip-submit');
   field.focus();
   field.addEventListener('blur',()=>{blurred=true},{once:true});
   click('nav-order');
  };
  join();
 }`);
 await ready("pageErrors.length||get('vip-status')?.textContent==='Joined 1'");
 if(!await evaluate('pageErrors.length')){
  await evaluate("join(true)");
  await ready("location.pathname==='/order'&&!!get('menu-card')&&posts.length===2");
  await evaluate("click('nav-home')");
  await ready("location.pathname==='/'&&get('vip-status')?.textContent==='Joined 2'");
  await evaluate('join()');
  await ready("pageErrors.length||get('vip-status')?.textContent==='Joined 3'");
 }
 return evaluate('[posts,get("vip-status")?.textContent??null,[...new Set(pageErrors)]]');
}
test('a focused field submits on blur through the deferred navigation module',async()=>{
 const run=mutate=>page('blur-store',signup,source=>{
  expect(source).toContain('const loadNav=');
  expect(source).not.toContain('function routeFocus(');
  return once(mutate(source),'turn.error=error;', 'turn.error=error;pageErrors.push(error.message);');
 },"!!document.querySelector('[data-testid=vip-input]')");
 const submissions=afterBlur=>[[['POST','/',false],['POST','/order',afterBlur],['POST','/',true]],'Joined 3',[]];
 expect(await run(s=>s)).toEqual(submissions(true));
 expect(await run(s=>once(s,'if(!routeBlur.field){','if(true){'))).toEqual(submissions(false));
 expect(await run(s=>once(s,'if(!routeBlur.field){','if(!routeFocus.field){')))
  .toEqual([[],null,['routeFocus is not defined']]);
});

for(const [variant,path,visible] of [['control','/order','menu-card'],['redir','/','home-page'],['nested','/catering','catering-page']]){
 test('a forwarded field action keeps the storefront and intercepted link in sync on '+variant,async()=>{
  const name='blur-tx-'+variant;
  const result=await page(name,async evaluate=>{
   await evaluate(`{
    const input=get('vip-input');
    input.value='visitor@example.com';
    input.dispatchEvent(new Event('input',{bubbles:true}));
   }`);
   const ready=signal=>fixtureReady({evaluate},name,signal);
   await ready("!!navigation.currentEntry?.getState()?.router");
   await evaluate(`{
    window.blurs=0;
    get('first').addEventListener('blur',()=>blurs++);
    get('first').focus();
    click('nav-order');
   }`);
   await ready("blurs&&!navigation.transition");
   return evaluate(`[location.pathname,get('route').textContent,navigation.currentEntry.getState()?.router?.stack.at(-1)[2],
    !!get('${visible}')?.getClientRects().length,blurs,pageErrors]`);
  },undefined,"!!document.querySelector('[data-testid=vip-input]')");
  expect(result).toEqual([path,path,path,true,1,[]]);
 });
}
async function storefrontLinks(){
 const read=()=>[location.pathname,navigation.currentEntry.getState()?.router?.stack.at(-1)[2],
  ['home','order','about'].find(id=>get(id+'-page'))];
 const start=navigation.entries().length;
 click('nav-order');
 await navigation.transition.finished;
 if(pageErrors.length)return [read(),pageErrors];
 const journey=[read()];
 await navigation.back().finished;
 journey.push(read());
 await navigation.forward().finished;
 journey.push(read());
 const request=window.fetch, held=Promise.withResolvers(), fetched=Promise.withResolvers();
 window.fetch=async(...args)=>{
  fetched.resolve();
  await held.promise;
  return request(...args);
 };
 click('nav-about');
 const done=navigation.transition.finished;
 await fetched.promise;
 const field=get('vip-input');
 field.value='edit@example.com';
 field.dispatchEvent(new Event('input',{bubbles:true}));
 const pending=read();
 held.resolve();
 await done.catch(e=>pageErrors.push(e.name));
 return [journey,pending,read(),field.value,navigation.entries().length-start,pageErrors];
}
test('deferred links preserve Back and Forward and the pending address during input',async()=>{
 // A fallback download can intercept the same URL again and hide the first failure.
 const run=mutate=>page('blur-store',evaluate=>evaluate(`(${storefrontLinks})()`),s=>once(mutate(s),
  'location.assign(event.destination.url);','pageErrors.push(error.message);'),
  "!!document.querySelector('[data-testid=vip-input]')");
 const order=['/order','/order','order'];
 const result=await run(s=>s);
 expect(result).toEqual([[order,['/','/','home'],order],['/about',null,'order'],
  ['/about','/about','about'],'edit@example.com',2,[]]);
 const missing=await run(s=>once(s,'function turn(body){',
  "function turn(body){if(traversing==='link')return routeReceive(arguments);"));
 expect(missing[1]).toEqual(['routeReceive is not defined']);
 const eager=await run(s=>once(s,'function routeCommit(){',
  "function routeCommit(){if(traversing==='link'&&routeTop()[2]!==location.pathname)history.replaceState(null,'',routeTop()[2]);"));
 expect(eager).toEqual([result[0],order,order,'edit@example.com',2,['AbortError']]);
});

function staticBlur(evaluate){
 return evaluate(`(()=>{
   get('name').focus();
   get('name').blur();
   return [get('count').textContent,document.documentElement.style.colorScheme,pageErrors];
  })()`);
}
test('static route documents handle blur without shipping the inactive router',async()=>{
 for(const name of ['blur-static','blur-static-release']){
  const routed=name==='blur-static';
  const result=await page(name,staticBlur,s=>{
   for(const marker of ['function routeFocus(','routeBlur','_retireBlur']){
    expect(s.includes(marker),name+' '+marker).toBe(routed);
   }
   return s;
  },"document.readyState==='complete'");
  expect(result).toEqual(['1','light',[]]);
 }
 const stale=await page('blur-static-release',staticBlur,s=>{
  s=once(s,'turn.error=error;', 'turn.error=error;pageErrors.push(error.message);');
  return once(s,'releaseScheme(previousScheme);','if(schemeNext===undefined||!routeBlur.field)releaseScheme(previousScheme);');
 },"document.readyState==='complete'");
 expect(stale).toEqual(['1','',['routeBlur is not defined']]);
});

function singleTimer(){
 let pending,now=0;
 window.armed=[];
 window.exactClock={
  now:()=>now,
  set(f,delay){armed.push([delay,location.pathname]);return pending=f},
  clear(id){if(id===pending)pending=undefined},
 };
 window.fire=()=>{now=300;pending?.()};
}
function timerBlur(refuse){
 const push=history.pushState;
 history.pushState=function(...args){
  if(refuse)throw new DOMException('history write rejected','SecurityError');
  return push.apply(this,args);
 };
 get('modal-blur').focus();
 click('push');
 const before=get('ticks').textContent;
 fire();
 return [location.pathname,armed,before,get('ticks').textContent,pageErrors];
}
for(const name of ['blur-timer','blur-timer-release']){
 test(name+' arms the final timer only after the browser accepts the redirect',async()=>{
  const run=(refuse,mutate=s=>s)=>page(name,evaluate=>evaluate(`(${timerBlur})(${refuse})`),
   mutate,"!!navigation.currentEntry?.getState()?.router",`(${singleTimer})();`);
  expect(await run(true)).toEqual(['/',[],'0','0',[]]);
  expect(await run(false)).toEqual(['/other',[[300,'/other']],'0','1',[]]);
  const early=await run(true,s=>once(s,'if(!routeBlur.field){const {timing}=routeBlur;',
   'if(true){'));
  expect(early).toEqual(['/',[[300,'/']],'0','1',[]]);
  const stale=await run(false,s=>once(s,'const {timing}=routeBlur;',''));
  expect(stale).toEqual(['/other',[],'0','0',[]]);
 });
}

function schemeBlur(field,refuse){
 const style=document.documentElement.style;
 const cookie=()=>document.cookie.split('; ').find(value=>value.startsWith('exact-scheme-'));
 const scheme=()=>[style.colorScheme,cookie()?.split('=')[1]??''];
 const push=history.pushState;
 let atPush;
 history.pushState=function(...args){
  atPush=scheme();
  if(refuse)throw new DOMException('history write rejected','SecurityError');
  return push.apply(this,args);
 };
 get(field).focus();
 click('push');
 return [location.pathname,atPush,scheme(),pageErrors];
}
for(const name of ['blur-scheme','blur-scheme-release']){
 test(name+' keeps the last accepted scheme choice until the history write succeeds',async()=>{
  const run=(field,refuse,mutate=s=>s)=>page(name,
   evaluate=>evaluate(`(${schemeBlur})(${JSON.stringify(field)},${refuse})`),
   mutate,"!!navigation.currentEntry?.getState()?.router");
  const initial=['',''],dark=['dark','dark'],light=['light','light'];
  expect(await run('modal-blur',true)).toEqual(['/',initial,initial,[]]);
  expect(await run('modal-blur',false)).toEqual(['/other',initial,dark,[]]);
  for(const field of ['keep-blur','refuse-blur']){
   expect(await run(field,false)).toEqual(['/detail',initial,light,[]]);
  }
  const early=await run('modal-blur',true,s=>once(s,'if(routeBlur.field)schemeNext??=previousScheme;else ',''));
  expect(early).toEqual(['/',dark,dark,[]]);
  const lost=await run('keep-blur',false,s=>once(s,'schemeNext??=previousScheme;','{}'));
  expect(lost).toEqual(['/detail',initial,initial,[]]);
 });
}

async function fragmentVisit(){
 const writes=[];
 const replace=history.replaceState;
 history.replaceState=function(...args){writes.push(args[2]);return replace.apply(this,args)};
 window.fetch=()=>new Promise(()=>{});
 const read=()=>[location.pathname+location.hash,navigation.currentEntry.getState().router.stack.at(-1)[5],
  get('fragment-home').textContent,navigation.entries().length];
 click('push');
 get('modal-blur').focus();
 await navigation.back().finished.catch(e=>{if(e.name!=='AbortError')throw e});
 const first=read();
 get('notice').close();
 await navigation.forward().finished;
 const forward=read();
 await navigation.back().finished;
 return [first,forward,read(),writes,pageErrors];
}
for(const name of ['blur-frag','blur-frag-release']){
 test(name+' records a fragment-only redirect on the arrived entry',async()=>{
  const run=mutate=>page(name,async(e,send)=>{
   const visits=await e(`(${fragmentVisit})()`);
   await send('Page.reload');
   await fixtureReady({evaluate:e},name,"!window.get&&!!document.querySelector('[data-testid=push]')?._press");
   const restored=await e(`[location.hash,document.querySelector('[data-testid=fragment-home]').textContent]`);
   return [visits,restored];
  },mutate,"!!navigation.currentEntry?.getState()?.router");
  const home=['/#summary','summary','summary',2];
  expect(await run()).toEqual([[home,['/detail','','summary',2],home,['/#summary'],[]],['#summary','summary']]);
  const stale=await run(s=>once(s,"||routeBlur.arrival?.redirected&&top[5]!==location.hash.slice(1)",""));
  expect(stale[0][0]).toEqual(['/','summary','summary',2]);
 });
}

function watchEdit(kind){
 if(kind==='back')click('push');
 const field=get('modal-blur'),events=[],posts=[],writes=[];
 for(const type of ['input','change','blur'])field.addEventListener(type,e=>events.push([type,e.isTrusted]),true);
 if(kind==='reenter')field.addEventListener('blur',()=>{
  field.value='later';
  field.dispatchEvent(new Event('change',{bubbles:true}));
 },{capture:true,once:true});
 window.fetch=(_,init)=>{posts.push([location.pathname,JSON.parse(init.body).value]);return new Promise(()=>{})};
 for(const method of ['pushState','replaceState']){
  const write=history[method];
  history[method]=function(...args){
   writes.push([method,args[2],get('saved').textContent,get('notice').open]);
   if(kind==='refuse')throw new DOMException('refused','SecurityError');
   return write.apply(this,args);
  };
 }
 window.editState=()=>[events,location.pathname,get('route').textContent,get('saved').textContent,
  field.value,get('notice').open,writes,posts,pageErrors];
 field.focus();
 field.select();
}
async function sendEdit(name,kind,mutate,text='fresh',track){
 return page(name,async(evaluate,send)=>{
  await evaluate(`(${watchEdit})(${JSON.stringify(kind)})`);
  if(track)await evaluate(`(${track})()`);
  await send('Input.insertText',{text});
  expect(await evaluate("[get('modal-blur').value,get('saved').textContent]")).toEqual([text,'initial']);
  if(kind==='back')await evaluate("navigation.back().finished.catch(e=>{if(e.name!=='AbortError')throw e})");
  else await evaluate("click('push')");
  if(kind==='cold')await fixtureReady({evaluate},name,"__exactLoaded.has('redirected')");
  return evaluate('editState()');
 },mutate,"!!navigation.currentEntry?.getState()?.router");
}
const nativeEdit=[['input',true],['change',true],['blur',true]];
for(const name of ['blur-edit','blur-edit-release','blur-plain-edit','blur-plain-edit-release']){
 test(name+' delivers the native change before the departing field saves its edit',async()=>{
  const accepted=method=>[nativeEdit,'/other','/other','fresh','fresh',true,[[method,'/other','fresh',false]],[['/other','fresh']],[]];
  expect(await sendEdit(name,'push')).toEqual(accepted('pushState'));
  expect(await sendEdit(name,'back')).toEqual(accepted('replaceState'));
  expect(await sendEdit(name,'refuse')).toEqual([nativeEdit,'/','/','initial','initial',false,[['pushState','/other','fresh',false]],[],[]]);
  const stale=await sendEdit(name,'push',s=>once(s,'e.isTrusted?routeFieldEvent(e,run):run()','run()'));
  expect(stale[7]).toEqual([['/other','initial']]);
  const early=await sendEdit(name,'push',s=>once(s,'if(routeBlur.field){for(const id of dialogCommands)','if(false){for(const id of dialogCommands)'));
  expect(early[6]).toEqual([['pushState','/other','fresh',true]]);
 });
 test(name+' defers a synthetic change on the same field until after the redirect',async()=>{
  const final=value=>[[...nativeEdit,['change',false]],'/other','/other','later','later',true,
   [['pushState','/other',value,false]],[['/other',value]],[]];
  expect(await sendEdit(name,'reenter')).toEqual(final('fresh'));
  const mixed=await sendEdit(name,'reenter',s=>once(s,'e.isTrusted?routeFieldEvent(e,run):run()','routeFieldEvent(e,run)'));
  expect(mixed).toEqual(final('later'));
 });
}
function trackWindows(){
 const effects=[],read=editState;
 window.open=url=>{
  effects.push(['open',url,location.pathname]);
  return {closed:false,location:new URL(url,location.href),focus(){effects.push(['focus',location.pathname])}};
 };
 window.editState=()=>[read(),effects];
}
for(const [name,kind,path] of [['blur-window','push','/other'],['blur-window-release','cold','/redirect']]){
 test(name+' opens a reusable window once under the accepted address',async()=>{
  const send=(how,mutate,text='/detail')=>sendEdit(name,how,mutate,text,trackWindows);
  const settled=(value,posts)=>[nativeEdit,path,path,value,value,false,[['pushState',path,value,false]],posts,[]];
  const opened=address=>[['open','/detail',address],['focus',address]];
  const accepted=settled('/detail',[[path,'/detail']]);
  expect(await send(kind)).toEqual([accepted,opened(path)]);
  if(kind==='push'){
   const refused=[nativeEdit,'/','/','initial','initial',false,[['pushState',path,'/detail',false]],[],[]];
   expect(await send('refuse')).toEqual([refused,[]]);
   expect(await send(kind,undefined,'invalid')).toEqual([settled('initial',[[path,'initial']]),[]]);
  }
  const early=await send(kind,s=>once(s,'if(routeBlur.field)browserCommands.push([deliverWindow])','if(false)browserCommands.push([deliverWindow])'));
  expect(early).toEqual([accepted,kind==='cold'?[...opened('/'),['focus','/']]:opened('/')]);
 });
}

test('a cold redirect replays the edit captured before blur',async()=>{
 const read=await sendEdit('blur-cold-edit-release','cold');
 expect(read).toEqual([nativeEdit,'/redirect','/redirect','fresh','fresh',true,
  [['pushState','/redirect','fresh',false]],[['/redirect','fresh']],[]]);
});
for(const name of ['blur-change-flat-release','blur-change-view-release']){
 test(name+' evaluates blur only after the suspended change has supplied its value',async()=>{
  const settled=(text,posts)=>[nativeEdit,'/redirect','/redirect',text,text,true,
   [['pushState','/redirect',text,false]],posts,[]];
  expect(await sendEdit(name,'cold')).toEqual(settled('fresh',[['/redirect','fresh']]));
  expect(await sendEdit(name,'cold',undefined,'refuse')).toEqual(settled('refuse',[]));
  const lost=await sendEdit(name,'cold',s=>once(s,'if(routeBlur.pending){routeBlur.steps.push','if(false){routeBlur.steps.push'));
  expect(lost).toEqual(settled('fresh',[]));
 });
}

function coldPush(outcome){
 const writes=[],posts=[];
 const read=()=>[location.pathname,get('route').textContent,
  navigation.currentEntry.getState().router.stack.at(-1)[2],get('blurred').textContent,
  get('notice').open,[...writes],[...posts],get('item-8')?.textContent??null,pageErrors];
 window.fetch=()=>{posts.push(location.pathname);return new Promise(()=>{})};
 const push=history.pushState;
 history.pushState=function(...args){
  writes.push(args[2]);
  if(outcome==='refuse'&&writes.length===1)throw new DOMException('refused','SecurityError');
  return push.apply(this,args);
 };
 get('modal-blur').focus();
 click('push');
 const before=read();
 // Both actions happen in the same task, before the module promise can settle.
 if(outcome==='supersede')click('other');
 window.afterLoad=read;
 return before;
}
test('the retry owns the captured field actions as soon as the import starts',async()=>{
 const name='blur-cold-edit-release';
 const retained=mutate=>page(name,async e=>{
  const pending=await e("get('modal-blur').focus();click('push');Object.hasOwn(window.suspension,'again')");
  await fixtureReady({evaluate:e},name,"__exactLoaded.has('redirected')");
  return [pending,await e("Object.hasOwn(window.suspension,'again')")];
 },s=>once(mutate(s),'const again=turn.error.again;', 'window.suspension=turn.error;const again=turn.error.again;'),
 "!!navigation.currentEntry?.getState()?.router","window.fetch=()=>new Promise(()=>{})");
 expect(await retained(s=>s)).toEqual([false,false]);
 expect(await retained(s=>once(s,'delete turn.error.again;',''))).toEqual([true,true]);
});
async function coldBlur(name,outcome,mutate){
 return page(name,async evaluate=>{
  expect(await evaluate("!__exactLoaded.has('redirected')")).toBe(true);
  const before=await evaluate(`(${coldPush})(${JSON.stringify(outcome)})`);
  await fixtureReady({evaluate},name,"__exactLoaded.has('redirected')");
  return [before,await evaluate('afterLoad()')];
 },mutate,"!!navigation.currentEntry?.getState()?.router");
}
for(const name of ['blur-coldview-release','blur-coldflat-release']){
 test(name+' waits for a cold redirect before publishing the push and blur together',async()=>{
  const home=['/','/','/','0',false,[],[],null,[]];
  const redirected=['/redirect','/redirect','/redirect','1',true,['/redirect'],['/redirect'],'Item 8 1',[]];
  expect(await coldBlur(name,'accept')).toEqual([home,redirected]);
  expect(await coldBlur(name,'refuse')).toEqual([home,['/','/','/','0',false,['/redirect'],[],null,[]]]);
  expect(await coldBlur(name,'supersede')).toEqual([home,['/other','/other','/other','0',false,['/other'],[],null,[]]]);
  const escaped=await coldBlur(name,'refuse',s=>once(s,'if(routeBlur.field){routeBlur.pending=','if(false){routeBlur.pending='));
  expect(escaped[1][5]).toEqual(['/detail','/redirect']);
 });
}

for(const kind of ['link','Back after session expiry']){
 test(kind+' keeps the requested focus when a redirect resumes',async()=>{
  const name='blur-link-focus-release';
  const run=mutate=>page(name,async e=>{
   await e(`(${watchNavigation})();window.targets=[];
    document.addEventListener('focusin',e=>targets.push(e.target.dataset.testid));`);
   if(kind==='link')await e("get('modal-blur').focus();click('link')");
   else await e(`get('push').focus();click('push');get('modal-blur').focus();
    addEventListener('popstate',()=>navigation.updateCurrentEntry({
     state:{...navigation.currentEntry.getState(),authGen:'expired'}
    }),{capture:true,once:true});
    navigation.back().finished`);
   await fixtureReady({evaluate:e},name,"__exactLoaded.has('redirected')");
   return e(`[location.pathname,get('route').textContent,document.activeElement.dataset.testid,
    targets.slice(targets.indexOf('modal-blur')),pageErrors]`);
  },mutate,"!!navigation.currentEntry?.getState()?.router");
  const outcome=(...targets)=>['/redirect','/redirect',targets.at(-1),['modal-blur',...targets],[]];
  expect(await run()).toEqual(outcome('next'));
  const stale=await run(s=>once(s,'if(tr===true&&historyEntry().key===routeBlur.restore)routeRestore();','if(tr)routeRestore();'));
  expect(stale).toEqual(outcome('next',kind==='link'?'head-redirected':'push'));
 });
}
function autofocusAfterBack(name,fallback,mutate){
 const ready=fallback?"!!history.state?.router":"!!navigation.currentEntry?.getState()?.router";
 const init="window.savedApi=navigation;"+(fallback?"Object.defineProperty(window,'navigation',{value:undefined})":"");
 return page(name,async e=>{
  await e(`(${watchNavigation})();
   get('dialog-field').addEventListener('focus',()=>{
    const heading=document.createElement('h2');
    heading.dataset.testid='caption';
    heading.textContent='Caption';
    get('notice').appendChild(heading);
   },{once:true});
   click('push');get('modal-blur').focus();
   new Promise(resolve=>{addEventListener('popstate',()=>resolve(true),{once:true});history.back()})`);
  if(name.endsWith('-release'))await fixtureReady({evaluate:e},name,"__exactLoaded.has('redirected')");
  return e(`[readState(),document.activeElement?.dataset.testid,
   savedApi.entries().map(entry=>new URL(entry.url).pathname),savedApi.currentEntry.index]`);
 },mutate,ready,init);
}
for(const layout of ['flat','view']){
 const name='blur-focus-'+layout+'-release';
 test(name+' opens the dialog once when its autofocus handler navigates',async()=>{
  const run=async mutate=>(await coldBlur(name,'accept',mutate))[1];
  const redirect='/redirect',detail='/detail';
  expect(await run()).toEqual([detail,detail,detail,'1',true,[redirect,detail],[redirect],layout==='flat'?null:'Item 8 1',[]]);
  const duplicate=await run(s=>once(s,'routeBlur.steps=[];','routeBlur.retry=retry;routeBlur.steps=[];'));
  expect(duplicate).toEqual([redirect,redirect,redirect,'2',true,[redirect,redirect],[redirect,redirect],
   layout==='flat'?'Item 8 2':'Item 8 1',[]]);
 });
}
for(const name of ['blur-focus-flat-release','blur-focus-view-release','blur-replace-flat-release',
 'blur-replace-view-release','blur-replace']){
 const replace=name.startsWith('blur-replace');
 for(const fallback of [false,true]){
  test(name+' gives dialog autofocus its own navigation after Back redirects'+(fallback?' without the Navigation API':''),async()=>{
   const run=mutate=>autofocusAfterBack(name,fallback,mutate);
   const writes=fallback?['/detail',null,'/redirect',null,null,'/detail',null]:['/detail','/redirect','/detail'];
   const visit=['/detail','/detail','1',writes,[['/redirect','redirect']],['modal-blur'],[]];
   const outcome=id=>[visit,id,[replace?'/detail':'/redirect','/detail'],replace?0:1];
   expect(await run()).toEqual(outcome('dialog-field'));
   if(replace||fallback){
    const stale=await run(s=>once(s,'else if(changed)routeBlur.restore=null;',''));
    expect(stale).toEqual(outcome('caption'));
   }else{
    const inherited=await run(s=>once(s,'routeBlur.arrival=null;traversing=false;',''));
    expect(inherited).toEqual([visit,'caption',['/detail','/detail'],0]);
    const stale=await run(s=>once(s,'if(tr===true&&historyEntry().key===routeBlur.restore)routeRestore();','if(tr)routeRestore();'));
    expect(stale).toEqual(outcome('caption'));
   }
  });
 }
}

async function failedImport(kind){
 const hold=Promise.withResolvers(),reported=Promise.withResolvers(),writes=[],requests=[];
 window.redirectLoad=hold.promise;
 const read=()=>[location.pathname,get('route').textContent,navigation.currentEntry.getState()?.router?.stack.at(-1)[2],
  get('blurred').textContent,get('notice').open];
 if(kind!=='push')click('push');
 const input=get('modal-blur');
 let blurs=0;
 input.addEventListener('blur',()=>blurs++);
 const failed=Error('redirect failed'),log=console.error;
 console.error=e=>{if(e===failed)reported.resolve();else log(e)};
 window.fetch=()=>{requests.push(location.pathname);return new Promise(()=>{})};
 for(const method of ['pushState','replaceState']){
  const write=history[method];
  history[method]=function(...args){
   writes.push(args[2]);
   return write.apply(this,args);
  };
 }
 input.focus();
 if(kind==='push')click('push');else await navigation.back().finished;
 const pending=read();
 if(kind==='supersede')click('other');
 hold.reject(failed);
 await reported.promise;
 const settled=read();
 if(kind==='back')await navigation.forward().finished;
 return [pending,settled,read(),writes,requests,blurs,pageErrors];
}
for(const name of ['blur-coldview-release','blur-coldflat-release']){
 test(name+' settles a browser arrival when the blur destination fails to load',async()=>{
  const run=(kind,mutate=s=>s)=>page(name,e=>e(`(${failedImport})(${JSON.stringify(kind)})`),
   s=>once(mutate(s),'load=import(regionPaths[name])',"load=(name==='redirected'?window.redirectLoad:import(regionPaths[name]))"),
   "!!navigation.currentEntry?.getState()?.router");
  const view=path=>[path,path,path,'0',false];
  const home=view('/'),detail=view('/detail'),other=view('/other');
  const waiting=['/','/detail','/','0',false];
  expect(await run('push')).toEqual([home,home,home,[],[],1,[]]);
  expect(await run('back')).toEqual([waiting,home,detail,[],[],1,[]]);
  expect(await run('supersede')).toEqual([waiting,other,other,['/other'],[],1,[]]);
  const stale=await run('back',s=>once(s,'if(tr&&again)resume([]);',''));
  expect(stale).toEqual([waiting,waiting,detail,[],[],1,[]]);
 });
}

function watchNavigation(){
 const writes=[],posts=[],blurs=[];
 window.fetch=(_,options)=>{posts.push([location.pathname,JSON.parse(options.body).value]);return new Promise(()=>{})};
 for(const method of ['pushState','replaceState']){
  const write=history[method];
  history[method]=function(...args){writes.push(args[2]);return write.apply(this,args)};
 }
 window.readState=()=>[location.pathname,get('route').textContent,get('blurred').textContent,writes,posts,blurs,pageErrors];
 for(const id of ['modal-blur','refuse-blur'])get(id).addEventListener('blur',()=>blurs.push(id));
}
test('a redirected Back restores private focus without putting the row key in history',async()=>{
 const run=mutate=>page('blur-private-release',async e=>{
  await e(`window.fetch=()=>new Promise(()=>{});
   get('inside').focus();click('inside');get('modal-blur').focus();navigation.back().committed`);
  return e(`[location.pathname,get('route').textContent,document.activeElement?.dataset.testid??null,
   navigation.currentEntry.getState().focus,navigation.canGoForward,
   JSON.stringify(navigation.entries().map(entry=>entry.getState())).includes('private-key'),pageErrors]`);
 },mutate,"!!navigation.currentEntry?.getState()?.router");
 const restored=id=>['/other','/other',id,[],true,false,[]];
 expect(await run()).toEqual(restored('inside'));
 expect(await run(s=>once(s,'if(paths)captures.set(key,paths);',''))).toEqual(restored(null));
});
function twoRoutes(name,check,mutate=s=>s){
 return page(name,async e=>{
  await e(`window.holds={redirected:Promise.withResolvers(),second:Promise.withResolvers()};
   (${watchNavigation})()`);
  return check(e,async route=>{
   await e(`holds.${route}.resolve()`);
   await fixtureReady({evaluate:e},name,`__exactLoaded.has('${route}')`);
  });
 },s=>once(mutate(s),'load=import(regionPaths[name])',
  "load=(window.holds?.[name]?(window.waiting=name,holds[name].promise):Promise.resolve()).then(()=>import(regionPaths[name]))"),
 "!!navigation.currentEntry?.getState()?.router");
}
for(const name of ['blur-two-flat-release','blur-two-view-release']){
 test(name+' keeps both field edits when each redirect loads a different module',async()=>{
  const run=mutate=>twoRoutes(name,async(e,release)=>{
   await e("get('modal-blur').focus();click('push');get('refuse-blur').focus()");
   const first=await e('readState()');
   await release('redirected');
   expect(await e('waiting')).toBe('second');
   const second=await e('readState()');
   await release('second');
   return [first,second,await e('readState()')];
  },mutate);
  const first=['modal-blur'],both=[...first,'refuse-blur'];
  const pending=events=>['/','/','0',[],[],events,[]];
  const settled=(count,...posts)=>['/second','/second',count,['/second'],posts.map(value=>['/second',value]),both,[]];
  const waiting=[pending(first),pending(both)];
  expect(await run(s=>s)).toEqual([...waiting,settled('11','redirect','again')]);
  const lost=await run(s=>once(s,"(p||v==='Accepted')","p"));
  expect(lost).toEqual([...waiting,settled('10','again')]);
 });
 test(name+' does not focus the saved field while Back waits for a module',async()=>{
  const run=mutate=>twoRoutes(name,async(e,release)=>{
   await e("get('modal-blur').focus();click('push')");
   await release('redirected');
   await e("get('refuse-blur').focus();navigation.back().finished");
   const focused=await e("document.activeElement?.dataset.testid??null");
   await release('second');
   return [focused,await e('readState()')];
  },mutate);
  const first=['/redirect','redirect'],both=['modal-blur','refuse-blur'];
  expect(await run()).toEqual([null,['/second','/second','11',['/redirect','/second'],[first,['/second','again']],both,[]]]);
  const early=await run(s=>once(s,"return 'Deferred'}","return}"));
  expect(early).toEqual(['modal-blur',['/redirect','/redirect','12',['/redirect','/redirect'],
   [first,['/redirect','again'],first],[...both,'modal-blur'],[]]]);
 });
 test(name+' defers focus restoration through a second module load on Back',async()=>{
  const run=mutate=>twoRoutes(name,async(e,release)=>{
   await e(`navigation.updateCurrentEntry({state:{...navigation.currentEntry.getState(),tag:'keep'}});
    get('push').focus();click('push');get('modal-blur').focus();navigation.back().finished`);
   await e("get('refuse-blur').focus()");
   await release('redirected');
   const focused=await e("document.activeElement?.dataset.testid??null");
   await release('second');
   const restored=await e(`[document.activeElement?.dataset.testid??null,
    navigation.currentEntry.getState().tag??null,navigation.canGoForward]`);
   return [focused,await e('readState()'),restored];
  },mutate);
  const settled=['/second','/second','11',['/detail','/second'],
   [['/second','redirect'],['/second','again']],['modal-blur','refuse-blur'],[]];
  const restored=['push','keep',true];
  expect(await run()).toEqual([null,settled,restored]);
  const early=await run(s=>once(s,"if(turn(...a)==='Deferred')return","turn(...a)"));
  expect(early).toEqual(['push',settled,restored]);
  expect(await run(s=>once(s,'...arrival,',''))).toEqual([null,settled,[null,null,true]]);
 });
 test(name+' keeps Forward when another field redirects after an import fails on Back',async()=>{
  const run=mutate=>twoRoutes(name,async(e,release)=>{
   await e("get('push').focus();click('push');get('modal-blur').focus();navigation.back().finished");
   await e(`new Promise(done=>{
    get('refuse-blur').focus();
    const failed=Error('redirect failed'),log=console.error;
    console.error=e=>{if(e===failed){console.error=log;done()}else log(e)};
    holds.redirected.reject(failed);
   })`);
   const waiting=await e("[get('route').textContent,document.activeElement?.dataset.testid??null]");
   await release('second');
   return [waiting,await e('readState()'),await e('navigation.canGoForward')];
  },mutate);
  const second=['/second','/second','10',['/detail','/second'],[['/second','again']],
   ['modal-blur','refuse-blur'],[]];
  expect(await run()).toEqual([['/detail',null],second,true]);
  const skipped=await run(s=>once(s,'if(!routeBlur.pending)a?.blur()',
   'if(!routeBlur.pending&&retry?.length!==0)a?.blur()'));
  expect(skipped).toEqual([['/','push'],second,false]);
 });
}

function focusWhileLoading(){
 const held=Promise.withResolvers();
 window.allow=held.promise;
 const posts=[],writes=[],blurs=[];
 window.fetch=()=>{posts.push(location.pathname);return new Promise(()=>{})};
 const field=get('refuse-blur');
 field.addEventListener('blur',()=>blurs.push(location.pathname));
 const push=history.pushState;
 history.pushState=function(...args){
  writes.push([args[2],document.activeElement===field,blurs.length]);
  return push.apply(this,args);
 };
 get('modal-blur').focus();
 click('push');
 field.focus();
 const pending=[document.activeElement===field,location.pathname];
 held.resolve();
 window.afterLoad=()=>[pending,location.pathname,get('blurred').textContent,get('notice').open,writes,blurs,posts,pageErrors];
}
for(const name of ['blur-coldview-release','blur-coldflat-release']){
 test(name+' blurs a field focused while a redirect loads',async()=>{
  const run=mutate=>page(name,async e=>{
   await e(`(${focusWhileLoading})()`);
   await fixtureReady({evaluate:e},name,"__exactLoaded.has('redirected')");
   return e('afterLoad()');
  },s=>once(mutate(s),'load=import(regionPaths[name])',"load=(name==='redirected'?window.allow:Promise.resolve()).then(()=>import(regionPaths[name]))"),
  "!!navigation.currentEntry?.getState()?.router");
  const expected=[[true,'/'],'/redirect','1',true,[['/redirect',false,1]],['/'],['/redirect'],[]];
  expect(await run(s=>s)).toEqual(expected);
  const late=await run(s=>once(s,'if(!routeBlur.pending)a?.blur()','if(!retry)a?.blur()'));
  expect(late).toEqual([[true,'/'],'/redirect','1',true,[['/redirect',true,0]],['/redirect'],['/redirect'],[]]);
 });
}

function modeOnBlur(refuse){
 const state=()=>[document.body.dataset.exactMode,getComputedStyle(get('reader')).rowGap];
 const push=history.pushState;
 let atPush;
 history.pushState=function(...args){
  atPush=state();
  if(refuse)throw new DOMException('refused','SecurityError');
  return push.apply(this,args);
 };
 get('modal-blur').focus();
 click('push');
 const result=[location.pathname,atPush,state()];
 // A later turn reads the live counter even if rollback repaired the rendered text.
 if(refuse)click('list');
 return [...result,get('blurred').textContent,pageErrors];
}
for(const name of ['blur-mode','blur-mode-release']){
 test(name+' holds the window mode and slot edits until history accepts',async()=>{
  const run=(refuse,mutate)=>page(name,evaluate=>evaluate(`(${modeOnBlur})(${refuse})`),
   mutate,"!!navigation.currentEntry?.getState()?.router");
  const compact=['density=compact','4px'], roomy=['density=roomy','8px'];
  expect(await run(false)).toEqual(['/other',compact,roomy,'1',[]]);
  expect(await run(true)).toEqual(['/',compact,compact,'0',[]]);
  const early=await run(true,s=>once(s,'if(!routeBlur.field)publishMode(mode);','publishMode(mode);'));
  expect(early).toEqual(['/',roomy,roomy,'0',[]]);
  const saved=await run(true,s=>once(s,'if(routeBlur.field)joinMode(mode);else ',''));
  expect(saved).toEqual(['/',compact,compact,'1',[]]);
 });
}

function modeAxes(refuse){
 const read=()=>[document.body.dataset.exactMode,get('pin').dataset.exactMode];
 const revision=()=>document.body.sessionHost?.frame().at.applied??0;
 const initial=revision(),push=history.pushState;
 let atPush;
 history.pushState=function(...args){
  atPush=read();
  if(refuse)throw new DOMException('refused','SecurityError');
  return push.apply(this,args);
 };
 get('modal-blur').focus();
 click('push');
 const after=read(),applied=revision();
 click(refuse?'list':'other');
 return [atPush,after,applied-initial,revision()-applied,pageErrors];
}
for(const name of ['blur-mode-axes','blur-mode-axes-release']){
 test(name+' joins independent axis assignments and records the final view once',async()=>{
  const run=(refuse,mutate)=>page(name,evaluate=>evaluate(`(${modeAxes})(${refuse})`),
   mutate,"!!navigation.currentEntry?.getState()?.router");
  const before=['tone=soft density=compact','tone=soft density=roomy'];
  const final=['tone=strong density=roomy','tone=strong density=compact'];
  expect(await run(false)).toEqual([before,final,name.endsWith('-release')?0:1,0,[]]);
  expect(await run(true)).toEqual([before,before,0,0,[]]);
  const lost=await run(false,s=>once(s,'Object.assign(p.word??=[],mode.word)','p.word=mode.word'));
  expect(lost[1]).toEqual(['tone=soft density=roomy','tone=soft density=compact']);
  if(name==='blur-mode-axes'){
   const stale=await run(false,s=>once(s,'mode.present??=present','mode.present=present'));
   expect(stale[3]).toBe(1);
  }
 });
}

function readRevisions(refuse){
 const revision=()=>document.body.sessionHost.frame().at.applied;
 const before=revision(),push=history.pushState;
 let atPush;
 history.pushState=function(...args){
  atPush=revision()-before;
  if(refuse)throw new DOMException('refused','SecurityError');
  return push.apply(this,args);
 };
 get('modal-blur').focus();
 click('push');
 const after=revision();
 click(refuse?'list':'other');
 return [atPush,after-before,revision()-after,pageErrors];
}
test('only the final accepted view advances the development revision',async()=>{
 const run=(refuse,mutate)=>page('blur-timer',e=>e(`(${readRevisions})(${refuse})`),
  mutate,"!!navigation.currentEntry?.getState()?.router",`(${singleTimer})();`);
 expect(await run(false)).toEqual([0,1,0,[]]);
 expect(await run(true)).toEqual([0,0,0,[]]);
 const nested=await run(true,s=>once(s,'hostCommit();if(routeBlur.field)return;','hostCommit();'));
 expect(nested).toEqual([1,1,1,[]]);
 const stale=await run(false,s=>once(s,
  'hostCommit();if(routeBlur.field)return;\n  const stamp=JSON.stringify(prepared);',
  'const stamp=JSON.stringify(prepared);hostCommit();if(routeBlur.field)return;'));
 expect(stale).toEqual([0,1,1,[]]);
});
async function modeBack(once){
 click('push');
 const writes=[];
 const read=()=>[location.pathname,get('route').textContent,navigation.currentEntry.getState().router.stack.at(-1)[2],
  document.body.dataset.exactMode,get('pin').dataset.exactMode,get('blurred').textContent];
 const before=read();
 const replace=history.replaceState;
 history.replaceState=function(...args){
  writes.push(args[2]);
  if(!once||writes.length===1)throw new DOMException('refused','SecurityError');
  return replace.apply(this,args);
 };
 get('modal-blur').focus();
 await navigation.back().finished.catch(e=>{if(e.name!=='AbortError')throw e});
 const arrived=read();
 await navigation.forward().finished;
 return [before,arrived,read(),writes,pageErrors];
}
for(const name of ['blur-mode-axes','blur-mode-axes-release']){
 test(name+' restores pinned rows without writing history again on refused Back',async()=>{
  const run=(single,mutate)=>page(name,e=>e(`(${modeBack})(${single})`),
   mutate,"!!navigation.currentEntry?.getState()?.router");
  const view=path=>[path,path,path,'tone=strong density=compact','tone=strong density=roomy','0'];
  const detail=view('/detail'), home=view('/');
  for(const single of [false,true]){
   expect(await run(single)).toEqual([detail,home,detail,['/other'],[]]);
  }
  const repeated=await run(true,s=>once(s,'putBack(saved);','putBack(saved);if(mode.dirty){prepared=view();commitView();}'));
  expect(repeated).toEqual([detail,detail,detail,['/other','/detail'],[]]);
 });
}

async function moduleBlur(name,field,refuse=false,mutate=s=>s){
 return page(name,async evaluate=>{
  const loads=await evaluate(`(()=>{
   window.loads=[];
   window.fetch=()=>new Promise(()=>{});
   if(${refuse})history.pushState=()=>{throw new DOMException('refused','SecurityError')};
   const field=${JSON.stringify(field)};
   if(field)get(field).focus();
   click('push');
   return loads;
  })()`);
  if(loads.length)await fixtureReady({evaluate},name,"get('answer').textContent!==''||pageErrors.length");
  return evaluate("[location.pathname,loads,get('answer').textContent,pageErrors]");
 },s=>once(mutate(s),'function $appLoad(){','function $appLoad(){loads.push(location.pathname);'),
 "!!navigation.currentEntry?.getState()?.router");
}
for(const name of ['blur-module','blur-module-release']){
 test(name+' releases a cold module job once for the accepted key',async()=>{
  const received=['/detail',['/detail'],'answer received',[]];
  expect(await moduleBlur(name,null)).toEqual(received);
  const same=await moduleBlur(name,'modal-blur');
  const refused=await moduleBlur(name,'refuse-blur');
  expect([same,refused]).toEqual([['/other',['/other'],'answer received',[]],received]);
  expect(await moduleBlur(name,'change-blur')).toEqual(['/detail',['/detail'],'latest received',[]]);
  expect(await moduleBlur(name,'cancel-blur')).toEqual(['/detail',[],'',[]]);
  expect(await moduleBlur(name,'modal-blur',true)).toEqual(['/',[],'',[]]);
  const lost=await moduleBlur(name,'modal-blur',false,s=>once(s,'$appPending=saved.jobs.concat($appPending);',''));
  expect(lost).toEqual(['/other',[],'',[]]);
  const dropped=await moduleBlur(name,'refuse-blur',false,s=>once(s,'$appPending=saved.jobs;','$appPending=[];'));
  expect(dropped).toEqual(['/detail',[],'',[]]);
  const obsolete=await moduleBlur(name,'change-blur',false,s=>once(s,'if(!prom&&(hidden||','if(false&&(hidden||'));
  expect(obsolete).toEqual(['/detail',['/detail','/detail'],'latest received',[]]);
 });
}

async function warmRead(evaluate){
 await evaluate("click('push')");
 await fixtureReady({evaluate},'warm module',"get('answer').textContent==='answer received'");
 return evaluate(`(async()=>{
  await navigation.back().finished;
  const rejected=[],end=Promise.withResolvers();
  // Chromium reports unhandled promises from a turn in order.
  const marker=Error('end of turn');
  addEventListener('unhandledrejection',event=>{
   event.preventDefault();
   if(event.reason===marker)end.resolve();else rejected.push(event.reason.message);
  });
  history.pushState=()=>{throw new DOMException('refused','SecurityError')};
  get('change-blur').focus();
  click('push');
  Promise.reject(marker);
  await end.promise;
  return [location.pathname,get('answer').textContent,window.attempts,rejected,pageErrors];
 })()`);
}
for(const name of ['blur-module','blur-module-release']){
 test(name+' observes a rejected warm read discarded by a refused push',async()=>{
  const run=mutate=>page(name,warmRead,s=>once(mutate(s),'const out=fn(...args);',
    "attempts.push(args[0]);const out=Promise.reject(Error('discarded read'));"),
   "!!navigation.currentEntry?.getState()?.router","window.attempts=[];");
  expect(await run(s=>s)).toEqual(['/','answer received',['latest'],[],[]]);
  const escaped=await run(s=>once(s,'Promise.allSettled($appPending.map(([,,,,promise])=>promise));',''));
  expect(escaped).toEqual(['/','answer received',['latest'],['discarded read'],[]]);
 });
}

async function persistedBlur(evaluate,send){
 const saved=await evaluate(`(()=>{
  const writes=[];
  const set=Storage.prototype.setItem;
  Storage.prototype.setItem=function(key,value){
   if(key.startsWith('exact:persist:'))writes.push([key.split(':').at(-1),value]);
   return set.call(this,key,value);
  };
  history.pushState=()=>{throw new DOMException('refused','SecurityError')};
  get('modal-blur').focus();
  click('push');
  return [location.pathname,writes,pageErrors];
 })()`);
 await send('Page.reload');
 await fixtureReady({evaluate},'restored draft',`!window.get&&!!document.querySelector('[data-testid=push]')?.onclick`);
 const reloaded=await evaluate(`(()=>{
  const field=id=>document.querySelector('[data-testid='+id+']');
  const counts=[field('pushed').textContent,field('blurred').textContent];
  field('modal-blur').focus();
  field('push').click();
  const stored={};
  for(const key of Object.keys(localStorage))if(key.startsWith('exact:persist:')){
   stored[key.split(':').at(-1)]=localStorage.getItem(key);
  }
  return [counts,location.pathname,stored,pageErrors];
 })()`);
 return [saved,...reloaded];
}
for(const name of ['blur-persist','blur-persist-release']){
 test(name+' saves neither edit when the browser refuses a redirect',async()=>{
  // The early write seed also releases the POST. A reply could overwrite storage before reload.
  const run=mutate=>page(name,persistedBlur,mutate,"!!document.querySelector('[data-testid=push]')?.onclick",
   "window.fetch=()=>new Promise(()=>{});");
  expect(await run(s=>s)).toEqual([['/',[],[]],['0','0'],'/other',{pushed:'1',blurred:'1'},[]]);
  const early=await run(s=>once(s,'if(!routeBlur.field){','if(true){'));
  expect(early).toEqual([['/',[['pushed','1'],['blurred','1']],[]],['1','1'],'/other',{pushed:'2',blurred:'2'},[]]);
 });
}

function countUnowned(source){
 const owner=source.includes('$c.acceptedScope')?'$c.':'';
 return once(source,'function cacheRefuse(){',`
  window.unowned=()=>[${owner}bindingCache,${owner}regionCache].map((cache,i)=>
   [...cache.keys()].filter(key=>!cacheRefs.has((i?'r|':'b|')+key)).length);
  function cacheRefuse(){`);
}
async function popOnBlur(evaluate){
 return evaluate(`(()=>{
  const rows=[];
  for(let i=1;i<=64;i++){
   get('modal-blur').focus();
   click('push');
   if(i===8||i===64)rows.push([i,location.pathname,get('route').textContent,get('blurred').textContent,unowned()]);
  }
  return [rows,pageErrors];
 })()`);
}
for(const name of ['blur-pop','blur-pop-release']){
 const run=mutate=>page(name,popOnBlur,source=>countUnowned(mutate(source)),"!!navigation.currentEntry?.getState()?.router");
 test(name+' retires entries owned only by the interrupted visit',async()=>{
  const rows=n=>[n,'/','/',String(n),[0,0]];
  expect(await run(s=>s)).toEqual([[rows(8),rows(64)],[]]);
  const [leaked,errors]=await run(s=>once(s,'(routeBlur.undo.via??=[]).push(seen);',''));
  expect(errors).toEqual([]);
  expect(leaked.map(([n])=>n)).toEqual([8,64]);
  for(const [n,path,route,count,sizes] of leaked){
   expect([path,route,count]).toEqual(['/','/',String(n)]);
   expect(sizes.every(size=>size>=n)).toBe(true);
  }
 });
}

// A failed commit can replace records without changing the size of either cache.
function trackBlurWrites(html) {
 const owner=html.includes('$c.acceptedScope')?'$c.':'';
 return once(html,'function cacheRefuse(){',`
    window.beforePush=()=>{
      const scope=${owner}acceptedScope;
      const saved=[${owner}bindingCache,${owner}regionCache].map(cache=>[cache,new Map(cache)]);
      window.restored=()=>[
        scope===${owner}acceptedScope,
        ...saved.map(([cache,old])=>cache.size===old.size&&[...old].every(([key,value])=>cache.get(key)===value))
      ];
    };
    function cacheRefuse(){`);
}
async function refocusOnRefusal(){
 const field=get('modal-blur'),writes=[],posts=[];
 window.fetch=()=>{posts.push(location.pathname);return new Promise(()=>{})};
 click('push');
 field.focus();
 const replace=history.replaceState;
 history.replaceState=function(...args){
  writes.push(args[2]);
  if(writes.length===1){
   field.focus();
   throw new DOMException('refused','SecurityError');
  }
  return replace.apply(this,args);
 };
 await navigation.back().committed;
 return [location.pathname,get('route').textContent,get('blurred').textContent,writes,posts,
  document.activeElement?.dataset.testid??null,navigation.canGoForward,pageErrors];
}
async function syntheticBlur(refuse){
 const input=get('modal-blur'),posted=[],writes=[];
 window.fetch=()=>{posted.push(location.pathname);return new Promise(()=>{})};
 const push=history.pushState;
 history.pushState=function(...args){
  writes.push([args[2],get('blurred').textContent]);
  if(refuse)throw new DOMException('push refused','SecurityError');
  return push.apply(this,args);
 };
 input.focus();
 input.addEventListener('blur',()=>input.dispatchEvent(new FocusEvent('blur')),{capture:true,once:true});
 click('push');
 const accepted=get('blurred').textContent;
 await Promise.resolve();
 return [accepted,get('blurred').textContent,writes,posted,location.pathname,pageErrors];
}
for(const name of ['blur','blur-release','blur-plain','blur-plain-release']){
 test(name+' skips a second blur when a refused Back redirect restores focus',async()=>{
  const run=mutate=>page(name,e=>e(`(${refocusOnRefusal})()`),mutate,
   "!!navigation.currentEntry?.getState()?.router");
  expect(await run()).toEqual(['/','/','0',['/other'],[],'modal-blur',true,[]]);
  const repeated=await run(s=>once(s,'if(arrival?.redirected)return;',''));
  expect(repeated).toEqual(['/other','/other','1',['/other','/other'],['/other'],'dialog-field',true,[]]);
 });
 test(name+' defers a synthetic blur on the departing field to its own turn',async()=>{
  const run=(refuse,mutate)=>page(name,e=>e(`(${syntheticBlur})(${refuse})`),mutate,
   "!!navigation.currentEntry?.getState()?.router");
  const single=['/other','1'];
  expect(await run(false)).toEqual(['1','2',[single],['/other','/other'],'/other',[]]);
  expect(await run(true)).toEqual(['0','0',[single,single],[],'/',[]]);
  const mixed=await run(false,s=>once(s,'e.isTrusted?routeFieldEvent(e,run):run(e)','routeFieldEvent(e,run)'));
  expect(mixed).toEqual(['2','2',[['/other','2']],['/other'],'/other',[]]);
 });
}
async function duringBlur(kind,from) {
 const rollback=kind.startsWith('rollback');
 const start=navigation.currentEntry.key;
 const frame=()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)));
 const field=get('draft-0');
 if(field){
  field.value='preserved';
  field.dispatchEvent(new InputEvent('input',{bubbles:true,data:field.value}));
 }
 if(from){
  click(from);
  await frame();
 }
 const departure=navigation.currentEntry;
 const input=get('modal-blur');
 let blurs=0;
 if(from)input.addEventListener('blur',()=>blurs++);
 const writes=[],requests=[];
 const fetch=window.fetch;
 window.fetch=function(url,options){
  if(url!=='https://draft.example/save')return fetch.call(this,url,options);
  requests.push([options.method,location.pathname,writes.length]);
  return new Promise(()=>{});
 };
 let modals=0;
 const show=HTMLDialogElement.prototype.showModal;
 HTMLDialogElement.prototype.showModal=function(){modals++;return show.call(this)};
 for(const method of ['pushState','replaceState']){
  const write=history[method];
  history[method]=function(...args){
   writes.push([method,args[2],get('route').textContent,modals]);
   if(rollback)throw new DOMException('history write rejected','SecurityError');
   return write.apply(this,args);
  };
 }
 if(kind==='interrupt')get('modal-blur').addEventListener('blur',()=>click('list'),{once:true,capture:true});
 if(kind==='reentry'){
  navigation.addEventListener('currententrychange',function blur(event){
   if(event.navigationType!=='push')return;
   navigation.removeEventListener('currententrychange',blur);
   get('modal-blur').focus();
   get('modal-blur').blur();
  });
 }else if(kind!=='rollback-push')get(kind==='refuse'?'refuse-blur':'modal-blur').focus();
 if(rollback)window.beforePush?.();
 if(from){
  try{await navigation.back().finished}
  catch(error){if(error.name!=='AbortError')throw error}
 }else click('push');
 await frame();
 const result={writes:writes.slice(),requests:requests.slice(),modals,errors:pageErrors};
 if(rollback){
  result.open=get('notice').open;
  if(window.restored)result.restored=restored();
 }
 const route=()=>[location.pathname,get('route').textContent,navigation.currentEntry.getState().router.stack.at(-1)[2]];
 result.route=route();
 result.blurred=get('blurred').textContent;
 if(kind==='refuse'){
  for(const id of ['other','list','back']){click(id);await frame()}
 }
 if(kind==='refuse'||rollback){
  const input=get('draft-0');
  result.draft=input&&!input.closest('[inert]')?input.value:null;
 }
 if(from){
  get('notice').close();
  await frame();
  result.journey=[];
  if(navigation.canGoForward){
   const arrived=navigation.currentEntry;
   if(arrived.key!==start||arrived.key===departure.key)throw Error('Back did not retain the arrived entry');
   for(const [direction,entry] of [['forward',departure],['back',arrived]]){
    await navigation[direction]().finished;
    await frame();
    if(navigation.currentEntry.id!==entry.id)throw Error(direction+' changed the history entry');
    if(direction==='forward'&&document.activeElement!==input)throw Error('Forward lost field focus');
    result.journey.push({route:route(),blurs,accepted:get('blurred').textContent,
     writes:writes.length,requests:requests.length,modals});
   }
  }
 }
 return result;
}
// Forward refocuses the departing field. Leaving that visit again can deliver a new blur.
function stopAt(route,blurs,accepted,writes=1){
 return {route,blurs,accepted:String(accepted),writes,requests:accepted,modals:accepted};
}
function runBlur(name,kind,mutate=s=>s,from){
 return page(name,evaluate=>evaluate(`(${duringBlur})(${JSON.stringify(kind)},${JSON.stringify(from)})`),
  html=>mutate(kind.startsWith('rollback')&&!from&&html.includes('function cacheTrack(')?trackBlurWrites(html):html), "!!navigation.currentEntry?.getState()?.router");
}
function paintOnBlur(){
 const push=history.pushState;
 const read=()=>[get('label-0').textContent,get('label-1').textContent];
 const attempted=[];
 history.pushState=()=>{attempted.push(read());throw new DOMException('refused','SecurityError')};
 get('modal-blur').focus();
 click('push');
 const restored=read();
 history.pushState=push;
 get('modal-blur').focus();
 click('push');
 return [attempted,restored,read(),location.pathname,pageErrors];
}
for(const name of ['blur-leaf','blur-leaf-release']){
 test(name+' restores text painted inside unchanged cached parents',async()=>{
  const run=mutate=>page(name,evaluate=>evaluate(`(${paintOnBlur})()`),mutate,
   "!!navigation.currentEntry?.getState()?.router","window.fetch=()=>new Promise(()=>{});");
  const changed=['changed','changed'], original=['original','original'];
  expect(await run(s=>s)).toEqual([[changed],original,changed,'/other',[]]);
  const stale=await run(s=>once(s,'cacheUndo?.push([patch,group,[node._row]]);',''));
  expect(stale).toEqual([[changed],changed,changed,'/other',[]]);
 });
}
for(const name of ['blur-viewport','blur-viewport-release']){
 test(name+' rolls back a refused resize and replays the sample on the next turn',async()=>{
  const run=mutate=>page(name,async(evaluate,send)=>{
   const before=await evaluate("Number(get('width').textContent)");
   const width=before+83;
   await evaluate(`window.refuseWidth=${width}`);
   await send('Emulation.setDeviceMetricsOverride',{width,height:750,deviceScaleFactor:1,mobile:false});
   await fixtureReady({evaluate},name,"!!window.attemptedWidth");
   const restored=await evaluate("[attemptedWidth,Number(get('width').textContent),location.pathname]");
   await evaluate("click('push')");
   const next=await evaluate("[Number(get('width').textContent),location.pathname,pageErrors]");
   return {before,width,restored,next};
  },s=>once(mutate(s),'prepared);routeCommit();',`prepared);
   if(window.refuseWidth===innerWidth){
    window.refuseWidth=null;
    window.attemptedWidth=Number(get('width').textContent);
    throw Error('refused viewport sample');
   }
   routeCommit();`),"!!navigation.currentEntry?.getState()?.router");
  const {before,width,restored,next}=await run(s=>s);
  expect(restored).toEqual([width,before,'/']);
  expect(next).toEqual([width,'/detail',[]]);
  const leaked=await run(s=>once(s,'if(saved?.rows&&prepared!==saved.rows)','if(false)'));
  expect(leaked.restored).toEqual([leaked.width,leaked.width,'/']);
 });
 for(const [kind,destination] of [['rollback','/other'],['rollback-push','/detail']]){
  test(name+' restores the retained list when history refuses '+destination,async()=>{
   const result=await runBlur(name,kind);
   expect(result).toEqual({route:['/','/','/'],draft:'preserved',restored:[true,true,true],errors:[],
    writes:[['pushState',destination,destination,0]],blurred:'0',requests:[],modals:0,open:false});
   const repainted=await runBlur(name,kind,s=>once(s,'putBack(saved);',
    'putBack(saved);prepared=view();commitView();'));
   expect(repainted).toEqual({...result,restored:[false,true,true]});
  });
 }
}
for(const name of ['blur-plain','blur-plain-release']){
 test(name+' queues unrelated actions even without a covered region',async()=>{
  const run=(kind,mutate)=>runBlur(name,kind,mutate);
  const push=['pushState','/detail','/detail',0], redirect=['pushState','/other','/other',0];
  const visit={route:['/other','/other','/other'],blurred:'1',modals:1,errors:[]};
  expect(await run('reentry')).toEqual({...visit,writes:[push,redirect],requests:[['POST','/other',2]]});
  expect(await run('interrupt')).toEqual({...visit,route:['/detail','/detail','/detail'],
   writes:[redirect,['pushState','/detail','/detail',1]],requests:[['POST','/other',1]]});
  expect(await run('rollback')).toEqual({route:['/','/','/'],writes:[redirect],blurred:'0',requests:[],
   modals:0,errors:[],open:false,draft:null});
  const mixed=await run('reentry',s=>once(s,'if(publishing&&!routeBlur.enter){queueMicrotask(()=>turn(body));return;}',''));
  expect(mixed).toEqual({...visit,route:['/detail','/other','/other'],writes:[push],requests:[['POST','/detail',1]]});
 });
}
async function ordinaryDialog(evaluate){
 await evaluate(`{
  const show=HTMLDialogElement.prototype.showModal;
  HTMLDialogElement.prototype.showModal=function(){
   show.call(this);
   window.landing=duringOpen();
   throw Error('opening failed');
  };
  click('second-open');
 }`);
 return evaluate("[get('second').open,get('focused').textContent,landing,pageErrors]");
}
for(const name of ['blur-dialog','blur-dialog-release','blur-button','blur-button-release']){
 test(name+' rolls back a button dialog when opening it throws',async()=>{
  const run=mutate=>page(name,ordinaryDialog,source=>{
   if(name.startsWith('blur-button')){
    expect(source).not.toContain('function openBrowserDialog(');
    expect(source).not.toContain('let browserCommands;');
   }
   return once(mutate(source),'function land(){','window.duringOpen=land;function land(){');
  },"!!navigation.currentEntry?.getState()?.router");
  expect(await run(s=>s)).toEqual([false,'0','Queued',[]]);
  expect(await run(s=>once(s,'try{closeDialogs(_d);}','try{}'))).toEqual([true,'0','Queued',[]]);
  const early=await run(s=>once(s,"if(dialogBusy){queueMicrotask(land);return 'Queued';}",""));
  expect(early).toEqual([false,'0','Accepted',[]]);
 });
}
for(const name of ['blur-dialog','blur-dialog-release','blur-forwarded','blur-forwarded-release']){
 test(name+' holds a dialog-only blur until the enclosing push succeeds',async()=>{
  const push=['pushState','/detail','/detail',0];
  const visit={route:['/detail','/detail','/detail'],writes:[push],blurred:'1',
   requests:[['POST','/detail',1]],modals:1,errors:[]};
  expect(await runBlur(name,'redirect',source=>{
   if(name.startsWith('blur-forwarded'))expect(source).toContain('$f[0](');
   return source;
  })).toEqual(visit);
  const rollback=await runBlur(name,'rollback');
  expect(rollback).toEqual({route:['/','/','/'],writes:[push],blurred:'0',requests:[],modals:0,
   errors:[],open:false,restored:[true,true,true],draft:'preserved'});
  const early=await runBlur(name,'redirect',s=>once(s,'if(previous&&routeBlur.field)previous.push(...commands);else ',''));
  expect(early).toEqual({...visit,writes:[['pushState','/detail','/detail',1]]});
 });
}
async function interceptedLink(refuse){
 const writes=[], requests=[];
 window.fetch=()=>{requests.push(location.pathname);return new Promise(()=>{})};
 const replace=history.replaceState;
 history.replaceState=function(...args){
  writes.push(args[2]);
  if(refuse)throw new DOMException('refused','SecurityError');
  return replace.apply(this,args);
 };
 get('modal-blur').focus();
 click('link');
 await new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)));
 const current=navigation.currentEntry;
 return [location.pathname,get('route').textContent,current.getState()?.router?.stack.at(-1)[2]??null,
  get('blurred').textContent,writes,requests,get('notice').open,pageErrors];
}
for(const name of ['blur-link','blur-link-release']){
 test(name+' settles an intercepted link even if blur returns to the departure',async()=>{
  const run=(refuse,mutate)=>page(name,evaluate=>evaluate(`(${interceptedLink})(${refuse})`),
   mutate,"!!navigation.currentEntry?.getState()?.router");
  expect(await run(false)).toEqual(['/','/','/','1',['/'],['/'],true,[]]);
  expect(await run(true)).toEqual(['/detail','/detail','/detail','0',['/'],[],false,[]]);
  const stale=await run(false,s=>once(s,"||routeBlur.arrival?.redirected",""));
  expect(stale).toEqual(['/detail','/',null,'1',[],['/detail'],true,[]]);
 });
}
for(const name of ['blur-shell','blur-shell-release']){
 test(name+' settles refused Back through the authored navigation handler',async()=>{
  const back=mutate=>runBlur(name,'rollback',mutate,'push');
  const result=await back();
  const home=['/','/','/'],detail=['/detail','/detail','/detail'];
  expect(result).toEqual({route:home,writes:[['replaceState','/other','/other',0]],
   requests:[],modals:0,errors:[],open:false,blurred:'0',draft:'preserved',journey:[stopAt(detail,1,0),stopAt(home,2,0,2)]});
  const lost=await back(s=>once(s,"==='CommitRefused'&&arrival.redirected","==='CommitRefused'&&false"));
  expect(lost.route).toEqual(['/','/detail','/']);
 });
}
for(const name of ['blur','blur-release','blur-instance','blur-instance-release']){
 const flat=name.startsWith('blur-instance');
 const run=(kind,mutate)=>runBlur(name,kind,mutate);
 const push=['pushState','/detail','/detail',0], redirect=['pushState','/other','/other',0];
 const visit={route:['/other','/other','/other'],blurred:'1',requests:[['POST','/other',1]],modals:1,errors:[]};
 const refused={route:['/detail','/detail','/detail'],writes:[push],blurred:'0',requests:[],modals:0,draft:'preserved',errors:[]};
 const rollback={...refused,open:false,route:['/','/','/'],writes:[redirect],restored:[true,true,true]};
 test(name+' keeps the owner of a refused blur and defers unrelated input',async()=>{
  expect(await run('refuse')).toEqual(refused);
  expect(await run('reentry')).toEqual({...visit,writes:[push,redirect],requests:[['POST','/other',2]]});
 });
 test(name+' releases the request and modal after a successful history call',async()=>{
  expect(await run('redirect')).toEqual({...visit,writes:[redirect]});
  const back=mutate=>runBlur(name,'redirect',mutate,'push');
  expect(await back()).toEqual({...visit,writes:[['replaceState','/other','/other',0]],
   journey:[stopAt(refused.route,1,1),stopAt(visit.route,2,2)]});
  const pushed=await back(s=>once(s,"history[push?'pushState':'replaceState']","history.pushState"));
  expect(pushed).toEqual({...visit,writes:[redirect],journey:[]});
  expect(await run('rollback')).toEqual(rollback);
  const stale=await run('rollback',s=>once(s,'if(saved?.rows&&prepared!==saved.rows)','if(false)'));
  expect(stale).toEqual({...rollback,route:['/','/other','/'],blurred:'1',draft:flat?'preserved':null});
 });
 test(name+' replaces the arrived address even when blur reselects the departing tab',async()=>{
  const back=mutate=>runBlur(name,'redirect',mutate,'other');
  const expected={...visit,writes:[['replaceState','/other','/other',0]],journey:[stopAt(visit.route,1,1),stopAt(visit.route,1,1)]};
  expect(await back()).toEqual(expected);
  const stale=await back(s=>once(s,"||routeBlur.arrival?.redirected",""));
  const wrong=['/','/other','/'];
  expect(stale).toEqual({...expected,route:wrong,writes:[],requests:[['POST','/',0]],journey:[stopAt(visit.route,1,1,0),stopAt(wrong,2,2,0)]});
 });
 test(name+' settles the arrived entry when history refuses a blur redirect during Back',async()=>{
  const back=mutate=>runBlur(name,'rollback',mutate,'push');
  const expected={...refused,open:false,route:rollback.route,writes:[['replaceState','/other','/other',0]],
   journey:[stopAt(refused.route,1,0),stopAt(rollback.route,2,0,2)]};
  expect(await back()).toEqual(expected);
  const stale=await back(s=>once(s,"==='CommitRefused'&&arrival.redirected","==='CommitRefused'&&false"));
  const wrong=['/','/detail','/'];
  expect(stale).toEqual({...expected,route:wrong,draft:flat?'preserved':null,journey:[stopAt(refused.route,1,0),stopAt(wrong,2,0,2)]});
 });
 test(name+' detects discarded owners and premature effects',async()=>{
  const lost=await run('refuse',s=>once(s,s.includes('$c.routeSeen')?'else $c.routeSeen=seen;':'else routeSeen=seen;',''));
  expect(lost).toEqual({...refused,draft:''});
  const early=await run('redirect',s=>once(s,'if(previous&&routeBlur.field)previous.push(...commands);else ',''));
  expect(early).toEqual({...visit,writes:[['pushState','/other','/other',1]]});
  const leaking=await run('rollback',s=>once(s,'if(!routeBlur.field){','if(true){'));
  expect(leaking).toEqual({...rollback,requests:[['POST','/',0]]});
  const unrelated=await run('reentry',s=>once(s,'routeBlur.field!==e.target','!publishing'));
  expect(unrelated).toEqual({...visit,writes:[push],route:['/detail','/other','/other'],requests:[['POST','/detail',1]]});
 });
 test(name+' detects lost outer and inner undo records and early retirement',async()=>{
  for(const mutation of ['cacheUndo=routeBlur.undo;','for(const op of cacheUndo)routeBlur.undo.push(op)']){
   const lost=await run('rollback',s=>once(s,mutation,''));
   expect(lost).toEqual({...rollback,restored:[true,false,flat]});
  }
  const early=await run('rollback',s=>once(s,'if(!routeBlur.undo){scopeRetire(','{scopeRetire('));
  expect(early).toEqual({...rollback,restored:[false,true,true]});
 });
}

async function signedZero(evaluate){return evaluate(`(()=>{if(get('equal').textContent!=='true')throw Error('Contract zero equality changed');const signs=[get('sign').textContent];click('flip');signs.push(get('sign').textContent);click('flip');signs.push(get('sign').textContent);return signs;})()`)}
const wantedZero=['-Infinity|-Infinity|-Infinity','Infinity|Infinity|Infinity','-Infinity|-Infinity|-Infinity'];
test('scalar, list and record derive caches distinguish both signs of zero',async()=>{
 expect(await page('zero',signedZero)).toEqual(wantedZero);
});
async function signedSlot(evaluate){return evaluate(`(()=>{const signs=[get('sign').textContent];click('positive');signs.push(get('sign').textContent);click('negative');signs.push(get('sign').textContent);return signs;})()`)}
test('owned slot versions distinguish both signs of zero',async()=>{
 expect(await page('zero-slot',signedSlot)).toEqual(['-Infinity','Infinity','-Infinity']);
});
test('folding zero signs fails the same derive and slot outcome checks',async()=>{
 const mutate=s=>once(s,'Object.is(a,b)','(a===b)');
 expect(await page('zero',signedZero,mutate)).not.toEqual(wantedZero);
 expect(await page('zero-slot',signedSlot,mutate)).not.toEqual(['-Infinity','Infinity','-Infinity']);
});

test('covered retirement invalidates cached enclosing rows before equal reinsertion',async()=>{
 expect(await coveredModes('covered-nested')).toEqual(retiredDrafts);
});

test('retaining a cached ancestor fails the same covered reinsertion check',async()=>{
 expect(await coveredModes('covered-nested',s=>once(s,"next.entries.delete('b|'+id);",'void 0;'))).toEqual([['edited0','edited1'],['edited0','edited1']]);
});

});
