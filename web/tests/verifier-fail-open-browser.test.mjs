import {afterAll, beforeAll, describe, expect, test} from 'bun:test';
import {copyFileSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname, join, relative, resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
import {cdpBrowser} from '../../tools/browser/launch.mjs';
import {within} from '../../tools/browser/paths.mjs';
import * as barDriver from './bar-driver.mjs';
import {fixtureReady, webPublisher} from './support/browser.mjs';

const BAR_DRIVER_PATH = resolve(import.meta.dir, 'bar-driver.mjs');
const PROFILE_NAME = 'linux_probe';
const BAR_PROFILE = {cpu_slowdown: 1};
const COUNTER_ROUTE = {
  name: 'counter',
  entry_url: '/',
  ready: 'increment',
  measures: ['inp'],
  interaction: [{op: 'tap', target: 'increment', measure: 'inp', outcome: 'counter-value', outcomes: ['counter-value']}],
};
const COUNTER_BAR = {route: [COUNTER_ROUTE], measures: {lcp: {samples: 1}}};
const frames = 'new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))';

const ROUTES_APP = `routes nav
  home "/" render=build
  item "/items/:id" render=request
  about "/about" render=build

component App
  state count = 0
  action increment
    count = count + 1
  view
    column
      if top(nav).name == "home"
        link href=path("item", "one") testId="open"
          text "Open item"
      if top(nav).name == "item"
        text "Item" testId="item"
      if top(nav).name == "about"
        text "About" testId="about"
      button press=increment testId="increment"
        text count.toString() testId="counter-value"
`;

function once(source, from, to) {
  const parts = source.split(from);
  if (parts.length !== 2) {
    throw Error(`Expected exactly one mutation anchor (${parts.length - 1} found): ${from}`);
  }
  return parts[0] + to + parts[1];
}

async function expectSeedRefusal(run, expected, label) {
  let caught = null;
  try {
    await run();
  } catch (error) {
    caught = error;
  }
  expect(caught, label).toBeTruthy();
  expect(caught.message, label).toBe(expected);
  return caught.message;
}

function readFilesMap(dir) {
  const files = new Map();
  function walk(at) {
    for (const entry of readdirSync(at, {withFileTypes: true})) {
      const full = join(at, entry.name);
      if (entry.isDirectory()) walk(full);
      else files.set(relative(dir, full).replaceAll('\\', '/'), readFileSync(full));
    }
  }
  walk(dir);
  return files;
}

function rewriteRelativeImports(source, baseDir) {
  return source.replace(/((?:import|export)\s+[^'"]*?\s+from\s+)(['"])(\.[^'"]+)\2/g, (whole, prefix, quote, spec) => {
    const abs = pathToFileURL(resolve(baseDir, spec)).href;
    return `${prefix}${quote}${abs}${quote}`;
  });
}

async function loadMutatedBarDriver(tempDir, name, mutate) {
  const original = readFileSync(BAR_DRIVER_PATH, 'utf8');
  const mutated = rewriteRelativeImports(mutate(original), dirname(BAR_DRIVER_PATH));
  const outPath = join(tempDir, `${name}-${Date.now()}-${Math.random().toString(36).slice(2)}.mjs`);
  writeFileSync(outPath, mutated);
  return await import(pathToFileURL(outPath).href);
}

describe('web-chrome verifier fail-open and dishonest receipt refusal', () => {
  let temp, publisher, releaseSite, devSite;

  async function publish(mode) {
    const dir = mkdtempSync(join(temp, `routes-${mode}-`));
    const out = join(dir, 'site');
    copyFileSync('web/tests/route-loading/app.json', join(dir, 'app.json'));
    writeFileSync(join(dir, 'app.contract'), ROUTES_APP);
    const args = ['--static-web', 'build', dir, '--out', out, '--json'];
    if (mode === 'development') args.push('--dev');
    const cmd = Bun.spawn([publisher, ...args], {stdout: 'pipe', stderr: 'pipe'});
    const [stdout, stderr, status] = await Promise.all([
      new Response(cmd.stdout).text(),
      new Response(cmd.stderr).text(),
      cmd.exited,
    ]);
    expect(status, `static-web build failed (${mode}): ${stderr || stdout}`).toBe(0);
    const result = JSON.parse(stdout);
    const messages = (result.findings ?? []).map(f => f.message).join('\n');
    expect(result.findings ?? [], messages).toEqual([]);
    expect(existsSync(join(out, 'provenance.json')), `${mode} provenance.json`).toBe(mode === 'development');
    return {out, html: readFileSync(join(out, 'index.html'), 'utf8'), files: readFilesMap(out)};
  }

  beforeAll(async () => {
    publisher = webPublisher();
    temp = mkdtempSync(resolve(tmpdir(), 'exact-web-verifier-'));
    releaseSite = await publish('release');
    devSite = await publish('development');
  }, 120000);

  afterAll(() => {
    if (temp) rmSync(temp, {recursive: true, force: true});
  });

  async function withStaticServer(site, run, {mutateHtml = html => html, tamperPath = null, tamperSuffix = ''} = {}) {
    const html = mutateHtml(site.html);
    const failedResponses = [];
    const servedPaths = [];
    const server = Bun.serve({
      hostname: '127.0.0.1',
      port: 0,
      fetch(req) {
        const pathname = new URL(req.url).pathname;
        if (pathname === '/' || pathname === '/index.html') {
          return new Response(html, {headers: {'content-type': 'text/html; charset=utf-8'}});
        }
        if (pathname === '/favicon.ico') return new Response(null, {status: 204});
        const candidate = resolve(site.out, pathname.slice(1));
        if (!within(site.out, candidate)) {
          failedResponses.push(`403 ${pathname}`);
          return new Response(null, {status: 403});
        }
        if (tamperPath && pathname === tamperPath) {
          servedPaths.push(pathname);
          const original = readFileSync(candidate, 'utf8');
          return new Response(original + tamperSuffix, {
            headers: {'content-type': 'text/javascript; charset=utf-8', 'cache-control': 'no-store'},
          });
        }
        const file = Bun.file(candidate);
        return file.exists().then(exists => {
          if (exists) {
            servedPaths.push(pathname);
            return new Response(file);
          }
          failedResponses.push(`404 ${pathname}`);
          return new Response(null, {status: 404});
        });
      },
    });
    try {
      return await run({url: server.url.href, origin: server.url.origin, failedResponses, servedPaths});
    } finally {
      await server.stop(true);
    }
  }

  async function withPage(browser, site, run, options = {}) {
    return await withStaticServer(
      site,
      async ({url, origin, failedResponses, servedPaths}) => {
        let targetId;
        try {
          const page = await browser.page();
          targetId = page.targetId;
          const send = (method, params = {}) => browser.cdp.send(method, params, page.sessionId);
          const evaluate = async expression => {
            const response = await send('Runtime.evaluate', {expression, returnByValue: true, awaitPromise: true});
            if (response.exceptionDetails) throw Error(JSON.stringify(response.exceptionDetails));
            return response.result.value;
          };
          const clickTestId = async testId => {
            const rect = await evaluate(`(() => {
              const el = get(${JSON.stringify(testId)});
              if (!el) return null;
              const r = el.getBoundingClientRect();
              return {x: r.left + r.width / 2, y: r.top + r.height / 2, width: r.width, height: r.height};
            })()`);
            if (!rect || rect.width <= 0 || rect.height <= 0) {
              throw Error(`Element ${testId} has empty bounding rect: ${JSON.stringify(rect)}`);
            }
            await send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: rect.x, y: rect.y, button: 'none', buttons: 0});
            await send('Input.dispatchMouseEvent', {
              type: 'mousePressed',
              x: rect.x,
              y: rect.y,
              button: 'left',
              buttons: 1,
              clickCount: 1,
            });
            await send('Input.dispatchMouseEvent', {
              type: 'mouseReleased',
              x: rect.x,
              y: rect.y,
              button: 'left',
              buttons: 0,
              clickCount: 1,
            });
            await evaluate(frames);
          };
          await send('Page.enable');
          await send('Runtime.enable');
          await send('Emulation.setDeviceMetricsOverride', {
            width: 480,
            height: 360,
            deviceScaleFactor: 1,
            mobile: false,
          });
          await send('Page.addScriptToEvaluateOnNewDocument', {
            source: `globalThis.errors = [];
              addEventListener('error', e => errors.push(e.message === 'Uncaught ' ? String(e.error) : e.message));
              addEventListener('unhandledrejection', e => errors.push(String(e.reason)));
              globalThis.get = id => document.querySelector('[data-testid="' + id + '"]');`,
          });
          await send('Page.navigate', {url});
          const targetOrigin = JSON.stringify(origin);
          await fixtureReady(
            {evaluate},
            'verifier-probe',
            `location.origin === ${targetOrigin} && typeof get === 'function' && document.readyState === 'complete' && !!get('increment') && !!get('counter-value')`,
          );
          await evaluate(frames);
          return await run({evaluate, send, clickTestId, failedResponses, servedPaths, url});
        } finally {
          if (targetId) await browser.cdp.send('Target.closeTarget', {targetId}).catch(() => {});
        }
      },
      options,
    );
  }

  async function settleAndReadPageErrors(page) {
    await page.evaluate(
      '(typeof regionPress === "string" ? import(regionPress) : Promise.resolve()).then(() => new Promise(done => setTimeout(() => setTimeout(done, 0), 0)))',
    );
    return await page.evaluate('Array.isArray(self.bar?.errors) ? self.bar.errors : null');
  }

  async function measureLiveBarReceipt(driver, site, mode, {mutateHtml = html => html} = {}) {
    const pressMatch = site.html.match(/const regionPress="([^"]+)";/);
    const expectedRegionPath = pressMatch ? pressMatch[1] : null;
    return await withStaticServer(
      site,
      async ({url, origin, failedResponses}) => {
        const p = await driver.pageFor(BAR_PROFILE);
        let vitals, observed;
        const collectObserved = () =>
          p.events
            .filter(e => e.method === 'Network.responseReceived')
            .map(e => {
              try {
                return new URL(e.params.response.url);
              } catch {
                return null;
              }
            })
            .filter(parsed => parsed && parsed.origin === origin && parsed.pathname !== '/favicon.ico')
            .map(parsed => parsed.pathname.slice(1))
            .filter(Boolean);
        try {
          await driver.navigate(p, url, COUNTER_ROUTE.ready);
          if (expectedRegionPath) {
            await p.evaluate('typeof regionPress === "string" ? import(regionPress).then(() => true) : true');
            const deadline = Date.now() + 5000;
            while (Date.now() < deadline && !collectObserved().includes(expectedRegionPath)) {
              await new Promise(done => setTimeout(done, 10));
            }
          }
          await p.evaluate('new Promise(done => setTimeout(() => setTimeout(done, 0), 0))');
          vitals = await driver.readVitals(p, {navigation: true});
          observed = collectObserved();
        } finally {
          await p.close();
        }
        const pointer = await driver.inputPair(COUNTER_ROUTE, BAR_PROFILE, url, false, settleAndReadPageErrors);
        const keyboard = await driver.inputPair(COUNTER_ROUTE, BAR_PROFILE, url, true, settleAndReadPageErrors);
        expect(Array.isArray(vitals.errors), `vitals errors array (${mode})`).toBe(true);
        expect(vitals.errors, `page errors (${mode})`).toEqual([]);
        expect(Array.isArray(pointer.after), `pointer errors array (${mode})`).toBe(true);
        expect(pointer.after, `pointer page errors (${mode})`).toEqual([]);
        expect(Array.isArray(keyboard.after), `keyboard errors array (${mode})`).toBe(true);
        expect(keyboard.after, `keyboard page errors (${mode})`).toEqual([]);
        expect(failedResponses, `http failures (${mode})`).toEqual([]);
        const closure = driver.closureFiles(site.files, 'index.html', url, observed);
        const bytes = driver.measureBytes(site.files, closure);
        const sample = {...vitals, interactions: [...pointer.interactions, ...keyboard.interactions]};
        const reading = [{route: COUNTER_ROUTE.name, profile: PROFILE_NAME, samples: [sample]}];
        return {mode, url, observed, closure, bytes, reading};
      },
      {mutateHtml},
    );
  }

  function verifyReceiptVerdicts(verifier, live, site, {expectFailOpen = null} = {}) {
    expect(verifier.validateCoverage(COUNTER_BAR, [PROFILE_NAME], live.reading), `honest receipt (${live.mode})`).toEqual([]);

    const checkDeficient = (label, expectedFailure, mutatedReading, diagnostic) => {
      const failures = verifier.validateCoverage(COUNTER_BAR, [PROFILE_NAME], mutatedReading);
      if (failures.length === 0) {
        throw Error(diagnostic);
      }
      if (expectFailOpen !== label) {
        expect(failures, `${label} (${live.mode})`).toEqual([expectedFailure]);
      }
    };

    const missingOutcome = structuredClone(live.reading);
    missingOutcome[0].samples[0].interactions[0].outcome = false;
    checkDeficient(
      'missing-outcome',
      `counter/${PROFILE_NAME}/pointer-cold/1: missing presented outcome`,
      missingOutcome,
      `bar verifier accepted receipt with missing presented outcome (${live.mode})`,
    );

    const missingEventTiming = structuredClone(live.reading);
    missingEventTiming[0].samples[0].interactions[0].event_count = 0;
    checkDeficient(
      'missing-event-timing',
      `counter/${PROFILE_NAME}/pointer-cold/1: missing Event Timing`,
      missingEventTiming,
      `bar verifier accepted receipt with missing Event Timing (${live.mode})`,
    );

    const missingPresentationTrace = structuredClone(live.reading);
    missingPresentationTrace[0].samples[0].interactions[0].actions[0].next = null;
    checkDeficient(
      'missing-presentation-trace',
      `counter/${PROFILE_NAME}/pointer-cold/1: counter-value: missing trace from the writing event to presentation`,
      missingPresentationTrace,
      `bar verifier accepted receipt with missing presentation trace (${live.mode})`,
    );

    const limits = {...live.bytes};
    expect(verifier.checkReading(live.bytes, limits), `exact byte ceiling (${live.mode})`).toEqual([]);
    const grownFiles = new Map(site.files);
    grownFiles.set('index.html', Buffer.concat([site.files.get('index.html'), Buffer.from(' ')]));
    const grownBytes = verifier.measureBytes(grownFiles, live.closure);
    expect(grownBytes.raw, `1-byte file mutation increased raw size (${live.mode})`).toBe(live.bytes.raw + 1);
    const byteFailures = verifier.checkReading(grownBytes, limits);
    if (byteFailures.length === 0) {
      throw Error(`bar verifier accepted 1-byte file growth beyond raw byte ceiling (${live.mode})`);
    }
    if (expectFailOpen !== 'byte-growth') {
      expect(byteFailures, `1-byte growth (${live.mode})`).toContain('raw exceeds ceiling');
    }
  }

  test('Chrome bar-driver measures live receipts, rejects an invisible counter, and detects fail-open verifier seeds', async () => {
    const releaseLive = await measureLiveBarReceipt(barDriver, releaseSite, 'release');
    const devLive = await measureLiveBarReceipt(barDriver, devSite, 'development');

    const pressMatch = releaseSite.html.match(/const regionPress="([^"]+)";/);
    expect(pressMatch, 'release publication regionPress path').toBeTruthy();
    expect(releaseLive.closure, 'release closure includes observed region module').toContain(pressMatch[1]);
    expect(releaseLive.bytes.raw).toBeGreaterThan(releaseSite.files.get('index.html').length);
    expect(devLive.bytes.raw).toBeGreaterThan(0);

    verifyReceiptVerdicts(barDriver, releaseLive, releaseSite);
    verifyReceiptVerdicts(barDriver, devLive, devSite);

    // Live Chrome visibility refusal: hiding the counter outcome (opacity:0) must fail
    // bar-driver's live presentation verifier, whereas a fail-open verifier omitting
    // checkVisibility falsely accepts the invisible counter with zero inputVerdict failures.
    const hideCounterHtml = html =>
      once(html, 'data-testid="counter-value">', 'data-testid="counter-value" style="opacity:0;">');

    async function verifyHiddenCounterRefused(driver, mode) {
      let pointer = null;
      let caught = null;
      let httpFailures = [];
      try {
        pointer = await withStaticServer(
          releaseSite,
          async ({url, failedResponses}) => {
            httpFailures = failedResponses;
            return await driver.inputPair(COUNTER_ROUTE, BAR_PROFILE, url, false, settleAndReadPageErrors);
          },
          {mutateHtml: hideCounterHtml},
        );
      } catch (error) {
        caught = error;
      }
      expect(httpFailures, `hidden counter http failures (${mode})`).toEqual([]);
      if (!caught && pointer) {
        expect(Array.isArray(pointer.after), `hidden counter errors array (${mode})`).toBe(true);
        expect(pointer.after, `hidden counter page errors (${mode})`).toEqual([]);
        const verdict = driver.inputVerdict(COUNTER_ROUTE, PROFILE_NAME, [{interactions: pointer.interactions}]);
        if (verdict.failures.length === 0 && pointer.interactions.length === 2 && pointer.interactions.every(i => i.outcome)) {
          throw Error(`bar verifier accepted invisible counter outcome in Chrome (${mode})`);
        }
      }
      expect(caught, `unmodified verifier must refuse invisible counter (${mode})`).toBeTruthy();
      expect(caught.message, `visibility deadline diagnostic (${mode})`).toContain('checkVisibility');
      const detailIndex = caught.message.lastIndexOf('; ');
      expect(detailIndex, `deadline detail payload (${mode})`).toBeGreaterThan(0);
      const detail = JSON.parse(caught.message.slice(detailIndex + 2));
      expect(Array.isArray(detail.errors), `hidden counter errors array (${mode})`).toBe(true);
      expect(detail.errors, `hidden counter page errors (${mode})`).toEqual([]);
      const lines = detail.body.split(/\r?\n/).map(line => line.trim());
      expect(lines, `hidden counter reached 1 before checkVisibility deadline (${mode})`).toContain('1');
      expect(lines, `hidden counter no longer at 0 (${mode})`).not.toContain('0');
    }

    await verifyHiddenCounterRefused(barDriver, 'release');

    const skipVisibilityVerifier = await loadMutatedBarDriver(temp, 'skip-visibility', src =>
      once(
        src,
        'const visible = outcomes.map(region => `${selector(region)}?.checkVisibility({opacityProperty:true,visibilityProperty:true})`);',
        'const visible = [];',
      ),
    );
    const releaseWitness = await expectSeedRefusal(
      () => verifyHiddenCounterRefused(skipVisibilityVerifier, 'release'),
      'bar verifier accepted invisible counter outcome in Chrome (release)',
      'skip-visibility live Chrome seed (release)',
    );

    const skipOutcomeVerifier = await loadMutatedBarDriver(temp, 'skip-outcome', src =>
      once(src, "if (!input.outcome) failures.push(`${label}: missing presented outcome`);", 'void 0;'),
    );
    const skipTimingVerifier = await loadMutatedBarDriver(temp, 'skip-timing', src =>
      once(
        src,
        "if (!input.event_count || !Number.isFinite(input.duration)) failures.push(`${label}: missing Event Timing`);",
        'void 0;',
      ),
    );
    const skipTraceVerifier = await loadMutatedBarDriver(temp, 'skip-trace', src =>
      once(
        src,
        "else if (!action.event || !Number.isFinite(action.boundaries) || action.next == null) {",
        'else if (false) {',
      ),
    );
    const skipBytesVerifier = await loadMutatedBarDriver(temp, 'skip-bytes', src =>
      once(src, 'reading[key]>limits[key]', 'false'),
    );

    for (const [site, live] of [
      [releaseSite, releaseLive],
      [devSite, devLive],
    ]) {
      await expectSeedRefusal(
        () => verifyReceiptVerdicts(skipOutcomeVerifier, live, site, {expectFailOpen: 'missing-outcome'}),
        `bar verifier accepted receipt with missing presented outcome (${live.mode})`,
        `skip-outcome seed (${live.mode})`,
      );
      await expectSeedRefusal(
        () => verifyReceiptVerdicts(skipTimingVerifier, live, site, {expectFailOpen: 'missing-event-timing'}),
        `bar verifier accepted receipt with missing Event Timing (${live.mode})`,
        `skip-timing seed (${live.mode})`,
      );
      await expectSeedRefusal(
        () => verifyReceiptVerdicts(skipTraceVerifier, live, site, {expectFailOpen: 'missing-presentation-trace'}),
        `bar verifier accepted receipt with missing presentation trace (${live.mode})`,
        `skip-trace seed (${live.mode})`,
      );
      await expectSeedRefusal(
        () => verifyReceiptVerdicts(skipBytesVerifier, live, site, {expectFailOpen: 'byte-growth'}),
        `bar verifier accepted 1-byte file growth beyond raw byte ceiling (${live.mode})`,
        `skip-bytes seed (${live.mode})`,
      );
    }

    console.info(`seed refused: bar-verifier-accepts-invisible-outcome :: ${releaseWitness}`);
  }, 90000);

  test('Chrome importmap SRI verifier blocks tampered release region modules and refuses stripped integrity seed', async () => {
    const pressMatch = releaseSite.html.match(/const regionPress="([^"]+)";/);
    expect(pressMatch, 'release publication regionPress path').toBeTruthy();
    const pressPath = '/' + pressMatch[1];

    const mapMatch = releaseSite.html.match(/<script type="importmap">([\s\S]*?)<\/script>/);
    expect(mapMatch, 'release importmap script').toBeTruthy();
    const parsedMap = JSON.parse(mapMatch[1]);
    expect(parsedMap.integrity?.[pressPath], 'pinned SRI digest for regionPress').toMatch(/^sha256-/);

    const browser = await cdpBrowser();
    try {
      // Honest release publication pins the SHA-256 SRI digest, loads regionPress, and navigates client-side.
      await withPage(browser, releaseSite, async ({evaluate, clickTestId, failedResponses, servedPaths}) => {
        await evaluate('import(regionPress).then(() => new Promise(done => requestAnimationFrame(done)))');
        await clickTestId('open');
        await fixtureReady({evaluate}, 'client-side item route', "location.pathname === '/items/one' && !!get('item')");
        expect(servedPaths).toContain(pressPath);
        expect(await evaluate('errors')).toEqual([]);
        expect(failedResponses).toEqual([]);
        expect(await evaluate('globalThis.__tamperedRegion === undefined')).toBe(true);
      });

      async function verifyTamperedRegionBlocked({mutateHtml = html => html} = {}) {
        await withPage(
          browser,
          releaseSite,
          async ({evaluate, servedPaths, failedResponses}) => {
            await fixtureReady(
              {evaluate},
              'tampered region check settled',
              'globalThis.__tamperedRegion === true || errors.length > 0',
            );
            expect(servedPaths).toContain(pressPath);
            expect(failedResponses).toEqual([]);
            const executed = await evaluate('globalThis.__tamperedRegion === true');
            if (executed) {
              throw Error(`Chrome executed tampered region module without valid SRI: ${pressPath}`);
            }
            const errors = await evaluate('errors');
            expect(
              errors.some(err => err.includes('Failed to fetch dynamically imported module') && err.includes(pressPath)),
              `expected SRI module rejection for ${pressPath}, got: ${JSON.stringify(errors)}`,
            ).toBe(true);
          },
          {mutateHtml, tamperPath: pressPath, tamperSuffix: '\nglobalThis.__tamperedRegion = true;\n'},
        );
      }

      await verifyTamperedRegionBlocked();

      const stripIntegritySeed = html =>
        once(html, mapMatch[0], `<script type="importmap">${JSON.stringify({imports: parsedMap.imports})}</script>`);

      await expectSeedRefusal(
        () => verifyTamperedRegionBlocked({mutateHtml: stripIntegritySeed}),
        `Chrome executed tampered region module without valid SRI: ${pressPath}`,
        'stripped importmap integrity seed',
      );
    } finally {
      await browser.close();
    }
  }, 60000);
});
