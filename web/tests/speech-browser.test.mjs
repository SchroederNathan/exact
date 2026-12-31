import {afterAll, beforeAll, expect, test} from 'bun:test';
import {cpSync, mkdtempSync, mkdirSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {webPublisher} from './support/browser.mjs';

const installed = resolve(import.meta.dir, '../../modules/schema/src/local/install/speech');
const root = mkdtempSync(join(tmpdir(), 'exact-speech-'));
let server;

/** The commands example of the module guide, as a release. */
beforeAll(async () => {
  const app = join(root, 'app'), site = join(root, 'site');
  mkdirSync(join(app, 'modules/speech/web'), {recursive: true});
  cpSync(join(installed, 'module.contract'), join(app, 'modules/speech/module.contract'));
  cpSync(join(installed, 'index.mjs'), join(app, 'modules/speech/web/index.mjs'));
  cpSync(join(installed, 'commands.contract'), join(app, 'app.contract'));
  writeFileSync(join(app, 'app.json'), JSON.stringify({app: {id: 'test.commands', name: 'Commands'},
    packages: ['local/speech'], grants: ['speech.recognize', 'media.microphone']}));
  const built = Bun.spawn([webPublisher(process.env.EXACT_WEB_PUBLISHER), '--static-web', 'build', app, '--out', site, '--json']);
  const said = await new Response(built.stdout).text();
  if (await built.exited) throw Error(said);
  writeFileSync(site + '.json', said);
  const serve = staticPublication(site);
  server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: async request => {
    const {pathname} = new URL(request.url);
    if (pathname === '/elsewhere') return new Response('Elsewhere', {headers: {'Content-Type': 'text/html'}});
    const {found} = await serve(pathname);
    return new Response(found.body, {headers: {
      'Content-Type': /\.m?js$/.test(pathname) ? 'text/javascript' : 'text/html; charset=utf-8',
      ...found.policy && {'Content-Security-Policy': found.policy}}});
  }});
}, 60000);
afterAll(() => {
  server?.stop(true);
  rmSync(root, {recursive: true, force: true});
});

/** A recognizer that the test speaks to. The page's storage keeps its calls after the page is gone. */
function recognizer(answer) {
  delete window.SpeechRecognition;
  window.webkitSpeechRecognition = answer && class {
    constructor() { window.engine = this; }
    note(call) { localStorage.calls = `${localStorage.calls ?? ''} ${call}`.trim(); }
    start() {
      setTimeout(() => {
        if (answer !== 'allow') return this.onerror({error: 'not-allowed'});
        this.note('start');
        this.onstart();
      });
    }
    stop() { this.note('stop'); }
    abort() { this.note('abort'); }
    hear(transcript) { this.onresult({results: [[{transcript}]]}); }
  };
}

async function commands(answer, check) {
  const browser = await suiteBrowser('chromium');
  try {
    const page = await browser.newPage(), errors = [];
    page.setDefaultTimeout(10000);
    page.on('pageerror', error => errors.push(error.message));
    await page.addInitScript(recognizer, answer);
    await page.goto(server.url.href);
    const button = name => page.getByRole('button', {name, exact: true});
    await check({page, button, says: text => page.getByText(text, {exact: true}).waitFor(),
      calls: () => page.evaluate(() => localStorage.calls ?? '')});
    expect(errors).toEqual([]);
  } finally {
    await browser.close();
  }
}

test('Stop answers with the final words, and with the partial ones when no more come', () =>
  commands('allow', async ({page, button, says, calls}) => {
    await button('Listen').click();
    await page.waitForFunction(() => localStorage.calls === 'start');
    await page.evaluate(() => window.engine.hear('play'));
    await button('Stop').click();
    await page.waitForFunction(() => localStorage.calls === 'start stop');
    await page.evaluate(() => {
      window.engine.hear('play again');
      window.engine.onend();
    });
    await says('play again');

    await page.evaluate(() => { localStorage.calls = ''; });
    await button('Listen').click();
    await page.waitForFunction(() => localStorage.calls === 'start');
    await page.evaluate(() => {
      window.engine.hear('slower');
      window.engine.onend();
    });
    await button('Stop').click();
    await says('slower');
    expect(await calls()).toBe('start abort');
  }), 40000);

test('a refused microphone is an answer', () => commands('refuse', async ({button, says}) => {
  await button('Listen').click();
  await says('Listening unavailable');
}), 40000);

test('a browser without a recognizer says so before a press', () =>
  commands(null, async ({button, says}) => {
    await says('No speech recognizer here');
    expect(await button('Listen').isDisabled()).toBe(true);
  }), 40000);

test('the page stops listening when it is hidden', () => commands('allow', async ({page, button, says, calls}) => {
  await button('Listen').click();
  await page.waitForFunction(() => localStorage.calls === 'start');
  await page.evaluate(() => {
    window.engine.hear('play');
    Object.defineProperty(document, 'hidden', {configurable: true, value: true});
    document.dispatchEvent(new Event('visibilitychange'));
    delete document.hidden;
  });
  expect(await calls()).toBe('start abort');
  await button('Stop').click();
  await says('play');
}), 40000);

test('the page stops listening when it is left', () => commands('allow', async ({page, button, calls}) => {
  await button('Listen').click();
  await page.waitForFunction(() => localStorage.calls === 'start');
  await page.goto(new URL('/elsewhere', server.url).href);
  expect(await calls()).toBe('start abort');
}), 40000);
