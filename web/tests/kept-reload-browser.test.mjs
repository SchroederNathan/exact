import assert from 'node:assert/strict';
import {afterAll, beforeAll, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {createServer} from 'node:http';
import {suiteBrowser} from '../../tools/browser/launch.mjs';

// Real pages over the shipped adapter, and a server that records each request and each end that a page was told.
const source = name => readFileSync(new URL('../src/' + name, import.meta.url), 'utf8');
const files = {'/kept.js': source('kept.js'), '/kept-adapter.js': source('kept-adapter.js')};
const runs = Number(process.env.EXACT_KEPT_RELOAD_RUNS ?? 24);
const first = Number(process.env.EXACT_KEPT_RELOAD_SEED ?? 1);
const engines = (process.env.EXACT_KEPT_RELOAD_BROWSERS ?? 'chromium,firefox,webkit').split(',');
const worlds = new Map();
let server, origin;

const page = (app, queue) => `<!doctype html><script type="module">
import {KeptAdapter,operationId} from '/kept-adapter.js';
import {Machine} from '/kept.js';
// Without \`queue\`, a press while another operation is open is that operation. A preview passes 0 and decides nothing.
const step=Machine.prototype.step;
Machine.prototype.step=function(input,random){
  const effects=step.call(this,input,random),id=input.record?.id;
  if(random&&input.type==='Send'&&this.ops.length&&!this.ops.some(o=>o.record.id===id))navigator.sendBeacon('/joined/'+this.ops.at(-1).record.id+'/'+id+'?app=${app}');
  return effects;
};
const adapter=window.adapter=new KeptAdapter({app:'${app}',names:['saved'],owner:'',
  changed(){},
  tell(record,outcome){return fetch('/told/'+outcome.type+'/'+record.id+'?app=${app}',{method:'POST'}).then(()=>{});},
  validate(record,value){if(value?.id!==record.id)throw Error('shape');},
  failure:()=>({code:'refused',message:'',reason:''}),
  fetch:(request,controller)=>fetch(request.url,{method:'POST',headers:request.headers,signal:controller.signal})
});
window.press=()=>{
  // A page ignores a press while it tells an end.
  const ignored=${!queue}&&adapter.tells.size>0;
  const now=Date.now(),id=operationId(now),request={url:'/save/'+id+'?app=${app}',headers:{'Idempotency-Key':id}};
  adapter.submit({type:'Send',queue:${queue},record:{id,mutation:'saved',owner:'',place:0,since:now,send_until:now+300000,
    close_until:now+2592000000,request:JSON.stringify(request),closing:null,phase:'Send',may_have:false,attempts:0,refusal:null,answer:null,seen:false}});
  return ignored?null:id;
};
</script>`;

beforeAll(async () => {
  server = createServer((req, res) => {
    const url = new URL(req.url, 'http://site'), world = worlds.get(url.searchParams.get('app'));
    if (files[url.pathname]) return void res.writeHead(200, {'content-type': 'text/javascript'}).end(files[url.pathname]);
    if (!world) return void res.writeHead(204).end();
    const [, kind, other, id = other] = url.pathname.split('/').map(decodeURIComponent);
    if (kind === 'joined') { world.joined.set(id, other); return void res.writeHead(204).end(); }
    if (url.pathname.startsWith('/told/')) {
      if (!url.pathname.startsWith('/told/Done/')) world.refused.push(id);
      world.told.add(id);
      return void res.end();
    }
    if (url.pathname.startsWith('/save/')) {
      if (world.told.has(id)) world.again.push(id);
      return void setTimeout(() => res.writeHead(200, {'content-type': 'application/json'}).end(JSON.stringify({id})), world.latency);
    }
    res.writeHead(200, {'content-type': 'text/html'}).end(page(url.searchParams.get('app'), world.queue));
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  origin = 'http://127.0.0.1:' + server.address().port;
});
afterAll(() => server?.close());

const nap = ms => new Promise(done => setTimeout(done, ms));

async function world(engine, {queue = true, latency = 20, init}, run) {
  const app = crypto.randomUUID(), state = {queue, latency, told: new Set(), again: [], refused: [], joined: new Map(), presses: []};
  worlds.set(app, state);
  const context = await (await suiteBrowser(engine)).newContext();
  if (init) await context.addInitScript(init);
  state.open = async () => {
    const tab = await context.newPage();
    await tab.goto(origin + '/?app=' + app);
    await tab.waitForFunction(() => window.press);
    return tab;
  };
  state.press = async tab => {
    const id = await tab.evaluate(() => window.press());
    if (id) state.presses.push(id);
  };
  state.reload = async tab => { await tab.reload(); await tab.waitForFunction(() => window.press); };
  // As a person closes it, with the page's own events. Headless WebKit leaves the page instead: it never ends such a close.
  state.close = async tab => {
    if (engine === 'webkit') { await tab.goto('about:blank'); await tab.close(); }
    else await Promise.all([tab.waitForEvent('close'), tab.close({runBeforeUnload: true})]);
  };
  // The operation that a press joined can itself join another before it is saved.
  const answered = (id, past = []) => !!id && !past.includes(id) && (state.told.has(id) || answered(state.joined.get(id), [...past, id]));
  state.lost = () => state.presses.filter(id => !answered(id));
  state.settle = async () => {
    for (let i = 0; i < 600 && state.lost().length; i++) await nap(50);
    assert.deepEqual({lost: state.lost(), again: state.again, refused: state.refused}, {lost: [], again: [], refused: []});
  };
  try { return await run(state); }
  finally { await context.close(); worlds.delete(app); }
}
// A failure names its run, and the others still end.
async function each(count, run) {
  const failures = [];
  let next = 0;
  await Promise.all(Array.from({length: 8}, async () => {
    while (next < count) {
      const i = next++;
      try { await run(i); } catch (error) { failures.push(`run ${i}: ${error.message}`); }
    }
  }));
  assert.equal(failures.length, 0, `${failures.length} of ${count}\n${failures.slice(0, 3).join('\n')}`);
}

// The last press takes the lock before the first is saved. The first page tries again after 500 ms.
async function overtaken(state) {
  const [a, b] = [await state.open(), await state.open()];
  await state.press(a);
  await state.settle();
  await state.press(b);
  await state.press(a);
  return [a, b];
}

for (const engine of engines) {
  const keeps = (name, run, options = {}) => test(`${engine}: ${name}`, async () => {
    await each(4, () => world(engine, options, run));
  }, 120000);

  keeps('a tab that reloads after another tab took the lock keeps its press', async state => {
    const [, b] = await overtaken(state);
    await nap(100);
    await state.reload(b);
    await state.settle();
  });
  keeps('a tab that closes after another tab took the lock leaves its press to that tab', async state => {
    const [, b] = await overtaken(state);
    await nap(100);
    await state.close(b);
    await state.settle();
  });
  keeps('the tab that holds the lock closes, and the other keeps every press', async state => {
    const [a] = await overtaken(state);
    await state.close(a);
    await state.settle();
  });
  keeps('several presses of one tab survive a reload in the same moment, in order', async state => {
    const a = await state.open();
    await a.evaluate(() => { window.ids = [window.press(), window.press(), window.press()]; sessionStorage.ids = window.ids; location.reload(); });
    await a.waitForFunction(() => window.press && !window.ids);
    const ids = (await a.evaluate(() => sessionStorage.ids)).split(',');
    state.presses.push(...ids);
    await state.settle();
    assert.deepEqual([...state.told], ids);
  });
  keeps('a press that localStorage refuses asks before the page ends', async state => {
    const a = await state.open(), asked = [];
    a.on('dialog', dialog => { asked.push(dialog.type()); return dialog.dismiss(); });
    // A browser asks only in a page that the person has used.
    await a.mouse.click(5, 5);
    await a.evaluate(() => { window.same = true; setTimeout(() => { window.press(); location.reload(); }); });
    for (let i = 0; i < 200 && !asked.length; i++) await nap(50);
    assert.deepEqual(asked, ['beforeunload']);
    assert.equal(await a.evaluate(() => window.same), true);
  }, {init: () => {
    Storage.prototype.setItem = () => { throw new DOMException('full', 'QuotaExceededError'); };
    // The press stays unsaved until the page ends.
    IDBFactory.prototype.open = () => ({});
  }});

  test(`${engine}: no press is lost or sent again under random reloads`, async () => {
    await each(runs, async i => {
      let x = (first + i) * 2654435761 >>> 0 || 1;
      const below = n => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>>= 0) % n; };
      try {
        await world(engine, {queue: below(4) > 0, latency: below(3) * 60}, async state => {
          const tabs = [await state.open(), await state.open()];
          for (let step = 0; step < 14; step++) {
            const at = below(tabs.length), act = below(10);
            if (act < 5) await state.press(tabs[at]);
            else if (act < 8) await state.reload(tabs[at]);
            else if (act === 8) { await state.close(tabs[at]); tabs[at] = await state.open(); }
            else if (tabs.length < 3) tabs.push(await state.open());
            if (below(2)) await nap(below(below(2) ? 700 : 30));
          }
          await state.settle();
        });
      } catch (error) { error.message = `seed ${first + i}: ${error.message}`; throw error; }
    });
  }, 60000 + runs * 10000);
}
