import {expect, setDefaultTimeout, test} from 'bun:test';
import {copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {publishedPage, withBrowserApp} from './support/browser.mjs';

setDefaultTimeout(60_000);
// A note crosses the playhead, where its offset is zero, half way through its animation.
const app = `type Note = { atMs: number }
keyframes pass:
  from translate="200px 0px"
  to translate="-200px 0px"
component App:
  state start: number? = none
  state shown = true
  state moving = true
  state notes = [Note(atMs=1000), Note(atMs=60000)]
  action play:
    start = some(performanceNow())
  action seek:
    start = some(performanceNow() - 59000)
  action toggle:
    shown = !shown
  action hold:
    moving = !moving
  view:
    column width=400:
      button "Play" testId="play" press=play
      button "Seek" testId="seek" press=seek
      button "Toggle" testId="toggle" press=toggle
      button "Hold" testId="hold" press=hold
      text (start ?? 0).toString() testId="start"
      if shown:
        for note in notes key=note.atMs:
          box testId=\`note-\${note.atMs}\` width=20 height=20 animation="pass 2s linear both" animation-play-state=(moving ? "running" : "paused") -exact-animation-start-time=(start == none ? none : some((start ?? 0) + note.atMs - 1000))
        box testId="brief" width=20 height=20 animation="pass 2s linear" -exact-animation-start-time=start
      box testId="fixed" width=20 height=20 animation="pass 1000s linear both" -exact-animation-start-time=-500000
`;

for (const engine of ['chromium', 'firefox', 'webkit']) for (const mode of ['release', 'development']) {
  test(`${engine}/${mode}: a note crosses the playhead at its time of the session clock`, async () => {
    const folder = mkdtempSync(join(tmpdir(), 'exact-animation-start-'));
    let browser;
    try {
      const source = join(folder, 'app');
      mkdirSync(source);
      copyFileSync(new URL('../../apps/hello/app.json', import.meta.url), join(source, 'app.json'));
      writeFileSync(join(source, 'app.contract'), app);
      browser = await suiteBrowser(engine);
      // A prerendered page can wait a long time between navigation and its first session.
      const delayed = mode === 'development';
      const page = await publishedPage(source, join(folder, 'site'), browser, delayed ? {
        flags: ['--dev'],
        init: () => Object.defineProperty(document, 'prerendering', {value: true, configurable: true}),
      } : {});
      const errors = [];
      page.on('pageerror', error => errors.push(error.message));
      if (delayed) {
        await page.waitForFunction(() => performance.now() > 200);
        await page.evaluate(() => {
          delete document.prerendering;
          document.dispatchEvent(new Event('prerenderingchange'));
        });
      }
      // How far the note is from its place at the time of the frame, in milliseconds.
      const drift = atMs => page.evaluate(atMs => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => {
        const start = document.body._exactClockOrigin + Number(document.querySelector('[data-testid=start]').textContent);
        const x = parseFloat(getComputedStyle(document.querySelector(`[data-testid=note-${atMs}]`)).translate);
        done({x, late: start + atMs - x * 5 - document.timeline.currentTime, clock: performance.now() - document.timeline.currentTime});
      }))), atMs);
      const onTime = async atMs => {
        const {x, late, clock} = await drift(atMs);
        expect(Math.abs(x), `the note at ${atMs} is under way`).toBeLessThan(200);
        expect(Math.abs(late), `the note at ${atMs} is ${late} ms late`).toBeLessThan(50);
        expect(Math.abs(clock)).toBeLessThan(50);
      };
      const press = id => page.getByTestId(id).click();
      const started = old => page.waitForFunction(old => document.querySelector('[data-testid=start]').textContent !== old, old);

      const {x} = await page.getByTestId('fixed').evaluate(el => ({x: parseFloat(getComputedStyle(el).translate)}));
      expect(Math.abs(x), 'a literal start').toBeLessThan(15);

      await press('play');
      await started('0');
      await onTime(1000);
      expect((await drift(60000)).x, 'the later note waits').toBe(200);

      // The browser moves the note, so the session writes nothing.
      const writes = await page.evaluate(() => new Promise(done => {
        let count = 0, frames = 0;
        const observer = new MutationObserver(records => count += records.length);
        observer.observe(document, {subtree: true, childList: true, attributes: true, characterData: true});
        const frame = () => ++frames < 20 ? requestAnimationFrame(frame) : done(count);
        requestAnimationFrame(frame);
      }));
      expect(writes).toBe(0);

      const first = await page.getByTestId('start').textContent();
      await page.getByTestId('brief').evaluate(el => Promise.all(el.getAnimations().map(animation => animation.finished)));
      await press('seek');
      await started(first);
      await onTime(60000);
      await press('toggle');
      await page.getByTestId('note-60000').waitFor({state: 'detached'});
      await press('toggle');
      await page.getByTestId('note-60000').waitFor();
      await onTime(60000);

      // A new take starts every animation again, also one that ended without a fill.
      const second = await page.getByTestId('start').textContent();
      await press('play');
      await started(second);
      await onTime(1000);
      expect(await page.getByTestId('brief').evaluate(el => getComputedStyle(el).translate)).not.toBe('none');

      // A paused note stays, and meets the clock again when it goes on.
      await press('hold');
      await page.waitForFunction(() => document.querySelector('[data-testid=note-1000]').getAnimations()[0].playState === 'paused');
      const held = (await drift(1000)).x;
      expect((await drift(1000)).x).toBe(held);
      await press('hold');
      await page.waitForFunction(() => document.querySelector('[data-testid=note-1000]').getAnimations()[0].playState === 'running');
      await onTime(1000);
      expect(errors).toEqual([]);
    } finally {
      await browser?.close();
      rmSync(folder, {recursive: true, force: true});
    }
  });
}

test('a start can be absent, set and cleared without another optional attribute', () =>
  withBrowserApp('clock', async (folder, browser) => {
    copyFileSync(new URL('../../apps/hello/app.json', import.meta.url), join(folder, 'app.json'));
    writeFileSync(join(folder, 'app.contract'), `keyframes fade:
  from opacity=0
  to opacity=1
component App:
  state start: number? = none
  action play:
    start = some(0)
  action stop:
    start = none
  view:
    column:
      button "Play" testId="play" press=play
      button "Stop" testId="stop" press=stop
      box testId="note" animation="fade 10s linear both" -exact-animation-start-time=start
      box testId="held" animation="fade 10s linear both paused" -exact-animation-start-time=start
`);
    const page = await publishedPage(folder, join(folder, 'site'), browser, {
      init: () => {
        window.time = 100000;
        window.exactClock = {now: () => window.time};
        window.errors = [];
        addEventListener('error', event => window.errors.push(event.message));
      },
    });
    const note = page.getByTestId('note');
    const held = () => page.getByTestId('held').evaluate(el => Number(getComputedStyle(el).opacity));
    expect(await note.getAttribute('data-exact-start')).toBeNull();
    await page.evaluate(() => window.time += 2500);
    await page.getByTestId('play').click();
    await page.waitForFunction(() => document.querySelector('[data-exact-start]'));
    const first = await held();
    const before = await note.evaluate(el => el.getAnimations()[0].startTime);
    await page.getByTestId('stop').click();
    expect(await note.getAttribute('data-exact-start')).toBeNull();
    expect(await note.evaluate(el => el.getAnimations()[0].startTime)).toBe(before);
    await page.evaluate(() => window.time += 5000);
    await page.getByTestId('play').click();
    expect([first, await held()]).toEqual([0.25, 0.75]);
    await note.evaluate(el => el.setAttribute('data-exact-start', 'Infinity'));
    expect(await page.evaluate(() => window.errors)).toEqual([]);
  }));

test('a static page keeps literal milliseconds and starts paused animations in place', () =>
  withBrowserApp('literal', async (folder, browser) => {
    copyFileSync(new URL('../../apps/hello/app.json', import.meta.url), join(folder, 'app.json'));
    writeFileSync(join(folder, 'app.contract'), `keyframes fade:
  from opacity=0
  to opacity=1
component App:
  view:
    column:
      box testId="note" animation="fade 1s" -exact-animation-start-time=16777217
      box testId="later" animation="fade 1s forwards paused" -exact-animation-start-time=60000
      box testId="mid" animation="fade 100s linear forwards paused" -exact-animation-start-time=-50000
`);
    const page = await publishedPage(folder, join(folder, 'site'), browser);
    const opacity = id => page.getByTestId(id).evaluate(el => Number(getComputedStyle(el).opacity));
    expect(await opacity('later')).toBe(1);
    expect(await opacity('mid')).toBeCloseTo(0.5, 2);
    expect(await page.getByTestId('note').getAttribute('data-exact-start')).toBe('16777217');
  }));

test('the server prints the exact start that the page writes', () =>
  withBrowserApp('exact-start', async (folder, browser) => {
    copyFileSync(new URL('../../apps/hello/app.json', import.meta.url), join(folder, 'app.json'));
    writeFileSync(join(folder, 'app.contract'), `type Note = { atMs: number }
keyframes fade:
  from opacity=0
  to opacity=1
component App:
  state base = 16777217
  state late: number? = some(4294968296.25)
  state notes = [Note(atMs=16777220)]
  action next:
    base = base + 2
  view:
    column:
      button "Next" testId="next" press=next
      box testId="base" animation="fade 1s" -exact-animation-start-time=base
      box testId="late" animation="fade 1s" -exact-animation-start-time=late
      for note in notes key=note.atMs:
        box testId="row" animation="fade 1s" -exact-animation-start-time=(note.atMs + base)
`);
    const page = await publishedPage(folder, join(folder, 'site'), browser);
    const starts = () => page.evaluate(() => ['base', 'late', 'row'].map(id =>
      document.querySelector(`[data-testid=${id}]`).getAttribute('data-exact-start')));
    const html = readFileSync(join(folder, 'site/index.html'), 'utf8');
    const printed = [...html.matchAll(/ data-exact-start="([^"]*)"/g)].map(match => match[1]);
    expect(printed).toEqual(['16777217', '4294968296.25', '33554437']);
    expect(await starts()).toEqual(printed);
    await page.getByTestId('next').click();
    await page.waitForFunction(() => document.querySelector('[data-testid=base]').getAttribute('data-exact-start') === '16777219');
    expect(await starts()).toEqual(['16777219', '4294968296.25', '33554439']);
  }));
