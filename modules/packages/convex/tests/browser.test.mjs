// The guide's Convex apps (docs/site/pages/typescript.md) keep a sign-in across reloads and tabs.
// The test's server is the site, a Convex deployment with Convex Auth. It needs
// SDK_MATRIX, a directory with `convex` in its node_modules.
import { afterAll, afterEach, beforeAll, expect, test } from 'bun:test';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { webPublisher } from '../../../../web/tests/support/browser.mjs';
import { suiteBrowser } from '../../../../tools/browser/launch.mjs';

const guide = readFileSync(join(import.meta.dir, '../../../../docs/site/pages/typescript.md'), 'utf8');
const between = (text, from, to) => {
  const start = text.indexOf(from);
  if (start < 0) throw Error('The guide has no ' + from);
  return text.slice(start + from.length, text.indexOf(to, start + from.length));
};
const section = heading => between(guide, `\n### ${heading}\n`, '\n### ');
const blocks = (heading, name) => section(heading).split('```' + name + '\n').slice(1).map(text => text.split('```\n')[0]);
const KEEP = 'Keep the Convex sign-in on the web';

const API = `import { anyApi, type FunctionReference as F } from "convex/server"
type Tokens = { accessToken: string; refreshToken: string }
type SignIn = { status: "complete"; tokens: Tokens } | { status: "error"; userError: { error: string } }
export const api = anyApi as unknown as {
  auth: {
    signInWithUsernamePassword: F<"mutation", "public", { username: string; password: string }, SignIn>
    refreshSession: F<"mutation", "public", { refreshToken: string }, { kind: "rotated"; tokens: Tokens } | { kind: "noSession" }>
    signOut: F<"mutation", "public", { refreshToken: string }, null>
  }
  messages: { list: F<"query", "public", { channel: string }, string[]> }
}
`;

const root = mkdtempSync(join(tmpdir(), 'exact-convex-'));
const site = join(root, 'app/site');
let browser, server, context, play;

/** What the servers know and how they behave in one test. */
const fresh = () => ({
  life: 3600, serial: 0, access: new Map(), sessions: new Map(), exchanges: 0, running: 0, most: 0, revoked: [],
  // A test sets one to a promise, and the answer waits for it.
  signIn: null, signOut: null, refresh: null,
});

function access(user) {
  const iat = Math.floor(Date.now() / 1000), part = value => Buffer.from(JSON.stringify(value)).toString('base64url');
  const token = [part({ alg: 'none' }), part({ sub: user, iat, exp: iat + play.life, n: ++play.serial }), 'SIGNATURE'].join('.');
  play.access.set(token, user);
  return token;
}
function tokens(user, family = {}) {
  const refreshToken = 'REFRESH' + ++play.serial;
  play.newest = refreshToken;
  play.sessions.set(refreshToken, { user, used: false, family });
  return { accessToken: access(user), refreshToken };
}

const functions = {
  async 'auth:signInWithUsernamePassword'({ username, password }) {
    if (play.signIn) play.asked();
    await play.signIn;
    return password === 'right'
      ? { status: 'complete', tokens: tokens(username) } : { status: 'error', userError: { error: 'INVALID_CREDENTIALS' } };
  },
  async 'auth:refreshSession'({ refreshToken }) {
    const session = play.sessions.get(refreshToken);
    play.exchanges++;
    if (play.refresh) play.asked();
    await play.refresh;
    // As in Convex Auth 2.1, a token whose reply was lost works again until a later one is used.
    if (!session || session.used && session.family.used !== session) return { kind: 'noSession' };
    session.used = true;
    session.family.used = session;
    return { kind: 'rotated', tokens: tokens(session.user, session.family) };
  },
  async 'auth:signOut'({ refreshToken }) {
    play.revoked.push(refreshToken);
    if (play.signOut) play.asked();
    await play.signOut;
    play.sessions.delete(refreshToken);
    return null;
  },
};

const stamp = n => { const bytes = Buffer.alloc(8); bytes.writeBigUInt64LE(BigInt(n)); return bytes.toString('base64'); };
function transition(socket, change) {
  const { data } = socket, wire = v => ({ ...v, ts: stamp(v.ts) }), startVersion = wire(data.version);
  data.version = { ...data.version, ...change, ts: data.version.ts + 1 };
  const modifications = !data.user ? [] : [...data.queries].map(queryId =>
    ({ type: 'QueryUpdated', queryId, value: ['for ' + data.user], logLines: [], journal: null }));
  socket.send(JSON.stringify({ type: 'Transition', startVersion, endVersion: wire(data.version), modifications }));
}
async function message(socket, text) {
  const m = JSON.parse(text), { data } = socket;
  if (m.type === 'Authenticate') {
    data.user = play.access.get(m.value);
    transition(socket, { identity: m.baseVersion + 1 });
  } else if (m.type === 'ModifyQuerySet') {
    for (const { type, queryId } of m.modifications) type === 'Add' ? data.queries.add(queryId) : data.queries.delete(queryId);
    transition(socket, { querySet: m.newVersion });
  } else if (m.type === 'Mutation') {
    play.most = Math.max(play.most, ++play.running);
    const result = await functions[m.udfPath](m.args[0]);
    play.running--;
    socket.send(JSON.stringify({ type: 'MutationResponse', requestId: m.requestId, success: true, result, ts: stamp(data.version.ts + 1), logLines: [] }));
    transition(socket, {});
  }
}

/** Publishes the guide's app with the store of the guide. */
function publish() {
  const app = join(root, 'app'), [source] = blocks('Sign in to Convex', 'ts app.ts');
  const origin = 'ws://127.0.0.1:' + server.port, [imported, client] = blocks(KEEP, 'ts')[0].split('\n\n');
  const manifest = JSON.parse(blocks('Use Convex', 'json')[0]);
  manifest.dataActor.sources = ['messages', 'connection', 'account', 'resume', 'signIn', 'signOut'];
  const swap = (text, from, to) => { if (!text.includes(from)) throw Error('The guide has no ' + from); return text.replace(from, to); };
  // The buttons do what the guide's screen has no control for: a sign-in on top of another or during
  // a sign-out, a reset alone, and a sign-out during a restore or while nobody is signed in.
  let contract = swap(blocks('Sign in to Convex', 'contract app.contract')[0], '    column gap=8 padding=16:\n',
    '    column gap=8 padding=16:\n      button "Enter again" press=again\n      button "Enter wrongly" press=wrongly\n      button "Start over" press=restart\n      button "Leave" press=exit\n      for row in list key=row:\n        text row\n');
  contract = swap(contract, '  action exit:\n', '  action again:\n    send entered = signIn("robin", "right")\n  action wrongly:\n    send entered = signIn("robin", "wrong")\n  action restart:\n    nav = reset(nav, path("home"))\n  action exit:\n');
  mkdirSync(join(app, 'convex/_generated'), { recursive: true });
  cpSync(join(process.env.SDK_MATRIX, 'node_modules/convex'), join(app, 'node_modules/convex'), { recursive: true });
  const written = {
    'app.json': JSON.stringify(manifest), 'app.contract': contract, 'convex/_generated/api.ts': API,
    'app.ts': imported + '\n' + swap(swap(source, 'wss://happy-animal-123.convex.cloud', origin),
      'const client = convexAccount(import.meta.env.CONVEX_URL, convexAuth(api.auth))', 
      // An exchange over HTTP fails without a network, where the Convex client waits.
      swap(client.trim(), 'convexAuth(api.auth)', '{ ...auth, refresh: (mutate, token) => "offline" in globalThis ? Promise.reject(Error("offline")) : auth.refresh(mutate, token) }')
        .replace('const client', 'const auth = convexAuth(api.auth)\nconst client')),
  };
  for (const [file, text] of Object.entries(written)) writeFileSync(join(app, file), text);
  const run = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site],
    { env: { ...process.env, CONVEX_URL: 'http://127.0.0.1:' + server.port } });
  expect(run.exitCode, run.stdout.toString() + run.stderr.toString()).toBe(0);
}

beforeAll(async () => {
  server = Bun.serve({
    hostname: '127.0.0.1', port: 0,
    async fetch(request, server) {
      const { pathname } = new URL(request.url);
      if (pathname.startsWith('/api/')) {
        const data = { version: { querySet: 0, identity: 0, ts: 0 }, queries: new Set() };
        return server.upgrade(request, { data }) ? undefined : new Response(null, { status: 400 });
      }
      const file = Bun.file(join(site, pathname));
      return new Response(await file.exists() ? file : Bun.file(join(site, 'index.html')));
    },
    websocket: { message },
  });
  publish();
  browser = await suiteBrowser();
}, 300_000);
afterEach(async () => {
  await context?.close();
  context = undefined;
});
afterAll(async () => {
  await browser?.close();
  server?.stop(true);
  rmSync(root, { recursive: true, force: true });
});

async function start(options) {
  play = Object.assign(fresh(), options);
  context = await browser.newContext();
  const errors = [];
  context.on('weberror', error => errors.push(error.error().message));
  return errors;
}
async function tab() {
  const page = await context.newPage();
  page.setDefaultTimeout(15_000);
  await page.goto(server.url.href);
  return page;
}
const press = (page, name) => page.getByRole('button', { name, exact: true }).click();
async function signIn(page, name, password = 'right') {
  await page.getByLabel('Name').fill(name);
  await page.getByLabel('Password').fill(password);
  await press(page, 'Sign in');
}
const shows = (page, text) => page.getByText(text, { exact: true }).waitFor();
const signedOut = page => page.getByRole('button', { name: 'Sign in', exact: true }).waitFor();
async function exchanged(count) {
  for (const end = Date.now() + 15_000; play.exchanges < count; await Bun.sleep(50)) {
    if (Date.now() > end) throw Error(`${play.exchanges} of ${count} exchanges`);
  }
}
const stored = page => page.evaluate(() => localStorage.getItem('exact.convex messages'));
/** Runs `work` while the server holds back its answer to `name`, once it has the question. */
async function during(name, work, ask) {
  const answer = Promise.withResolvers(), asked = Promise.withResolvers();
  play[name] = answer.promise;
  play.asked = asked.resolve;
  await ask();
  await asked.promise;
  await work(answer.resolve);
  answer.resolve();
  play[name] = null;
}

const removed = page => page.waitForFunction(() => localStorage.getItem('exact.convex messages') === null);
const settled = page => page.getByRole('button', { name: 'Sign out', exact: true, disabled: false }).waitFor();
const REFUSED = 'Check the name and the password.';

test('tabs share a sign-in across reloads and resets', async () => {
  const errors = await start();
  const first = await tab(), second = await tab();
  await signedOut(first);
  await signedOut(second);
  expect(play.exchanges).toBe(0);
  await signIn(first, 'kit');
  await shows(first, 'for kit');
  await shows(second, 'for kit');

  await first.reload();
  await shows(first, 'for kit');
  expect(await stored(first)).toContain('REFRESH');
  expect(await stored(first)).not.toContain('SIGNATURE');

  // A reset alone starts a new client, which finds the sign-in.
  const before = play.exchanges;
  await press(first, 'Start over');
  await exchanged(before + 1);
  await shows(first, 'for kit');

  await press(first, 'Sign out');
  await signedOut(first);
  await signedOut(second);
  expect(play.revoked).toEqual([play.newest]);
  await removed(first);
  await first.reload();
  await signedOut(first);

  // Somebody else signs in, in the other tab.
  await signIn(second, 'robin');
  await shows(second, 'for robin');
  await shows(first, 'for robin');
  expect(errors).toEqual([]);
}, 60_000);

test('a wrong password on top of a sign-in signs everyone out', async () => {
  const errors = await start();
  const first = await tab(), second = await tab();
  await signIn(first, 'kit');
  await shows(second, 'for kit');
  await shows(first, 'for kit');
  await press(first, 'Enter wrongly');
  await shows(first, REFUSED);
  await signedOut(second);
  await removed(first);
  await shows(first, REFUSED);
  await first.reload();
  await signedOut(first);
  expect(errors).toEqual([]);
}, 60_000);

test('a sign-in replaces an account that another tab is refreshing', async () => {
  const errors = await start();
  const first = await tab();
  await signIn(first, 'kit');
  await shows(first, 'for kit');
  let second;
  await during('refresh', async answer => {
    await press(first, 'Enter again');
    await first.waitForFunction(async () => (await navigator.locks.query()).pending.length === 1);
    answer();
    await shows(first, 'for robin');
  }, async () => { second = await tab(); });
  await shows(second, 'for robin');
  await first.reload();
  await shows(first, 'for robin');
  expect(play.most).toBe(1);
  expect(errors).toEqual([]);
}, 60_000);

test('one tab at a time exchanges the token, also after a reset during an exchange', async () => {
  // The client asks for the next token ten seconds before this one expires.
  const errors = await start({ life: 12 });
  const pages = [await tab(), await tab(), await tab()];
  await signIn(pages[0], 'kit');
  for (const page of pages) await shows(page, 'for kit');
  await exchanged(12);
  expect(play.most).toBe(1);
  for (const page of pages) await shows(page, 'for kit');

  await pages[1].close();
  await pages[2].close();
  const [page] = pages;
  await during('refresh', async () => {
    const before = play.exchanges;
    await press(page, 'Start over');
    // The new client has the lock although the exchange before it never ended on the page.
    await exchanged(before + 1);
  }, async () => {});
  await shows(page, 'for kit');
  await exchanged(play.exchanges + 1);
  await page.reload();
  await shows(page, 'for kit');
  expect(errors).toEqual([]);
}, 60_000);

test('a sign-out ends the session whose token another tab has exchanged', async () => {
  await start();
  const first = await tab();
  await signIn(first, 'kit');
  await shows(first, 'for kit');
  const second = await tab();
  await shows(second, 'for kit');
  expect(play.exchanges).toBe(1);
  await press(first, 'Sign out');
  await signedOut(first);
  await signedOut(second);
  expect(play.revoked).toEqual([play.newest]);
}, 60_000);

for (const answers of [true, false]) {
  test(`a sign-in during a slow sign-out ${answers ? 'with' : 'without'} an answer decides`, async () => {
    const errors = await start();
    const page = await tab();
    await signIn(page, 'kit');
    await shows(page, 'for kit');
    await during('signOut', async answer => {
      await press(page, 'Enter again');
      await shows(page, 'for robin');
      if (answers) answer();
      // The sign-out has ended once its button works again.
      await settled(page);
    }, () => press(page, 'Sign out'));
    await shows(page, 'for robin');

    await during('signOut', async answer => {
      await press(page, 'Enter wrongly');
      if (answers) answer();
      await signedOut(page);
    }, () => press(page, 'Sign out'));
    await signedOut(page);
    await removed(page);
    await page.reload();
    await signedOut(page);
    expect(errors).toEqual([]);
  }, 60_000);
}

test('a sign-out waits for a new sign-in that takes longer than its own limit', async () => {
  const errors = await start();
  const page = await tab();
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  await page.clock.install();
  await during('signOut', () => during('signIn', async answer => {
    await page.clock.fastForward(4000);
    answer();
    await shows(page, 'for robin');
  }, () => press(page, 'Enter again')), () => press(page, 'Sign out'));
  await settled(page);
  await shows(page, 'for robin');
  expect(errors).toEqual([]);
}, 60_000);

test('an exchange that failed is tried again after one second', async () => {
  await start();
  const page = await tab();
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  await page.clock.install();
  await page.clock.pauseAt(Date.now() + 60_000);
  await page.evaluate(() => {
    const request = navigator.locks.request.bind(navigator.locks);
    globalThis.failed = 0;
    navigator.locks.request = (...args) => request(...args).catch(error => { failed++; throw error; });
    globalThis.offline = true;
  });
  await press(page, 'Start over');
  await page.waitForFunction(() => failed === 1, undefined, { polling: 'raf' });
  await page.evaluate(() => { delete globalThis.offline; });
  await page.clock.runFor(1000);
  await exchanged(1);
  await page.clock.resume();
  await shows(page, 'for kit');
}, 60_000);

test('a sign-out without an answer ends here and in the other tab, which can sign in at once', async () => {
  await start();
  const first = await tab(), second = await tab();
  await signIn(first, 'kit');
  await shows(first, 'for kit');
  await shows(second, 'for kit');
  await during('signOut', async () => {
    await signedOut(first);
    await signedOut(second);
    await signIn(second, 'robin');
    await shows(second, 'for robin');
    await shows(first, 'for robin');
  }, () => press(first, 'Sign out'));
}, 60_000);

test('signing out during a restore leaves nobody signed in', async () => {
  const errors = await start();
  const page = await tab();
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  await during('refresh', async () => {
    await press(page, 'Leave');
    await signedOut(page);
  }, () => page.reload());
  await removed(page);
  await page.reload();
  await signedOut(page);
  expect(play.exchanges).toBe(1);
  expect(errors).toEqual([]);
}, 60_000);

test('without storage the sign-in lasts on this page, and a token left behind is reported', async () => {
  await start();
  const page = await tab();
  const block = name => page.evaluate(name => {
    Storage.prototype[name] = () => { throw new DOMException('blocked', 'SecurityError') };
  }, name);
  await block('setItem');
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  expect(await stored(page)).toBe(null);
  await page.reload();
  await signedOut(page);

  await signIn(page, 'robin');
  await shows(page, 'for robin');
  await block('removeItem');
  await press(page, 'Sign out');
  await shows(page, 'This device may still keep the sign-in.');
  await signedOut(page);
  expect(play.revoked).toEqual([play.newest]);
}, 60_000);

test('a page that cannot read storage signs in and out', async () => {
  const errors = await start();
  const block = names => { for (const name of names) Storage.prototype[name] = () => { throw new DOMException('blocked', 'SecurityError') }; };
  const page = await tab();
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  await page.evaluate(block, ['getItem']);
  await press(page, 'Sign out');
  await signedOut(page);
  expect(play.revoked).toEqual([play.newest]);
  expect(await page.evaluate(() => 'exact.convex messages' in localStorage)).toBe(false);

  await context.addInitScript(block, ['getItem', 'setItem', 'removeItem']);
  await page.reload();
  await signedOut(page);
  await press(page, 'Leave');
  await signIn(page, 'kit', 'wrong');
  await shows(page, REFUSED);
  expect(await page.getByText('This device may still keep the sign-in.').count()).toBe(0);
  await signIn(page, 'kit');
  await shows(page, 'for kit');
  await press(page, 'Sign out');
  await signedOut(page);
  expect(play.revoked[1]).toBe(play.newest);
  expect(errors).toEqual([]);
}, 60_000);

test('a browser without Web Locks keeps and shares the sign-in', async () => {
  const errors = await start();
  await context.addInitScript(() => Object.defineProperty(navigator, 'locks', { value: undefined }));
  const first = await tab(), second = await tab();
  await signIn(first, 'kit');
  await shows(first, 'for kit');
  await shows(second, 'for kit');
  await first.reload();
  await shows(first, 'for kit');
  await press(first, 'Sign out');
  await signedOut(first);
  await signedOut(second);
  expect(errors).toEqual([]);
}, 60_000);
