import assert from 'node:assert/strict';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { tool } from '../../../tools/browser/paths.mjs';
import { fixtureReady } from '../support/browser.mjs';

const REPO_ROOT = resolve(import.meta.dir, '../../..');

const fixedSplitDiscreteSource = `routes nav:
  home "/" render=build:
    detail "/detail" render=build:
      more "/detail/more" render=build
  notfound render=build
component App:
  state hits = 0
  action follow(url: string):
    nav = go(nav, url)
  action openDetail:
    nav = push(nav, "/detail")
  action openMore:
    nav = push(nav, "/detail/more")
  action goBack:
    nav = back(nav)
  action bump:
    hits = hits + 1
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow position="relative" width=960 background-color="#ffffff":
      row:
        button press=openDetail testId="push-detail":
          text "Detail"
        button press=openMore testId="push-more":
          text "More"
        button press=goBack testId="go-back":
          text "Back"
      for entry in stack(nav) key=entry.id:
        if entry.name == "home":
          column navigationKey=\`\${entry.id}\` navigationSplit=280 testId="visit-home":
            text "Split home"
            column width=180 height=120 background-color="#ff00ff" testId="home-beacon":
              text "Home beacon"
        if entry.name == "detail":
          column navigationKey=\`\${entry.id}\` testId="visit-detail":
            button press=bump width=220 height=72 testId="detail-btn":
              text \`\${hits}\` testId="detail-hits"
            column width=180 height=120 background-color="#ff00ff" testId="detail-beacon":
              text "Detail beacon"
        if entry.name == "more":
          column navigationKey=\`\${entry.id}\` testId="visit-more":
            text "More pane"
`;

const declarativeSplitDiscreteSource = `routes nav
  home "/" split Home width=280 minWidth=900
    detail "/detail" Detail
      more "/detail/more" More
  notfound NotFound

component App
  state detailHits = 0
  state homeHits = 0
  action follow(url: string)
    nav = go(nav, url)
  action openDetail
    nav = push(nav, "/detail")
  action openMore
    nav = push(nav, "/detail/more")
  action goBack
    nav = back(nav)
  action bumpDetail
    detailHits = detailHits + 1
  action bumpHome
    homeHits = homeHits + 1
  provide
    detailHits = detailHits
    homeHits = homeHits
    bumpDetail = bumpDetail
    bumpHome = bumpHome
  view
    main navigationKey=\`\${top(nav).id}\` navigate=follow position="relative" background-color="#ffffff"
      row
        button press=openDetail testId="push-detail"
          text "Detail"
        button press=openMore testId="push-more"
          text "More"
        button press=goBack testId="go-back"
          text "Back"
      outlet

component Home
  inject
    homeHits: number
    bumpHome: action
  view
    button press=bumpHome width=220 height=72 testId="home-btn"
      text \`\${homeHits}\` testId="home-hits"
    column width=180 height=120 background-color="#ff00ff" testId="home-beacon"
      text "Home beacon"

component Detail
  inject
    detailHits: number
    bumpDetail: action
  view
    button press=bumpDetail width=220 height=72 testId="detail-btn"
      text \`\${detailHits}\` testId="detail-hits"
    column width=180 height=120 background-color="#ff00ff" testId="detail-beacon"
      text "Detail beacon"

component More
  view
    text "More pane"

component NotFound
  view
    text "Missing"
`;

export const coveringDescendantEdgeFixtures = [
  { id: 'fixed-split-discrete', entries: ['/'], source: fixedSplitDiscreteSource },
  { id: 'decl-split-discrete', entries: ['/'], source: declarativeSplitDiscreteSource },
];

export function coveringDescendantEdgeTests({
  test, tab, modes, node, settle, observe, viewport, addHeadStyle, countMagentaPixels,
  visibleDescendantTabpanelSource, stylesheetCollapsedTbodySource,
}) {
  const splitDiscreteStyle = html =>
    addHeadStyle(
      html,
      '[data-testid="home-btn"],[data-testid="detail-btn"]{transition:all 30s linear allow-discrete}'
      + '[data-testid="home-beacon"],[data-testid="detail-beacon"]{visibility:visible}'
      + '[data-route-list]{clip-path:inset(1px)}'
      + '@layer app{[data-route-top=false]:not([data-route-list]){clip-path:none!important}}',
    );

  const clickCenter = async (page, selectorExpr) => {
    const pt = await page.evaluate(`(() => {
      const btn = ${selectorExpr};
      const r = btn.getBoundingClientRect();
      const x = r.left + r.width / 2, y = r.top + r.height / 2;
      const el = document.elementFromPoint(x, y);
      return {
        x, y,
        inter: getComputedStyle(btn).interactivity,
        vis: getComputedStyle(btn).visibility,
        inside: btn.contains(el),
        hit: el?.dataset?.testid ?? el?.tagName ?? null,
      };
    })()`);
    for (const type of ['mousePressed', 'mouseReleased']) {
      await page.call('Input.dispatchMouseEvent', { type, x: pt.x, y: pt.y, button: 'left', clickCount: 1 });
    }
    return pt;
  };

  for (const mode of modes) {
    test(`covering cancels split-pane descendant interactivity transitions on Back (${mode})`, async () => {
      await observe('fixed-split-discrete', mode, '/', {
        prepare: page => page.call('Emulation.setDeviceMetricsOverride', {
          width: 1024, height: 480, deviceScaleFactor: 1, mobile: false,
        }),
        mutate: splitDiscreteStyle,
        check: async page => {
          await page.evaluate(settle);
          await page.evaluate(`${node('push-detail')}.click()`);
          await fixtureReady(page, `${mode} fixed split /detail`, 'location.pathname==="/detail"');
          await page.evaluate(settle);
          assert.equal(
            await page.evaluate(`getComputedStyle(${node('visit-home')}).clipPath`),
            'inset(1px)',
            `${mode} wide fixed split preserves author clip-path on visible list pane`,
          );
          await page.evaluate(`${node('push-more')}.click()`);
          await fixtureReady(page, `${mode} fixed split /detail/more`, 'location.pathname==="/detail/more"');
          await page.evaluate(settle);
          assert.equal(
            await page.evaluate(`getComputedStyle(${node('visit-detail')}).clipPath`),
            'polygon(0px 0px)',
            `${mode} fixed split clips covered non-list pane`,
          );
          await page.evaluate(`${node('go-back')}.click()`);
          await fixtureReady(page, `${mode} fixed split back /detail`, 'location.pathname==="/detail"');
          await page.evaluate(settle);
          const pt = await clickCenter(page, node('detail-btn'));
          assert.deepEqual(
            { inter: pt.inter, vis: pt.vis, inside: pt.inside },
            { inter: 'auto', vis: 'visible', inside: true },
            `${mode} fixed split detail pane cancels interactivity on Back (${JSON.stringify(pt)})`,
          );
          await fixtureReady(page, `${mode} fixed split detail click`, `${node('detail-hits')}.textContent==='1'`);

          // Narrow viewport covers fixed-split list and detail panes completely (0 leaked magenta pixels).
          await page.call('Emulation.setDeviceMetricsOverride', {
            width: 640, height: 480, deviceScaleFactor: 1, mobile: false,
          });
          await page.evaluate(`${node('push-more')}.click()`);
          await fixtureReady(page, `${mode} narrow fixed split /detail/more`, 'location.pathname==="/detail/more"');
          await page.evaluate(settle);
          const narrowFixedShot = await page.call('Page.captureScreenshot', { format: 'png' });
          assert.equal(
            countMagentaPixels(narrowFixedShot.data),
            0,
            `${mode} narrow fixed split suppresses explicitly visible descendants inside covered panes`,
          );
        },
      });

      await observe('decl-split-discrete', mode, '/', {
        prepare: page => page.call('Emulation.setDeviceMetricsOverride', {
          width: 640, height: 480, deviceScaleFactor: 1, mobile: false,
        }),
        mutate: splitDiscreteStyle,
        check: async page => {
          await page.evaluate(settle);
          const declBeforeShot = await page.call('Page.captureScreenshot', { format: 'png' });
          assert.ok(countMagentaPixels(declBeforeShot.data) > 1000, `${mode} decl split active home beacon paints`);
          await page.evaluate(`${node('push-detail')}.click()`);
          await fixtureReady(page, `${mode} decl split /detail`, 'location.pathname==="/detail"');
          await page.evaluate(`${node('push-more')}.click()`);
          await fixtureReady(page, `${mode} decl split /detail/more`, 'location.pathname==="/detail/more"');
          await page.evaluate(settle);
          const declCoveredShot = await page.call('Page.captureScreenshot', { format: 'png' });
          assert.equal(
            countMagentaPixels(declCoveredShot.data),
            0,
            `${mode} narrow decl split suppresses explicitly visible descendants inside covered list and detail panes`,
          );
          await page.evaluate(`${node('go-back')}.click()`);
          await fixtureReady(page, `${mode} decl split back /detail`, 'location.pathname==="/detail"');
          await page.evaluate(settle);
          const detailPt = await clickCenter(page, node('detail-btn'));
          assert.deepEqual(
            { inter: detailPt.inter, vis: detailPt.vis, inside: detailPt.inside },
            { inter: 'auto', vis: 'visible', inside: true },
            `${mode} decl split detail pane cancels interactivity on Back (${JSON.stringify(detailPt)})`,
          );
          await fixtureReady(page, `${mode} decl split detail click`, `${node('detail-hits')}.textContent==='1'`);

          // Wide viewport shows decl split list pane and preserves its author clip-path.
          await page.call('Emulation.setDeviceMetricsOverride', {
            width: 1024, height: 480, deviceScaleFactor: 1, mobile: false,
          });
          await page.evaluate(settle);
          const wideListState = await page.evaluate(`(() => {
            const list = document.querySelector('[data-route-list][data-route-top=false]');
            return { clip: getComputedStyle(list).clipPath, vis: getComputedStyle(list).visibility };
          })()`);
          assert.deepEqual(
            wideListState,
            { clip: 'inset(1px)', vis: 'visible' },
            `${mode} wide decl split preserves author clip-path and visibility on shown list pane`,
          );
          await page.call('Emulation.setDeviceMetricsOverride', {
            width: 640, height: 480, deviceScaleFactor: 1, mobile: false,
          });
          await page.evaluate(`${node('go-back')}.click()`);
          await fixtureReady(page, `${mode} decl split back /`, 'location.pathname==="/"');
          await page.evaluate(settle);
          const homePt = await clickCenter(page, node('home-btn'));
          assert.deepEqual(
            { inter: homePt.inter, vis: homePt.vis, inside: homePt.inside },
            { inter: 'auto', vis: 'visible', inside: true },
            `${mode} decl split home pane cancels interactivity on Back (${JSON.stringify(homePt)})`,
          );
          await fixtureReady(page, `${mode} decl split home click`, `${node('home-hits')}.textContent==='1'`);
        },
      });
    }, 180_000);
  }

  test('covering hides explicitly visible descendants inside embedded route panes (shadow and light DOM)', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'exact-covering-embed-'));
    let server;
    const page = await tab();
    try {
      const exactBin = tool(REPO_ROOT, 'exact', ['-p', 'exact-cli', '--bin', 'exact']);
      const buildEmbed = (name, source) => {
        const appDir = join(dir, `${name}-app`);
        const outDir = join(dir, `${name}-dist`);
        mkdirSync(appDir, { recursive: true });
        writeFileSync(join(appDir, 'app.contract'), source);
        copyFileSync(join(REPO_ROOT, 'apps/hello/app.json'), join(appDir, 'app.json'));
        const built = Bun.spawnSync([exactBin, '--static-web', 'build', appDir, '--out', outDir, '--embed'], { cwd: REPO_ROOT });
        assert.equal(built.exitCode, 0, built.stdout.toString() + built.stderr.toString());
        return readFileSync(join(outDir, 'index.js'), 'utf8');
      };

      const helloOut = join(dir, 'hello-dist');
      const helloBuilt = Bun.spawnSync(
        [exactBin, '--static-web', 'build', join(REPO_ROOT, 'apps/hello'), '--out', helloOut, '--embed'],
        { cwd: REPO_ROOT },
      );
      assert.equal(helloBuilt.exitCode, 0, helloBuilt.stdout.toString() + helloBuilt.stderr.toString());
      assert.equal(
        readFileSync(join(helloOut, 'index.js'), 'utf8').includes('__injectStyle'),
        false,
        'non-routed embedded hello must omit unused __injectStyle helper',
      );

      const tabbedJs = buildEmbed('tabbed', visibleDescendantTabpanelSource);
      const tbodyJs = buildEmbed('tbody', stylesheetCollapsedTbodySource);
      const leakedTabJs = tabbedJs.replace(
        'styleHost.prepend(st)',
        'r.prepend(st)',
      );
      assert.notEqual(leakedTabJs, tabbedJs, 'expected styleHost.prepend(st) in routed embed module');

      server = Bun.serve({
        hostname: '127.0.0.1',
        port: 0,
        fetch(request) {
          const url = new URL(request.url);
          if (url.pathname === '/tabbed.js') {
            return new Response(tabbedJs, { headers: { 'content-type': 'text/javascript; charset=utf-8' } });
          }
          if (url.pathname === '/tabbed-leaked.js') {
            return new Response(leakedTabJs, { headers: { 'content-type': 'text/javascript; charset=utf-8' } });
          }
          if (url.pathname === '/tbody.js') {
            return new Response(tbodyJs, { headers: { 'content-type': 'text/javascript; charset=utf-8' } });
          }
          const mod = url.searchParams.get('mod') || 'tabbed';
          const shadow = url.searchParams.get('shadow') !== 'false';
          const dual = url.searchParams.get('dual') === 'true';
          const hostCss = mod === 'tbody'
            ? '@layer app{tbody:has(+ tbody){visibility:collapse}[data-route-pane]{clip-path:inset(0)!important}}'
            : '@layer app{tbody:has(+ tbody){visibility:collapse}[data-route-pane]{clip-path:inset(0)!important;transition:all 30s linear allow-discrete!important}}';
          const html = `<!doctype html><html><head><style>${hostCss}</style></head><body><div id="host"></div>${dual ? '<div id="host2"></div>' : ''}<script type="module">import {mount} from '/${mod}.js';self.__m1 = mount(document.getElementById('host'), {shadow: ${shadow}});${dual ? `self.__m2 = mount(document.getElementById('host2'), {shadow: ${shadow}});` : ''}</script></body></html>`;
          return new Response(html, { headers: { 'content-type': 'text/html; charset=utf-8' } });
        },
      });
      await viewport(page);

      // Tabbed (page.covered == true) embed under host @layer !important overrides in shadow + light DOM.
      for (const shadow of [true, false]) {
        const label = shadow ? 'covered shadow embed' : 'covered light-DOM embed';
        await page.navigate(`${server.url.origin}/?mod=tabbed&shadow=${shadow}${shadow ? '' : '&dual=true'}`);
        const rootExpr = shadow ? "document.getElementById('host').shadowRoot" : "document.getElementById('host')";
        await fixtureReady(page, `${label} mounted`, `Boolean(${rootExpr}?.querySelector('[data-testid="tab-other"]'))`);
        await page.evaluate(settle);
        const beforeShot = await page.call('Page.captureScreenshot', { format: 'png' });
        assert.ok(countMagentaPixels(beforeShot.data) > 1000, `${label} active home tab paints beacon`);
        await page.evaluate(`${rootExpr}.querySelector('[data-testid="tab-other"]').click()`);
        if (!shadow) {
          await page.evaluate("document.getElementById('host2').querySelector('[data-testid=\"tab-other\"]').click()");
          await fixtureReady(page, `${label} host2 switched to /other`, "document.getElementById('host2').querySelector('[data-testid=\"visit-home\"]').hasAttribute('inert')");
        }
        await fixtureReady(page, `${label} switched to /other`, `${rootExpr}.querySelector('[data-testid="visit-home"]').hasAttribute('inert')`);
        await page.evaluate(settle);
        const state = await page.evaluate(`(() => {
          const root = ${rootExpr};
          const home = root.querySelector('[data-testid="visit-home"]');
          const panelHome = root.querySelector('[data-testid="panel-home"]');
          const btn = root.querySelector('[data-testid="other-action"]');
          const r = btn.getBoundingClientRect();
          const x = r.left + r.width / 2, y = r.top + r.height / 2;
          const hit = (root.elementFromPoint ? root.elementFromPoint(x, y) : document.elementFromPoint(x, y));
          return {
            homeClip: getComputedStyle(home).clipPath,
            panelHomePE: getComputedStyle(panelHome).pointerEvents,
            hitInsideOther: btn.contains(hit),
            dedupCount: ${shadow ? "root.querySelectorAll('style').length >= 2 ? 1 : 0" : "document.head.querySelectorAll('style[data-exact-cover]').length"},
            x, y,
          };
        })()`);
        const afterShot = await page.call('Page.captureScreenshot', { format: 'png' });
        assert.deepEqual(
          { homeClip: state.homeClip, panelHomePE: state.panelHomePE, hitInsideOther: state.hitInsideOther, dedupCount: state.dedupCount, magenta: countMagentaPixels(afterShot.data) },
          { homeClip: 'polygon(0px 0px)', panelHomePE: 'none', hitInsideOther: true, dedupCount: 1, magenta: 0 },
          `${label} prepends covering style ahead of host @layer overrides and deduplicates cover style`,
        );
        for (const type of ['mousePressed', 'mouseReleased']) {
          await page.call('Input.dispatchMouseEvent', { type, x: state.x, y: state.y, button: 'left', clickCount: 1 });
        }
        await fixtureReady(page, `${label} active tab click`, `${rootExpr}.querySelector('[data-testid="other-hits"]').textContent==='1'`);
      }

      // W1 seed: reverting styleHost.prepend to r.prepend wipes the covering style on initial patch and leaks magenta.
      await page.navigate(`${server.url.origin}/?mod=tabbed-leaked&shadow=true`);
      await fixtureReady(page, 'leaked embed mounted', "Boolean(document.getElementById('host').shadowRoot?.querySelector('[data-testid=\"tab-other\"]'))");
      await page.evaluate("document.getElementById('host').shadowRoot.querySelector('[data-testid=\"tab-other\"]').click()");
      await fixtureReady(page, 'leaked embed switched', "document.getElementById('host').shadowRoot.querySelector('[data-testid=\"visit-home\"]').hasAttribute('inert')");
      await page.evaluate(settle);
      const leakedShot = await page.call('Page.captureScreenshot', { format: 'png' });
      assert.ok(countMagentaPixels(leakedShot.data) > 1000, 'seed r.prepend(st) leaks covered magenta pixels');

      // Light-DOM embed with 2-tbody table preserves host @layer visibility:collapse.
      await page.navigate(`${server.url.origin}/?mod=tbody&shadow=false`);
      await fixtureReady(page, 'tbody embed mounted', "Boolean(document.getElementById('host').querySelector('[data-testid=\"push-detail\"]'))");
      await page.evaluate("document.getElementById('host').querySelector('[data-testid=\"push-detail\"]').click()");
      await fixtureReady(page, 'tbody embed pushed', "Boolean(document.getElementById('host').querySelector('[data-testid=\"visit-detail\"]'))");
      await page.evaluate(settle);
      const tbodyState = await page.evaluate(`(() => {
        const home = document.getElementById('host').querySelector('[data-testid="visit-home"]');
        return { vis: getComputedStyle(home).visibility, height: home.getBoundingClientRect().height };
      })()`);
      assert.equal(tbodyState.vis, 'collapse', 'light-DOM embed preserves host @layer visibility:collapse');
      assert.equal(tbodyState.height, 0, 'light-DOM embed keeps collapsed tbody at 0px height');
    } finally {
      await page.close();
      server?.stop(true);
      rmSync(dir, { recursive: true, force: true });
    }
  }, 180_000);

  test('covering handles data-* with authored inert, deep nesting > 32, and tabpanel allow-discrete', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'exact-covering-extra-'));
    let server;
    const page = await tab();
    try {
      const exactBin = tool(REPO_ROOT, 'exact', ['-p', 'exact-cli', '--bin', 'exact']);
      const baseAppJson = JSON.parse(readFileSync(join(REPO_ROOT, 'apps/hello/app.json'), 'utf8'));
      const buildStatic = (name, source, extraAppJson = {}) => {
        const appDir = join(dir, `${name}-app`);
        const outDir = join(dir, `${name}-dist`);
        mkdirSync(appDir, { recursive: true });
        writeFileSync(join(appDir, 'app.contract'), source);
        writeFileSync(join(appDir, 'app.json'), JSON.stringify({ ...baseAppJson, ...extraAppJson }));
        const built = Bun.spawnSync([exactBin, '--static-web', 'build', appDir, '--out', outDir], { cwd: REPO_ROOT });
        assert.equal(built.exitCode, 0, built.stdout.toString() + built.stderr.toString());
        return readFileSync(join(outDir, 'index.html'), 'utf8');
      };

      const dataInertSource = `routes nav:
  home "/" render=build:
    detail "/detail" render=build
  notfound render=build
component App:
  state locked = false
  state tick = 0
  state hits = 0
  action follow(url: string):
    nav = go(nav, url)
  action openDetail:
    nav = push(nav, "/detail")
  action goBack:
    nav = back(nav)
  action bumpTick:
    tick = tick + 1
  action bumpHits:
    hits = hits + 1
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow data-count=\`\${tick}\` position="relative" width=480 background-color="#ffffff":
      row:
        button press=openDetail testId="push-detail":
          text "Detail"
        button press=goBack testId="go-back":
          text "Back"
        button press=bumpTick testId="bump-tick":
          text \`\${tick}\` testId="tick-count"
      for entry in stack(nav) key=entry.id:
        if entry.name == "home":
          column navigationKey=\`\${entry.id}\` inert=locked testId="visit-home":
            button press=bumpHits width=220 height=72 testId="visible-child":
              text \`\${hits}\` testId="hits"
        if entry.name == "detail":
          column navigationKey=\`\${entry.id}\` testId="visit-detail":
            text "Detail pane"
`;
      const deepWrappers = Array.from({ length: 36 }, (_, i) => `${'  '.repeat(i + 5)}column:`).join('\n');
      const deepInnerIndent = '  '.repeat(41);
      const deepNestSource = `routes nav:
  home "/" render=build:
    detail "/detail" render=build
  notfound render=build
component App:
  state hits = 0
  action follow(url: string):
    nav = go(nav, url)
  action openDetail:
    nav = push(nav, "/detail")
  action goBack:
    nav = back(nav)
  action bumpHits:
    hits = hits + 1
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow position="relative" width=480 background-color="#ffffff":
      row:
        button press=openDetail testId="push-detail":
          text "Detail"
        button press=goBack testId="go-back":
          text "Back"
      for entry in stack(nav) key=entry.id:
        if entry.name == "home":
          column navigationKey=\`\${entry.id}\` testId="visit-home":
${deepWrappers}
${deepInnerIndent}button press=bumpHits width=220 height=72 testId="visible-child":
${deepInnerIndent}  text \`\${hits}\` testId="hits"
        if entry.name == "detail":
          column navigationKey=\`\${entry.id}\` testId="visit-detail":
            text "Detail pane"
`;
      const tabpanelBidirSource = `routes nav:
  tab home "/" render=build
  tab other "/other" render=build
component App:
  state homeHits = 0
  state otherHits = 0
  action pick(t: string):
    nav = select(nav, t)
  action bumpHome:
    homeHits = homeHits + 1
  action bumpOther:
    otherHits = otherHits + 1
  view:
    main navigationKey=\`\${top(nav).id}\` position="relative" width=480 height=320 background-color="#ffffff":
      row role="tablist":
        button role="tab" aria-controls="panel-home" aria-selected=(nav.tab == "home") press=pick("home") testId="tab-home":
          text "Home"
        button role="tab" aria-controls="panel-other" aria-selected=(nav.tab == "other") press=pick("other") testId="tab-other":
          text "Other"
      for t in nav.tabs key=t.name:
        column role="tabpanel" id=\`panel-\${t.name}\` position="absolute" top=40 left=0 width=480 height=240 z-index=(t.name == "home" ? 2 : 1) testId=\`panel-\${t.name}\`:
          column display="none" testId=\`hidden-sibling-\${t.name}\`:
            text "Hidden"
          for entry in t.stack key=entry.id:
            column navigationKey=\`\${entry.id}\` position="absolute" inset=0 testId=\`visit-\${entry.name}\`:
              if entry.name == "home":
                button press=bumpHome width=220 height=72 testId="home-action":
                  text \`\${homeHits}\` testId="home-hits"
              if entry.name == "other":
                button press=bumpOther width=220 height=72 testId="other-action":
                  text \`\${otherHits}\` testId="other-hits"
`;

      const pages = {
        '/data-inert': addHeadStyle(
          buildStatic('data-inert', dataInertSource, { data: ['count'] }),
          '[data-testid="visible-child"]{transition:all 30s linear allow-discrete}',
        ),
        '/deep-nest': addHeadStyle(
          buildStatic('deep-nest', deepNestSource),
          '*{transition:all 30s linear allow-discrete}',
        ),
        '/tabpanel-discrete': addHeadStyle(
          buildStatic('tabpanel-discrete', tabpanelBidirSource),
          '*{transition:all 30s linear allow-discrete}',
        ),
      };
      let activeHtml = '';
      server = Bun.serve({
        hostname: '127.0.0.1',
        port: 0,
        fetch() {
          return new Response(activeHtml, { headers: { 'content-type': 'text/html; charset=utf-8' } });
        },
      });
      await viewport(page);

      // 1. Dynamic data-* coexisting with dynamic authored inert on route pane: 0 inert thrash & immediate Back click.
      activeHtml = pages['/data-inert'];
      await page.navigate(`${server.url.origin}/`);
      await fixtureReady(page, 'data-inert ready', `Boolean(${node('push-detail')})`);
      await page.evaluate(`${node('push-detail')}.click()`);
      await fixtureReady(page, 'data-inert /detail', `${node('visit-home')}.hasAttribute('inert')`);
      await page.evaluate(`(() => {
        self.__inertMutations = 0;
        const obs = new MutationObserver(list => {
          for (const m of list) if (m.attributeName === 'inert') self.__inertMutations++;
        });
        obs.observe(${node('visit-home')}, { attributes: true });
      })()`);
      for (let i = 1; i <= 3; i++) {
        await page.evaluate(`${node('bump-tick')}.click()`);
        await fixtureReady(page, `data-inert tick ${i}`, `${node('tick-count')}.textContent==='${i}'`);
      }
      assert.equal(await page.evaluate('self.__inertMutations'), 0, 'data-* updates must not thrash covered route-pane inert');
      await page.evaluate(`${node('go-back')}.click()`);
      await fixtureReady(page, 'data-inert back', `!${node('visit-home')}.hasAttribute('inert')`);
      await page.evaluate(settle);
      const dataPt = await clickCenter(page, node('visible-child'));
      assert.deepEqual({ inter: dataPt.inter, inside: dataPt.inside }, { inter: 'auto', inside: true });
      await fixtureReady(page, 'data-inert back click', `${node('hits')}.textContent==='1'`);

      // 2. Deep nesting > 32 transitioning wrappers settles on Back in one commit.
      activeHtml = pages['/deep-nest'];
      await page.navigate(`${server.url.origin}/`);
      await fixtureReady(page, 'deep-nest ready', `Boolean(${node('push-detail')})`);
      await page.evaluate(`${node('push-detail')}.click()`);
      await fixtureReady(page, 'deep-nest /detail', `${node('visit-home')}.hasAttribute('inert')`);
      await page.evaluate(`${node('go-back')}.click()`);
      await fixtureReady(page, 'deep-nest back', `!${node('visit-home')}.hasAttribute('inert')`);
      await page.evaluate(settle);
      const deepPt = await clickCenter(page, node('visible-child'));
      assert.deepEqual({ inter: deepPt.inter, inside: deepPt.inside }, { inter: 'auto', inside: true });
      await fixtureReady(page, 'deep-nest back click', `${node('hits')}.textContent==='1'`);

      // 3. Tabpanel with display="none" sibling under *{transition:all 30s linear allow-discrete} clicks in both directions.
      activeHtml = pages['/tabpanel-discrete'];
      await page.navigate(`${server.url.origin}/`);
      await fixtureReady(page, 'tabpanel-discrete ready', `Boolean(${node('tab-other')})`);
      await page.evaluate(`${node('tab-other')}.click()`);
      await fixtureReady(page, 'tabpanel-discrete /other', `${node('visit-home')}.hasAttribute('inert')`);
      await page.evaluate(settle);
      const otherPt = await clickCenter(page, node('other-action'));
      assert.deepEqual({ inter: otherPt.inter, inside: otherPt.inside }, { inter: 'auto', inside: true });
      assert.equal(
        await page.evaluate(`getComputedStyle(${node('panel-home')}).transitionBehavior`),
        'allow-discrete',
        'cancelling parent tabpanel pointer-events preserves author transition-behavior',
      );
      await fixtureReady(page, 'tabpanel-discrete other click', `${node('other-hits')}.textContent==='1'`);

      await page.evaluate(`${node('tab-home')}.click()`);
      await fixtureReady(page, 'tabpanel-discrete /home', `!${node('visit-home')}.hasAttribute('inert')`);
      await page.evaluate(settle);
      const homePt = await clickCenter(page, node('home-action'));
      assert.deepEqual({ inter: homePt.inter, inside: homePt.inside }, { inter: 'auto', inside: true });
      await fixtureReady(page, 'tabpanel-discrete home click', `${node('home-hits')}.textContent==='1'`);
    } finally {
      await page.close();
      server?.stop(true);
      rmSync(dir, { recursive: true, force: true });
    }
  }, 180_000);
}
