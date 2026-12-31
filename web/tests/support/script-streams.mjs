import {expect, test} from 'bun:test';
import {mkdtempSync, readFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {publishedPage, webPublisher, withBrowserApp} from './browser.mjs';

const meter = {
  'app.json': '{"app":{"id":"test.pause","name":"Pause"},"packages":["local/meter"]}',
  'modules/meter/module.contract': 'module:\n  stream ticks: number lossless(8)\n',
  'modules/meter/web/index.mjs': `
export async function* ticks({signal}) {
  signal.addEventListener("abort", () => events.push("abort"));
  try {
    while (window.pulls < 33 && !signal.aborted) yield ++window.pulls;
  } finally { events.push("closed"); }
}
`,
};

export function registerScriptStreams(writeApp) {
  test('a paused app.ts reader survives persisted pagehide and aborts before return on exit', () =>
    withBrowserApp('pagehide', async (root, browser) => {
      const app = writeApp(root, {
        ...meter,
        'app.contract': `routes nav:
  home "/" render=build
  total "/total" render=build
component App:
  resource count = read() as shape number else empty()
  resource sum = total() as shape number
  view:
    main:
      if top(nav).name == "home":
        text \`Count \${count}\` testId="value"
      else:
        text \`Total \${sum}\`
`,
        'app.ts': `import { ticks } from "local/meter";
export const total = async () => 7;
export function read(): AsyncIterator<number> {
  const start = ticks()[Symbol.asyncIterator];
  const it = start();
  return {
    next: () => it.next(),
    return() {
      console.log("return");
      return it.return!();
    }
  };
}
`,
      });
      const page = await publishedPage(app, join(root, 'site'), browser, {init: () => {
        window.events = [];
        window.pulls = 0;
        console.log = line => window.events.push(line);
        Object.defineProperty(window, 'scheduler', {value: {
          yield: () => new Promise(resolve => window.resume = resolve).finally(() => window.resume = null),
        }});
      }});
      const hide = persisted => page.evaluate(persisted =>
        dispatchEvent(new PageTransitionEvent('pagehide', {persisted})), persisted);
      expect(readFileSync(join(root, 'site/total/index.html'), 'utf8')).not.toContain('$sourceResult');
      for (let i = 1; i <= 32; i++) {
        await page.waitForFunction(() => window.resume);
        if (i === 1) await hide(true);
        const state = await page.evaluate(async () => {
          await new Promise(requestAnimationFrame);
          return [window.pulls, document.querySelector('[data-testid="value"]').textContent, window.events];
        });
        expect(state).toEqual([i, 'Count ' + i, []]);
        if (i < 32) await page.evaluate(() => window.resume());
      }
      await hide(false);
      await page.evaluate(() => window.resume());
      await page.waitForFunction(() => window.events.includes('closed'));
      expect(await page.evaluate(() => window.events)).toEqual(['abort', 'return', 'closed']);
    }), 30000);

  test('a failed app.ts reader aborts before return and never pulls another value', () =>
    withBrowserApp('failed-read', async (root, browser) => {
      const app = writeApp(root, {
        ...meter,
        'app.contract': `component App:
  state mode = "shape"
  resource count = read(mode) as shape number else empty()
  derive ratio = 1 / (count - 1)
  action change(value: string):
    mode = value
  view:
    column:
      text (match failure(count) { case some(f) => f.code, case none => "ok" }) testId="code"
      text ratio.toString()
      button "throw" press=change("throw")
      button "refuse" press=change("refuse")
`,
        'app.ts': `import { ticks } from "local/meter";
export function read(mode: string): AsyncIterator<number> {
  const start = ticks()[Symbol.asyncIterator];
  const it = start();
  return {
    async next() {
      const step = await it.next();
      if (mode === "throw") throw Error("read failed");
      if (mode === "shape" && step.value === 1) return {done:false, value:"bad" as unknown as number};
      return step;
    },
    return() {
      console.log("return");
      return it.return!();
    }
  };
}
`,
      });
      const page = await publishedPage(app, join(root, 'site'), browser, {init: () => {
        window.events = [];
        window.pulls = 0;
        console.log = line => window.events.push(line);
      }});
      // In the last case the value has the right shape, but the derived ratio is infinite.
      const outcomes = [];
      for (const mode of ['shape', 'throw', 'refuse']) {
        if (mode !== 'shape') {
          await page.evaluate(() => { window.events = []; window.pulls = 0; });
          await page.getByRole('button', {name:mode}).click();
        }
        await page.waitForFunction(() => window.events.includes('closed'));
        outcomes.push(await page.evaluate(() =>
          [document.querySelector('[data-testid="code"]').textContent, window.pulls, window.events]));
      }
      expect(outcomes).toEqual(['shape', 'error', 'error'].map(code => [code, 1, ['abort', 'return', 'closed']]));
    }), 30000);

  for (const [name, resource, source] of [
    ['row', 'total(room) for room in ["x"] key=room as shape string',
      'export function total(room: string) { return room; }'],
    ['pages', `total(cursor)
    pages cursor: string
    next page => page.token
    limit 3
    as shape Page`,
      'export function total(cursor: string | null) { return { token: null }; }'],
    ['scalar', 'total() as shape string', 'export function total(): string { return "x"; }'],
    ['quoted', 'total() as shape string', 'async function fn() { return "x"; } export { fn as "total" };'],
  ]) test('app.ts omits the reader for a single answer, ' + name, () => {
    const root = mkdtempSync(join(tmpdir(), 'exact-single-'));
    try {
      const app = writeApp(root, {
        ...meter,
        'app.contract': `type Page = { token: string? }
component App:
  resource first = read() as shape number
  resource result = ${resource}
  view:
    column:
      text first.toString()
      text result.length.toString()
`,
        'app.ts': `import { ticks } from "local/meter";
export async function read() {
  for await (const tick of ticks()) return tick;
  return 0;
}
${source}`,
      });
      const out = join(root, 'site');
      const built = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', out]);
      expect(built.exitCode, built.stdout.toString() + built.stderr.toString()).toBe(0);
      expect(readFileSync(join(out, 'index.html'), 'utf8').includes('$sourceResult')).toBe(false);
    } finally {
      rmSync(root, {recursive:true, force:true});
    }
  }, 30000);
}
