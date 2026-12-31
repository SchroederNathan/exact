// The guide's paged list and upload in a browser, against a deployment that the test plays.
// SDK_MATRIX names a folder with the pinned `convex`.
import { afterAll, beforeAll, expect, test } from 'bun:test';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { suiteBrowser } from '../../../../tools/browser/launch.mjs';
import { webPublisher } from '../../../../web/tests/support/browser.mjs';

const guide = readFileSync('docs/site/pages/typescript.md', 'utf8');
const block = (heading, kind) =>
  guide.split(`\n### ${heading}\n`)[1].split('\n### ')[0].split('```' + kind + '\n')[1].split('```\n')[0];
const LIST = 'Load a Convex list page by page', FILE = 'Send a file to Convex';
const API = `import { anyApi, type FunctionReference as F, type PaginationOptions, type PaginationResult } from "convex/server"
import type { GenericId } from "convex/values"
type Message = { _id: GenericId<"messages">; body: string }
export const api = anyApi as unknown as {
  messages: { page: F<"query", "public", { channel: string; paginationOpts: PaginationOptions }, PaginationResult<Message>> }
  files: {
    generateUploadUrl: F<"mutation", "public", {}, string>
    save: F<"mutation", "public", { storageId: GenericId<"_storage"> }, null>
  }
}
`;
const CORS = { 'access-control-allow-origin': '*', 'access-control-allow-headers': 'content-type' };
const root = mkdtempSync(join(tmpdir(), 'exact-convex-files-'));
let deployment, play;

const stamp = n => { const bytes = Buffer.alloc(8); bytes.writeBigUInt64LE(BigInt(n)); return bytes.toString('base64'); };

/** The rows from a cursor to the end that the first answer fixed, newest first. */
function page(query) {
  const { numItems, cursor } = query.args[0].paginationOpts, rows = play.rows.toSorted((a, b) => b - a);
  const after = rows.filter(n => cursor === null || n < Number(cursor));
  query.end ??= after.length > numItems ? after[numItems - 1] : 0;
  const shown = after.filter(n => n >= query.end);
  return { page: shown.map(n => ({ _id: 'm' + n, body: 'body ' + n })), isDone: query.end === 0, continueCursor: String(query.end) };
}

function transition({ data, send }, change) {
  const wire = v => ({ ...v, ts: stamp(v.ts) }), startVersion = wire(data.version);
  data.version = { ...data.version, ...change, ts: data.version.ts + 1 };
  const modifications = [...data.queries.values()].map(query =>
    ({ type: 'QueryUpdated', queryId: query.queryId, value: page(query), logLines: [], journal: String(query.end) }));
  send(JSON.stringify({ type: 'Transition', startVersion, endVersion: wire(data.version), modifications }));
}

function answer(socket, text) {
  const m = JSON.parse(text), { data } = socket;
  if (m.type === 'ModifyQuerySet') {
    for (const change of m.modifications) {
      if (change.type === 'Add') data.queries.set(change.queryId, change);
      else data.queries.delete(change.queryId);
    }
    transition(data.wire, { querySet: m.newVersion });
  } else if (m.type === 'Mutation') {
    if (m.udfPath === 'files:save') play.saved.push(m.args[0].storageId);
    const result = m.udfPath === 'files:save' ? null : deployment.url.origin + '/api/storage/upload?token=T';
    socket.send(JSON.stringify({ type: 'MutationResponse', requestId: m.requestId, success: true, result, ts: stamp(data.version.ts + 1), logLines: [] }));
    transition(data.wire, {});
  }
}

function publish(heading, name, sources) {
  const app = join(root, name), manifest = JSON.parse(block('Use Convex', 'json'));
  manifest.dataActor.sources = sources;
  mkdirSync(join(app, 'convex/_generated'), { recursive: true });
  cpSync(join(process.env.SDK_MATRIX, 'node_modules/convex'), join(app, 'node_modules/convex'), { recursive: true });
  const { host, origin } = deployment.url;
  const files = {
    'app.json': JSON.stringify(manifest), 'convex/_generated/api.ts': API,
    'app.contract': block(heading, 'contract app.contract'),
    'app.ts': block(heading, 'ts app.ts').replaceAll('wss://happy-animal-123.convex.cloud', 'ws://' + host)
      .replaceAll('https://happy-animal-123.convex.cloud', origin),
  };
  for (const [file, text] of Object.entries(files)) writeFileSync(join(app, file), text);
  const run = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', join(root, name + '-site')],
    { env: { ...process.env, CONVEX_URL: origin } });
  expect(run.exitCode, run.stdout.toString() + run.stderr.toString()).toBe(0);
}

beforeAll(() => {
  deployment = Bun.serve({
    hostname: '127.0.0.1', port: 0,
    async fetch(request, server) {
      const { pathname } = new URL(request.url);
      if (pathname === '/api/storage/upload') {
        if (request.method === 'OPTIONS') return new Response(null, { headers: CORS });
        const { headers } = request, body = Buffer.from(await request.arrayBuffer());
        if (play.refuses) return Response.json({ code: 'StorageUploadExpired' }, { status: 403, headers: CORS });
        play.files.push({ type: headers.get('content-type'), cookie: headers.get('cookie'), body });
        return Response.json({ storageId: 'kg2picture' }, { headers: CORS });
      }
      return server.upgrade(request, { data: { version: { querySet: 0, identity: 0, ts: 0 }, queries: new Map() } })
        ? undefined : new Response(null, { status: 400 });
    },
    websocket: {
      open(socket) {
        socket.data.wire = { data: socket.data, send: text => socket.send(text) };
        play.sockets.push(socket.data.wire);
      },
      message: answer,
    },
  });
  publish(LIST, 'list', ['messages', 'older']);
  publish(FILE, 'file', ['attach', 'sent']);
});

afterAll(() => {
  deployment?.stop(true);
  rmSync(root, { recursive: true, force: true });
});

const nothing = () => ({ rows: [], files: [], saved: [], sockets: [], refuses: false });

/** Opens a published app on an origin of its own and gives it to `check`. */
async function withPage(name, engine, check) {
  play = nothing();
  const site = join(root, name + '-site');
  const pages = Bun.serve({
    hostname: '127.0.0.1', port: 0,
    fetch: request => {
      const { pathname } = new URL(request.url);
      return new Response(Bun.file(join(site, pathname === '/' ? 'index.html' : pathname)));
    },
  });
  const browser = await suiteBrowser(engine);
  try {
    const page = await browser.newPage(), errors = [];
    page.setDefaultTimeout(10_000);
    page.on('pageerror', error => errors.push(String(error)));
    await check(page, pages.url.href);
    expect(errors).toEqual([]);
  } finally {
    await browser.close();
    pages.stop(true);
  }
}

/** The package, from a folder that has the pinned `convex`. */
function convexPackage() {
  const copy = join(root, 'list/package.ts');
  cpSync('modules/packages/convex/index.ts', copy);
  return import(copy);
}

/** The paginated query of the double, with 50 rows, outside a browser. */
async function pagedQuery() {
  play = nothing();
  play.rows = Array.from({ length: 50 }, (_, i) => i + 1);
  const { convex, convexPages } = await convexPackage();
  return convexPages(convex(deployment.url.origin), 'messages:page', 20);
}

test('loadMore finds a list by the values of its arguments', async () => {
  const pages = await pagedQuery();
  const bytes = n => Uint8Array.of(n).buffer;
  const list = pages.live({ channel: 'general', thread: bytes(1) });
  await list.next();
  expect(pages.loadMore({ channel: 'general', thread: bytes(2) })).toBe(false);
  expect(pages.loadMore({ thread: bytes(1), channel: 'general' })).toBe(true);
  await list.return();
});

test('an error of show ends its own list and no other', async () => {
  const pages = await pagedQuery();
  let broken = false;
  // An app can throw any value.
  const bad = pages.live({}, rows => { if (broken) throw 'no name'; return rows; });
  const good = pages.live({});
  await Promise.all([bad.next(), good.next()]);
  broken = true;
  expect(pages.loadMore({})).toBe(true);
  expect((await bad.next()).value.status).toBe('LoadingMore');
  expect(await bad.next().catch(error => error)).toBe('no name');
  expect((await good.next()).value.status).toBe('LoadingMore');
  expect((await good.next()).value.results.length).toBe(40);
  await good.return();
});

test('loadMore waits while a list starts again', async () => {
  const { convexPages } = await convexPackage();
  const asked = [];
  const live = (query, args, show) => {
    const { promise, reject } = Promise.withResolvers();
    asked.push({ show, reject });
    return { next: () => promise, return: async () => {} };
  };
  const pages = convexPages({ live }, 'messages:page', 1);
  const list = pages.live({});
  asked[0].show({ page: [2], isDone: false, continueCursor: '2' });
  expect((await list.next()).value.status).toBe('CanLoadMore');
  asked[0].reject(Error('InvalidCursor'));
  await Bun.sleep(0);
  expect(asked.length).toBe(2);
  expect(pages.loadMore({})).toBe(false);
  await list.return();
});

test('a scrolled list loads its pages, and a row between two pages appears once', async () => {
  await withPage('list', 'chromium', async (page, url) => {
    play.rows = Array.from({ length: 50 }, (_, i) => i + 1);
    await page.goto(url);
    await page.getByText('body 50', { exact: true }).waitFor();
    play.rows.push(51);
    transition(play.sockets[0], {});
    await page.getByText('body 51', { exact: true }).waitFor();
    // Scrolls the list to `top` and returns the rows in view.
    const scroll = top => page.evaluate(async top => {
      const list = [...document.querySelectorAll('*')].find(e => e.clientHeight === 400 && e.scrollHeight > 400);
      list.scrollTop = top ?? list.scrollHeight;
      await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
      const box = e => e.getBoundingClientRect(), view = box(list);
      const rows = [...list.querySelectorAll('*')].filter(e => !e.children.length && e.textContent.startsWith('body ')
        && box(e).bottom > view.top && box(e).top < view.bottom).sort((a, b) => box(a).top - box(b).top);
      return { rows: rows.map(e => e.textContent), end: list.scrollTop + 400 >= list.scrollHeight - 1 };
    }, top);
    while (!await page.getByText('No older messages').isVisible()) await scroll();
    const seen = [];
    for (let top = 0, end = false; !end; top += 200) {
      const view = await scroll(top);
      expect(new Set(view.rows).size).toBe(view.rows.length);
      seen.push(...view.rows);
      end = view.end;
    }
    expect([...new Set(seen)]).toEqual(Array.from({ length: 51 }, (_, i) => 'body ' + (51 - i)));
    expect(play.sockets[0].data.queries.size).toBe(3);
  });
}, 60_000);

test.each(['chromium', 'webkit'])('a chosen file arrives byte for byte with its progress in %s', async engine => {
  await withPage('file', engine, async (page, url) => {
    const buffer = Buffer.from(Uint32Array.from({ length: 400_000 }, (_, i) => Math.imul(i, 2654435761)).buffer);
    await page.goto(url);
    // The deployment has the page's host, so a request with credentials would carry this.
    await page.evaluate(() => { document.cookie = 'session=secret'; });
    if (engine === 'chromium') {
      const network = await page.context().newCDPSession(page);
      await network.send('Network.emulateNetworkConditions', { offline: false, latency: 0, downloadThroughput: -1, uploadThroughput: 1_000_000 });
    }
    const input = page.getByLabel('Picture');
    await input.setInputFiles({ name: 'a.png', mimeType: 'image/png', buffer });
    if (engine === 'chromium') await page.getByText(/^Sending [1-9]\d?%$/).waitFor();
    await page.getByText('Sent', { exact: true }).waitFor();
    const [{ type, cookie, body }] = play.files;
    expect({ type, cookie, same: body.equals(buffer) }).toEqual({ type: 'image/png', cookie: null, same: true });
    expect(play.saved).toEqual(['kg2picture']);

    play.refuses = true;
    await input.setInputFiles({ name: 'b.png', mimeType: 'image/png', buffer: Buffer.from('b') });
    await page.getByText('Could not send the picture.').waitFor();
    expect(play.saved).toEqual(['kg2picture']);
  });
}, 60_000);
