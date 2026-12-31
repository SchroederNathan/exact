// Runs the Rust and C WebAssembly library modules through `carrier.mjs` in real Chrome.
import { afterAll, beforeAll, expect, test } from 'bun:test';
import { join } from 'node:path';
import { cdpBrowser } from '../../../tools/browser/launch.mjs';
import { ROOT, WASM_OUT, buildFixtures, buildRustWasm } from './support.mjs';

let fixtures;
let carelessPath;
let server;
let apiServer;
let apiRequests = [];
let browser;

beforeAll(async () => {
  fixtures = await buildFixtures();
  await buildRustWasm(
    join(ROOT, 'app-library/web/tests/careless.rs'),
    'exact_library_careless',
  );
  carelessPath = join(WASM_OUT, 'exact_library_careless.wasm');
  const carrierFile = join(ROOT, 'app-library/web/carrier.mjs');
  const abiFile = join(ROOT, 'app-library/web/abi.mjs');
  const servicesFile = join(ROOT, 'app-library/web/services.mjs');
  const netFile = join(ROOT, 'app-library/web/net.mjs');
  const kotlinAdapterFile = join(ROOT, 'app-library/kotlin/web/adapter.mjs');
  const html = `<!doctype html><meta charset="utf-8"><title>app-library web</title>
<script type="module">
import { start, LibraryFailure } from '/carrier.mjs';
import { adaptKotlinWasm, KOTLIN_WASM_OPTIONS } from '/kotlin/adapter.mjs';

const ENC = new TextEncoder();
const DEC = new TextDecoder('utf-8', { fatal: true });

function encodeValue(v) {
  const parts = [];
  const u32 = (n) => { const b = new Uint8Array(4); new DataView(b.buffer).setUint32(0, n, true); return b; };
  const write = (val) => {
    if (val.tag === 0) { const b = new Uint8Array(9); b[0] = 0; new DataView(b.buffer).setFloat64(1, val.value, true); parts.push(b); }
    else if (val.tag === 1) parts.push(new Uint8Array([1, val.value ? 1 : 0]));
    else if (val.tag === 2) { const u = ENC.encode(val.value); parts.push(new Uint8Array([2]), u32(u.length), u); }
    else if (val.tag === 3 || val.tag === 4) parts.push(new Uint8Array([val.tag]));
    else if (val.tag === 5) { parts.push(new Uint8Array([5])); write(val.value); }
    else { parts.push(new Uint8Array([val.tag]), u32(val.items.length)); for (const x of val.items) write(x); }
  };
  write(v);
  let len = 0; for (const p of parts) len += p.length;
  const out = new Uint8Array(len); let at = 0; for (const p of parts) { out.set(p, at); at += p.length; }
  return out;
}

function decodeValue(bytes) {
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 0;
  const read = () => {
    const tag = bytes[at++];
    if (tag === 0) { const value = dv.getFloat64(at, true); at += 8; return { tag, value }; }
    if (tag === 1) return { tag, value: bytes[at++] !== 0 };
    if (tag === 2) { const n = dv.getUint32(at, true); at += 4; const value = DEC.decode(bytes.subarray(at, at + n)); at += n; return { tag, value }; }
    if (tag === 3 || tag === 4) return { tag };
    if (tag === 5) return { tag, value: read() };
    const n = dv.getUint32(at, true); at += 4;
    const items = []; for (let i = 0; i < n; i++) items.push(read());
    return { tag, items };
  };
  return read();
}

function orders(rows) {
  const HEADER = 64, DIR = 24, STRIDE = 32;
  const rowsOff = HEADER + rows * DIR, poolOff = rowsOff + rows * STRIDE;
  let random = 1, most = 0;
  const expected = { total: 0, active: 0, row: 0 };
  const p = new Float64Array(rows), q = new Float64Array(rows), a = new Uint8Array(rows);
  const names = new Array(rows); let poolLen = 0;
  for (let i = 0; i < rows; i++) {
    random = (Math.imul(random, 1664525) + 1013904223) >>> 0;
    const price = random >>> 16, qty = (random >>> 8) & 0xff, active = (random >>> 31) === 1;
    p[i] = price; q[i] = qty; a[i] = active ? 1 : 0;
    if (active) {
      expected.total += price * qty;
      if (expected.active === 0 || price * qty > most) { most = price * qty; expected.row = i; }
      expected.active++;
    }
    const s = ENC.encode('order ' + i); names[i] = s; poolLen += s.length;
  }
  const buf = new Uint8Array(Math.ceil((poolOff + poolLen) / 8) * 8);
  const dv = new DataView(buf.buffer);
  dv.setUint32(0, 0x4c534249, true); dv.setUint32(4, 1, true);
  dv.setUint32(24, rows, true); dv.setUint32(28, STRIDE, true); dv.setUint32(32, 1, true);
  dv.setUint32(36, HEADER, true); dv.setUint32(40, rowsOff, true);
  dv.setUint32(44, poolOff, true); dv.setUint32(48, poolLen, true); dv.setUint32(52, poolLen, true);
  let at = 0;
  for (let i = 0; i < rows; i++) {
    const off = rowsOff + i * STRIDE;
    dv.setFloat64(off, p[i], true); dv.setFloat64(off + 8, q[i], true); dv.setUint32(off + 16, a[i], true);
    dv.setUint32(off + 20, at, true); dv.setUint32(off + 24, names[i].length, true);
    buf.set(names[i], poolOff + at); at += names[i].length;
  }
  return { table: buf, expected };
}

window.runSuite = async (url, kind = 'plain') => {
  const res = await fetch(url);
  let mod;
  if (kind === 'kotlin') {
    const { importObject } = await import('/kotlin/notes_kotlin.import-object.mjs');
    const wasmMod = await WebAssembly.compile(await res.arrayBuffer(), KOTLIN_WASM_OPTIONS);
    mod = adaptKotlinWasm(wasmMod, importObject);
  } else {
    mod = await WebAssembly.compile(await res.arrayBuffer());
  }
  const { table, expected } = orders(4096);
  const args = (items = []) => encodeValue({ tag: 6, items });

  const events = [];
  const waiters = [];
  let replies;
  const nextEvent = () => events.length ? Promise.resolve(events.shift()) : new Promise((r) => waiters.push(r));
  const push = (e) => waiters.length ? waiters.shift()(e) : events.push(e);

  const c1 = start(mod, (r) => {
    replies = r;
    return {
      send(token, request) { push({ kind: 'sent', token, request }); },
      stop(token) { push({ kind: 'stopped', token }); },
    };
  });
  const c2 = start(mod, () => ({ send() {}, stop() {} }));

  // Direct function.
  const bestFn = c1.function('best', 'notes-1');
  const out = bestFn([table], 16);
  const dv = new DataView(out.buffer, out.byteOffset, out.byteLength);
  const best = { total: dv.getFloat64(0, true), active: dv.getUint32(8, true), row: dv.getUint32(12, true) };

  // Async write + concurrent count + independent session c2.
  const added = c1.ask('addNote', args([{ tag: 2, value: 'Milk' }]));
  const ev1 = await nextEvent();
  const count1 = decodeValue(await c1.ask('count', args()));
  const countOther = decodeValue(await c2.ask('count', args()));
  replies.give(ev1.token, { ok: true, status: 201, headers: [], body: ENC.encode('Milk') });
  const addedAns = decodeValue(await added);

  // Method + request headers + reply headers.
  const put = c1.ask('putNote', args([{ tag: 2, value: 'Milk' }, { tag: 2, value: 'Bearer tok' }]));
  const evPut = await nextEvent();
  const replyHeaders = [
    ['Content-Type', 'text/plain'],
    ['ETag', '"v1"'],
    ['etag', '"v2"'],
    ['Set-Cookie', 'a=1'],
    ['Set-Cookie', 'b=2'],
  ];
  replies.give(evPut.token, { ok: true, status: 200, headers: replyHeaders, body: ENC.encode('saved') });
  const putAns = decodeValue(await put);

  // Kept table via sum.
  const sumAns = decodeValue(await c1.ask('sum', args([{ tag: 0, value: 1 }]), [table]));

  // Crash during write -> unknown outcome, reopen sees after_failure = true, c2 unaffected.
  const write2 = c1.ask('addNote', args([{ tag: 2, value: 'Eggs' }]));
  const ev2 = await nextEvent();
  const crashErr = await c1.ask('crash', args()).catch((e) => e);
  const write2Err = await write2.catch((e) => e);
  const stoppedEv = await nextEvent();
  const afterCrash = decodeValue(await c1.ask('count', args()));
  const c2After = decodeValue(await c2.ask('count', args()));

  c1.close();
  c2.close();
  return {
    best,
    expected,
    method: ev1.request.method,
    addHeaders: ev1.request.headers,
    body: DEC.decode(ev1.request.body),
    putMethod: evPut.request.method,
    putHeaders: evPut.request.headers,
    putBody: DEC.decode(evPut.request.body),
    putAns: [
      putAns.items[0].value,
      putAns.items[1].value,
      putAns.items[2].value,
      putAns.items[3].items.map((pair) => pair.items.map((x) => x.value)),
    ],
    count1: count1.items.map((x) => x.value),
    countOther: countOther.items.map((x) => x.value),
    addedAns: addedAns.items.map((x) => x.value),
    sumTotal: sumAns.value,
    crashKind: crashErr.kind,
    crashUnknown: crashErr.unknown,
    write2Kind: write2Err.kind,
    write2Unknown: write2Err.unknown,
    stoppedRequest: stoppedEv.token.request,
    afterCrash: afterCrash.items.map((x) => x.value),
    c2After: c2After.items.map((x) => x.value),
    isFailureInstance: write2Err instanceof LibraryFailure,
  };
};

const FORBIDDEN = /^(accept-charset|accept-encoding|access-control-request-headers|access-control-request-method|connection|content-length|cookie|cookie2|date|dnt|expect|host|keep-alive|origin|referer|set-cookie|te|trailer|transfer-encoding|upgrade|via|proxy-.*|sec-.*)$/;
const OVERRIDE = /^(x-http-method|x-http-method-override|x-method-override)$/;
const FORBIDDEN_METHOD = /^(CONNECT|TRACE|TRACK)$/;
const METHOD_TOKEN = /^[!#$%&'*+\\-.^_\`|~0-9A-Z]+$/;

window.runLiveFetch = async (apiOrigin) => {
  const res = await fetch('/careless.wasm');
  const mod = await WebAssembly.compile(await res.arrayBuffer());
  const args = (items = []) => encodeValue({ tag: 6, items });
  const active = new Map();
  const carrier = start(mod, (replies) => ({
    send(token, req) {
      const method = String(req.method).toUpperCase();
      if (!METHOD_TOKEN.test(method) || FORBIDDEN_METHOD.test(method)) {
        replies.give(token, { ok: false, reason: 'Invalid or forbidden HTTP method: ' + req.method });
        return;
      }
      let headers;
      if (req.headers && req.headers.length) {
        headers = new Headers();
        for (const [name, value] of req.headers) {
          const lower = name.toLowerCase();
          if (FORBIDDEN.test(lower) || (OVERRIDE.test(lower) && value.split(',').some((v) => FORBIDDEN_METHOD.test(v.trim().toUpperCase())))) {
            replies.give(token, { ok: false, reason: 'The browser forbids the \`' + name + '\` request header' });
            return;
          }
          try {
            headers.append(name, value);
          } catch {
            replies.give(token, { ok: false, reason: 'Invalid request header \`' + name + '\`' });
            return;
          }
        }
      }
      const key = token.opening + ':' + token.request;
      const ac = new AbortController();
      active.set(key, ac);
      const body = req.body && req.body.byteLength ? req.body : undefined;
      fetch(req.url, { method, headers, body, credentials: 'omit', signal: ac.signal })
        .then(async (r) => {
          const bytes = new Uint8Array(await r.arrayBuffer());
          if (active.delete(key)) {
            replies.give(token, { ok: true, status: r.status, headers: [...r.headers], body: bytes });
          }
        })
        .catch((err) => {
          if (active.delete(key)) replies.give(token, { ok: false, reason: String(err?.message ?? err) });
        });
    },
    stop(token) {
      const key = token.opening + ':' + token.request;
      const ac = active.get(key);
      if (ac) { active.delete(key); ac.abort(); }
    },
  }));

  const callPut = (method, name, value, body) =>
    carrier.ask('put', args([
      { tag: 2, value: apiOrigin + '/item' },
      { tag: 2, value: method },
      { tag: 2, value: name },
      { tag: 2, value: value },
      { tag: 2, value: body },
    ]));

  const ok = decodeValue(await callPut('PUT', 'Authorization', 'Bearer chrome-tok', 'payload'));
  const hostErr = await callPut('PUT', 'Host', 'evil.test', 'payload').catch((e) => ({
    code: e.code,
    message: e.message,
  }));
  const clErr = await callPut('PUT', 'Content-Length', '7', 'payload').catch((e) => ({
    code: e.code,
    message: e.message,
  }));
  carrier.close();
  return {
    status: ok.items[0].value,
    body: ok.items[1].value,
    etag: ok.items[2].value,
    headers: ok.items[3].items.map((pair) => pair.items.map((x) => x.value)),
    hostErr,
    clErr,
  };
};
</script>`;

  apiServer = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    async fetch(req) {
      const cors = {
        'Access-Control-Allow-Origin': '*',
        'Access-Control-Allow-Methods': 'GET, POST, PUT, OPTIONS',
        'Access-Control-Allow-Headers': 'Authorization, Content-Type, X-Tag',
        'Access-Control-Expose-Headers': 'ETag, Location, X-Echo',
      };
      if (req.method === 'OPTIONS') return new Response(null, { status: 204, headers: cors });
      const body = await req.text();
      apiRequests.push({
        method: req.method,
        path: new URL(req.url).pathname,
        authorization: req.headers.get('authorization'),
        xTag: req.headers.get('x-tag'),
        body,
      });
      return new Response('saved', {
        status: 200,
        headers: {
          ...cors,
          'Content-Type': 'text/plain',
          ETag: '"chrome-v1"',
          Location: '/item/1',
          'X-Echo': 'ok',
          'X-Hidden': 'secret',
        },
      });
    },
  });

  server = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    fetch(req) {
      const path = new URL(req.url).pathname;
      if (path === '/') return new Response(html, { headers: { 'Content-Type': 'text/html' } });
      if (path === '/carrier.mjs') {
        return new Response(Bun.file(carrierFile), { headers: { 'Content-Type': 'text/javascript' } });
      }
      if (path === '/abi.mjs') {
        return new Response(Bun.file(abiFile), { headers: { 'Content-Type': 'text/javascript' } });
      }
      if (path === '/services.mjs') {
        return new Response(Bun.file(servicesFile), { headers: { 'Content-Type': 'text/javascript' } });
      }
      if (path === '/net.mjs') {
        return new Response(Bun.file(netFile), { headers: { 'Content-Type': 'text/javascript' } });
      }
      if (path === '/rust.wasm') {
        return new Response(Bun.file(fixtures.rustPath), { headers: { 'Content-Type': 'application/wasm' } });
      }
      if (path === '/careless.wasm') {
        return new Response(Bun.file(carelessPath), { headers: { 'Content-Type': 'application/wasm' } });
      }
      if (path === '/c.wasm' && fixtures.cPath) {
        return new Response(Bun.file(fixtures.cPath), { headers: { 'Content-Type': 'application/wasm' } });
      }
      if (path === '/kotlin/adapter.mjs') {
        return new Response(Bun.file(kotlinAdapterFile), { headers: { 'Content-Type': 'text/javascript' } });
      }
      if (fixtures.kotlin) {
        if (path === '/kotlin/notes_kotlin.wasm') {
          return new Response(Bun.file(fixtures.kotlin.wasmPath), { headers: { 'Content-Type': 'application/wasm' } });
        }
        if (path === '/kotlin/notes_kotlin.import-object.mjs') {
          return new Response(Bun.file(fixtures.kotlin.importObjectPath), { headers: { 'Content-Type': 'text/javascript' } });
        }
        if (path === '/kotlin/notes_kotlin.js-builtins.mjs') {
          return new Response(Bun.file(fixtures.kotlin.jsBuiltinsPath), { headers: { 'Content-Type': 'text/javascript' } });
        }
        if (path === '/kotlin/exact-host.mjs') {
          return new Response(Bun.file(fixtures.kotlin.hostStubPath), { headers: { 'Content-Type': 'text/javascript' } });
        }
      }
      return new Response(null, { status: 404 });
    },
  });
  browser = await cdpBrowser();
}, 120_000);

afterAll(async () => {
  await browser?.close();
  apiServer?.stop(true);
  server?.stop(true);
});

test('Rust and C wasm32 modules run end-to-end in real Chrome', async () => {
  const { sessionId } = await browser.page('about:blank');
  const send = (method, params = {}) => browser.cdp.send(method, params, sessionId, 30_000);
  await send('Page.enable');
  const loaded = new Promise((resolve) => {
    const onMsg = (msg) => {
      if (msg.sessionId === sessionId && msg.method === 'Page.loadEventFired') {
        const idx = browser.cdp.listeners.indexOf(onMsg);
        if (idx >= 0) browser.cdp.listeners.splice(idx, 1);
        resolve();
      }
    };
    browser.cdp.listeners.push(onMsg);
  });
  await send('Page.navigate', { url: server.url.href });
  await loaded;

  const targets = [['Rust', '/rust.wasm', 'plain'], ['C', '/c.wasm', 'plain']];
  if (fixtures.kotlin) targets.push(['Kotlin', '/kotlin/notes_kotlin.wasm', 'kotlin']);

  for (const [language, wasmUrl, kind] of targets) {
    const evaluated = await send('Runtime.evaluate', {
      expression: `window.runSuite(${JSON.stringify(wasmUrl)}, ${JSON.stringify(kind)})`,
      awaitPromise: true,
      returnByValue: true,
    });
    expect(evaluated.exceptionDetails, `${language} Chrome exception`).toBeUndefined();
    const r = evaluated.result.value;
    expect(r.best, language).toEqual(r.expected);
    expect(r.method, language).toBe('POST');
    expect(r.addHeaders, language).toEqual([['Content-Type', 'text/plain']]);
    expect(r.body, language).toBe('Milk');
    expect(r.putMethod, language).toBe('PUT');
    expect(r.putHeaders, language).toEqual([
      ['Authorization', 'Bearer tok'],
      ['X-Tag', 'a'],
      ['X-Tag', 'b'],
    ]);
    expect(r.putBody, language).toBe('Milk');
    expect(r.putAns, language).toEqual([
      200,
      'saved',
      '"v1"',
      [
        ['Content-Type', 'text/plain'],
        ['ETag', '"v1"'],
        ['etag', '"v2"'],
        ['Set-Cookie', 'a=1'],
        ['Set-Cookie', 'b=2'],
      ],
    ]);
    expect(r.count1, language).toEqual([1, false]);
    expect(r.countOther, language).toEqual([1, false]);
    expect(r.addedAns, language).toEqual([201, 'Milk']);
    expect(r.sumTotal, language).toBe(r.expected.total);
    expect(r.crashKind, language).toBe('unavailable');
    expect(r.crashUnknown, language).toBe(false);
    expect(r.write2Kind, language).toBe('unknown');
    expect(r.write2Unknown, language).toBe(true);
    expect(r.stoppedRequest, language).toBe(3);
    expect(r.afterCrash, language).toEqual([1, true]);
    expect(r.c2After, language).toEqual([2, false]);
    expect(r.isFailureInstance, language).toBe(true);
  }

  apiRequests = [];
  const live = await send('Runtime.evaluate', {
    expression: `window.runLiveFetch(${JSON.stringify(apiServer.url.origin)})`,
    awaitPromise: true,
    returnByValue: true,
  });
  expect(live.exceptionDetails, 'live Chrome fetch exception').toBeUndefined();
  const lr = live.result.value;
  expect(lr.status).toBe(200);
  expect(lr.body).toBe('saved');
  expect(lr.etag).toBe('"chrome-v1"');
  const map = new Map(lr.headers);
  expect(map.get('etag')).toBe('"chrome-v1"');
  expect(map.get('location')).toBe('/item/1');
  expect(map.get('x-echo')).toBe('ok');
  expect(map.has('x-hidden')).toBe(false);
  expect(lr.hostErr.code).toBe('E_NETWORK');
  expect(lr.hostErr.message).toContain('Host');
  expect(lr.clErr.code).toBe('E_NETWORK');
  expect(lr.clErr.message).toContain('Content-Length');
  expect(apiRequests).toEqual([
    {
      method: 'PUT',
      path: '/item',
      authorization: 'Bearer chrome-tok',
      xTag: 'a, b',
      body: 'payload',
    },
  ]);
}, 60_000);
