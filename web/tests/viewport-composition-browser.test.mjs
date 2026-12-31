import {expect, test} from 'bun:test';
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {webPublisher} from './support/browser.mjs';

const root = resolve(import.meta.dir, '../..');
const fixture = name => readFileSync(resolve(import.meta.dir, 'fixtures/viewport', name + '.contract'), 'utf8');

async function publications(source, manifest, run, files = {}, engine) {
  const app = mkdtempSync(resolve(tmpdir(), 'exact-viewport-'));
  let site, browser, server;
  try {
    writeFileSync(resolve(app, 'app.contract'), source);
    for (const [name, text] of Object.entries(files)) writeFileSync(resolve(app, name), text);
    writeFileSync(resolve(app, 'app.json'), JSON.stringify({name:'Viewport', app:{id:'dev.exact.viewport',name:'Viewport'}, ...manifest}));
    server = Bun.serve({hostname:'127.0.0.1', port:0, fetch(request) {
      let path = new URL(request.url).pathname;
      if (path.startsWith('/item/')) path = '/routes/1.html';
      return new Response(Bun.file(resolve(site, path === '/' ? 'index.html' : path.slice(1))));
    }});
    browser = await suiteBrowser(engine);
    for (const development of [false, true]) {
      site = resolve(app, development ? 'development' : 'release');
      const p = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app,
        '--out', site, ...(development ? ['--dev'] : [])], {cwd:root});
      expect(p.exitCode, p.stdout.toString()+p.stderr.toString()).toBe(0);
      const page = await browser.newPage({reducedMotion:'no-preference'});
      try { await run(page, server.url.href, site, development); } finally { await page.close(); }
    }
  } finally { await browser?.close(); server?.stop(true); rmSync(app,{recursive:true,force:true}); }
}

test('a derive refuses a comparison when a saved zero makes its slot infinite on reload', async () => {
  const source = `type Device = { width: number }
component App:
  resource device = exactViewport() as shape Device
  state denom = 1 persist
  state rate = 10 / denom
  state compared = false
  state high = false
  derive reading = rate
  action decrement:
    denom = denom - 1
  action compare:
    compared = true
    high = reading > 100
  view:
    column:
      text \`\${device.width} / \${denom}\`
      text (compared ? (high ? "High" : "Low") : "Unchecked") testId="result"
      button "Decrement" press=decrement
      button "Compare" press=compare
`;
  await publications(source, {}, async (page, url) => {
    const compare = page.getByRole('button', {name:'Compare'});
    const result = page.getByTestId('result');
    const zero = page.getByText(`${page.viewportSize().width} / 0`, {exact:true});
    await page.goto(url);
    await compare.click();
    expect(await result.textContent()).toBe('Low');
    await page.getByRole('button', {name:'Decrement'}).click();
    await zero.waitFor();
    await page.reload();
    await zero.waitFor();
    await compare.click();
    expect(await result.textContent()).toBe('Unchecked');
  });
}, 30000);

test('a pane that closes releases each of its lists', async () => {
  await publications(`component App:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column:
      button "Toggle" press=toggle
      if shown:
        column testId="pane":
          text "Lists"
          for side in ["left","right"] key=side:
            list listStyle="none" virtualized=true height=200 estimated-item-height=40 testId=side:
              for i in range(100) key=i:
                row height=40:
                  text i.toString()
`, {}, async (page, url) => {
    await page.addInitScript(() => {
      const observed = globalThis.observed = new Map(), {observe, disconnect} = ResizeObserver.prototype;
      ResizeObserver.prototype.observe = function(node, ...rest) {
        const list = node.closest('[data-testid=left],[data-testid=right]');
        if (list) observed.set(this, list.dataset.testid);
        return observe.call(this, node, ...rest);
      };
      ResizeObserver.prototype.disconnect = function() { observed.delete(this); return disconnect.call(this); };
    });
    await page.goto(url);
    const watched = () => page.evaluate(() => [...new Set(observed.values())].sort());
    const toggle = page.getByRole('button', {name:'Toggle'});
    for (const pass of [1, 2]) {
      await page.getByTestId('right').getByText('0', {exact:true}).waitFor();
      expect(await watched(), `open ${pass}`).toEqual(['left', 'right']);
      await toggle.click();
      await page.getByTestId('pane').waitFor({state:'detached'});
      expect(await watched(), `closed ${pass}`).toEqual([]);
      await toggle.click();
    }
  });
}, 30000);

test('a routed TypeScript read follows a viewport declared after it', async () => {
  const appTs = 'export async function label(width: number, url: string) { return url + " at " + width }';
  await publications(fixture('routed-source'), {}, async (page, url) => {
    const link = name => page.getByRole('link', {name, exact:true});
    page.setDefaultTimeout(10000);
    await page.setViewportSize({width:600, height:480});
    await page.goto(url);
    await link('/ at 600').waitFor();
    await page.setViewportSize({width:720, height:480});
    await link('/ at 720').click();
    await link('/detail at 720').waitFor();
  }, {'app.ts': appTs});
}, 30000);

test('a resize keeps the final scroll before removing a pane and a virtualized list', async () => {
  await publications(`type Window = { width: number }
component App:
  resource viewport = exactViewport() as shape Window
  state offset = 0
  state first = ""
  state reports = 0
  action moved(x: number, y: number):
    offset = y
    reports = reports + 1
  action listed(x: number, y: number, e: ScrollEvent):
    first = \`\${e.firstVisibleKey ?? "-"} at \${e.firstVisibleOffset}\`
    reports = reports + 1
  view:
    column:
      if viewport.width >= 640:
        scroll id="pane" height=100 scrollTop=offset scroll=moved:
          box height=500 flex-shrink=0
        list id="items" virtualized=true listStyle="none" height=100 scroll=listed:
          for i in range(32) key=i:
            row height=20:
              text i.toString()
      else:
        text \`\${first} (\${reports})\` id="narrow"
`, {}, async (page, url) => {
    const wide = {width:800, height:600};
    await page.setViewportSize(wide);
    await page.goto(url);
    await page.locator('#items [aria-posinset="1"]').waitFor();
    const resize = async (target, y) => {
      await page.locator(target).evaluate((node, y) => {
        addEventListener('resize', () => node.scrollTop = y, {once:true});
      }, y);
      await page.setViewportSize({width:480, height:600});
      const report = await page.locator('#narrow').textContent();
      await page.setViewportSize(wide);
      return report;
    };
    // A move under 35% of the list height waits for the next band update.
    expect(await resize('#items', 25)).toBe('1 at 5 (1)');
    expect(await resize('#pane', 75)).toBe('1 at 5 (2)');
    expect(await page.locator('#pane').evaluate(node => node.scrollTop)).toBe(75);
  });
}, 30000);

test('world and platform observations stay mounted alongside a declared fetch', async () => {
  await publications(fixture('world'), {worlds:{world:'exact-game-vector-swarm'}}, async (page, url) => {
    const requests = [];
    await page.route('https://viewport.example/**', route => {
      requests.push(route.request().url());
      return route.fulfill({json:'ready'});
    });
    await page.addInitScript(() => {
      globalThis.mounts = [];
      globalThis.exact = {gpu:{
        surface: (id, name) => mounts.push([id,name]), destroy: id => mounts.push(['destroy',id]),
      }};
    });
    await page.goto(url);
    await page.waitForFunction(() => document.querySelector('[data-testid=reply]')?.textContent === 'ready' && mounts.length === 1);
    const original = await page.evaluate(() => [...mounts]);
    expect(original[0][1]).toBe('world');
    await page.evaluate(() => exact.surfaceRecord('world', '{"time":23}'));
    expect(await page.getByTestId('hud').textContent()).toBe('23');
    await page.emulateMedia({reducedMotion:'reduce'});
    await page.waitForFunction(() => getComputedStyle(document.querySelector('[data-testid=card]')).transitionDuration === '0s');
    await page.emulateMedia({reducedMotion:'no-preference'});
    await page.waitForFunction(() => getComputedStyle(document.querySelector('[data-testid=card]')).transitionDuration === '0.11s');
    expect(await page.evaluate(() => mounts)).toEqual(original);
    expect(requests).toEqual(['https://viewport.example/label']);
  });
}, 30000);

for (const engine of ['chromium', 'firefox', 'webkit']) {
  const check = async (page, url) => {
    await page.goto(url);
    const box = page.locator('#box');
    const offsets = () => box.evaluate(node => [node.scrollLeft, node.scrollTop]);
    const initial = await offsets();
    await box.evaluate(node => node.scrollTo(46, 258));
    await page.getByRole('button', {name:'Edit 0'}).click();
    await page.getByText('Edit 1').waitFor();
    expect([initial, await offsets()]).toEqual([[77, 132], [46, 258]]);
  };
  const box = `      scroll id="box" overflow="auto" width=200 height=80 scrollLeft=77 scrollTop=132:
        row width=800 min-width=800 height=600:
          text "Pages"`;
  const edit = `  state count = 0
  action edit:
    count = count + 1`;
  for (const large of [false, true]) test(`a passive scroller keeps the reader's position in ${engine} (large=${large})`, async () => {
    // The first patch can skip passive rows at 48 nodes and wait for input at 24 KB.
    let page = `component App:
${edit}
  view:
    column:
      button \`Edit \${count}\` press=edit
${box}
` + '      text "Pad"\n'.repeat(48);
    if (large) page += `      text (count == 0 ? "Ready" : "${'x'.repeat(24000)}")\n`;
    await publications(page, {}, check, {}, engine);
  }, 60000);

  test(`a long list opens in place before either startup task in ${engine}`, async () => {
    await publications(`type Viewport = {width: number}
component App:
  resource port = exactViewport() as shape Viewport
${edit}
  state at = 132
  action move:
    at = 200
  view:
    column:
      button \`Edit \${count}\` press=edit
      button "Move" press=move
      if port.width > 9000:
        text "Wide"
      scroll id="box" overflow="auto" width=200 height=80 scrollLeft=77 scrollTop=at:
        for i in range(500) key=i:
          text \`Row \${i} \${count}\` min-width=800 height=20 flex-shrink=0
`, {}, async (page, url, site, development) => {
      await page.addInitScript(() => {
        self.tasks = [];
        Object.defineProperty(self, 'scheduler', {value:{postTask:run => tasks.push(run)}});
      });
      await page.goto(url);
      const box = page.locator('#box');
      const offsets = () => box.evaluate(n => [n.scrollLeft, n.scrollTop]);
      expect(await page.evaluate(() => tasks.length)).toBe(development ? 0 : 1);
      expect(await offsets()).toEqual([77, 132]);
      await box.evaluate(n => n.scrollTo(46, 258));
      if (!development) {
        await page.evaluate(() => tasks.shift()());
        expect(await page.evaluate(() => tasks.length)).toBe(1);
        await page.evaluate(() => tasks.shift()());
      }
      await page.getByRole('button', {name:'Edit 0'}).click();
      await page.getByText('Edit 1').waitFor();
      expect(await offsets()).toEqual([46, 258]);
      await page.getByRole('button', {name:'Move'}).click();
      expect(await offsets()).toEqual([46, 200]);
    }, {}, engine);
  }, 60000);

  test(`a page driven only by its address places the box on open and on a hash change in ${engine}`, async () => {
    await publications(`routes nav:
  home "/" render=build
  item "/item/:at" render=request
component App:
  view:
    column:
      text fragment(top(nav))
${box.replace('scrollTop=132', 'scrollTop=(fragment(top(nav)) == "low" ? 300 : 132)')}
`, {}, async (page, url) => {
      await page.goto(url);
      const box = page.locator('#box');
      const offsets = () => box.evaluate(n => [n.scrollLeft, n.scrollTop]);
      expect(await offsets()).toEqual([77, 132]);
      expect(await box.evaluate(n => n.hasAttribute('scrolltop') || n.hasAttribute('scrollleft'))).toBe(false);
      await box.evaluate(n => n.scrollTo(46, 258));
      await page.evaluate(() => location.hash = 'low');
      await page.getByText('low').waitFor();
      expect(await offsets()).toEqual([46, 300]);
    }, {}, engine);
  }, 60000);

  test(`a text edit on a split route leaves the scroll box in place in ${engine}`, async () => {
    await publications(`routes nav:
  home "/" render=build
    detail "/detail" render=request
  notfound render=build
component App:
${edit}
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
${box}
      if top(nav).name == "home":
        button \`Edit \${count}\` press=edit
        link "Detail" href="/detail"
      else:
        text "Detail"
`, {}, check, {}, engine);
  }, 60000);

  test(`a scroll box is in place before the modules of its page arrive in ${engine}`, async () => {
    // Eight local routes share their activation in modules.
    const names = [...'abcdefgh'];
    await publications(`routes nav:
  home "/" render=build
${names.map(name => `  ${name} "/${name}" render=build`).join('\n')}
  notfound render=build
component App:
${edit}
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      button \`Edit \${count}\` press=edit
      if top(nav).name == "home":
${box.replace(/^/gm, '  ')}
${names.map(name => `      if top(nav).name == "${name}":\n        text "Page ${name}"`).join('\n')}
`, {}, async (page, url, site, development) => {
      const {promise: released, resolve: release} = Promise.withResolvers();
      // A development page loads its script before it is ready.
      if (development) release();
      await page.route('**/*.js', async route => { await released; await route.continue(); });
      try {
        await page.goto(url, {waitUntil:'domcontentloaded'});
        const box = page.locator('#box');
        const offsets = () => box.evaluate(node => [node.scrollLeft, node.scrollTop]);
        expect(await offsets()).toEqual([77, 132]);
        await box.evaluate(node => node.scrollTo(46, 258));
        release();
        await page.getByRole('button', {name:'Edit 0'}).click();
        await page.getByText('Edit 1').waitFor();
        expect(await offsets()).toEqual([46, 258]);
      } finally {
        release();
      }
    }, {}, engine);
  }, 60000);

  test(`a smooth scroll box opens in place for the address of its page in ${engine}`, async () => {
    const smooth = low => box.replace('width=200', 'scroll-behavior="smooth" width=200')
      .replace('scrollTop=132', `scrollTop=(${low} == "low" ? 300 : 40)`).replace(/^/gm, '  ');
    const source = `routes nav:
  home "/" render=build
  item "/item/:at" render=request
component App:
${edit}
  derive at = searchParam(top(nav), "at")
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      button \`Edit \${count}\` press=edit
      if top(nav).name == "home":
${smooth('at')}
      else:
${smooth('top(nav).params.at')}
`;
    await publications(source, {}, async (page, url) => {
      await page.addInitScript(() => {
        globalThis.tops = [];
        requestAnimationFrame(function read() {
          const box = document.querySelector('#box');
          if (box) tops.push(box.scrollTop);
          requestAnimationFrame(read);
        });
      });
      for (const [path, top] of [['item/high', 40], ['item/low', 300], ['?at=low', 300]]) {
        await page.goto(url + path);
        await page.waitForFunction(top => tops.at(-1) === top, top);
        // The published page can show 40 until its script reads the address. A slide shows more.
        expect((await page.evaluate(() => tops)).filter(at => at !== 40 && at !== top)).toEqual([]);
      }
    }, {}, engine);
  }, 60000);

  for (const snapshot of [false, true]) test(`a page of links opens at its bound position in ${engine} (snapshot=${snapshot})`, async () => {
    const manifest = snapshot ? {web:{url_states:['/', '/more'], snapshots:{}}} : {};
    await publications(`routes nav:
  home "/" render=build
  more "/more" render=build
component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    column${snapshot ? '' : ' navigationKey="main" navigate=follow'}:
      link "More" href="/more"
${box}
`, manifest, async (page, url) => {
      await page.goto(url);
      expect(await page.locator('#box').evaluate(n => [n.scrollLeft, n.scrollTop])).toEqual([77, 132]);
    }, {}, engine);
  }, 60000);
}

test('a new smooth scroller starts at its declared offsets, and later offsets slide together', async () => {
  const source = fixture('smooth-offset') + '      text "Pad"\n'.repeat(48);
  await publications(source, {}, async (page, url) => {
    page.setDefaultTimeout(5000);
    await page.goto(url);
    const press = id => page.evaluate(async id => {
      document.querySelector(`[data-testid="${id}"]`).click();
      await Promise.resolve();
      const {scrollLeft, scrollTop} = document.querySelector('[data-testid="pager"]');
      return [scrollLeft, scrollTop];
    }, id);
    const before = await page.getByTestId('pager').elementHandle();
    expect(await before.evaluate(node => [node.scrollLeft, node.scrollTop])).toEqual([400, 300]);
    expect(await press('grow')).toEqual([400, 300]);
    expect(await before.evaluate(node => node.isConnected)).toBe(false);
    const [left, top] = await press('move');
    expect(left).toBeLessThan(500);
    expect(top).toBeLessThan(350);
    await page.waitForFunction(() => {
      const {scrollLeft, scrollTop} = document.querySelector('[data-testid="pager"]');
      return scrollLeft === 500 && scrollTop === 350;
    });
  });
}, 30000);

test('both scope retirement paths release the removed row’s nested viewport cache', async () => {
  for (const labels of [0, 44]) {
    // This page selects fast cleanup in release with local state and at least 48 nodes.
    const source = fixture('keyed-motion') + '      text "x"\n'.repeat(labels);
    await publications(source, {}, async (page, url, site, development) => {
      const file = resolve(site, 'index.html');
      const html = readFileSync(file, 'utf8');
      expect(html.includes('function scopeRetire(old,next){if(!old)')).toBe(labels === 44 && !development);
      const mark = 'const viewportRegions=new Map(),viewportJournals=[];';
      expect(html.split(mark).length).toBe(2);
      writeFileSync(file, html.replace(mark, mark+'globalThis.liveRegions=()=>[...viewportRegions.keys()].sort();'));
      await page.goto(url);
      const select = name => page.getByRole('button',{name,exact:true}).click();
      const keys = () => page.evaluate(() => liveRegions());
      await select('a');
      expect(await page.getByTestId('selected').textContent()).toBe('a');
      const before = await keys();
      expect(before.length).toBe(3);
      await page.emulateMedia({reducedMotion:'reduce'});
      await page.waitForFunction(() => getComputedStyle([...document.querySelectorAll('button')].find(b => b.textContent === 'b')).transitionDuration === '0s');
      await select('b');
      expect(await page.getByTestId('selected').textContent()).toBe('b');
      await select('Count b 0');
      await select('Remove');
      expect(await page.getByRole('button',{name:'Count b 1',exact:true}).count()).toBe(1);
      expect(await page.getByRole('button',{name:'a',exact:true}).count()).toBe(0);
      const after = await keys();
      expect(after.length).toBe(before.length - 1);
      expect(after.every(key => before.includes(key))).toBe(true);
    });
  }
}, 30000);

test('a recycled shelf keeps the books from a component shared with the header', async () => {
  await publications(fixture('shared-shelves'), {}, async (page, url) => {
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.goto(url);
    const list = page.getByTestId('shelves');
    const row = shelf => list.locator(`[aria-posinset="${shelf + 1}"]`);
    const pick = async shelf => {
      const kept = await row(shelf).getByRole('button', {name:`Book ${shelf}.2`}).evaluate(button => {
        button.click();
        return button.isConnected;
      });
      expect(await page.getByTestId('picked').textContent()).toBe(`${shelf}.2`);
      expect(kept).toBe(true);
      expect(await row(shelf).getByText(`Book ${shelf}.4`).count()).toBe(0);
    };
    await pick(0);
    const slots = await list.evaluateHandle(node => new Set(node.querySelectorAll('[role=listitem]')));
    expect(await row(13).count()).toBe(0);
    for (const shelf of [13, 0]) {
      await list.evaluate((node, y) => new Promise(resolve => {
        node.addEventListener('scroll', () => requestAnimationFrame(resolve), {once:true});
        requestAnimationFrame(() => { node.scrollTop = y; });
      }), shelf * 100);
      expect(errors).toEqual([]);
      const books = row(shelf).locator('[data-testid=books] > *');
      expect(await books.allTextContents()).toEqual([1,2,3,4].map(book => `Book ${shelf}.${book}`));
      expect(await row(shelf).evaluate((node, slots) => slots.has(node), slots)).toBe(true);
      expect(await row(shelf).evaluate(node => node.firstElementChild.offsetHeight)).toBe(100);
      await pick(shelf);
    }
  });
}, 30000);

test('a recycled row takes focus from its own button', async () => {
  await publications(`component App:
  action aim:
    focus("open")
  action other:
    focus("other")
  view:
    list listStyle="none" virtualized=true height=200 estimated-item-height=40 testId="rows":
      for i in range(200) key=i:
        row height=40:
          if i == 50:
            button "Other" testId=\`open-\${i}\`
            button "Aim" testId=\`aim-\${i}\` press=other
          else:
            button "Open" id="open" testId=\`open-\${i}\`
            button "Aim" testId=\`aim-\${i}\` press=aim
`, {}, async (page, url) => {
    await page.goto(url);
    const list = page.getByTestId('rows');
    // A row can take a button that left the window several jumps earlier.
    const buttons = await page.evaluateHandle(() => new Set());
    for (const row of [100, 0, 50]) {
      await list.evaluate((node, buttons) => {
        for (const button of node.querySelectorAll('button[id]')) buttons.add(button);
      }, buttons);
      await list.evaluate((node, y) => { node.scrollTop = y; }, row * 40);
      const aim = page.getByTestId(`aim-${row}`);
      await aim.waitFor();
      const target = page.getByTestId(`open-${row}`);
      expect(await target.evaluate((node, buttons) => buttons.has(node), buttons), `row ${row}`).toBe(true);
      // The page can give an unnamed button an ID after it mounts.
      if (row === 50) await target.evaluate(node => { node.id = 'other'; });
      await aim.click();
      expect(await target.evaluate(node => document.activeElement === node), `focus on row ${row}`).toBe(true);
    }
  });
}, 30000);

test('a button added to a recycled row stops sending presses when its list retires', async () => {
  await publications(`component App:
  state shown = true
  state hits = 0
  action show(value: bool):
    shown = value
  action hit:
    hits = hits + 1
  view:
    column:
      input type="checkbox" checked=shown change=show aria-label="Show"
      button "Hide" pointerdown=show(false)
      text hits.toString() testId="hits"
      if shown:
        list listStyle="none" virtualized=true height=200 estimated-item-height=40 testId="rows":
          for i in range(200) key=i:
            row height=40:
              text i.toString()
              if i > 20:
                button "Hit" press=hit testId=\`hit-\${i}\`
`, {}, async (page, url) => {
    await page.goto(url);
    await page.getByTestId('rows').evaluate(node => { node.scrollTop = 4000; });
    const hit = await page.getByTestId('hit-100').elementHandle();
    await hit.click();
    const hits = page.getByTestId('hits');
    expect(await hits.textContent()).toBe('1');
    await page.getByRole('button', {name:'Hide'}).click();
    expect(await hit.evaluate(node => node.isConnected)).toBe(false);
    // Putting the retired element back in the mount must not revive its action.
    await hits.evaluate((node, button) => { node.after(button); button.click(); }, hit);
    expect(await hits.textContent()).toBe('1');
  });
}, 30000);

test('a recycled row names its own note', async () => {
  await publications(`component App:
  view:
    list listStyle="none" virtualized=true height=200 estimated-item-height=40 testId="rows":
      for i in range(200) key=i:
        row height=40:
          button "Details" testId=\`details-\${i}\` aria-describedby="note" aria-labelledby=\`name-\${i}\`
          text \`Row \${i}\` id=\`name-\${i}\`
          if i % 6 == 0:
            text \`Note \${i}\` id="note"
`, {web_mounted_references:true}, async (page, url) => {
    await page.goto(url);
    const list = page.getByTestId('rows');
    // The window holds one note or two, so a note's public ID comes and goes.
    for (const row of [144, 90, 186, 84, 31, 66, 0]) {
      await list.evaluate((node, y) => { node.scrollTop = y; }, row * 40);
      await page.getByTestId(`details-${row}`).waitFor();
      const wrong = await list.evaluate(node => [...node.querySelectorAll('[data-testid^=details-]')].filter(button => {
        const row = button.dataset.testid.slice(8);
        const [name] = button.ariaLabelledByElements ?? [], [note] = button.ariaDescribedByElements ?? [];
        if (name?.textContent !== 'Row ' + row) return true;
        // A note's ID is the authored one while it is the only note, and otherwise carries its row's key.
        return row % 6 === 0 && (note?.textContent !== 'Note ' + row ||
          note.id !== 'note' && !note.id.includes(encodeURIComponent(`"${row}:`)));
      }).map(button => button.dataset.testid));
      expect(wrong, `row ${row}`).toEqual([]);
    }
  });
}, 30000);

test('keyboard and display listeners survive a cached hide and retire without an abort error', async () => {
  await publications(`type Viewport = { keyboardHeight: number, displayMode: string }
component App:
  resource viewport = exactViewport() as shape Viewport
  view:
    text (viewport.keyboardHeight == 0 ? viewport.displayMode : "inset")
`, {}, async (page, url) => {
    await page.addInitScript(() => {
      const add = EventTarget.prototype.addEventListener;
      EventTarget.prototype.addEventListener = function(type, listener, options) {
        if (this === visualViewport && type === 'resize') window.keyboardSignal = options.signal;
        if (this instanceof MediaQueryList && this.media.includes('display-mode')) window.displaySignal = options.signal;
        return add.call(this, type, listener, options);
      };
    });
    await page.goto(url);
    await page.getByText('browser', {exact:true}).waitFor();
    const hide = persisted => page.evaluate(persisted => {
      dispatchEvent(new PageTransitionEvent('pagehide', {persisted}));
      return [keyboardSignal, displaySignal].map(signal => signal.aborted ? signal.reason : 'live');
    }, persisted);
    expect(await hide(true)).toEqual(['live', 'live']);
    await page.evaluate(() => dispatchEvent(new PageTransitionEvent('pageshow', {persisted:true})));
    expect(await hide(false)).toEqual([null, null]);
  });
}, 30000);

test('a page without a canvas observes fractional display density independently of its width', async () => {
  const source = fixture('pixel-ratio');
  await publications(source, {}, async (page, url) => {
    await page.addInitScript(() => {
      const match = window.matchMedia.bind(window), listeners = new Map();
      window.matchMedia = query => {
        const media = match(query);
        if (!query.startsWith('(resolution:')) return media;
        const callbacks = new Set();
        listeners.set(media, callbacks);
        const add = media.addEventListener.bind(media), remove = media.removeEventListener.bind(media);
        media.addEventListener = (kind, callback, options) => {
          if (kind === 'change') callbacks.add(callback);
          return add(kind, callback, options);
        };
        media.removeEventListener = (kind, callback, options) => {
          if (kind === 'change') callbacks.delete(callback);
          return remove(kind, callback, options);
        };
        return media;
      };
      globalThis.resolutionListeners = () => [...listeners.values()].reduce((n, set) => n + set.size, 0);
    });
    const cdp = await page.context().newCDPSession(page);
    const density = async deviceScaleFactor => {
      await cdp.send('Emulation.setDeviceMetricsOverride', {
        width:700, height:420, deviceScaleFactor, mobile:false,
      });
      // Headless metrics update the window value before Chromium reevaluates media queries.
      await cdp.send('Emulation.setEmulatedMedia', {features:[{name:'resolution', value:deviceScaleFactor+'dppx'}]});
    };
    await density(1.5);
    await page.goto(url);
    for (const ratio of [1.5, 2.25, 1.75]) {
      await density(ratio);
      await page.waitForFunction(ratio => document.querySelector('[data-testid=ratio]')?.textContent === String(ratio), ratio, {timeout:5000});
      expect(await page.getByTestId('width').textContent()).toBe('700');
      expect(await page.getByTestId('optional').textContent()).toBe(String(ratio));
      expect(await page.evaluate(() => resolutionListeners())).toBe(1);
    }
    await page.evaluate(() => dispatchEvent(new PageTransitionEvent('pagehide')));
    expect(await page.evaluate(() => resolutionListeners())).toBe(0);
    await density(3);
    expect(await page.getByTestId('ratio').textContent()).toBe('1.75');
  });
  const widthOnly = source.split('\n').filter(line => !line.includes('testId="ratio"') && !line.includes('testId="optional"')).join('\n');
  await publications(widthOnly, {}, async (page, url, site) => {
    const html = readFileSync(resolve(site, 'index.html'), 'utf8');
    expect(html).not.toContain('watchViewportResolution');
    await page.goto(url);
    await page.waitForFunction(() => Number(document.querySelector('[data-testid=width]').textContent) === window.innerWidth);
  });
}, 30000);

test("the body takes the color of the app's root", async () => {
  // Enough script for a release to leave the session out until the first press.
  const lines = Array.from({length:60}, (_, i) => `        text \`Line ${i}: \${night ? "dark" : "light"}\``);
  await publications(`routes nav:
  home "/"
  about "/about"

component App:
  state night = false
  action follow(url: string):
    nav = go(nav, url)
  action flip:
    night = !night
  view:
    column testId="root" navigationKey=\`\${top(nav).id}\` navigate=follow color-scheme=(night ? "dark" : "light") background-color=(night ? "#102a43" : "#f0b429"):
      if top(nav).name == "home":
        link "About" href="/about"
${lines.join('\n')}
      if top(nav).name == "about":
        text "About us"
      button "Change" press=flip
`, {}, async (page, url) => {
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    page.setDefaultTimeout(10000);
    const colors = () => page.evaluate(() => [document.body, document.querySelector('[data-testid=root]')].map(n => {
      const {backgroundColor, colorScheme} = getComputedStyle(n);
      return backgroundColor + ' ' + colorScheme;
    }));
    const day = 'rgb(240, 180, 41) light', night = 'rgb(16, 42, 67) dark';
    await page.goto(url);
    expect(await colors()).toEqual([day, day]);
    await page.getByRole('button', {name:'Change'}).click();
    await page.getByText('Line 0: dark').waitFor();
    expect(await colors()).toEqual([night, night]);
    await page.getByRole('link', {name:'About'}).click();
    await page.getByText('About us').waitFor();
    expect(await colors()).toEqual([night, night]);
    await page.getByRole('button', {name:'Change'}).click();
    await page.waitForFunction(() => getComputedStyle(document.querySelector('[data-testid=root]')).colorScheme === 'light');
    expect(await colors()).toEqual([day, day]);
    expect(errors).toEqual([]);
  });
}, 30000);

const groundTheme = `forma ground

axes
  tone = day | night

theme
  paper = #f0b429 scheme=fixed
    when tone=night: #102a43
`;

const backgrounds = page => page.evaluate(() => [document.body, document.querySelector('[data-testid=root]')]
  .map(node => getComputedStyle(node).backgroundColor));

test('a large page behind the viewport guard shows its color and skips the layout of its rows', async () => {
  const rows = Array.from({length:1200}, (_, i) => `        text "Row ${i}"`);
  await publications(`type Window = { width: number }
component App:
  resource viewport = exactViewport() as shape Window
  view:
    column background-color="#103060":
      text (viewport.width >= 640 ? "Wide" : "Narrow")
      if viewport.width < 640:
${rows.join('\n')}
`, {}, async (page, url, site, development) => {
    // Keep only the guard and stop its fallback timer, so the page stays as it is before the session starts.
    const html = readFileSync(resolve(site, 'index.html'), 'utf8')
      .replace(/<script[\s\S]*?<\/script>/g, script => script.includes('exactViewportPending') ? script : '');
    await page.route(url, route => route.fulfill({contentType:'text/html', body:html}));
    await page.addInitScript('window.setTimeout = () => 0');
    await page.goto(url);
    expect(await page.locator('style[data-exact-viewport-pending]').count()).toBe(1);
    expect(await page.evaluate('document.documentElement.scrollHeight === innerHeight')).toBe(true);
    // A development page takes its color from the session.
    if (development) return;
    const pending = await page.screenshot();
    await page.setContent('<body style="background:#103060">');
    expect(pending.equals(await page.screenshot())).toBe(true);
  });
}, 30000);

test('the page resolves the background in the root’s own mode', async () => {
  await publications(`component App:
  state night = false
  action flip:
    night = !night
  view:
    column testId="root" -exact-mode=(night ? "tone=night" : "tone=day") background-color="paper":
      button "Change" press=flip
      text (night ? "Night" : "Day")
      column background-color="paper":
        text "First"
      column background-color="paper":
        text "Second"
`, {}, async (page, url) => {
    await page.goto(url);
    expect(await backgrounds(page)).toEqual(['rgb(240, 180, 41)', 'rgb(240, 180, 41)']);
    for (const [label, color] of [['Night', 'rgb(16, 42, 67)'], ['Day', 'rgb(240, 180, 41)']]) {
      await page.getByRole('button').click();
      await page.getByText(label).waitFor();
      expect(await backgrounds(page)).toEqual([color, color]);
    }
    await page.addStyleTag({content:'body{background-color:#123456}'});
    await page.getByRole('button').click();
    await page.getByText('Night').waitFor();
    expect(await backgrounds(page)).toEqual(['rgb(18, 52, 86)', 'rgb(16, 42, 67)']);
  }, {'app.forma':groundTheme});
}, 30000);

test('a window mode changes the page background with a full-width root', async () => {
  await publications(`component App:
  action flip:
    setMode("tone", "night")
  view:
    column width="100%" testId="root" background-color="paper":
      button "Change" press=flip
`, {}, async (page, url, site, development) => {
    if (!development) expect(readFileSync(resolve(site, 'index.html'), 'utf8')).not.toContain('MutationObserver');
    await page.goto(url);
    await page.getByRole('button').click();
    await page.waitForFunction(() => document.body.dataset.exactMode === 'tone=night');
    expect(await backgrounds(page)).toEqual(['rgb(16, 42, 67)', 'rgb(16, 42, 67)']);
  }, {'app.forma':groundTheme});
}, 30000);

const clear = 'rgba(0, 0, 0, 0)';

test('a pinned root can clear and restore a system background', async () => {
  await publications(`component App:
  state on = false
  action flip:
    on = !on
  view:
    column testId="root" -exact-mode=(on ? "tone=night" : "tone=day") background-color=(on ? "transparent" : "-exact-grouped-background"):
      button (on ? "Restore" : "Clear") press=flip color="light-dark(#000, #fff)"
`, {}, async (page, url) => {
    await page.emulateMedia({colorScheme:'light'});
    await page.goto(url);
    const light = 'rgb(242, 242, 247)';
    expect(await backgrounds(page)).toEqual([light, light]);
    await page.getByRole('button', {name:'Clear'}).click();
    const restore = page.getByRole('button', {name:'Restore'});
    await restore.waitFor();
    expect(await backgrounds(page)).toEqual([clear, clear]);
    await restore.click();
    await page.getByRole('button', {name:'Clear'}).waitFor();
    expect(await backgrounds(page)).toEqual([light, light]);
    await page.emulateMedia({colorScheme:'dark'});
    expect(await backgrounds(page)).toEqual(['rgb(0, 0, 0)', 'rgb(0, 0, 0)']);
  }, {'app.forma':groundTheme});
}, 30000);

for (const [what, styles, first, last] of [
  ['color', 'background-color=(on ? "" : "#102a43")', 'rgb(16, 42, 67)', clear],
  ['scheme', 'class=(on ? Plain : Dark) background-color="light-dark(#fff, #102a43)"', 'rgb(16, 42, 67)', 'rgb(255, 255, 255)'],
]) test(`a root that clears its ${what} leaves none on the page`, async () => {
  await publications(`style Dark:
  color-scheme="dark"

style Plain:
  padding=4

component App:
  state on = false
  action flip:
    on = !on
  view:
    column testId="root" ${styles}:
      button (on ? "Restore" : "Clear") press=flip
`, {}, async (page, url) => {
    await page.emulateMedia({colorScheme:'light'});
    await page.goto(url);
    expect(await backgrounds(page)).toEqual([first, first]);
    for (const [press, next, color] of [['Clear', 'Restore', last], ['Restore', 'Clear', first]]) {
      await page.getByRole('button', {name:press}).click();
      await page.getByRole('button', {name:next}).waitFor();
      expect(await backgrounds(page)).toEqual([color, color]);
    }
  });
}, 30000);

test('a route background stays inside its pane after navigation', async () => {
  await publications(`routes nav:
  home "/"
  about "/about"

component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        column testId="root" background-color="#102a43":
          link "Next" href="/about"
      else:
        column testId="root" background-color="#f0b429":
          text "About"
`, {}, async (page, url) => {
    await page.goto(url);
    expect(await backgrounds(page)).toEqual([clear, 'rgb(16, 42, 67)']);
    await page.getByRole('link').click();
    await page.getByText('About').waitFor();
    expect(await backgrounds(page)).toEqual([clear, 'rgb(240, 180, 41)']);
  });
}, 30000);

test('the page follows a development paint edit without adding an adoption row', async () => {
  await publications(`component App:
  state value = ""
  action change(s: string):
    value = s
  view:
    column testId="root" background-color="#102a43":
      input value=value input=change aria-label="Name"
`, {}, async (page, url, site, development) => {
    if (development) await page.addInitScript(() => { globalThis.exactSessionCold = true; });
    await page.goto(url);
    expect(await backgrounds(page)).toEqual(['rgb(16, 42, 67)', 'rgb(16, 42, 67)']);
    if (development) {
      expect(await page.locator('body > *').count()).toBe(1);
      await page.evaluate(() => {
        const host = document.body.sessionHost;
        const root = host.inspect('root');
        host.setTokens({0:'display:flex;flex-direction:column;background-color:#f0b429ff;'}, [root]);
        host.inspect('root');
      });
      expect(await backgrounds(page)).toEqual(['rgb(240, 180, 41)', 'rgb(240, 180, 41)']);
    }
  });
}, 30000);

test('a page keeps its colors in both schemes and builds', async () => {
  const design = `forma t

axes
  density = compact | roomy

theme
  ink = #ff0000
    when density=roomy: light-dark(#ff0000, #0000ff)
`;
  const colors = page => page.evaluate(() => Object.fromEntries([...document.querySelectorAll('[data-testid]')]
    .map(node => [node.dataset.testid, getComputedStyle(node).color])));
  await publications(`component App
  action flip
    setMode("density", "roomy")
  view
    column color="ink" testId="ink"
      button "Flip" press=flip
`, {}, async (page, url) => {
    for (const [colorScheme, last] of [['light', 'rgb(255, 0, 0)'], ['dark', 'rgb(0, 0, 255)']]) {
      await page.emulateMedia({colorScheme});
      await page.goto(url);
      expect(await colors(page)).toEqual({ink:'rgb(255, 0, 0)'});
      await page.getByRole('button').click();
      expect(await colors(page)).toEqual({ink:last});
    }
  }, {'app.forma': design});
  await publications(`component App
  view
    column background-color="-exact-platform-color(ios systemBackgroundColor, light-dark(#ffffff, #102a43))" testId="root"
      column color="#123456" testId="around"
        link "Go" href="https://example.org" role="button" testId="link"
        link href="https://example.org" testId="row"
          row
            text "Row"
`, {}, async (page, url) => {
    for (const [colorScheme, ground] of [['light', 'rgb(255, 255, 255)'], ['dark', 'rgb(16, 42, 67)']]) {
      await page.emulateMedia({colorScheme});
      await page.goto(url);
      expect(await page.evaluate(() => getComputedStyle(document.documentElement).colorScheme)).toBe('light dark');
      expect(await backgrounds(page)).toEqual([ground, ground]);
      const {around, link, row} = await colors(page);
      expect([link, row]).toEqual([around, around]);
    }
  });
}, 30000);

/** The WCAG contrast of each named element's text with the nearest ground painted behind it. */
const contrasts = page => page.evaluate(() => {
  const context = document.createElement('canvas').getContext('2d', {willReadFrequently:true});
  const bytes = color => {
    context.clearRect(0, 0, 1, 1);
    context.fillStyle = color;
    context.fillRect(0, 0, 1, 1);
    return [...context.getImageData(0, 0, 1, 1).data];
  };
  const luminance = color => bytes(color).slice(0, 3)
    .map(byte => byte / 255 <= .04045 ? byte / 255 / 12.92 : ((byte / 255 + .055) / 1.055) ** 2.4)
    .reduce((sum, light, i) => sum + light * [.2126, .7152, .0722][i], 0);
  const probe = document.documentElement.appendChild(document.createElement('i'));
  probe.style.color = 'Canvas';
  const canvas = getComputedStyle(probe).color;
  probe.remove();
  return Object.fromEntries([...document.querySelectorAll('[data-testid]')].map(node => {
    let ground = canvas;
    for (let at = node; at; at = at.parentElement) {
      const {backgroundColor} = getComputedStyle(at);
      if (bytes(backgroundColor)[3]) { ground = backgroundColor; break; }
    }
    const [dark, light] = [getComputedStyle(node).color, ground].map(luminance).sort((a, b) => a - b);
    return [node.dataset.testid, (light + .05) / (dark + .05)];
  }));
});

test('a page of system colors or a material follows the system and stays readable', async () => {
  const ground = page => page.getByTestId('ground').evaluate(node => getComputedStyle(node).backgroundColor);
  await Promise.all([
    [`column background-color="Canvas" color="CanvasText" testId="ground"
      text "Fill" background-color="AccentColor" color="AccentColorText" testId="fill"
      text "Accent" color="AccentColor" testId="accent"
      text "Link" color="-exact-link" testId="link"
      text "Symbol" color="-exact-symbol" testId="symbol"`, 'light dark'],
    [`column backgroundMaterial="glass" testId="ground"
      text "Glass" testId="text"`, 'light dark'],
    [`column background-color="#ffffff" color="CanvasText" testId="ground"
      text "Fixed" testId="text"`, 'normal'],
  ].map(([view, scheme]) => publications(`component App
  view
    ${view}
`, {}, async (page, url) => {
    await page.goto(url);
    const grounds = [];
    for (const colorScheme of ['light', 'dark']) {
      await page.emulateMedia({colorScheme});
      expect(await page.evaluate(() => getComputedStyle(document.documentElement).colorScheme)).toBe(scheme);
      for (const [name, ratio] of Object.entries(await contrasts(page)))
        expect(ratio, `${name} in ${colorScheme}`).toBeGreaterThanOrEqual(4.5);
      grounds.push(await ground(page));
    }
    expect(new Set(grounds).size).toBe(scheme === 'normal' ? 1 : 2);
  })));
}, 30000);

test('a fragment with a fixed scheme is readable inside a page of the other scheme', async () => {
  const app = mkdtempSync(resolve(tmpdir(), 'exact-fragment-scheme-'));
  let browser;
  try {
    writeFileSync(resolve(app, 'app.contract'), `component App
  view
    column background-color="light-dark(#ffffff, #102a43)" testId="root"
      text "Page" testId="text"
`);
    browser = await suiteBrowser();
    const page = await browser.newPage();
    for (const [own, around] of [['dark', 'light'], ['light', 'dark']]) {
      writeFileSync(resolve(app, 'app.json'), JSON.stringify({name:'Fragment', app:{id:'dev.exact.fragment', name:'Fragment'}, userInterfaceStyle:own}));
      const site = resolve(app, own);
      const p = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site, '--fragment', 'mount'], {cwd:root});
      expect(p.exitCode, p.stdout.toString()+p.stderr.toString()).toBe(0);
      const text = '<p data-testid="around">Around</p>';
      const host = `<!doctype html><html style="color-scheme:${around}">${text}`;
      await page.setContent(host);
      const before = await page.getByTestId('around').evaluate(node => getComputedStyle(node).color);
      await page.setContent(`${host}<div id="mount">${readFileSync(resolve(site, 'index.html'), 'utf8')}</div>`);
      expect(await page.getByTestId('around').evaluate(node => getComputedStyle(node).color)).toBe(before);
      for (const [name, ratio] of Object.entries(await contrasts(page)))
        expect(ratio, `${name}, ${own} in ${around}`).toBeGreaterThanOrEqual(4.5);
    }
  } finally { await browser?.close(); rmSync(app,{recursive:true,force:true}); }
}, 30000);

test('an embed with a fixed scheme keeps it inside a page of the other scheme', async () => {
  const app = mkdtempSync(resolve(tmpdir(), 'exact-embed-scheme-'));
  let server, browser;
  try {
    writeFileSync(resolve(app, 'app.contract'), `component App
  view
    column background-color="light-dark(#ffffff, #102a43)" testId="root"
      text "Page"
`);
    writeFileSync(resolve(app, 'app.json'), JSON.stringify({name:'Embed', app:{id:'dev.exact.embed', name:'Embed'}, userInterfaceStyle:'dark'}));
    const site = resolve(app, 'site');
    const p = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site, '--embed'], {cwd:root});
    expect(p.exitCode, p.stdout.toString()+p.stderr.toString()).toBe(0);
    server = Bun.serve({hostname:'127.0.0.1', port:0, fetch(request) {
      const path = new URL(request.url).pathname;
      if (path !== '/') return new Response(Bun.file(resolve(site, path.slice(1))));
      return new Response('<!doctype html><html style="color-scheme:light"><link rel="icon" href="data:,"><div></div>', {headers:{'content-type':'text/html'}});
    }});
    browser = await suiteBrowser();
    const page = await browser.newPage({colorScheme:'light'});
    for (const shadow of [true, false]) {
      await page.goto(server.url.href);
      await page.evaluate(async shadow => {
        const {mount} = await import('/index.js');
        mount(document.querySelector('div'), {shadow});
      }, shadow);
      const reading = await page.getByTestId('root').evaluate(node => {
        const {colorScheme, color, backgroundColor} = getComputedStyle(node);
        return [colorScheme, color, backgroundColor];
      });
      expect(reading, `shadow ${shadow}`).toEqual(['dark', 'rgb(255, 255, 255)', 'rgb(16, 42, 67)']);
    }
  } finally { await browser?.close(); server?.stop(true); rmSync(app,{recursive:true,force:true}); }
}, 30000);

test('a drag region of an installed app leaves its controls out', async () => {
  const source = `component App:
  state held = false
  action hold:
    held = !held
  view:
    main:
      row testId="library"
      column app-region=(held ? "no-drag" : "drag") testId="player":
        text "Episode one" testId="title"
        button "Hold" press=hold testId="hold"
        input type="range" min=0 max=9 value=3 aria-label="Volume" testId="volume"
        row app-region="no-drag" testId="wave":
          row app-region="drag" tabindex=0 testId="handle"
`;
  await publications(source, {display_override:['window-controls-overlay']}, async (page, url) => {
    await page.goto(url);
    const regions = async () => Object.fromEntries(await Promise.all(
      ['library', 'player', 'title', 'hold', 'volume', 'wave', 'handle'].map(async id =>
        [id, await page.getByTestId(id).evaluate(node => getComputedStyle(node).getPropertyValue('app-region'))])));
    const controls = {library:'none', hold:'no-drag', volume:'no-drag', wave:'no-drag', handle:'drag'};
    expect(await regions()).toEqual({...controls, player:'drag', title:'drag'});
    await page.getByTestId('hold').click();
    await page.locator('[data-testid=player][data-exact-app-region=no-drag]').waitFor();
    expect(await regions()).toEqual({...controls, player:'no-drag', title:'no-drag'});
  });
});

// The published rows are those of a narrow window. A row with a field stays in the document until
// the whole patch is written, so a wide window marks its lists around rows that leave.
test('a page starts when rows of its nested lists are not in the view', async () => {
  const all = ['a', 'b', 'c'], full = ['xa', 'xb', 'xc', 'ya', 'yb', 'yc'];
  const cases = {
    first: [['x'], `["b", "c"]`, ['xb', 'xc']],
    last: [['x'], `["a", "b"]`, ['xa', 'xb']],
    every: [['x'], 'empty', []],
    neighbors: [['x', 'y'], `["b"]`, ['xb', 'yb']],
    group: [['x', 'y'], `(group == "x" ? empty : ["a", "b", "c"])`, ['ya', 'yb', 'yc']],
    reversed: [['x', 'y'], `["c", "b"]`, ['xc', 'xb', 'yc', 'yb']],
  };
  const list = ([id, [groups, wide]]) => `      column testId="${id}":
        for group in ${JSON.stringify(groups)} key=group:
          for name in (wide ? ${wide} : ${JSON.stringify(all)}) key=name:
            column:
              input value=draft input=edit aria-label=\`\${group}\${name}\`
`;
  const source = `type Facts = { width: number }

component App:
  resource window = exactViewport() as shape Facts
  derive wide = window.width > 600
  state draft = ""
  state empty: string[] = []
  action edit(value: string):
    draft = value
  view:
    column:
${Object.entries(cases).map(list).join('')}      text (wide ? "wide" : "narrow") testId="shown"
`;
  await publications(source, {}, async (page, url) => {
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    page.setDefaultTimeout(10000);
    const shown = () => page.evaluate(ids => Object.fromEntries(ids.map(id =>
      [id, [...document.querySelectorAll(`[data-testid=${id}] input`)].map(input => input.ariaLabel)])), Object.keys(cases));
    const wide = Object.fromEntries(Object.entries(cases).map(([id, row]) => [id, row[2]]));
    const narrow = Object.fromEntries(Object.entries(cases).map(([id, [groups]]) => [id, full.slice(0, groups.length * 3)]));
    const resize = async (width, name) => {
      await page.setViewportSize({width, height:800});
      await page.getByTestId('shown').getByText(name, {exact:true}).waitFor();
    };
    await page.setViewportSize({width:1280, height:800});
    await page.goto(url, {waitUntil:'commit'});
    await page.getByTestId('shown').getByText('wide', {exact:true}).waitFor();
    expect(await shown()).toEqual(wide);
    await resize(400, 'narrow');
    expect(await shown()).toEqual(narrow);
    await resize(1280, 'wide');
    expect(await shown()).toEqual(wide);
    expect(errors).toEqual([]);
  });
}, 60000);

test('when a nested list moves later, leave the following lists and their focus in place', async () => {
  await publications(`type Window = { width: number }
component App:
  resource viewport = exactViewport() as shape Window
  state shifted = false
  action rotate:
    shifted = !shifted
  view:
    column:
      text \`\${viewport.width}\`
      button "Rotate" press=rotate
      for group in (shifted ? ["b","c","d","a"] : ["a","b","c","d"]) key=group:
        for name in ["1","2"] key=name:
          input aria-label=\`\${group}\${name}\`
`, {}, async (page, url) => {
    // The first group can move to the end unless it contains the active field.
    for (const [label, removed] of [['c1',['a1','a2']], ['a1',['b1','b2','c1','c2','d1','d2']]]) {
      await page.goto(url);
      const draft = page.getByLabel(label);
      await draft.fill('draft');
      await draft.evaluate(el => el.setSelectionRange(2, 4));
      const result = await page.evaluate(() => {
        const fields = () => [...document.querySelectorAll('input')];
        const original = fields(), active = document.activeElement;
        const moves = new MutationObserver(() => {});
        moves.observe(active.parentNode, {childList:true});
        document.querySelector('button').click();
        const removed = moves.takeRecords().flatMap(record => [...record.removedNodes]);
        moves.disconnect();
        return [fields().map(field => original.indexOf(field)), active === document.activeElement,
          active.value, active.selectionStart, active.selectionEnd,
          original.filter(field => removed.includes(field)).map(field => field.ariaLabel)];
      });
      expect(result).toEqual([[2,3,4,5,6,7,0,1], true, 'draft', 2, 4, removed]);
    }
  });
}, 30000);

test('swapping unequal nested lists moves just the shorter list in either direction', async () => {
  await publications(`type Window = { width: number }
component App:
  resource viewport = exactViewport() as shape Window
  state shifted = false
  action swap:
    shifted = !shifted
  view:
    column:
      text \`\${viewport.width}\`
      button "Swap" press=swap
      for size in (shifted ? [1,256] : [256,1]) key=size:
        for section in ["Items"] key=section:
          for item in range(size) key=item:
            input aria-label=\`\${section} \${size} \${item}\`
`, {}, async (page, url) => {
    await page.goto(url);
    const swaps = await page.evaluate(() => {
      const button = document.querySelector('button');
      button.focus();
      // Both lists have one section, but moving a section moves all its fields.
      const fields = document.getElementsByTagName('input');
      const small = fields[256];
      const moves = new MutationObserver(() => {});
      moves.observe(small.parentNode, {childList:true});
      function swap() {
        button.click();
        const removed = moves.takeRecords().flatMap(record => [...record.removedNodes]);
        return [[...fields].indexOf(small), removed.filter(node => node.localName === 'input').length];
      }
      const result = [swap(), swap()];
      moves.disconnect();
      return result;
    });
    expect(swaps).toEqual([[0,1], [256,1]]);
  });
}, 30000);

// Mulberry32: the same seed gives the same run.
const random = seed => () => {
  seed = seed + 0x6D2B79F5 | 0;
  let t = Math.imul(seed ^ seed >>> 15, 1 | seed);
  t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t;
  return ((t ^ t >>> 14) >>> 0) / 4294967296;
};
// Each button gives the page other lists and conditions.
const structures = (() => {
  const next = random(7), flag = () => next() < .5, below = n => Math.floor(next() * n);
  const names = () => JSON.stringify(['a', 'b', 'c', 'd', 'e'].map(name => [next(), name]).sort((a, b) => a[0] - b[0])
    .slice(0, below(6)).map(([, name]) => name));
  const buttons = Array.from({length:12}, (_, i) => i);
  return `type Window = { width: number }
component App:
  resource viewport = exactViewport() as shape Window
  state xs = ["a", "b"]
  state ys = ["c"]
  state open = false
  state more = false
  state count = 0
  state draft = ""
  action edit(value: string):
    draft = value
${buttons.map(i => `  action go${i}:
    xs = ${names()}
    ys = ${names()}
    open = ${flag()}
    more = ${flag()}
    count = ${below(4)}
`).join('')}  view:
    column:
${buttons.map(i => `      button "Go" press=go${i} testId="go${i}"\n`).join('')}      text \`\${viewport.width}\`
      column testId="body":
        if open:
          text "First"
          for x in xs key=x:
            text \`first \${x}\`
            input value=draft input=edit aria-label=\`Draft \${x}\`
        for x in (more ? xs : ys) key=x:
          if open:
            text \`open \${x} \${count}\` font-weight=(count == 1 ? 700 : 400)
            text \`more \${x}\`
          else:
            for y in ys key=y:
              button \`\${x} \${y}\` press=go0
        for x in xs key=x:
          for y in ys key=y:
            text \`pair \${x} \${y} \${count}\`
            if more:
              column:
                for z in xs key=z:
                  text \`deep \${x} \${y} \${z}\`
          text \`end \${x}\`
        for x in ys key=x:
          text \`last \${x}\`
`;
})();
test.each([
  ['a page', ''],
  // Its route runs a step between the last write of the patch and the removal of the elements that leave.
  ['a page with routes', 'routes nav:\n  tab home "/"\n  tab other "/other"\n  notfound\n\n'],
])('a refused change of structure leaves each row of %s once', async (_, routes) => {
  let refusals = 0, interrupted = 0;
  await publications(routes + structures, {}, async (page, url) => {
    const ready = () => page.waitForFunction(() => !!document.querySelector('[data-testid=go1]')?.onclick);
    // After the first load, the first change is refused while the page still has the published markup.
    let want;
    for (let seed = 0; seed < 6; seed++) {
      await page.goto(url);
      await ready();
      const run = await page.evaluate(({random, seed, want}) => {
        const next = eval(random)(seed), below = n => Math.floor(next() * n);
        const body = document.querySelector('[data-testid=body]');
        const buttons = [...document.querySelectorAll('[data-testid^=go]')];
        const show = (node = body) => [...node.children].map(child =>
          `<${child.localName} ${child.style.fontWeight} ${child.ariaLabel}>${child.children.length ? show(child) : child.textContent}`).join('');
        want ??= buttons.map(button => (button.click(), show()));
        const doors = [[Node, 'insertBefore'], [Element, 'moveBefore'], [Node, 'textContent'], [Element, 'setAttribute'],
          [Element, 'remove'], [CharacterData, 'remove'], [CharacterData, 'data'], [HTMLElement, 'onclick'], [Document, 'createElement']]
          .map(([owner, name]) => [owner.prototype, name, Object.getOwnPropertyDescriptor(owner.prototype, name)])
          .filter(([, , door]) => door);
        let current = show(), refusals = 0, interrupted = 0;
        for (let i = 0; i < 120; i++) {
          const go = below(buttons.length), lasting = next() < .5;
          let left = below(1 + below(80)), refused, marks = i % 8;
          // A walk moves the other rows around the one with the focus.
          const fields = body.querySelectorAll('input,button');
          if (next() < .5) fields[below(fields.length)]?.focus();
          // The write numbered `left` fails. A lasting fault fails those after it too, the undo among them.
          for (const [proto, name, door] of doors) {
            const kind = door.set ? 'set' : 'value';
            Object.defineProperty(proto, name, {...door, [kind](...args) {
              // Interrupt the undo once, while removing old marks or placing new ones.
              const mark = seed % 2 ? name === 'remove' && this.nodeType === 8 :
                seed > 0 && name === 'insertBefore' && args[0].nodeType === 8;
              if (refused && !lasting && mark && marks-- === 0) {
                interrupted++;
                throw Error('refuse range mark');
              }
              if (left === 0 || lasting && left < 0) { left--; refused = name; throw Error('refuse ' + name); }
              left--;
              return door[kind].apply(this, args);
            }});
          }
          try { buttons[go].click(); } catch {}
          finally { for (const door of doors) Object.defineProperty(...door); }
          if (refused) refusals++;
          if (refused && !lasting && show() !== current) return {seed, i, refused, wanted:current, undone:show()};
          buttons[go].click();
          current = want[go];
          if (show() !== current) return {seed, i, refused, lasting, wanted:current, retried:show()};
        }
        return {want, refusals, interrupted};
      }, {random:`(${random})`, seed, want});
      expect(run).toEqual({want:expect.any(Array), refusals:expect.any(Number), interrupted:expect.any(Number)});
      want = run.want;
      refusals += run.refusals;
      interrupted += run.interrupted;
    }
  });
  expect(refusals).toBeGreaterThan(1000);
  expect(interrupted).toBeGreaterThan(0);
}, 60000);

for (const engine of ['chromium', 'firefox', ...(process.platform === 'darwin' ? ['webkit'] : [])]) {
  test(engine + ' restores the rows after a failed write, even when keys change', async () => {
    const app = readFileSync(resolve(import.meta.dir, 'commit-windows/leaving-viewport/app.contract'), 'utf8');
    for (const extra of ['', '      if open:\n        text "Editing" testId="editing"\n']) {
      const source = app.replace('      select', extra + '      select') + `      for n in [count] key=n:
        text n.toString() testId="current"
`;
      await publications(source, {}, async (page, url) => {
        await page.goto(url);
        await page.waitForFunction(() => !!document.querySelector('[data-testid=leave]')?.onclick);
        const result = await page.evaluate(() => {
          const by = id => document.querySelector('[data-testid=' + id + ']');
          const count = by('count'), parent = count.parentNode;
          const snapshot = () => ({
            count: [...parent.querySelectorAll('[data-testid=count]')].map(n => n.textContent),
            same: by('count') === count, editing: !!by('editing'),
            options: [...by('choice').options].map(n => n.value).filter(Boolean), choice: by('choice').value,
            rows: [...parent.querySelectorAll('[data-testid=stays]')].map(n => n.textContent),
          });
          const before = snapshot();
          for (const [owner, name] of [
            [HTMLElement, 'onclick'], [Element, 'remove'], [Document, 'createElement'], [Element, 'setAttribute'],
            [Node, 'textContent'], [Node, 'insertBefore'], [HTMLSelectElement, 'selectedIndex'], [CharacterData, 'data'],
          ]) {
            const proto = owner.prototype, original = Object.getOwnPropertyDescriptor(proto, name);
            let refused = false;
            Object.defineProperty(proto, name, {...original, [original.set ? 'set' : 'value']() {
              Object.defineProperty(proto, name, original);
              refused = true;
              throw Error('refuse ' + name);
            }});
            by('leave').click();
            if (!refused || JSON.stringify(snapshot()) !== JSON.stringify(before)) return {name, refused, before, after:snapshot()};
          }
          const size = () => [...parent._slots.values()].reduce((n, row) => n + (row.start ? row._slots.size : 1), 0);
          const initial = size();
          for (let i = 0; i < 100; i++) by('advance').click();
          return {count: snapshot().count, same: by('count') === count, growth: size() - initial, current: by('current').textContent};
        });
        expect(result).toEqual({count:['100'], same:true, growth:0, current:'100'});
      }, {}, engine);
    }
  }, 60000);
  test(engine + ' removes a partially inserted batch before a retry', async () => {
    await publications(`routes nav:
  tab home "/" render=build
  tab away "/away" render=build
  notfound render=build
type Viewport = { width: number }
component App:
  resource viewport = exactViewport() as shape Viewport
  state current = 0
  state rows = [1]
  action more:
    rows = [1, 2, 0, 3]
    current = 2
  view:
    column:
      button "Grow" press=more
      text viewport.width.toString()
      column role="list":
        for i in rows key=i:
          text i.toString() role="listitem" font-weight=(current == i ? 700 : 400)
`, {}, async (page, url) => {
      await page.goto(url);
      await page.waitForFunction(() => !!document.querySelector('button')?.onclick);
      expect(await page.evaluate(() => {
        const list = document.querySelector('[role=list]'), insert = list.insertBefore;
        const grow = () => document.querySelector('button').click();
        let writes = 0;
        list.insertBefore = function(node, before) {
          if (++writes === 2) {
            delete list.insertBefore;
            throw Error('refuse second insertion');
          }
          return insert.call(this, node, before);
        };
        grow();
        const refused = list.textContent;
        grow();
        return [writes, refused, list.textContent];
      })).toEqual([2, '1', '1203']);
    }, {}, engine);
  }, 30000);
}
