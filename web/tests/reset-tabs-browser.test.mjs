// LLP 1172.007.000 D5: one tab signs a person out with `reset`, and the next one in. The other tab
// drops the rows of the first person when it hears of the `reset`, whatever it heard before.
import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {webPublisher} from './support/browser.mjs';

const png=readFileSync(join(import.meta.dir,'pictures/assets/thumb.png'));
const source=(guard,out)=>`routes nav:
  tab home "/"${guard}
  tab login "/login"
source list(token: string) -> string[]:
  origin serving
  url "/rows"
  header "Authorization" "Bearer {token}"
component App:
  state token = "" persist
  resource rows = list(token) when token != ""
  action enter(who: string):
    token = who
    nav = go(nav, "/")
  action leave:
    token = ""
    nav = reset(nav, "${out}")
  view:
    column:
      button "Ann" press=enter("ann")
      button "Bo" press=enter("bo")
      button "Leave" press=leave
      text token testId="token"
      text rows.join(", ") testId="rows"
`;
// The server knows the person by a cookie, so no saved state changes. Each kind of resource keeps its
// answer in its own way.
const session=`routes nav:
  tab home "/"
  tab login "/login"
source list(part: string) -> string[]:
  origin serving
  url "/session?part={part}"
component App:
  resource plain = list("plain")
  resource each = list(part) for part in ["a", "b"] key=part
  resource paged = list(cursor ?? "paged")
    pages cursor: string
    next p => none
    limit 2
  action leave:
    nav = reset(nav, "/")
  view:
    column:
      button "Leave" press=leave
      text plain.join(", ") testId="plain"
      text each.map(rows => rows.join(", ")).join("; ") testId="each"
      text paged.map(rows => rows.join(", ")).join("; ") testId="paged"
`;
// Each resource waits for the session, so its gate closes when the session goes.
const gated=each=>`type Me = { signedIn: bool }
routes nav:
  tab home "/"
  tab login "/login"
source getMe() -> Me:
  origin serving
  url "/me"
source list(part: string) -> string[]:
  origin serving
  url "/session?part={part}"
component App:
  resource me = getMe() as shape Me else empty()
  resource slow = list("slow") when me.signedIn
${each?'  resource each = list(part) for part in ["a"] key=part':`  resource paged = list(cursor ?? "paged")
    pages cursor: string
    next p => none
    limit 2
    when me.signedIn`}
  action leave:
    nav = reset(nav, "/")
  view:
    column:
      button "Leave" press=leave
      text (me.signedIn ? "in" : "out") testId="me"
      text (current(me) ? "current" : "stale") testId="current"
      text (pending(slow) ? "waits" : "idle") testId="slow"
${each?'':'      text paged.map(rows => rows.join(", ")).join("; ") testId="paged"'}
`;
// The document sends the request of this page in a script before the one that runs the page, because
// the request reads the address.
const launched=`routes nav:
  home "/" render=client:
    item "/items/:id" render=request
source list(part: string) -> string[]:
  origin serving
  url "/session?part={part}"
component App:
  derive route = top(nav)
  resource plain = list(route.params.id) when route.name == "item"
  action leave:
    nav = reset(nav, "/items/7")
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      button "Leave" press=leave
      text plain.join(", ") testId="plain"
`;
// The page has read its theme from the key of an older version.
const themed=`routes nav:
  tab home "/"
  tab login "/login"
source list() -> string[]:
  origin serving
  url "/session"
component App:
  state theme = "light" persist
  resource plain = list()
  action leave:
    nav = reset(nav, "/")
  view:
    column:
      button "Leave" press=leave
      text theme testId="theme"
      text plain.join(", ") testId="plain"
`;
// One tab switches from one person to the next. A field can take the reset back while the tab shows it.
const own=guard=>`type Me = { name: string }
routes nav:
  tab home "/"
  tab login "/login"${guard}
source list(who: string, part: string) -> string[]:
  origin serving
  url "/session?who={who}&part={part}"
source getMe() -> Me:
  origin serving
  url "/session?me=1"
component App:
  state who = "ann"
  state saved = nav
  state back = false
  resource me = getMe() as shape Me else empty()
  resource own = list(who, "own")
  resource plain = list("", "plain")
  resource each = list("", part) for part in ["a", "b"] key=part
  resource paged = list("", cursor ?? "paged")
    pages cursor: string
    next p => none
    limit 2
  action search:
    who = "ann again"
  action switch:
    who = "bo"
    saved = nav
    nav = reset(nav, "/")
  action arm:
    back = true
  action cancel:
    if back:
      who = "ann"
      nav = saved
  view:
    column:
      button "Search" press=search
      button "Arm" press=arm
      button "Switch" press=switch
      input blur=cancel aria-label="Draft"
      text \`\${me.name}|\${own.join("")}|\${plain.join("")}|\${each.map(rows => rows.join("")).join(",")}|\${paged.map(rows => rows.join("")).join("")}\` testId="all"
      text \`\${current(own)} \${pending(own)} \${current(plain)} \${pending(plain)}\` testId="flags"
`;
// Only the guard reads an answer.
const onlyGuard=`type Me = { name: string }
routes nav:
  tab home "/"
  tab login "/login"
    when me.name != "" else redirect home
source getMe() -> Me:
  origin serving
  url "/session?me=1"
component App:
  state saved = nav
  resource me = getMe() as shape Me else empty()
  action switch:
    saved = nav
    nav = reset(nav, "/")
  action cancel:
    nav = saved
  view:
    column:
      button "Switch" press=switch
      input blur=cancel aria-label="Draft"
      text me.name testId="all"
`;
const screens=`component Home:
  view:
    text "Home"
component Login:
  view:
    text "Sign in"
`;
// The page fades to the next one, so a change waits until the browser has the picture of the last.
const faded=`routes nav:
  home "/" Home
  login "/login" Login
source list(who: string) -> string[]:
  origin serving
  url "/session?who={who}"
component App:
  state who = "ann"
  resource rows = list(who)
  action switch:
    who = "bo"
    nav = reset(nav, "/login")
  view:
    main navigationKey=\`\${top(nav).id}\`:
      button "Switch" press=switch
      text rows.join(", ") testId="rows"
      outlet
${screens}`;
// Only the first person's screen has the timer.
const beating=`routes nav:
  home "/" Home
  login "/login" Login
component App:
  state who = "ann"
  state seen = ""
  action beat:
    seen = who
  action switch:
    who = "bo"
    nav = reset(nav, "/login")
  task beats when who == "ann":
    every(frame, beat)
  view:
    main navigationKey=\`\${top(nav).id}\`:
      button "Switch" press=switch
      text who testId="who"
      text seen testId="seen"
      outlet
${screens}`;
// Each request names the person twice, from two saved states. The script of each screen loads alone.
const twice=`routes nav:
  home "/" Home:
    when token != "" else redirect login
  login "/login" Login
source list(who: string, token: string) -> string[]:
  origin serving
  url "/pair?who={who}&token={token}"
component App:
  state who = "" persist
  state token = "" persist
  resource rows = list(who, token) when token != ""
  action enter(name: string):
    who = name
    token = name
    nav = reset(nav, "/")
  action leave:
    who = ""
    token = ""
    nav = reset(nav, "/login")
  action forgotten:
    forget who
    forget token
    nav = reset(nav, "/login")
  view:
    main navigationKey=\`\${top(nav).id}\`:
      button "Ann" press=enter("ann")
      button "Bo" press=enter("bo")
      button "Leave" press=leave
      button "Forget" press=forgotten
      text rows.join(", ") testId="rows"
      outlet
${screens}`;
// A send of one tab is still on its way, or waits in a queue, when another tab changes the person.
const sends=`routes nav:
  home "/" Home:
    when token != "" else redirect login
  login "/login" Login
source save() -> string:
  method POST
  origin serving
  url "/save"
component App:
  state token = "" persist
  state note = "" persist
  state failures = ""
  mutation saved as shape string queue then done
    on failed(e):
      failures = \`\${failures} \${e.code}\`
  mutation checked as shape string
  action done:
    note = \`\${token} saved\`
  action save:
    send saved = save()
  action check:
    send checked = save()
  action enter(name: string):
    token = name
    note = ""
    nav = reset(nav, "/")
  view:
    main navigationKey=\`\${top(nav).id}\`:
      button "Ann" press=enter("ann")
      button "Bo" press=enter("bo")
      button "Save" press=save
      button "Check" press=check
      text token testId="token"
      text \`\${saved ?? "none"}|\${checked ?? "none"}|\${note}|\${failures}\` testId="sends"
      text (pending(saved) ? "waits" : "idle") testId="pending"
      outlet
${screens}`;
// The server lets the browser keep its answers and does not say that they depend on the token.
const tokens=`source thumb(id: string, token: string) -> Image:
  origin serving
  url "/thumb?id={id}"
  header "Authorization" "Bearer {token}"
source title(id: string, token: string) -> string:
  origin serving
  url "/title?id={id}"
  header "authorization" "Bearer {token}"
component App:
  state token = ""
  state shown: string[] = []
  resource pictures = thumb(id, token) for id in shown
  resource titles = title(id, token) for id in shown
  action enter(name: string):
    token = name
    shown = ["a"]
  action leave:
    token = ""
    shown = []
  view:
    column:
      for id, i in shown key=id:
        image (pictures.at(i)?.src ?? "") alt=id width=40 height=40
      button "Ann" press=enter("ann")
      button "Bo" press=enter("bo")
      button "Leave" press=leave
      text titles.join(", ") testId="titles"
      text \`\${pictures.map(p => \`\${p.width}\`).join(", ")}\` testId="widths"
`;
const reader=`source title() -> string:
  origin serving
  url "/title"
  header "Authorization" "Bearer ann"
component App:
  resource name = title()
  view:
    text name testId="name"
`;
const writer=`source save() -> string:
  origin serving
  method POST
  url "/save"
  header "Authorization" "Bearer ann"
component App:
  mutation name as shape string
  action ask:
    send name = save()
  view:
    button "Ask" press=ask
`;
const ending=`routes nav:
  home "/":
    when token == "ann" else redirect login
  login "/login"
source save(token: string) -> string:
  origin serving
  method POST
  url "/save?token={token}"
component App:
  state token = "" persist
  state ran = ""
  mutation saved as shape string
    on failed(e):
      ran = \`\${ran}#\${token}@\${top(nav).name}\`
      written = some("new")
      send retry = save(token)
      send keyed = save(token) key="new"
  mutation fresh as shape string
  mutation written as shape string
  mutation retry as shape string
  mutation keyed as shape string parallel
  action start:
    token = "ann"
    nav = go(nav, "/")
    saved = some("old")
    written = some("old")
    retry = some("old")
    keyed = some("old")
  action saveBoth:
    send saved = save(token)
    send fresh = save(token)
  action leave:
    token = "bo"
    nav = reset(nav, "/login")
  view:
    column:
      button "Start" press=start
      button "Save" press=saveBoth
      button "Leave" press=leave
      text \`\${token}@\${top(nav).name}\` testId="who"
      text ran testId="ran"
      text \`\${saved ?? "-"}|\${failure(saved)?.code ?? "-"}|\${failure(fresh)?.code ?? "-"}\` testId="ended"
      text \`\${written ?? "-"}|\${retry ?? "-"}|\${keyed ?? "-"}|\${pending(retry)}|\${pending(keyed, "new")}\` testId="started"
      for id in ["local"] key=id:
        Child(id=id)
component Child(id: string):
  mutation local as shape string
  action mark:
    local = some(id)
  view:
    column:
      button "Mark" press=mark
      text (local ?? "-") testId="local"
`;
const kept=`routes nav:
  home "/"
  detail "/detail":
    when token != "" else redirect home
source order(token: string) -> string:
  origin serving
  url "/title"
  header "Authorization" "Bearer {token}"
  header "Idempotency-Key" "{operation}"
component App:
  state token = "ann"
  mutation bought as shape string
    keep 5m for token
  mutation witness as shape string
  action change:
    token = "bo"
  action buy:
    witness = some("sent")
    send bought = order(token)
  action leave:
    nav = reset(nav, "/")
  view:
    column:
      button "Change" press=change
      button "Buy" press=buy
      button "Leave" press=leave
      text (bought ?? "-") testId="answer"
      text (witness ?? "-") testId="witness"
`;
const servers={},asked=[],pairs=[],answers={'Bearer ann':['Oak']};
let root,browser,person,held,late;
beforeAll(async()=>{
  root=mkdtempSync(join(tmpdir(),'exact-reset-tabs-'));
  servers.plain=publish('plain',source('','/'));
  servers.guarded=publish('guarded',source('\n    when token != "" else redirect login','/login'));
  servers.session=publish('session',session);
  servers.own=publish('own',own(''));
  servers.ownGuarded=publish('ownGuarded',own('\n    when me.name != "" else redirect home'));
  servers.onlyGuard=publish('onlyGuard',onlyGuard);
  servers.keyed=publish('keyed',gated(true));
  servers.paged=publish('paged',gated(false));
  servers.launched=publish('launched',launched);
  servers.faded=publish('faded',faded,{web_routes:{client_shell:true,transition:'fade'}});
  servers.beating=publish('beating',beating,{web_routes:{client_shell:true,transition:'fade'}});
  servers.twice=publish('twice',twice);
  servers.refresh=publish('refresh',sends
    .replace('component App:', 'source list() -> string[]:\n  origin serving\n  url "/session"\ncomponent App:\n  resource rows = list()')
    .replace('queue then done','queue refreshes rows then done')
    .replace('action done:', 'action done(reply: string):')
    .replace('text token testId="token"', 'text rows.join("") testId="rows"\n      text token testId="token"'),{},['--dev']);
  servers.ending=publish('ending',ending);
  // A strict page cannot show Bo, because its share is not a number that a derive can hold.
  servers.refusing=publish('refusing',ending
    .replace('component App:',`component App:
  state zero = 0
  state strict = false
  derive share = strict && token == "bo" ? 1 / zero : 1`)
    .replace('  action leave:',`  action limit:
    strict = true
  action out:
    token = ""
    nav = reset(nav, "/login")
  action leave:`)
    .replace('      button "Leave"','      button "Strict" press=limit\n      button "Out" press=out\n      button "Leave"')
    .replace('      text ran ','      text share testId="share"\n      text ran '));
  servers.kept=publish('kept',kept);
  const cookie=JSON.parse(readFileSync(join(import.meta.dir,'auth-cookie/app.json'),'utf8'));
  servers.cookie=publish('cookie','type Account = { state: string, subject: string, error: string }\n'+kept
    .replace('component App:', 'component App:\n  resource account = exactAccount() as shape Account')
    .replace('keep 5m for token','keep 5m for account.subject')
    .replace('action change:', 'action change:\n    bought = none')
    .replace('      button "Change"', '      text account.subject testId="subject"\n      button "Change"'), cookie);
  servers.sends=publish('sends',sends);
  servers.tokens=publish('tokens',tokens);
  servers.reader=publish('reader',reader);
  servers.writer=publish('writer',writer);
  const pages=Array.from({length:7},(_,i)=>'page'+i);
  const views=['home','login',...pages].map(name=>
    '      if top(nav).name == "' + name + '":\n'+
    (name==='login'?'        text "Sign in"\n':'')+
    Array.from({length:48},(_,i)=>'        text "' + name + ' row ' + i + '"').join('\n')).join('\n');
  servers.split=publish('split',twice.replace('Home:', 'render=client').replace('Login\n',
    'render=client\n'+pages.map(name=>'  '+name+' "/'+name+'" render=client\n').join(''))
    .split('      outlet')[0]+views+'\n',{web_routes:{client_shell:true}});
  servers.ask=publish('ask',twice.replace('when token != "" else','when guard.join("") != "" else')
    .replace('component App:', 'source check() -> string[]:\n  origin serving\n  url "/pair?who=guard&token=yes"\ncomponent App:\n  resource guard = check()')
    .replace('when token != ""\n','when token != "" && top(nav).name == "home"\n')
    .replace('nav = reset(nav, "/")','nav = reset(nav, "/login")')
    .replace('      outlet','      text token testId="token"\n      outlet'));

  servers.themed=publish('themed',themed,{web_settings:{version:1,slots:{theme:{from:[{key:'old-theme'}]}}}});
  browser=await suiteBrowser('chromium',{needs:['bfcache'],ignoreDefaultArgs:['--disable-back-forward-cache']});
},120000);
afterAll(async()=>{
  await browser?.close();
  for(const server of Object.values(servers))server.stop(true);
  if(root)rmSync(root,{recursive:true,force:true});
});

function publish(name,source,manifest={},flags=[]){
  const app=join(root,name),out=app+'-site';
  mkdirSync(app);
  writeFileSync(join(app,'app.json'),JSON.stringify({name:'Rows',app:{id:'dev.exact.rows',name:'Rows'},...manifest}));
  writeFileSync(join(app,'app.contract'),source);
  const built=Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER),'--static-web','build',app,'--out',out,'--json',...flags]);
  expect(built.exitCode,built.stdout.toString().slice(0,1300)).toBe(0);
  writeFileSync(out+'.json',built.stdout);
  const serve=staticPublication(out);
  return Bun.serve({hostname:'127.0.0.1',port:0,fetch:async request=>{
    const {pathname,searchParams}=new URL(request.url);
    if(pathname==='/me'){
      const signedIn=!!person;
      await held?.promise;
      return Response.json({signedIn});
    }
    // The answer to this one never comes.
    if(searchParams.get('part')==='slow')return new Promise(()=>{});
    if(pathname==='/elsewhere')return new Response('<p>Elsewhere',{headers:{'Content-Type':'text/html'}});
    if(pathname==='/session'){
      const name=person;
      await late?.promise;
      if(searchParams.has('me'))return Response.json({name});
    }
    if(pathname==='/session')return person?Response.json([person]):new Response('',{status:503});
    if(pathname==='/auth/session')return Response.json({state:'signed-in',subject:'shop',error:''},
      {headers:{'Exact-Login':'x'.repeat(24),'Cache-Control':'no-store'}});
    if(pathname==='/thumb'||pathname==='/title'){
      const token=request.headers.get('Authorization');
      asked.push(pathname+' '+token);
      const headers={'Cache-Control':'max-age=600','Content-Type':pathname==='/thumb'?'image/png':'application/json'};
      if(request.headers.has('Exact-Login'))headers['Exact-Login']=request.headers.get('Exact-Login');
      return new Response(pathname==='/thumb'?png:JSON.stringify(token),{headers});
    }
    if(pathname==='/save'){
      const name=person;
      await late?.promise;
      return Response.json(name);
    }
    if(pathname==='/pair'){
      pairs.push([searchParams.get('who'),searchParams.get('token')].join());
      return Response.json([searchParams.get('token')]);
    }
    if(pathname==='/rows'){
      const rows=answers[request.headers.get('Authorization')];
      return rows?Response.json(rows):new Response('',{status:503});
    }
    let body=(await serve(pathname)).found.body;
    const [start,...rest]=Buffer.from(body).toString().split(/(?<=<script data-exact-route-requests>[^]*?<\/script>)/);
    // A slow document: its first requests are sent before the rest of it arrives.
    if(held&&rest.length)body=new ReadableStream({async start(stream){
      const write=text=>stream.enqueue(new TextEncoder().encode(text));
      write(start);
      await held?.promise;
      write(rest.join(''));
      stream.close();
    }});
    return new Response(body,
      {headers:{'Content-Type':/\.m?js$/.test(pathname)?'text/javascript':'text/html; charset=utf-8'}});
  }});
}
const press=(page,name)=>page.getByRole('button',{name,exact:true}).click();
const shows=(page,id,text)=>page.waitForFunction(([id,text])=>document.querySelector(`[data-testid="${id}"]`)?.textContent===text,[id,text]);

async function visit(page,server,path='/'){
  page.setDefaultTimeout(5000);
  await page.addInitScript(()=>{
    // Whether the browser took the page from its back/forward cache.
    addEventListener('pageshow',event=>{if(event.persisted)sessionStorage.kept=1;});
    // Chromium hands such a page the events that it missed. Safari and Firefox do not.
    addEventListener('pagehide',()=>{window.left=true;});
    addEventListener('storage',event=>{if(window.left)event.stopImmediatePropagation();});
  });
  await page.goto(new URL(path,server.url).href);
}

// How the first tab misses the moment without a token, and comes back.
const away={
  async busy(page){
    // Its events wait in a queue until it has time, and the storage then holds the last value.
    const busy=page.evaluate(()=>{for(const end=Date.now()+2500;Date.now()<end;);return Date.now();});
    await Bun.sleep(100);
    return async()=>expect(Date.now(),'the other tab was done first').toBeLessThan(await busy);
  },
  async 'in the back/forward cache'(page){
    await page.goto(new URL('/elsewhere',page.url()).href);
    return async()=>{
      await page.goBack({waitUntil:'commit'});
      await page.waitForFunction(()=>sessionStorage.kept);
    };
  },
};
for(const name of ['plain','guarded'])for(const [how,leave] of Object.entries(away))
  test(`${name}: a tab that was ${how} during a reset does not show the first person's rows to the next`,async()=>{
    const context=await browser.newContext();
    try{
      const [first,second]=[await context.newPage(),await context.newPage()];
      for(const page of [first,second])await visit(page,servers[name]);
      await press(first,'Ann');
      await shows(first,'rows','Oak');
      await shows(second,'token','ann');
      const back=await leave(first);
      await press(second,'Leave');
      await shows(second,'rows','');
      await press(second,'Bo');
      await shows(second,'token','bo');
      await back();
      await shows(first,'token','bo');
      await shows(first,'rows','');
    }finally{await context.close();}
  },30000);

for(const [how,leave] of Object.entries(away))
  test(`guarded: a tab that was ${how} leaves the next person's screen alone`,async()=>{
    const context=await browser.newContext();
    answers['Bearer bo']=['Fir'];
    try{
      const [first,second]=[await context.newPage(),await context.newPage()];
      for(const page of [first,second])await visit(page,servers.guarded);
      await press(first,'Ann');
      await shows(first,'rows','Oak');
      await shows(second,'rows','Oak');
      const back=await leave(first);
      await press(second,'Leave');
      await shows(second,'rows','');
      await press(second,'Bo');
      await shows(second,'rows','Fir');
      // What the first tab says while it catches up arrives before this.
      await second.evaluate(()=>{window.told=new Promise(done=>addEventListener('storage',event=>event.key==='done'&&done()));});
      await back();
      await shows(first,'token','bo');
      await first.evaluate(()=>localStorage.setItem('done','1'));
      await second.evaluate(()=>window.told);
      expect(new URL(second.url()).pathname).toBe('/');
      await second.reload();
      await shows(second,'rows','Fir');
    }finally{
      delete answers['Bearer bo'];
      await context.close();
    }
  },30000);

test('a page from the back/forward cache stays if no tab called reset',async()=>{
  const context=await browser.newContext();
  try{
    const page=await context.newPage();
    await visit(page,servers.plain);
    await press(page,'Ann');
    await shows(page,'rows','Oak');
    await page.evaluate(()=>window.same=true);
    await (await away['in the back/forward cache'](page))();
    expect(await page.evaluate(()=>window.same)).toBe(true);
    await shows(page,'rows','Oak');
  }finally{await context.close();}
});

for(const [how,leave] of Object.entries({...away,awake:async()=>async()=>{}}))
  test(`a session in a cookie: a tab that was ${how} drops the rows of every kind of resource`,async()=>{
    const context=await browser.newContext();
    person='Oak';
    try{
      const [first,second]=[await context.newPage(),await context.newPage()];
      for(const page of [first,second])await visit(page,servers.session);
      for(const [id,text] of [['plain','Oak'],['each','Oak; Oak'],['paged','Oak']])await shows(first,id,text);
      const back=await leave(first);
      person=null;
      await press(second,'Leave');
      await back();
      for(const [id,text] of [['plain',''],['each','; '],['paged','']])await shows(first,id,text);
      person='Fir';
      await first.evaluate(()=>{window.left=false;});
      await press(second,'Leave');
      for(const [id,text] of [['plain','Fir'],['each','Fir; Fir'],['paged','Fir']])await shows(first,id,text);
    }finally{await context.close();}
  },30000);

test('the same person signs in again: the token is the same, and the rows are asked for again',async()=>{
  const context=await browser.newContext();
  try{
    const [first,second]=[await context.newPage(),await context.newPage()];
    for(const page of [first,second])await visit(page,servers.plain);
    await press(first,'Ann');
    await shows(first,'rows','Oak');
    await shows(second,'rows','Oak');
    const back=await away.busy(first);
    answers['Bearer ann']=['Elm'];
    await press(second,'Leave');
    await press(second,'Ann');
    await back();
    await shows(first,'rows','Elm');
  }finally{
    answers['Bearer ann']=['Oak'];
    await context.close();
  }
},30000);

test('an answer that comes while a fade waits to start is not shown to the next person',async()=>{
  const context=await browser.newContext();
  person='Oak';
  late=Promise.withResolvers();
  try{
    const page=await context.newPage();
    // The browser never gets to the next frame, so only the answer can start the change.
    await page.addInitScript(()=>{
      document.startViewTransition=()=>({types:new Set(),ready:Promise.resolve(),finished:new Promise(()=>{}),skipTransition(){}});
    });
    await page.emulateMedia({reducedMotion:'no-preference'});
    const asked=page.waitForRequest(/who=ann/);
    await visit(page,servers.faded);
    await asked;
    await press(page,'Switch');
    await page.route('**/session?who=bo',route=>route.fulfill({json:['Fir']}));
    late.resolve();
    await shows(page,'rows','Fir');
  }finally{
    late.resolve();
    late=undefined;
    await context.close();
  }
});

for(const [what,names] of [['switches to another person',['Bo']],['signs out and in at once',['Leave','Ann']]])
  test(`a tab takes all the values together when another ${what}`,async()=>{
    const context=await browser.newContext();
    pairs.length=0;
    try{
      const [first,second]=[await context.newPage(),await context.newPage()];
      for(const page of [first,second])await visit(page,servers.twice);
      await press(first,'Ann');
      for(const page of [first,second])await shows(page,'rows','ann');
      await second.evaluate(names=>{
        for(const name of names)[...document.querySelectorAll('button')].find(button=>button.textContent===name).click();
      },names);
      const last=names.at(-1).toLowerCase();
      await first.waitForFunction(token=>Object.keys(localStorage).some(key=>key.endsWith(':token')&&localStorage[key]===JSON.stringify(token)),last);
      for(const page of [second,first])await shows(page,'rows',last);
      expect(pairs.filter(pair=>!['ann,ann','bo,bo'].includes(pair))).toEqual([]);
    }finally{await context.close();}
  },30000);

test('a sign-out clears the old view while the script of the next one loads',async()=>{
  const context=await browser.newContext(),resume=Promise.withResolvers();
  try{
    const [first,second]=[await context.newPage(),await context.newPage()];
    await visit(second,servers.split,'/login');
    await press(second,'Ann');
    await shows(second,'rows','ann');
    await visit(first,servers.split);
    await shows(first,'rows','ann');
    const held=Promise.withResolvers();
    await first.route('**/regions/**',async route=>{
      const response=await route.fetch();
      if((await response.text()).includes('Sign in')){
        held.resolve();
        await resume.promise;
      }
      await route.fulfill({response});
    });
    await press(second,'Leave');
    await held.promise;
    expect(await first.getByTestId('rows').textContent()).toBe('');
    resume.resolve();
    await first.getByText('Sign in',{exact:true}).waitFor();
  }finally{resume.resolve();await context.close();}
},15000);

test('a broadcast alone switches people when storage fails and then lags behind',async()=>{
  const context=await browser.newContext();
  try{
    const [first,second]=[await context.newPage(),await context.newPage()];
    for(const page of [first,second])await visit(page,servers.twice);
    await press(first,'Ann');
    for(const page of [first,second])await shows(page,'rows','ann');
    await first.evaluate(()=>{
      window.left=true;
      const read=Storage.prototype.getItem,old={...localStorage};
      let attempts=0;
      Storage.prototype.getItem=function(key){
        if(key.startsWith('exact:af:')){
          if(++attempts===1)throw Error('Storage is busy');
          if(attempts===3)Storage.prototype.getItem=read;
        }
        return attempts<3&&this===localStorage?old[key]??null:read.call(this,key);
      };
    });
    await press(second,'Bo');
    await shows(first,'rows','bo');
    // If the store stays unavailable, the tab must not ask again with Bo's token.
    await first.evaluate(()=>{
      const read=Storage.prototype.getItem;
      Storage.prototype.getItem=function(key){
        if(this===localStorage)throw Error('Storage is unavailable');
        return read.call(this,key);
      };
    });
    await press(second,'Ann');
    await first.getByText('Sign in',{exact:true}).waitFor();
    await shows(first,'rows','');
    await second.reload();
    await shows(second,'rows','ann');
  }finally{await context.close();}
},15000);

test('a guard that must ask again sends no request for the old page with the new token',async()=>{
  const context=await browser.newContext();
  try{
    const [first,second]=[await context.newPage(),await context.newPage()];
    await visit(second,servers.ask,'/login');
    await press(second,'Ann');
    await shows(second,'token','ann');
    await visit(first,servers.ask);
    await shows(first,'rows','ann');
    await first.evaluate(()=>{
      window.left=true;
      const send=window.fetch;
      window.asked=[];
      window.fetch=(url,...args)=>{
        if(String(url).includes('token=bo'))window.asked.push(String(url));
        return send(url,...args);
      };
    });
    await press(second,'Bo');
    await shows(first,'token','bo');
    expect(await first.evaluate(()=>window.asked)).toEqual([]);
    expect(new URL(first.url()).pathname).toBe('/login');
  }finally{await context.close();}
},15000);

test('an unrelated storage event reads no settings and an abandoned save expires',async()=>{
  const context=await browser.newContext();
  try{
    const page=await context.newPage();
    await visit(page,servers.plain);
    await press(page,'Ann');
    await shows(page,'rows','Oak');
    const reads=await page.evaluate(()=>{
      const read=Storage.prototype.getItem,seen=[];
      Storage.prototype.getItem=function(key){seen.push(key);return read.call(this,key);};
      const change=key=>dispatchEvent(new StorageEvent('storage',{storageArea:localStorage,key,newValue:localStorage[key]}));
      const reset=document.documentElement.outerHTML.match(/exact:af:[\w-]+/)[0];
      change('unrelated');
      change('exact:saves:'+reset);
      Storage.prototype.getItem=read;
      const key=Object.keys(localStorage).find(k=>k.endsWith(':token'));
      localStorage.setItem('exact:saves:'+reset,Date.now());
      localStorage.setItem(key,'"bo"');
      change(key);
      return seen;
    });
    expect(reads).toEqual([]);
    await shows(page,'token','bo');
  }finally{await context.close();}
},15000);

test('a refusal after writing history keeps the saved values and the last reset',async()=>{
  const context=await browser.newContext();
  try{
    const page=await context.newPage();
    await visit(page,servers.twice);
    await press(page,'Ann');
    await shows(page,'rows','ann');
    const saved=await page.evaluate(()=>{
      const before={...localStorage};
      let refused=false;
      window.scrollTo=()=>{refused=true;throw Error('Scroll refused');};
      [...document.querySelectorAll('button')].find(button=>button.textContent==='Forget').click();
      return {refused,before,after:{...localStorage}};
    });
    expect(saved.refused).toBe(true);
    expect(saved.after).toEqual(saved.before);
  }finally{await context.close();}
},15000);

test('a tab forgets the values when another forgets them and signs out',async()=>{
  const context=await browser.newContext();
  try{
    const [first,second]=[await context.newPage(),await context.newPage()];
    for(const page of [first,second])await visit(page,servers.twice);
    await press(first,'Ann');
    for(const page of [first,second])await shows(page,'rows','ann');
    // The first tab hears of each step of the sign-out before the next one.
    await second.evaluate(()=>{
      window.removed=[];
      for(const name of ['setItem','removeItem']){
        const step=Storage.prototype[name];
        Storage.prototype[name]=function(...args){
          if(name==='removeItem'&&args[0].startsWith('exact:persist:'))window.removed.push(args[0]);
          for(const end=Date.now()+40;Date.now()<end;);
          return step.apply(this,args);
        };
      }
    });
    await press(second,'Forget');
    expect(await second.evaluate(()=>window.removed.length)).toBe(2);
    for(const page of [second,first]){
      await shows(page,'rows','');
      await page.getByText('Sign in').waitFor();
    }
  }finally{await context.close();}
},30000);

test('a tab that could not show a saved value stores the same value when its own person sets it',async()=>{
  const context=await browser.newContext();
  try{
    const [first,second]=[await context.newPage(),await context.newPage()];
    for(const page of [first,second])await visit(page,servers.plain);
    await press(second,'Ann');
    await shows(first,'token','ann');
    await first.evaluate(()=>{
      const text=Object.getOwnPropertyDescriptor(Node.prototype,'textContent');
      window.refusals=0;
      Object.defineProperty(Node.prototype,'textContent',{...text,set(){
        window.refusals++;
        throw Error('The page refuses the turn');
      }});
      window.allow=()=>Object.defineProperty(Node.prototype,'textContent',text);
      window.back=new Promise(done=>addEventListener('storage',event=>event.newValue==='"ann"'&&done()));
    });
    await press(second,'Bo');
    await first.waitForFunction(()=>window.refusals);
    await press(second,'Ann');
    await first.evaluate(()=>window.back.then(window.allow));
    await press(first,'Bo');
    await shows(second,'token','bo');
  }finally{await context.close();}
},30000);

test('a frame timer of the last person does not run after a switch that waited for a fade',async()=>{
  const context=await browser.newContext();
  try{
    const page=await context.newPage();
    await page.emulateMedia({reducedMotion:'no-preference'});
    await visit(page,servers.beating);
    await shows(page,'seen','ann');
    const seen=await page.evaluate(async()=>{
      // The browser never takes its picture, so only the frame can start the change.
      document.startViewTransition=()=>({types:new Set(),ready:Promise.resolve(),finished:new Promise(()=>{}),skipTransition(){}});
      const text=id=>document.querySelector(`[data-testid="${id}"]`).textContent;
      [...document.querySelectorAll('button')].find(button=>button.textContent==='Switch').click();
      const waits=text('who');
      while(text('who')!=='bo')await new Promise(requestAnimationFrame);
      return [waits,text('seen')];
    });
    expect(seen).toEqual(['ann','ann']);
  }finally{await context.close();}
},30000);

test('an app inside another page signs in and out',async()=>{
  const context=await browser.newContext(),out=join(root,'inside');
  const built=Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER),'--static-web','build',join(root,'twice'),'--out',out,'--json','--embed']);
  expect(built.exitCode,built.stdout.toString().slice(0,1300)).toBe(0);
  try{
    const page=await context.newPage();
    await page.route('**/inside.js',route=>route.fulfill({path:join(out,'index.js')}));
    await page.route(servers.twice.url.href,route=>route.fulfill({contentType:'text/html',
      body:'<div id="host"></div><script type="module">import {mount} from "/inside.js";mount(document.getElementById("host"),{shadow:false});</script>'}));
    await visit(page,servers.twice);
    await page.getByText('Sign in').waitFor();
    await press(page,'Ann');
    await shows(page,'rows','ann');
    await press(page,'Leave');
    await shows(page,'rows','');
  }finally{await context.close();}
},30000);

// A browser promises no order between the two events, and a page can paint between them.
for(const last of ['token','reset'])
  test(`the event of the ${last} comes last: the rows are gone after both`,async()=>{
    const context=await browser.newContext();
    try{
      const page=await context.newPage();
      await visit(page,servers.plain);
      await press(page,'Ann');
      await shows(page,'rows','Oak');
      await page.evaluate(last=>{
        const changes=[];
        for(const [name,value] of [['token','"bo"'],['reset',JSON.stringify({g:String(Date.now()+1)})]]){
          const key=Object.keys(localStorage).find(key=>name==='token'?key.endsWith(':token'):key.startsWith('exact:af:'))??document.documentElement.outerHTML.match(/exact:af:[\w-]+/)[0];
          const oldValue=localStorage.getItem(key);
          localStorage.setItem(key,value);
          changes[name===last?1:0]=new StorageEvent('storage',{key,oldValue,newValue:value,storageArea:localStorage});
        }
        for(const event of changes)dispatchEvent(event);
      },last);
      await shows(page,'token','bo');
      expect(await page.getByTestId('rows').textContent()).toBe('');
    }finally{await context.close();}
  },30000);

for(const name of ['keyed','paged'])
  test(`${name}: a resource whose gate closes with the session keeps nothing of the last person`,async()=>{
    const context=await browser.newContext();
    person='Oak';
    try{
      const [first,second]=[await context.newPage(),await context.newPage()];
      await visit(first,servers[name]);
      const states=me=>[['me',me],['current','current'],['slow',me==='in'?'waits':'idle'],...name==='paged'?[['paged',me==='in'?'Oak':'']]:[]];
      for(const [id,text] of states('in'))await shows(first,id,text);
      await visit(second,servers[name]);
      await shows(second,'me','in');
      person=null;
      held=Promise.withResolvers();
      await press(second,'Leave');
      await shows(first,'me','out');
      // The next answer for the session is on its way.
      const seen=await first.evaluate(()=>Object.fromEntries(['current','slow','paged'].map(id=>[id,document.querySelector(`[data-testid="${id}"]`)?.textContent])));
      expect(seen).toEqual({current:'stale',slow:'idle',paged:name==='paged'?'':undefined});
      held.resolve();
      held=undefined;
      for(const [id,text] of states('out'))await shows(first,id,text);
    }finally{
      held?.resolve();
      held=undefined;
      await context.close();
    }
  },30000);

test('a setting read from an older key stays',async()=>{
  const context=await browser.newContext();
  person='Oak';
  try{
    await context.addInitScript(()=>localStorage.setItem('old-theme','"dark"'));
    const [first,second]=[await context.newPage(),await context.newPage()];
    for(const page of [first,second]){
      await visit(page,servers.themed);
      await shows(page,'theme','dark');
      await shows(page,'plain','Oak');
    }
    person='Fir';
    await press(second,'Leave');
    await shows(first,'plain','Fir');
    expect(await first.getByTestId('theme').textContent()).toBe('dark');
  }finally{await context.close();}
},30000);

test('a page that another tab signs out while it loads does not start from the old answers',async()=>{
  const context=await browser.newContext();
  person='Oak';
  try{
    const [first,second]=[await context.newPage(),await context.newPage()];
    await visit(second,servers.launched,'/items/7');
    await shows(second,'plain','Oak');
    held=Promise.withResolvers();
    const early=first.waitForResponse(response=>response.url().includes('/session'));
    const loaded=visit(first,servers.launched,'/items/7');
    expect(await (await early).json()).toEqual(['Oak']);
    expect(await first.evaluate(()=>!!document.body.exactLaunchScript),'the page has not started').toBe(true);
    await press(second,'Leave');
    await first.waitForFunction(()=>Object.keys(localStorage).some(key=>key.startsWith('exact:af:')));
    person='Fir';
    held.resolve();
    await loaded;
    await shows(first,'plain','Fir');
  }finally{
    held?.resolve();
    held=undefined;
    await context.close();
  }
},30000);

for(const name of ['own','ownGuarded']){
  test(`${name}: the tab that resets shows no answer from before it while the next ones are on their way`,async()=>{
    const context=await browser.newContext();
    person='Oak';
    try{
      const page=await context.newPage();
      await visit(page,servers[name]);
      await shows(page,'all','Oak|Oak|Oak|Oak,Oak|Oak');
      late=Promise.withResolvers();
      // For the same person the last answer stays until the next one.
      const seen=label=>page.getByRole('button',{name:label,exact:true}).evaluate(button=>{
        button.click();
        return ['all','flags'].map(id=>document.querySelector(`[data-testid="${id}"]`).textContent);
      });
      expect(await seen('Search')).toEqual(['Oak|Oak|Oak|Oak,Oak|Oak','false true true false']);
      person='Fir';
      expect(await seen('Switch')).toEqual(['|||,|','false true false true']);
      late.resolve();
      await shows(page,'all','Fir|Fir|Fir|Fir,Fir|Fir');
      await shows(page,'flags','true false true false');
    }finally{
      late?.resolve();
      late=undefined;
      await context.close();
    }
  },30000);

  test(`${name}: a field that takes the reset back keeps the answers`,async()=>{
    const context=await browser.newContext();
    person='Oak';
    try{
      const page=await context.newPage();
      await visit(page,servers[name]);
      await shows(page,'all','Oak|Oak|Oak|Oak,Oak|Oak');
      await press(page,'Arm');
      await page.getByLabel('Draft').focus();
      late=Promise.withResolvers();
      person='Fir';
      const seen=await page.getByRole('button',{name:'Switch'}).evaluate(button=>{
        button.click();
        return ['all','flags'].map(id=>document.querySelector(`[data-testid="${id}"]`).textContent);
      });
      expect(seen).toEqual(['Oak|Oak|Oak|Oak,Oak|Oak','true false true false']);
      late.resolve();
    }finally{
      late?.resolve();
      late=undefined;
      await context.close();
    }
  },30000);
}

test('a field that takes the reset back keeps the answer of a guard that is the only reader',async()=>{
  const context=await browser.newContext();
  person='Oak';
  try{
    const page=await context.newPage();
    await visit(page,servers.onlyGuard);
    await shows(page,'all','Oak');
    await page.getByLabel('Draft').focus();
    late=Promise.withResolvers();
    const seen=await page.getByRole('button',{name:'Switch'}).evaluate(button=>{
      button.click();
      return document.querySelector('[data-testid="all"]').textContent;
    });
    expect(seen).toBe('Oak');
  }finally{
    late?.resolve();
    late=undefined;
    await context.close();
  }
},30000);

test('a tab ends its sends and drops their answers when another tab changes the person',async()=>{
  const context=await browser.newContext();
  person='Oak';
  try{
    const [first,second]=[await context.newPage(),await context.newPage()];
    for(const page of [first,second])await visit(page,servers.sends,'/login');
    await press(second,'Ann');
    await shows(first,'token','ann');
    await press(first,'Check');
    await shows(first,'sends','none|Oak||');
    late=Promise.withResolvers();
    const sent=first.waitForRequest(request=>request.url().endsWith('/save'));
    await press(first,'Save');
    await press(first,'Save');
    await sent;
    await shows(first,'pending','waits');
    await press(second,'Bo');
    await shows(first,'token','bo');
    await shows(first,'sends','none|none|| unknown offline');
    await shows(first,'pending','idle');
    late.resolve();
    person='Fir';
    // The next send is the next person's. An earlier answer would have come before its own.
    await press(first,'Save');
    await shows(first,'sends','Fir|none|bo saved| unknown offline');
  }finally{
    late?.resolve();
    late=undefined;
    await context.close();
  }
},30000);

test('an answer that the browser keeps for one token is not given to the next',async()=>{
  asked.length=0;
  const context=await browser.newContext();
  try{
    const page=await context.newPage();
    await visit(page,servers.tokens);
    for(const [name,token] of [['Ann','Bearer ann'],['Bo','Bearer bo']]){
      await press(page,name);
      await shows(page,'widths','16');
      await page.waitForFunction(()=>document.querySelector('[data-testid="titles"]').textContent);
      expect(await page.getByTestId('titles').textContent()).toBe(token);
      await press(page,'Leave');
      await shows(page,'titles','');
    }
    expect(asked.toSorted()).toEqual(['/thumb Bearer ann','/thumb Bearer bo','/title Bearer ann','/title Bearer bo']);
  }finally{await context.close();}
},30000);

test('only an app that reads with a token leaves the cache of the browser',async()=>{
  asked.length=0;
  const context=await browser.newContext();
  try{
    for(let i=0;i<2;i++){
      const page=await context.newPage();
      await visit(page,servers.reader);
      await shows(page,'name','Bearer ann');
    }
    expect(asked).toEqual(['/title Bearer ann','/title Bearer ann']);
    const script=name=>readFileSync(join(root,name+'-site/index.html'),'utf8');
    expect(['reader','writer'].map(name=>script(name).includes("'no-store'"))).toEqual([true,false]);
  }finally{await context.close();}
},30000);

// Saves as Ann in the first page, whose answers wait, and returns the tokens of all its saves.
async function saving(first){
  await press(first,'Start');
  await shows(first,'who','ann@home');
  person='Oak';
  late=Promise.withResolvers();
  const tokens=[];
  first.on('request',request=>{
    const url=new URL(request.url());
    if(url.pathname==='/save')tokens.push(url.searchParams.get('token'));
  });
  const sent=first.waitForRequest(()=>tokens.length===2);
  await press(first,'Save');
  await sent;
  return tokens;
}

// Settles when the page hears of the next reset over the channel.
const hears=page=>page.evaluate(()=>{
  const key=Object.keys(localStorage).find(k=>k.startsWith('exact:af:'));
  window.heard=new Promise(resolve=>{
    const channel=new BroadcastChannel(key);
    channel.onmessage=()=>{channel.close();resolve();};
  });
});

for(const storage of ['available','blocked','stale','late','full','partial']){
  test(`a reset over the channel ends old sends before their handlers run with storage ${storage}`,async()=>{
    const context=await browser.newContext();
    try{
      const first=await context.newPage(),second=await context.newPage();
      await first.addInitScript(storage=>{
        if(storage!=='partial')addEventListener('storage',event=>event.stopImmediatePropagation());
        if(storage==='blocked')Object.defineProperty(window,'localStorage',{get(){throw Error('blocked');}});
        if(storage==='stale'||storage==='late'){
          const get=Storage.prototype.getItem;
          Storage.prototype.getItem=function(key){
            const value=get.call(this,key);
            if(!value||!key.startsWith('exact:af:'))return value;
            if(storage==='late')Storage.prototype.getItem=get;
            return null;
          };
        }
      },storage);
      for(const page of [first,second])await visit(page,servers.ending,'/login');
      const tokens=await saving(first);
      await press(first,'Mark');
      await shows(first,'ended','old|-|-');
      await shows(first,'started','old|old|old|false|false');
      await shows(first,'local','local');
      if(storage==='full'||storage==='partial')await second.evaluate(storage=>{
        const set=Storage.prototype.setItem;
        Storage.prototype.setItem=function(key,value){
          if(this===localStorage&&(storage==='full'||value==='"bo"'))throw new DOMException('full','QuotaExceededError');
          return set.call(this,key,value);
        };
      },storage);
      person='Fir';
      await press(second,'Leave');
      await first.waitForFunction(()=>document.querySelector('[data-testid="ran"]').textContent);
      const state=await Promise.all(['ran','ended','started','local'].map(id=>first.getByTestId(id).textContent()));
      const next=storage==='available'||storage==='late'?'bo':'';
      expect(state).toEqual([`#${next}@login`,'-|unknown|unknown','new|-|-|true|true','local']);
      late.resolve();
      await shows(first,'started','new|Fir|Fir|false|false');
      expect(tokens).toEqual(['ann','ann',next,next]);
      await shows(first,'who',next+'@login');
    }finally{
      late?.resolve();
      late=undefined;
      await context.close();
    }
  },30000);
}

test('a kept GET keeps its answer across a sibling reset but asks again with another token',async()=>{
  const context=await browser.newContext();
  asked.length=0;
  try{
    const first=await context.newPage(),second=await context.newPage();
    for(const page of [first,second])await visit(page,servers.kept);
    await press(first,'Buy');
    await shows(first,'answer','Bearer ann');
    await shows(first,'witness','sent');
    await press(second,'Leave');
    await shows(first,'witness','-');
    expect(await first.getByTestId('answer').textContent()).toBe('Bearer ann');
    await press(first,'Change');
    await shows(first,'answer','-');
    await press(first,'Buy');
    await first.waitForFunction(()=>document.querySelector('[data-testid="answer"]').textContent!=='-');
    expect(await first.getByTestId('answer').textContent()).toBe('Bearer bo');
    expect(asked).toEqual(['/title Bearer ann','/title Bearer bo']);
  }finally{await context.close();}
},30000);

test('a reset drops a reply still waiting for its handler and refreshes after the last writer',async()=>{
  const context=await browser.newContext();
  person='Oak';
  try{
    const first=await context.newPage(),second=await context.newPage();
    for(const page of [first,second])await visit(page,servers.refresh,'/login');
    await press(second,'Ann');
    await shows(first,'token','ann');
    await shows(first,'rows','Oak');
    await first.evaluate(()=>{document.body.exact.deferLanding=true;});
    await press(first,'Save');
    await shows(first,'sends','Oak|none||');
    await shows(first,'rows','Oak');
    await press(first,'Save');
    await shows(first,'pending','waits');
    person='Fir';
    await press(second,'Bo');
    await shows(first,'token','bo');
    await first.evaluate(()=>{document.body.exact.deferLanding=false;});
    await shows(first,'rows','Fir');
    await shows(first,'pending','idle');
    await first.waitForFunction(()=>document.querySelector('[data-testid="sends"]').textContent.includes('offline'));
    expect(await first.getByTestId('sends').textContent()).toBe('none|none|| offline');
  }finally{await context.close();}
},30000);

test('the channel alone drops answers even when their requests have no arguments',async()=>{
  const context=await browser.newContext();
  person='Oak';
  try{
    const first=await context.newPage(),second=await context.newPage();
    await first.addInitScript(()=>{
      addEventListener('storage',event=>event.stopImmediatePropagation());
      Object.defineProperty(window,'localStorage',{get(){throw Error('blocked');}});
    });
    for(const page of [first,second])await visit(page,servers.refresh,'/login');
    await shows(first,'rows','Oak');
    person='Fir';
    await press(second,'Bo');
    await shows(first,'rows','Fir');
    await shows(first,'token','');
  }finally{await context.close();}
},30000);

test('a tab still hears a saved value if the writer left a reset unfinished',async()=>{
  const context=await browser.newContext();
  try{
    const first=await context.newPage(),second=await context.newPage();
    for(const page of [first,second])await visit(page,servers.sends,'/login');
    await press(second,'Ann');
    await shows(first,'token','ann');
    await second.evaluate(()=>{
      const keys=Object.keys(localStorage);
      localStorage.setItem('exact:saves:'+keys.find(key=>key.startsWith('exact:af:')),Date.now());
      localStorage.setItem(keys.find(key=>localStorage.getItem(key)==='"ann"'),'"bo"');
    });
    await shows(first,'token','bo');
  }finally{await context.close();}
},30000);

test('a kept GET with its own Authorization header bypasses the cache in a cookie session',async()=>{
  const context=await browser.newContext();
  asked.length=0;
  try{
    const page=await context.newPage();
    await visit(page,servers.cookie);
    await shows(page,'subject','shop');
    await press(page,'Buy');
    await shows(page,'answer','Bearer ann');
    await press(page,'Change');
    await shows(page,'answer','-');
    await press(page,'Buy');
    await page.waitForFunction(()=>document.querySelector('[data-testid="answer"]').textContent!=='-');
    expect(await page.getByTestId('answer').textContent()).toBe('Bearer bo');
    expect(asked).toEqual(['/title Bearer ann','/title Bearer bo']);
  }finally{await context.close();}
},30000);

test('a reply arriving between the broadcast and the saved login cannot run its handler',async()=>{
  const context=await browser.newContext();
  person='Oak';
  try{
    const first=await context.newPage(),second=await context.newPage();
    for(const page of [first,second])await visit(page,servers.sends,'/login');
    await press(first,'Ann');
    await shows(second,'token','ann');
    await hears(first);
    await first.evaluate(()=>{
      window.left=true;
      const old={...localStorage},get=Storage.prototype.getItem;
      Storage.prototype.getItem=function(k){return this===localStorage?old[k]??null:get.call(this,k);};
    });
    late=Promise.withResolvers();
    const sent=first.waitForRequest(request=>request.url().endsWith('/save'));
    await press(first,'Save');
    await sent;
    await press(second,'Bo');
    await first.evaluate(()=>window.heard);
    late.resolve();
    await first.waitForFunction(()=>/saved|unknown/.test(document.querySelector('[data-testid="sends"]').textContent));
    expect(await first.getByTestId('sends').textContent()).toBe('none|none|| unknown');
    await shows(second,'sends','none|none||');
  }finally{
    late?.resolve();
    late=undefined;
    await context.close();
  }
},30000);

test('a second reset keeps the failures whose handlers have not run',async()=>{
  const context=await browser.newContext();
  try{
    const first=await context.newPage(),second=await context.newPage();
    for(const page of [first,second])await visit(page,servers.refresh,'/login');
    await press(second,'Ann');
    await shows(first,'token','ann');
    late=Promise.withResolvers();
    await press(first,'Save');
    await press(first,'Save');
    await shows(first,'pending','waits');
    await first.evaluate(()=>{document.body.exact.deferLanding=true;});
    for(const name of ['Bo','Ann']){
      await press(second,name);
      await shows(first,'token',name.toLowerCase());
    }
    await first.evaluate(()=>{document.body.exact.deferLanding=false;});
    await shows(first,'sends','none|none|| unknown offline');
  }finally{
    late?.resolve();
    late=undefined;
    await context.close();
  }
},30000);

test('sends that a broadcast ended fail in a reset of this tab that comes before the saved login',async()=>{
  const context=await browser.newContext();
  try{
    const first=await context.newPage(),second=await context.newPage();
    await first.addInitScript(()=>{
      addEventListener('storage',event=>event.stopImmediatePropagation());
      const get=Storage.prototype.getItem;
      Storage.prototype.getItem=function(key){return window.lags&&key.startsWith('exact:af:')?null:get.call(this,key);};
    });
    for(const page of [first,second])await visit(page,servers.ending,'/login');
    // Its first reset leaves the key of the channel in the storage.
    await press(first,'Leave');
    const tokens=await saving(first);
    await hears(first);
    await first.evaluate(()=>{window.lags=true;});
    await press(second,'Leave');
    await first.evaluate(()=>window.heard);
    await press(first,'Leave');
    await shows(first,'ran','#bo@login');
    late.resolve();
    await shows(first,'started','new|Oak|Oak|false|false');
    expect(tokens).toEqual(['ann','ann','bo','bo']);
  }finally{
    late?.resolve();
    late=undefined;
    await context.close();
  }
},30000);

test('a refused reset turn leaves the failures of the old sends to the next reset',async()=>{
  const context=await browser.newContext();
  try{
    const first=await context.newPage(),second=await context.newPage();
    for(const page of [first,second])await visit(page,servers.refusing,'/login');
    const tokens=await saving(first);
    await press(first,'Strict');
    const ended=first.waitForEvent('requestfailed');
    await press(second,'Leave');
    await ended;
    // The next turn of this page would run a handler that is due.
    await press(first,'Mark');
    await shows(first,'local','local');
    await first.evaluate(()=>new Promise(resolve=>setTimeout(resolve,20)));
    expect(await first.getByTestId('who').textContent()).toBe('ann@home');
    expect(await first.getByTestId('ran').textContent()).toBe('');
    expect(tokens).toEqual(['ann','ann']);
    await press(second,'Out');
    await shows(first,'ran','#@login');
    late.resolve();
    await shows(first,'started','new|Oak|Oak|false|false');
    expect(tokens).toEqual(['ann','ann','','']);
  }finally{
    late?.resolve();
    late=undefined;
    await context.close();
  }
},30000);
