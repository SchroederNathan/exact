// Real-Chrome end-to-end tests for Rust app code (`app.rs`) on the web host (LLP 1279).
import { expect, test } from 'bun:test';
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { suiteBrowser } from '../../tools/browser/launch.mjs';
import { withPublicationHost } from './route-loading/publication-host.mjs';
import { publishedPage, webPublisher, withBrowserApp } from './support/browser.mjs';

const ROOT = resolve(fileURLToPath(new URL('../..', import.meta.url)));
const EXACT_BIN = webPublisher(process.env.EXACT_BIN);

// A machine without a language's compiler skips its test, unless EXACT_REQUIRE_ALL_LANGS=1.
function missing(name, found) {
  if (found || process.env.EXACT_REQUIRE_ALL_LANGS === '1') return false;
  console.error(`skipped: ${name} is not on this machine`);
  return true;
}

const NOTES_CONTRACT = `type Added = { status: number, body: string }

component App:
  state draft = "milk"
  resource greeting = greeting() as shape string
  mutation added as shape Added
  mutation crashed as shape string
  action edit(v: string):
    draft = v
  action add:
    send added = addNote(draft)
  action end:
    send crashed = crash()
  derive said = match failure(added) { case some(f) => \`\${f.code}: \${f.message}\`, case none => "" }
  view:
    column gap=8 padding=16:
      text greeting testId="greeting"
      input value=draft input=edit aria-label="Title" testId="title"
      button "Add" press=add testId="add"
      button "End" press=end testId="end"
      text said testId="said"
      text match added { case some(a) => \`\${a.status} \${a.body}\`, case none => "nothing sent" } testId="reply"
`;

function notesAppRs(apiOrigin, text = 'edit 0') {
  return `use exact_app::{http, Error};
use exact_types::Added;

#[derive(Default)]
struct Notes;

exact_app::export!(Notes: greeting, addNote, crash);

impl Notes {
    async fn greeting(&self) -> Result<String, Error> {
        let text = "${text}";
        http::post("${apiOrigin}/shown").body(text).send().await?;
        Ok(text.into())
    }

    async fn add_note(&self, title: String) -> Result<Added, Error> {
        let reply = http::post("${apiOrigin}/notes").body(title).send().await?;
        let body = String::from_utf8_lossy(&reply.body).into_owned();
        Ok(Added { status: reply.status.into(), body })
    }

    async fn crash(&self) -> Result<String, Error> {
        panic!("asked for")
    }
}
`;
}

function notesManifest(apiOrigin) {
  return JSON.stringify({
    app: { id: 'dev.exact.appcode.webtest', name: 'AppCodeWebTest' },
    grants: [`net.fetch ${apiOrigin}`],
  });
}

function serveSite(siteDir) {
  return Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    fetch(request) {
      const pathname = new URL(request.url).pathname;
      if (pathname === '/self-ping') {
        return new Response('pong', { status: 200, headers: { 'content-type': 'text/plain' } });
      }
      let rel = pathname === '/' ? 'index.html' : pathname.replace(/^\/+/, '');
      if (!rel.includes('.') && existsSync(join(siteDir, rel, 'index.html'))) {
        rel = `${rel}/index.html`;
      }
      const file = join(siteDir, rel);
      const bunFile = Bun.file(file);
      const headers = {};
      if (rel.endsWith('.wasm')) headers['content-type'] = 'application/wasm';
      else if (rel.endsWith('.mjs') || rel.endsWith('.js')) headers['content-type'] = 'text/javascript; charset=utf-8';
      else if (rel.endsWith('.html')) headers['content-type'] = 'text/html; charset=utf-8';
      return new Response(bunFile, { headers });
    },
  });
}

function startApiServer() {
  const shown = [];
  const notes = [];
  let holdNotes = false;
  const heldWaiters = [];
  const noteArrivedWaiters = [];
  const shownWaiters = [];

  const server = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    async fetch(request) {
      const cors = {
        'Access-Control-Allow-Origin': '*',
        'Access-Control-Allow-Methods': 'GET, POST, OPTIONS',
        'Access-Control-Allow-Headers': '*',
      };
      if (request.method === 'OPTIONS') return new Response(null, { status: 204, headers: cors });
      const pathname = new URL(request.url).pathname;
      const body = await request.text();
      if (pathname === '/shown') {
        shown.push(body);
        for (let i = shownWaiters.length - 1; i >= 0; i--) {
          if (shownWaiters[i].want === body) {
            shownWaiters.splice(i, 1)[0].resolve(body);
          }
        }
        return new Response('ok', { status: 200, headers: cors });
      }
      if (pathname === '/notes') {
        notes.push(body);
        while (noteArrivedWaiters.length) noteArrivedWaiters.shift()(notes.length);
        if (holdNotes) {
          await new Promise((resolve) => {
            request.signal.addEventListener('abort', () => resolve(), { once: true });
            heldWaiters.push(resolve);
          });
          if (request.signal.aborted) {
            return new Response('aborted', { status: 499, headers: cors });
          }
        }
        return new Response(body, { status: 201, headers: cors });
      }
      return new Response('not found', { status: 404, headers: cors });
    },
  });

  return {
    server,
    origin: `http://127.0.0.1:${server.port}`,
    shown,
    notes,
    setHoldNotes(hold) {
      holdNotes = hold;
      if (!hold) {
        while (heldWaiters.length) heldWaiters.shift()();
      }
    },
    waitForNoteCount(count, ms = 10000) {
      if (notes.length >= count) return Promise.resolve(notes.length);
      return new Promise((resolve, reject) => {
        const timer = setTimeout(() => reject(new Error(`timed out waiting for ${count} notes (got ${notes.length})`)), ms);
        const onArrive = (n) => {
          if (n >= count) {
            clearTimeout(timer);
            resolve(n);
          } else {
            noteArrivedWaiters.push(onArrive);
          }
        };
        noteArrivedWaiters.push(onArrive);
      });
    },
    waitForShown(text, ms = 15000) {
      if (shown.includes(text)) return Promise.resolve(text);
      return new Promise((resolve, reject) => {
        const timer = setTimeout(() => reject(new Error(`timed out waiting for shown=${text} (saw ${JSON.stringify(shown)})`)), ms);
        shownWaiters.push({
          want: text,
          resolve: (val) => {
            clearTimeout(timer);
            resolve(val);
          },
        });
      });
    },
    stop() {
      while (heldWaiters.length) heldWaiters.shift()();
      server.stop(true);
    },
  };
}

function buildWeb(appDir, outDir, dev) {
  const args = ['--static-web', 'build', appDir, '--out', outDir];
  if (dev) args.push('--dev');
  const res = Bun.spawnSync([EXACT_BIN, ...args], { cwd: ROOT });
  expect(res.exitCode, res.stdout.toString() + res.stderr.toString()).toBe(0);
}

for (const screen of [true, false]) test(`app.rs runs beside a head script${screen ? ' and a server-driven view' : ''} under the recorded policy`, async () => {
  const work = mkdtempSync(join(tmpdir(), 'exact-appcode-screen-'));
  const app = join(work, 'app'), out = join(work, 'site');
  const api = startApiServer();
  let browser;
  try {
    mkdirSync(join(app, 'assets'), { recursive: true });
    const head = [{ script: { src: 'assets/setup.js' } }];
    writeFileSync(join(app, 'app.json'), JSON.stringify({ ...JSON.parse(notesManifest(api.origin)), host: { web: { head } } }));
    writeFileSync(join(app, 'assets/setup.js'), 'window.ready = true');
    writeFileSync(join(app, 'app.contract'), NOTES_CONTRACT + (screen ? '      remote-surface testId="slot":\n        text "Slot"\n' : ''));
    writeFileSync(join(app, 'app.rs'), notesAppRs(api.origin));
    const built = Bun.spawnSync([EXACT_BIN, '--static-web', 'build', app, '--out', out, '--json'], { cwd: ROOT });
    expect(built.exitCode, built.stdout.toString() + built.stderr.toString()).toBe(0);
    writeFileSync(out + '.json', built.stdout);
    browser = await suiteBrowser();
    await withPublicationHost(out, async (origin) => {
      const page = await browser.newPage(), errors = [];
      page.on('console', (message) => message.type() === 'error' && errors.push(message.text()));
      page.on('pageerror', (error) => errors.push(String(error)));
      const response = await page.goto(origin);
      expect(await response.headerValue('content-security-policy')).toContain(screen ? "'wasm-unsafe-eval'; style-src" : "'wasm-unsafe-eval'; worker-src");
      await page.waitForFunction(() => document.querySelector('[data-testid="greeting"]')?.textContent === 'edit 0');
      await page.getByTestId('add').click();
      await page.waitForFunction(() => document.querySelector('[data-testid="reply"]')?.textContent === '201 milk');
      if (screen) expect(await page.evaluate(() => import('exact-sdui/surface-host').then((library) => typeof library.mountRemoteSurface))).toBe('function');
      expect(errors.filter((text) => !text.includes('favicon'))).toEqual([]);
      expect((await page.goto(`${origin}absent`)).status()).toBe(404);
      expect(await page.evaluate(() => window.ready)).toBe(true);
    });
  } finally {
    await browser?.close();
    api.stop();
    rmSync(work, { recursive: true, force: true });
  }
}, 90000);

function freePort() {
  return new Promise((resolve, reject) => {
    const s = createServer();
    s.listen(0, '127.0.0.1', () => {
      const { port } = s.address();
      s.close(() => resolve(port));
    });
    s.on('error', reject);
  });
}

test('standalone app.rs works in dev and release: first screen, net.fetch write, reply', async () => {
  const work = mkdtempSync(join(tmpdir(), 'exact-appcode-standalone-'));
  const app = join(work, 'app');
  const api = startApiServer();
  let browser;
  try {
    mkdirSync(app, { recursive: true });
    writeFileSync(join(app, 'app.json'), notesManifest(api.origin));
    writeFileSync(join(app, 'app.contract'), NOTES_CONTRACT);
    writeFileSync(join(app, 'app.rs'), notesAppRs(api.origin, 'edit 0'));

    browser = await suiteBrowser();
    for (const mode of ['dev', 'release']) {
      const siteDir = join(work, `site-${mode}`);
      buildWeb(app, siteDir, mode === 'dev');
      if (mode === 'release') {
        const html = readFileSync(join(siteDir, 'index.html'), 'utf8');
        expect(html).toMatch(/<link rel="preload" as="fetch" href="\/assets\/app\.[0-9a-f]{12}\.wasm" crossorigin>/);
      }
      const site = serveSite(siteDir);
      const page = await browser.newPage();
      const errors = [];
      page.on('pageerror', (e) => errors.push(String(e)));
      try {
        await page.goto(site.url.href);
        await page.waitForFunction(() => document.querySelector('[data-testid="greeting"]')?.textContent === 'edit 0');
        expect(api.shown).toContain('edit 0');

        await page.getByTestId('add').click();
        await page.waitForFunction(() => document.querySelector('[data-testid="reply"]')?.textContent === '201 milk');

        await page.getByTestId('title').fill('bread');
        await page.getByTestId('add').click();
        await page.waitForFunction(() => document.querySelector('[data-testid="reply"]')?.textContent === '201 bread');
        expect(errors).toEqual([]);
      } finally {
        await page.context().close();
        site.stop(true);
      }
    }
  } finally {
    await browser?.close();
    api.stop();
    rmSync(work, { recursive: true, force: true });
  }
}, 90000);

test('app.ts and app.rs coexist and answer their own sources in dev and release', async () => {
  const work = mkdtempSync(join(tmpdir(), 'exact-appcode-coexist-'));
  const app = join(work, 'app');
  let browser;
  try {
    mkdirSync(app, { recursive: true });
    writeFileSync(join(app, 'app.json'), JSON.stringify({ app: { id: 'dev.exact.coexist', name: 'Coexist' } }));
    writeFileSync(
      join(app, 'app.contract'),
      `component App:
  state count = 2
  resource fromRs = rsHello() as shape string
  resource fromTs = tsDouble(count) as shape number
  action bump:
    count = count + 1
  view:
    column:
      text fromRs testId="rs"
      text \`\${fromTs}\` testId="ts"
      button "Bump" press=bump testId="bump"
`,
    );
    writeFileSync(
      join(app, 'app.rs'),
      `use exact_app::Error;
#[derive(Default)]
struct Coexist;
exact_app::export!(Coexist: rsHello);
impl Coexist {
    async fn rs_hello(&self) -> Result<String, Error> {
        Ok("rust says hi".into())
    }
}
`,
    );
    writeFileSync(join(app, 'app.ts'), 'export function tsDouble(n: number): number { return n * 2; }\n');

    browser = await suiteBrowser();
    for (const mode of ['dev', 'release']) {
      const siteDir = join(work, `site-${mode}`);
      buildWeb(app, siteDir, mode === 'dev');
      const site = serveSite(siteDir);
      const page = await browser.newPage();
      const errors = [];
      page.on('pageerror', (e) => errors.push(String(e)));
      try {
        await page.goto(site.url.href);
        await page.waitForFunction(() => document.querySelector('[data-testid="rs"]')?.textContent === 'rust says hi');
        await page.waitForFunction(() => document.querySelector('[data-testid="ts"]')?.textContent === '4');
        await page.getByTestId('bump').click();
        await page.waitForFunction(() => document.querySelector('[data-testid="ts"]')?.textContent === '6');
        expect(errors).toEqual([]);
      } finally {
        await page.context().close();
        site.stop(true);
      }
    }
  } finally {
    await browser?.close();
    rmSync(work, { recursive: true, force: true });
  }
}, 90000);

test('a page shows the values of an app.ts iterator and of app.rs streams', () =>
  withBrowserApp('app-code-streams', async (root, browser) => {
    const app = join(root, 'app');
    const files = {
      'app.json': '{"app":{"id":"test.both","name":"Both"},"packages":["local/ticks"]}',
      'app.contract': `component App:
  resource script = script() as shape number
  resource latest = latest() as shape number
  resource every = every() as shape number
  resource empty = empty() as shape number
  view:
    column:
      text \`script \${script}\`
      text \`latest \${latest}\`
      text \`every \${every}\`
      text (failed(empty) ? "empty failed" : "empty waits")
`,
      'modules/ticks/module.contract': 'module:\n  stream ticks: number lossless(8)\n',
      'modules/ticks/web/index.mjs': `
export async function* ticks({signal}) {
  yield 1;
  yield 2;
  yield 3;
  await new Promise(resolve => signal.addEventListener("abort", resolve, {once: true}));
}
`,
      'app.ts': `import { ticks } from "local/ticks";
export async function* script() {
  for await (const n of ticks()) yield n;
}
`,
      'app.rs': `use exact_app::{sleep, Error, EveryStream, Stream};
use std::time::Duration;

#[derive(Default)]
struct Both;
exact_app::export!(Both: latest, every, empty);

impl Both {
    async fn latest(&self, out: Stream<f64>) -> Result<(), Error> {
        for n in 1..=4 {
            out.send(n as f64).await?;
            sleep(Duration::from_millis(5)).await;
        }
        Ok(())
    }
    async fn every(&self, out: EveryStream<f64>) -> Result<(), Error> {
        for n in 1..=100 {
            out.send(n as f64).await?;
        }
        Ok(())
    }
    async fn empty(&self, _out: Stream<f64>) -> Result<(), Error> {
        Ok(())
    }
}
`,
    };
    for (const [name, text] of Object.entries(files)) {
      mkdirSync(join(app, name, '..'), { recursive: true });
      writeFileSync(join(app, name), text);
    }
    const page = await publishedPage(app, join(root, 'site'), browser);
    for (const text of ['script 3', 'latest 4', 'every 100', 'empty failed']) {
      await page.getByText(text, { exact: true }).waitFor();
    }
  }), 60000);

test('panic during write gives E_UNKNOWN with 1 write and working next call; closing/reloading while working neither hangs nor crashes', async () => {
  const work = mkdtempSync(join(tmpdir(), 'exact-appcode-panic-'));
  const app = join(work, 'app');
  const api = startApiServer();
  let browser, site;
  try {
    mkdirSync(app, { recursive: true });
    writeFileSync(join(app, 'app.json'), notesManifest(api.origin));
    writeFileSync(join(app, 'app.contract'), NOTES_CONTRACT);
    writeFileSync(join(app, 'app.rs'), notesAppRs(api.origin, 'edit 0'));

    const siteDir = join(work, 'site');
    buildWeb(app, siteDir, true);
    site = serveSite(siteDir);
    browser = await suiteBrowser();
    const page = await browser.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(String(e)));
    try {
      await page.goto(site.url.href);
      await page.waitForFunction(() => document.querySelector('[data-testid="greeting"]')?.textContent === 'edit 0');

      // Hold the write in flight, then trigger panic via crash().
      api.setHoldNotes(true);
      await page.getByTestId('add').click();
      await api.waitForNoteCount(1);
      await page.getByTestId('end').click();

      await page.waitForFunction(() =>
        (document.querySelector('[data-testid="said"]')?.textContent || '').includes('E_UNKNOWN'),
      );
      expect(api.notes.length).toBe(1);

      // Next call after panic works cleanly.
      api.setHoldNotes(false);
      await page.getByTestId('add').click();
      await page.waitForFunction(() => document.querySelector('[data-testid="reply"]')?.textContent === '201 milk');
      expect(api.notes.length).toBe(2);

      // Reload while a write is in flight: completes cleanly without hanging or crashing.
      api.setHoldNotes(true);
      await page.getByTestId('add').click();
      await api.waitForNoteCount(3);
      await page.reload();
      await page.waitForFunction(() => document.querySelector('[data-testid="greeting"]')?.textContent === 'edit 0');

      // Leave the page while a write is in flight: completes cleanly without hanging or crashing.
      await page.getByTestId('add').click();
      await api.waitForNoteCount(4);
      await page.goto('about:blank');
      expect(errors).toEqual([]);
    } finally {
      await page.context().close();
    }
  } finally {
    await browser?.close();
    site?.stop(true);
    api.stop();
    rmSync(work, { recursive: true, force: true });
  }
}, 90000);

test('denied net.fetch origin and JSON decode error fail like app.ts in Chrome', async () => {
  const work = mkdtempSync(join(tmpdir(), 'exact-appcode-errors-'));
  const app = join(work, 'app');
  let ungrantedHits = 0;
  const ungranted = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    fetch() {
      ungrantedHits++;
      return new Response('secret', { status: 200, headers: { 'Access-Control-Allow-Origin': '*' } });
    },
  });
  let browser, site;
  try {
    mkdirSync(app, { recursive: true });
    writeFileSync(
      join(app, 'app.json'),
      JSON.stringify({ app: { id: 'dev.exact.errors', name: 'Errors' }, grants: ['net.fetch self'] }),
    );
    writeFileSync(
      join(app, 'app.contract'),
      `component App:
  resource ping = selfPing() as shape string
  resource bad = badJson() as shape number else empty()
  resource denied = deniedNet() as shape string else empty()
  derive badCode = match failure(bad) { case some(f) => f.code, case none => "" }
  derive netCode = match failure(denied) { case some(f) => f.code, case none => "" }
  view:
    column:
      text ping testId="ping"
      text badCode testId="bad"
      text netCode testId="net"
`,
    );
    writeFileSync(
      join(app, 'app.rs'),
      `use exact_app::{http, Error};
#[derive(Default)]
struct ErrApp;
exact_app::export!(ErrApp: selfPing, badJson, deniedNet);
impl ErrApp {
    async fn self_ping(&self) -> Result<String, Error> {
        let reply = http::get("/self-ping").send().await?;
        Ok(String::from_utf8_lossy(&reply.body).into_owned())
    }
    async fn bad_json(&self) -> Result<f64, Error> {
        http::get("/self-ping").send().await?.json()
    }
    async fn denied_net(&self) -> Result<String, Error> {
        let _ = http::get("http://127.0.0.1:${ungranted.port}/secret").send().await?;
        Ok("ok".into())
    }
}
`,
    );

    const siteDir = join(work, 'site');
    buildWeb(app, siteDir, true);
    site = serveSite(siteDir);
    browser = await suiteBrowser();
    const page = await browser.newPage();
    try {
      await page.goto(site.url.href);
      await page.waitForFunction(() => document.querySelector('[data-testid="ping"]')?.textContent === 'pong');
      await page.waitForFunction(() => document.querySelector('[data-testid="bad"]')?.textContent === 'E_JSON');
      await page.waitForFunction(() => document.querySelector('[data-testid="net"]')?.textContent === 'E_NETWORK');
      expect(ungrantedHits).toBe(0);
    } finally {
      await page.context().close();
    }
  } finally {
    await browser?.close();
    site?.stop(true);
    ungranted.stop(true);
    rmSync(work, { recursive: true, force: true });
  }
}, 90000);

async function startDevWeb(app, port) {
  let log = '';
  const logWaiters = [];
  const waitForLog = (needle, ms = 60000) => {
    if (log.includes(needle)) return Promise.resolve();
    return new Promise((resolve, reject) => {
      const timer = setTimeout(
        () => reject(new Error(`timed out waiting for dev log ${JSON.stringify(needle)}; got:\n${log.slice(-1500)}`)),
        ms,
      );
      logWaiters.push({ needle, resolve: () => { clearTimeout(timer); resolve(); } });
    });
  };
  const onData = (chunk) => {
    log += chunk.toString();
    for (let i = logWaiters.length - 1; i >= 0; i--) {
      if (log.includes(logWaiters[i].needle)) logWaiters.splice(i, 1)[0].resolve();
    }
  };
  const dev = spawn(EXACT_BIN, ['dev', 'web', '--port', String(port)], {
    cwd: app,
    stdio: ['ignore', 'pipe', 'pipe'],
    env: { ...process.env, CARGO_INCREMENTAL: '0', CARGO_BUILD_JOBS: '6' },
  });
  dev.stdout.on('data', onData);
  dev.stderr.on('data', onData);
  const stop = async () => {
    if (!dev.pid) return;
    try { process.kill(dev.pid, 'SIGTERM'); } catch {}
    await new Promise((resolve) => {
      const timer = setTimeout(() => { try { process.kill(dev.pid, 'SIGKILL'); } catch {} resolve(); }, 3000);
      dev.once('exit', () => { clearTimeout(timer); resolve(); });
    });
  };
  await waitForLog(`http://127.0.0.1:${port}`);
  return { waitForLog, stop };
}

test('exact dev web reloads on app.rs edit and keeps running app on app.rs compile error', async () => {
  const work = mkdtempSync(join(tmpdir(), 'exact-appcode-devloop-'));
  const app = join(work, 'app');
  const api = startApiServer();
  const port = await freePort();
  let dev, browser;
  try {
    mkdirSync(app, { recursive: true });
    writeFileSync(join(app, 'app.json'), notesManifest(api.origin));
    writeFileSync(join(app, 'app.contract'), NOTES_CONTRACT);
    writeFileSync(join(app, 'app.rs'), notesAppRs(api.origin, 'edit 0'));

    dev = await startDevWeb(app, port);
    browser = await suiteBrowser();
    const page = await browser.newPage();
    try {
      await page.goto(`http://127.0.0.1:${port}/`);
      await api.waitForShown('edit 0');
      await page.waitForFunction(() => document.querySelector('[data-testid="greeting"]')?.textContent === 'edit 0');

      // Edit app.rs -> reloads and shows edit 1.
      writeFileSync(join(app, 'app.rs'), notesAppRs(api.origin, 'edit 1'));
      await api.waitForShown('edit 1');
      await page.waitForFunction(() => document.querySelector('[data-testid="greeting"]')?.textContent === 'edit 1');

      // Break app.rs -> dev server logs compile error, running app remains untouched and interactive.
      writeFileSync(
        join(app, 'app.rs'),
        'exact_app::export!(Notes: greeting, addNote, crash);\nfn broken() { let x: u32 = "nope"; }\n',
      );
      await dev.waitForLog('compile app.rs');
      expect(await page.getByTestId('greeting').textContent()).toBe('edit 1');
      const res = await fetch(`http://127.0.0.1:${port}/`);
      expect(res.status).toBe(200);
      await page.getByTestId('add').click();
      await page.waitForFunction(() => document.querySelector('[data-testid="reply"]')?.textContent === '201 milk');

      // Fix app.rs -> recovers and reloads to edit 2.
      writeFileSync(join(app, 'app.rs'), notesAppRs(api.origin, 'edit 2'));
      await api.waitForShown('edit 2');
      await page.waitForFunction(() => document.querySelector('[data-testid="greeting"]')?.textContent === 'edit 2');
    } finally {
      await page.context().close();
    }
  } finally {
    await browser?.close();
    await dev?.stop();
    api.stop();
    rmSync(work, { recursive: true, force: true });
  }
}, 90000);

const HAS_KOTLIN = Boolean(process.env.EXACT_JAVA_HOME && process.env.EXACT_KOTLIN_HOME);

const COEXIST_NOTES_CONTRACT = `type Added = { status: number, body: string }

component App:
  state draft = "milk"
  state count = 2
  resource greeting = greeting() as shape string
  resource fromTs = tsDouble(count) as shape number
  mutation added as shape Added
  mutation crashed as shape string
  action edit(v: string):
    draft = v
  action bump:
    count = count + 1
  action add:
    send added = addNote(draft)
  action end:
    send crashed = crash()
  view:
    column gap=8 padding=16:
      text greeting testId="greeting"
      text \`\${fromTs}\` testId="ts"
      button "Bump" press=bump testId="bump"
      input value=draft input=edit aria-label="Title" testId="title"
      button "Add" press=add testId="add"
      button "End" press=end testId="end"
      text match added { case some(a) => \`\${a.status} \${a.body}\`, case none => "nothing sent" } testId="reply"
`;

function notesAppC(apiOrigin, text = 'edit 0') {
  return `#include "exact_types.h"

typedef struct { int unused; } Notes;

static void on_greeting(exact_call *call, const exact_http_reply *reply, void *ud) {
  (void)ud;
  if (!reply->ok) { exact_fail_str(call, exact_str_lit("E_NETWORK"), reply->error); return; }
  exact_answer_greeting(call, exact_str_lit("${text}"));
}

static void greeting(Notes *app, exact_call *call) {
  (void)app;
  exact_http_req req = exact_http_post("${apiOrigin}/shown");
  exact_http_body(&req, (const uint8_t *)"${text}", sizeof("${text}") - 1u);
  exact_http_send(call, &req, on_greeting, NULL);
}

static void on_add(exact_call *call, const exact_http_reply *reply, void *ud) {
  (void)ud;
  if (!reply->ok) { exact_fail_str(call, exact_str_lit("E_NETWORK"), reply->error); return; }
  exact_answer_addNote(call, (Added){ .status = (double)reply->status, .body = exact_str_from_bytes(reply->body) });
}

static void addNote(Notes *app, exact_call *call, exact_str title) {
  (void)app;
  exact_http_req req = exact_http_post("${apiOrigin}/notes");
  exact_http_body(&req, (const uint8_t *)title.data, title.len);
  exact_http_send(call, &req, on_add, NULL);
}

static void crash(Notes *app, exact_call *call) {
  (void)app; (void)call;
  abort();
}

EXACT_EXPORT(Notes, greeting, addNote, crash);
`;
}

function notesAppKt(apiOrigin, text = 'edit 0') {
  return `import exact.app.*
import exact.types.*

class Notes {
    suspend fun greeting(): String {
        Http.post("${apiOrigin}/shown", "${text}").send()
        return "${text}"
    }

    suspend fun addNote(title: String): Added {
        val reply = Http.post("${apiOrigin}/notes", title).send()
        return Added(status = reply.status.toDouble(), body = reply.body.decodeToString())
    }

    fun crash(): String {
        throw RuntimeException("asked for")
    }
}

val exactApp = exactExport(::Notes, "greeting", "addNote", "crash")
`;
}

async function runLanguageWebLifecycle(fileName, makeSource, brokenSource, expectedCompileNeedle, expectKotlinPreload) {
  const work = mkdtempSync(join(tmpdir(), `exact-appcode-${fileName.replace('.', '-')}-`));
  const app = join(work, 'app');
  const api = startApiServer();
  let browser;
  try {
    mkdirSync(app, { recursive: true });
    writeFileSync(join(app, 'app.json'), notesManifest(api.origin));
    writeFileSync(join(app, 'app.contract'), NOTES_CONTRACT);
    writeFileSync(join(app, fileName), makeSource(api.origin, 'edit 0'));

    browser = await suiteBrowser();
    // 1. Standalone dev and release.
    for (const mode of ['dev', 'release']) {
      const siteDir = join(work, `site-${mode}`);
      buildWeb(app, siteDir, mode === 'dev');
      if (mode === 'release') {
        const html = readFileSync(join(siteDir, 'index.html'), 'utf8');
        expect(html).toMatch(/<link rel="preload" as="fetch" href="\/assets\/app\.[0-9a-f]{12}\.wasm" crossorigin>/);
        if (expectKotlinPreload) {
          expect(html).toMatch(/<link rel="modulepreload" href="\/assets\/exact-kotlin\.[0-9a-f]{12}\.mjs">/);
        }
      }
      const site = serveSite(siteDir);
      const page = await browser.newPage();
      const errors = [];
      page.on('pageerror', (e) => errors.push(String(e)));
      try {
        await page.goto(site.url.href);
        await page.waitForFunction(() => document.querySelector('[data-testid="greeting"]')?.textContent === 'edit 0');
        expect(api.shown).toContain('edit 0');

        await page.getByTestId('add').click();
        await page.waitForFunction(() => document.querySelector('[data-testid="reply"]')?.textContent === '201 milk');

        await page.getByTestId('title').fill('bread');
        await page.getByTestId('add').click();
        await page.waitForFunction(() => document.querySelector('[data-testid="reply"]')?.textContent === '201 bread');

        // Mid-write crash: exactly 1 write, E_UNKNOWN, and clean recovery on next write.
        if (mode === 'dev') {
          const writesBefore = api.notes.length;
          api.setHoldNotes(true);
          await page.getByTestId('title').fill('crashed-write');
          await page.getByTestId('add').click();
          await api.waitForNoteCount(writesBefore + 1);
          await page.getByTestId('end').click();
          await page.waitForFunction(() => document.querySelector('[data-testid="said"]')?.textContent?.includes('E_UNKNOWN'));
          api.setHoldNotes(false);
          expect(api.notes.slice(writesBefore)).toEqual(['crashed-write']);
          await page.getByTestId('title').fill('after-crash');
          await page.getByTestId('add').click();
          await page.waitForFunction(() => document.querySelector('[data-testid="reply"]')?.textContent === '201 after-crash');

          // Reload while a write is in flight: still only 1 write, clean session after reload.
          const writesBeforeReload = api.notes.length;
          api.setHoldNotes(true);
          await page.getByTestId('title').fill('reloaded-write');
          await page.getByTestId('add').click();
          await api.waitForNoteCount(writesBeforeReload + 1);
          await page.reload();
          api.setHoldNotes(false);
          await page.waitForFunction(() => document.querySelector('[data-testid="greeting"]')?.textContent === 'edit 0');
          expect(api.notes.slice(writesBeforeReload)).toEqual(['reloaded-write']);
        }
        expect(errors).toEqual([]);
      } finally {
        await page.context().close();
        site.stop(true);
      }
    }

    // 2. Coexistence beside app.ts in dev and release.
    writeFileSync(join(app, 'app.contract'), COEXIST_NOTES_CONTRACT);
    writeFileSync(join(app, 'app.ts'), 'export function tsDouble(n: number): number { return n * 2; }\n');
    for (const mode of ['dev', 'release']) {
      const siteDir = join(work, `coexist-${mode}`);
      buildWeb(app, siteDir, mode === 'dev');
      const site = serveSite(siteDir);
      const page = await browser.newPage();
      const errors = [];
      page.on('pageerror', (e) => errors.push(String(e)));
      try {
        await page.goto(site.url.href);
        await page.waitForFunction(() => document.querySelector('[data-testid="greeting"]')?.textContent === 'edit 0');
        await page.waitForFunction(() => document.querySelector('[data-testid="ts"]')?.textContent === '4');
        await page.getByTestId('bump').click();
        await page.waitForFunction(() => document.querySelector('[data-testid="ts"]')?.textContent === '6');
        await page.getByTestId('add').click();
        await page.waitForFunction(() => document.querySelector('[data-testid="reply"]')?.textContent === '201 milk');
        expect(errors).toEqual([]);
      } finally {
        await page.context().close();
        site.stop(true);
      }
    }

    // 3. exact dev web: edit reload + compile error leaves running app untouched + recovery.
    writeFileSync(join(app, 'app.contract'), NOTES_CONTRACT);
    rmSync(join(app, 'app.ts'), { force: true });
    const port = await freePort();
    const dev = await startDevWeb(app, port);
    try {
      const page = await browser.newPage();
      try {
        await page.goto(`http://127.0.0.1:${port}/`);
        await page.waitForFunction(() => document.querySelector('[data-testid="greeting"]')?.textContent === 'edit 0');

        writeFileSync(join(app, fileName), makeSource(api.origin, 'edit 1'));
        await api.waitForShown('edit 1', 30000);
        await page.waitForFunction(() => document.querySelector('[data-testid="greeting"]')?.textContent === 'edit 1');

        writeFileSync(join(app, fileName), brokenSource);
        await dev.waitForLog(expectedCompileNeedle);
        expect(await page.getByTestId('greeting').textContent()).toBe('edit 1');
        expect((await fetch(`http://127.0.0.1:${port}/`)).status).toBe(200);
        await page.getByTestId('add').click();
        await page.waitForFunction(() => document.querySelector('[data-testid="reply"]')?.textContent === '201 milk');

        writeFileSync(join(app, fileName), makeSource(api.origin, 'edit 2'));
        await api.waitForShown('edit 2', 30000);
        await page.waitForFunction(() => document.querySelector('[data-testid="greeting"]')?.textContent === 'edit 2');
      } finally {
        await page.context().close();
      }
    } finally {
      await dev.stop();
    }
  } finally {
    await browser?.close();
    api.stop();
    rmSync(work, { recursive: true, force: true });
  }
}

test('app.c works on the web in dev, release, coexistence with app.ts, and live edit/error recovery', async () => {
  await runLanguageWebLifecycle(
    'app.c',
    notesAppC,
    '#include "exact_types.h"\ntypedef struct { int x; } Notes;\nEXACT_EXPORT(Notes, greeting, addNote, crash);\nint bad(void) { return missing; }\n',
    'compile app.c',
    false,
  );
}, 120000);

function notesAppCpp(apiOrigin, text = 'edit 0') {
  return `#include "exact_types.hpp"

struct Notes {
  exact::Task<std::string> greeting() {
    co_await exact::http::post("${apiOrigin}/shown").body("${text}").send();
    co_return std::string("${text}");
  }

  exact::Task<Added> addNote(std::string title) {
    auto reply = co_await exact::http::post("${apiOrigin}/notes").body(title).send();
    co_return Added{ static_cast<double>(reply.status), std::string(reply.text()) };
  }

  exact::Task<std::string> crash() {
    abort();
  }
};

EXACT_EXPORT(Notes, greeting, addNote, crash);
`;
}

test('app.cpp works on the web in dev, release, coexistence with app.ts, and live edit/error recovery', async () => {
  await runLanguageWebLifecycle(
    'app.cpp',
    notesAppCpp,
    '#include "exact_types.hpp"\nstruct Notes { exact::Task<std::string> greeting() { co_return missing; } };\nEXACT_EXPORT(Notes, greeting, addNote, crash);\n',
    'compile app.cpp',
    false,
  );
}, 120000);

function notesAppZig(apiOrigin, text = 'edit 0') {
  return `const exact = @import("exact_app");
const types = @import("exact_types");

pub const exact_sources = .{ "greeting", "addNote", "crash" };

fn onShown(call: *exact.Call, _: exact.HttpReply, _: ?*anyopaque) void {
  call.answer("${text}");
}

fn onAdded(call: *exact.Call, reply: exact.HttpReply, _: ?*anyopaque) void {
  if (!reply.ok) {
    call.fail("E_HTTP", reply.err_msg);
    return;
  }
  call.answer(types.Added{ .status = @floatFromInt(reply.status), .body = reply.body });
}

pub const App = struct {
  pub fn greeting(_: *App, call: *exact.Call) void {
    var req = exact.http.post("${apiOrigin}/shown");
    _ = req.body("${text}");
    req.send(call, null, onShown, null);
  }

  pub fn addNote(_: *App, call: *exact.Call, title: []const u8) void {
    var req = exact.http.post("${apiOrigin}/notes");
    _ = req.body(title);
    req.send(call, null, onAdded, null);
  }

  pub fn crash(_: *App, _: *exact.Call) void {
    @trap();
  }
};
`;
}

test('app.zig works on the web in dev, release, coexistence with app.ts, and live edit/error recovery', async () => {
  if (missing('Zig', process.env.EXACT_ZIG || Bun.which('zig'))) return;
  await runLanguageWebLifecycle(
    'app.zig',
    notesAppZig,
    'const exact = @import("exact_app");\npub const exact_sources = .{ "greeting", "addNote", "crash" };\npub const App = struct { pub fn greeting(_: *App, call: *exact.Call) void { call.answer(missing); } };\n',
    'compile app.zig',
    false,
  );
}, 120000);

function notesAppLaser(apiOrigin, text = 'edit 0') {
  return `use exact_app
use exact_types

const EXACT_SOURCES = "greeting, addNote, crash"

const TAG_SHOWN: u64 = 1
const TAG_ADDED: u64 = 2

record App:
\t_unused: u32

fn greeting(edit app: App, call: u64):
\thttp_post("${apiOrigin}/shown").body("${text}").send(call, TAG_SHOWN, 0)

fn addNote(edit app: App, call: u64, title: u8[]):
\thttp_post("${apiOrigin}/notes").body(title).send(call, TAG_ADDED, 0)

fn crash(edit app: App, call: u64):
\tassert false

fn on_http(edit app: App, call: u64, tag: u64, ctx: u64, reply: HttpReply):
\tif tag == TAG_SHOWN:
\t\tanswer_greeting(call, "${text}")
\t\treturn
\tif not reply.ok:
\t\texact_fail(call, "E_HTTP", reply_error(reply))
\t\treturn
\tanswer_addNote(call, Added(status: f64(reply.status), body: reply_body(reply)))
`;
}

test('app.lsr works on the web in dev, release, coexistence with app.ts, and live edit/error recovery', async () => {
  if (missing('Laser S', process.env.EXACT_LASER_S)) return;
  await runLanguageWebLifecycle(
    'app.lsr',
    notesAppLaser,
    'use exact_app\nuse exact_types\nconst EXACT_SOURCES = "greeting, addNote, crash"\nrecord App:\n\t_unused: u32\nfn greeting(edit app: App, call: u64):\n\tanswer_greeting(call, missing)\n',
    'compile app.lsr',
    false,
  );
}, 120000);

function notesAppBlood(apiOrigin, text = 'edit 0') {
  return `namespace app

pub const EXACT_SOURCES: str = "greeting, addNote, crash"

const TAG_SHOWN: u64 = 1
const TAG_ADDED: u64 = 2

pub struct App {
  pub unused: u32
}

pub fn app_init() -> App {
  App { unused: 0 }
}

pub fn greeting(mut app: App, call: exact.Call) needs { exact.Host } {
  let req = exact.http_body(exact.http_post("${apiOrigin}/shown"), "${text}")
  exact.http_send(req, call, TAG_SHOWN, 0)
}

pub fn addNote(mut app: App, call: exact.Call, title: str) needs { exact.Host } {
  let req = exact.http_body(exact.http_post("${apiOrigin}/notes"), title)
  exact.http_send(req, call, TAG_ADDED, 0)
}

pub fn crash(mut app: App, call: exact.Call) needs { exact.Host } {
  assert false
}

pub fn on_http(mut app: App, call: exact.Call, tag: u64, ctx: u64, reply: exact.HttpReply) needs { exact.Host } {
  let _ = ctx
  if tag == TAG_SHOWN {
    exact_types.answer_greeting(call, "${text}")
    return
  }
  if !reply.ok {
    exact.fail(call, "E_HTTP", exact.reply_error(reply))
    return
  }
  exact_types.answer_addNote(call, exact_types.Added { status: reply.status.to_f64(), body: exact.reply_body(reply) })
}
`;
}

test('app.blood works on the web in dev, release, coexistence with app.ts, and live edit/error recovery', async () => {
  if (missing('Blood', process.env.EXACT_BLOOD || Bun.which('blood'))) return;
  await runLanguageWebLifecycle(
    'app.blood',
    notesAppBlood,
    'namespace app\npub const EXACT_SOURCES: str = "greeting, addNote, crash"\npub struct App { pub unused: u32 }\npub fn app_init() -> App { App { unused: 0 } }\npub fn greeting(mut app: App, call: exact.Call) needs { exact.Host } { exact_types.answer_greeting(call, missing) }\n',
    'compile app.blood',
    false,
  );
}, 120000);

test('dropped calls cancel in-flight requests and several calls wait without blocking each other in Chrome', async () => {
  const work = mkdtempSync(join(tmpdir(), 'exact-app-code-web-conc-'));
  const app = join(work, 'app');
  mkdirSync(app, { recursive: true });
  let slowAborted = false;
  let releaseSlow = null;
  let slowRequests = 0;
  let slowArrived = null;
  const api = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    async fetch(request) {
      const cors = {
        'Access-Control-Allow-Origin': '*',
        'Access-Control-Allow-Methods': 'GET, POST, OPTIONS',
        'Access-Control-Allow-Headers': '*',
      };
      if (request.method === 'OPTIONS') return new Response(null, { status: 204, headers: cors });
      const pathname = new URL(request.url).pathname;
      if (pathname === '/slow') {
        slowRequests++;
        const notify = slowArrived;
        slowArrived = null;
        notify?.();
        await new Promise((resolve) => {
          request.signal.addEventListener('abort', () => {
            slowAborted = true;
            resolve();
          }, { once: true });
          releaseSlow = resolve;
        });
        if (request.signal.aborted) return new Response('aborted', { status: 499, headers: cors });
        return new Response('slow-ok', { status: 200, headers: cors });
      }
      return new Response('fast-ok', { status: 200, headers: cors });
    },
  });
  const origin = `http://127.0.0.1:${api.port}`;
  writeFileSync(
    join(app, 'app.json'),
    JSON.stringify({
      app: { id: 'dev.exact.appcode.webconc', name: 'AppCodeWebConc' },
      grants: [`net.fetch ${origin}`],
    }),
  );
  writeFileSync(
    join(app, 'app.contract'),
    `component App:
  state open = false
  state n = 0
  resource slow = slow() when open as shape string else empty()
  resource fast = fast(n) as shape string else empty()
  action toggle:
    open = !open
  action bump:
    n = n + 1
  view:
    column:
      text slow testId="slow"
      text fast testId="fast"
      button "Toggle" press=toggle testId="toggle"
      button "Bump" press=bump testId="bump"
`,
  );
  writeFileSync(
    join(app, 'app.rs'),
    `use exact_app::{http, Error, State};

#[derive(Default)]
struct Probe {
    dropped: State<u32>,
}

struct OnDrop<'a>(&'a State<u32>, bool);
impl Drop for OnDrop<'_> {
    fn drop(&mut self) {
        if !self.1 {
            self.0.set(self.0.get() + 1);
        }
    }
}

exact_app::export!(Probe: slow, fast);

impl Probe {
    async fn slow(&self) -> Result<String, Error> {
        let mut guard = OnDrop(&self.dropped, false);
        let reply = http::get("${origin}/slow").send().await?;
        guard.1 = true;
        Ok(String::from_utf8_lossy(&reply.body).into_owned())
    }

    async fn fast(&self, n: f64) -> Result<String, Error> {
        let reply = http::get("${origin}/fast").send().await?;
        let body = String::from_utf8_lossy(&reply.body);
        Ok(format!("{n}:{body}:dropped={}", self.dropped.get()))
    }
}
`,
  );
  const siteDir = join(work, 'site');
  let browser;
  try {
    buildWeb(app, siteDir, true);
    const site = serveSite(siteDir);
    browser = await suiteBrowser();
    const page = await browser.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(String(e)));
    try {
      await page.goto(site.url.href);
      await page.waitForFunction(() => document.querySelector('[data-testid="fast"]')?.textContent === '0:fast-ok:dropped=0');

      // 1. Slow server holds one call while another source answers immediately.
      const firstSlow = new Promise((r) => { slowArrived = r; });
      await page.getByTestId('toggle').click();
      await firstSlow;
      await page.getByTestId('bump').click();
      await page.waitForFunction(() => document.querySelector('[data-testid="fast"]')?.textContent === '1:fast-ok:dropped=0');
      expect(await page.getByTestId('slow').textContent()).toBe('');

      // 2. Dropping the waiting call cancels its in-flight HTTP request and runs Drop inside app.rs.
      await page.getByTestId('toggle').click();
      await page.waitForFunction(() => true);
      await page.getByTestId('bump').click();
      await page.waitForFunction(() => document.querySelector('[data-testid="fast"]')?.textContent === '2:fast-ok:dropped=1');
      expect(slowAborted).toBe(true);
      expect(slowRequests).toBe(1);

      // 3. Reopening completes cleanly once the slow server replies.
      slowAborted = false;
      const secondSlow = new Promise((r) => { slowArrived = r; });
      await page.getByTestId('toggle').click();
      await secondSlow;
      releaseSlow?.();
      await page.waitForFunction(() => document.querySelector('[data-testid="slow"]')?.textContent === 'slow-ok');
      expect(errors).toEqual([]);
    } finally {
      await page.context().close();
      site.stop(true);
    }
  } finally {
    await browser?.close();
    api.stop(true);
    rmSync(work, { recursive: true, force: true });
  }
}, 120000);

test.if(HAS_KOTLIN)('app.kt works on the web in dev, release, coexistence with app.ts, and live edit/error recovery', async () => {
  await runLanguageWebLifecycle(
    'app.kt',
    notesAppKt,
    'import exact.app.*\nclass Notes { fun greeting(): String = missing }\nval exactApp = exactExport(::Notes, "greeting", "addNote", "crash")\n',
    'compile app.kt',
    true,
  );
}, 600_000);

test('app.rs combines with dataActor in app.ts, modules app-sources, and mixed build/client routes in Chrome', async () => {
  const work = mkdtempSync(join(tmpdir(), 'exact-appcode-combine-web-'));
  const api = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    fetch(request) {
      const cors = { 'Access-Control-Allow-Origin': '*' };
      if (new URL(request.url).pathname === '/live-feed') {
        return new Response('live-from-http', { status: 200, headers: cors });
      }
      return new Response('not found', { status: 404, headers: cors });
    },
  });
  let browser;
  try {
    browser = await suiteBrowser();

    // 1. dataActor in app.ts beside app.rs + direct fn + navigation reset closing both.
    const actorApp = join(work, 'actor-app');
    const actorSite = join(work, 'actor-site');
    mkdirSync(actorApp, { recursive: true });
    writeFileSync(
      join(actorApp, 'app.json'),
      JSON.stringify({
        app: { id: 'dev.exact.combine.actor', name: 'CombineActor' },
        dataActor: { scope: 'session-reset', sources: ['nextScore'] },
      }),
    );
    writeFileSync(
      join(actorApp, 'app.contract'),
      `routes nav:
  tab home "/"
  tab account "/account"
    when signedIn else redirect signedOut
  signedOut "/out"
component App:
  state signedIn = true
  state step = 1
  resource banner = banner(step) as shape string
  resource score = nextScore(step) as shape number
  action bump:
    step = step + 1
  action leave:
    signedIn = false
  view:
    column:
      text \`\${top(nav).name}:\${banner}:\${score}\` testId="status"
      button "Bump" press=bump testId="bump"
      button "Leave" press=leave testId="leave"
`,
    );
    writeFileSync(
      join(actorApp, 'app.rs'),
      `use exact_app::Error;
use std::cell::Cell;
#[derive(Default)]
struct ActorRust { calls: Cell<u32> }
exact_app::export!(ActorRust: banner; scale);
impl ActorRust {
    async fn banner(&self, step: f64) -> Result<String, Error> {
        let next = self.calls.get() + 1;
        self.calls.set(next);
        Ok(format!("rs#{next}@{}", step as u32))
    }
}
fn scale(value: f64) -> f64 { value * 10.0 }
`,
    );
    writeFileSync(
      join(actorApp, 'app.ts'),
      `import { scale } from "exact:app";
let total = 0;
export function nextScore(step: number): number {
  total += scale(step);
  return total;
}
`,
    );
    buildWeb(actorApp, actorSite, false);
    const actorServer = serveSite(actorSite);
    try {
      const page = await browser.newPage();
      const errors = [];
      page.on('pageerror', (e) => errors.push(String(e)));
      await page.goto(actorServer.url.href);
      await page.waitForFunction(() => document.querySelector('[data-testid="status"]')?.textContent === 'home:rs#1@1:10');
      await page.getByTestId('bump').click();
      await page.waitForFunction(() => document.querySelector('[data-testid="status"]')?.textContent === 'home:rs#2@2:30');
      await page.getByTestId('leave').click();
      // Both actors answer the open reads again as soon as the session resets.
      await page.waitForFunction(() => document.querySelector('[data-testid="status"]')?.textContent === 'signedOut:rs#1@2:20');
      await page.getByTestId('bump').click();
      await page.waitForFunction(() => document.querySelector('[data-testid="status"]')?.textContent === 'signedOut:rs#2@3:50');
      expect(errors).toEqual([]);
      await page.context().close();
    } finally {
      actorServer.stop(true);
    }

    // 2. modules: ["app-sources"] (modules/web/index.mjs) beside app.rs.
    const ownedApp = join(work, 'owned-app');
    const ownedSite = join(work, 'owned-site');
    mkdirSync(join(ownedApp, 'modules/web'), { recursive: true });
    writeFileSync(
      join(ownedApp, 'app.json'),
      JSON.stringify({
        app: { id: 'dev.exact.combine.owned', name: 'CombineOwned' },
        modules: ['app-sources'],
      }),
    );
    writeFileSync(
      join(ownedApp, 'app.contract'),
      `component App:
  resource greeting = greeting() as shape string
  resource extra = fromModule() as shape string
  view:
    column:
      text greeting testId="greeting"
      text extra testId="extra"
`,
    );
    writeFileSync(
      join(ownedApp, 'app.rs'),
      `use exact_app::Error;
#[derive(Default)]
struct OwnedRs;
exact_app::export!(OwnedRs: greeting);
impl OwnedRs {
    async fn greeting(&self) -> Result<String, Error> { Ok("rust-owned".into()) }
}
`,
    );
    writeFileSync(
      join(ownedApp, 'modules/web/index.mjs'),
      `export function implementation() { return { fromModule: () => "module-owned" }; }\n`,
    );
    buildWeb(ownedApp, ownedSite, false);
    const ownedServer = serveSite(ownedSite);
    try {
      const page = await browser.newPage();
      const errors = [];
      page.on('pageerror', (e) => errors.push(String(e)));
      await page.goto(ownedServer.url.href);
      await page.waitForFunction(() => document.querySelector('[data-testid="greeting"]')?.textContent === 'rust-owned');
      await page.waitForFunction(() => document.querySelector('[data-testid="extra"]')?.textContent === 'module-owned');
      expect(errors).toEqual([]);
      await page.context().close();
    } finally {
      ownedServer.stop(true);
    }

    // 3. Mixed render=build (pure app.rs baked into HTML) + render=client (live HTTP app.rs).
    const mixedApp = join(work, 'mixed-app');
    const mixedSite = join(work, 'mixed-site');
    const apiOrigin = `http://127.0.0.1:${api.port}`;
    mkdirSync(mixedApp, { recursive: true });
    writeFileSync(
      join(mixedApp, 'app.json'),
      JSON.stringify({
        app: { id: 'dev.exact.combine.mixed', name: 'CombineMixed' },
        grants: [`net.fetch ${apiOrigin}`],
      }),
    );
    writeFileSync(
      join(mixedApp, 'app.contract'),
      `routes nav:
  home "/" render=build
  live "/live" render=client
type Feed = { body: string }
component App:
  resource banner = banner() as shape string
  resource feed = liveFeed() as shape Feed
  action goLive:
    nav = push(nav, "/live")
  view:
    column:
      if top(nav).name == "home":
        text banner testId="banner"
        button "Live" press=goLive testId="go-live"
      else:
        text feed.body testId="feed"
`,
    );
    writeFileSync(
      join(mixedApp, 'app.rs'),
      `use exact_app::{http, Error};
use exact_types::Feed;
#[derive(Default)]
struct Mixed;
exact_app::export!(Mixed: banner, liveFeed);
impl Mixed {
    async fn banner(&self) -> Result<String, Error> { Ok("baked-static".into()) }
    async fn live_feed(&self) -> Result<Feed, Error> {
        let reply = http::get("${apiOrigin}/live-feed").send().await?;
        Ok(Feed { body: String::from_utf8_lossy(&reply.body).into_owned() })
    }
}
`,
    );
    buildWeb(mixedApp, mixedSite, false);
    expect(readFileSync(join(mixedSite, 'index.html'), 'utf8')).toContain('baked-static');
    const mixedServer = serveSite(mixedSite);
    try {
      const page = await browser.newPage();
      const errors = [];
      page.on('pageerror', (e) => errors.push(String(e)));
      await page.goto(mixedServer.url.href);
      expect(await page.getByTestId('banner').textContent()).toBe('baked-static');
      await page.getByTestId('go-live').click();
      await page.waitForFunction(() => document.querySelector('[data-testid="feed"]')?.textContent === 'live-from-http');
      await page.goto(`${mixedServer.url.href}live`);
      await page.waitForFunction(() => document.querySelector('[data-testid="feed"]')?.textContent === 'live-from-http');
      expect(errors).toEqual([]);
      await page.context().close();
    } finally {
      mixedServer.stop(true);
    }
  } finally {
    await browser?.close();
    api.stop(true);
    rmSync(work, { recursive: true, force: true });
  }
}, 180000);
