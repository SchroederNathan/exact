// What a tab return and a width change cost beside a split list.
import assert from 'node:assert/strict';
import { suiteBrowser } from '../../../tools/browser/launch.mjs';
import { once } from '../support/differential.mjs';

const profiles = ['dev', 'release'];

export function declaredSplitWorkTests({ test, fixtures, serve, site, frames, resizeAndPaint, homeTest }) {
  for (const action of ['button', 'wheel', 'twice', 'waiting', 'continuous', 'arrival']) homeTest('', 980, `restores the window after Back (${action})`, async page => {
    const pane = page.getByTestId('pane-first').getByTestId('detail-scroll');
    const extent = height => page.locator('main').evaluate((n, h) => { n.style.minHeight = h; }, height);
    await page.getByTestId('first-link').click();
    await frames(page);
    await extent('1800px');
    const key = await pane.evaluate(node => {
      node.scrollTop = 210;
      scrollTo(0, 185);
      return navigation.currentEntry.key;
    });
    await page.getByTestId('more').evaluate(n => n.click());
    await frames(page);
    await extent('380px');
    if (action === 'waiting') {
      const older = page.getByTestId('pane-second').getByTestId('detail-scroll');
      await older.evaluate(n => { n.scrollTop = 140; });
      await page.getByTestId('sheet-link').click();
      await frames(page);
      await older.evaluate(n => { n.inert = true; });
      await page.goBack();
      await frames(page);
    }
    if (action === 'twice') await page.getByTestId('first-link').click();
    const resume = await page.evaluateHandle(() => {
      const hold = Promise.withResolvers();
      navigation.addEventListener('navigate', e => e.intercept({ precommitHandler: () => hold.promise }), { once: true });
      return hold.resolve;
    });
    const back = page.locator('[data-route-top=true]').getByTestId('back');
    if (action !== 'waiting') await back.click({ noWaitAfter: true });
    if (action === 'twice') await back.click({ noWaitAfter: true });
    if (action === 'button') await page.getByTestId('rename').click({ noWaitAfter: true });
    else await pane.evaluate((node, action) => {
      if (action === 'waiting') document.querySelector('[data-route-top=true] [data-testid=back]').click();
      const wheel = () => {
        node.dispatchEvent(new WheelEvent('wheel', { bubbles: true }));
        node.scrollTop = 330;
      };
      if (action !== 'arrival') wheel();
      if (action === 'continuous' || action === 'arrival') navigation.addEventListener('currententrychange', event => {
        if (event.navigationType === 'traverse') wheel();
      });
    }, action);
    await page.waitForFunction(() => navigation.transition?.navigationType === 'traverse');
    await frames(page);
    await resume.evaluate(commit => commit());
    await page.waitForFunction(key => navigation.currentEntry.key === key, key);
    await frames(page);
    await extent('1800px');
    await frames(page);
    assert.equal(new URL(page.url()).pathname, '/first');
    assert.deepEqual(await pane.evaluate(n => [scrollY, n.scrollTop]), [185, action === 'button' ? 210 : 330]);
  });

  async function tabResetWork(browser, rows, width, profile, seed = false) {
    const name = 'retained-tab-' + rows;
    await fixtures(name);
    const server = serve('work-' + name + profile + seed, site(name, profile),
      seed ? html => once(html, 'function* routeScrollReset(selection,skip){',
        'function* routeScrollReset(selection,skip){(function visit(node){if(node.inert||node.hidden)return;for(const child of node.children)visit(child);})(r);') : undefined);
    const page = await browser.newPage({ viewport: { width, height: 760 } });
    try {
      if (profile === 'dev') await page.addInitScript(() => {
        const work = window.tabResetWork = { rows: 0, scrollers: 0, ancestors: 0 };
        const frame = window.requestAnimationFrame.bind(window);
        let measuring = false;
        window.requestAnimationFrame = callback => frame(time => {
          measuring = window.measureTabReset;
          try { callback(time); } finally { measuring = false; }
        });
        const children = Object.getOwnPropertyDescriptor(Element.prototype, 'children');
        Object.defineProperty(Element.prototype, 'children', {
          ...children,
          get() {
            if (measuring && this.dataset?.testid?.startsWith('retained-')) work.rows++;
            return children.get.call(this);
          },
        });
        const parent = Object.getOwnPropertyDescriptor(Node.prototype, 'parentElement');
        Object.defineProperty(Node.prototype, 'parentElement', {
          ...parent,
          get() {
            if (measuring) {
              if (this.dataset?.testid === 'detail-scroll') work.scrollers++;
              work.ancestors++;
            }
            return parent.get.call(this);
          },
        });
      });
      await page.goto(server.url.href);
      await page.getByTestId('first-link').click();
      await frames(page);
      const detail = page.getByTestId('pane-first').getByTestId('detail-scroll');
      assert.equal(await detail.locator('[data-testid^=retained-]').count(), rows);
      assert.equal(await detail.evaluate(node => (node.scrollTop = 230, node.scrollTop)), 230);
      await page.getByTestId('tab-other').evaluate(node => node.click());
      await frames(page);
      assert.equal(new URL(page.url()).pathname, '/other');
      const start = performance.now();
      await page.getByTestId('tab-home').evaluate(node => {
        window.measureTabReset = true;
        node.click();
      });
      await frames(page);
      const ms = +(performance.now() - start).toFixed(2);
      await page.evaluate(() => { window.measureTabReset = false; });
      assert.equal(new URL(page.url()).pathname, '/first');
      assert.equal(await detail.evaluate(node => node.scrollTop), 230, 'the indexed visit keeps its live position');
      if (profile === 'dev') {
        const work = await page.evaluate(() => window.tabResetWork);
        assert.equal(work.rows, 0, 'tab return reads no ordinary detail row');
        assert.equal(work.scrollers, 1, 'tab return considers its one mounted scroller');
        assert.ok(work.ancestors <= 5, 'tab return walks at most five ownership ancestors');
        console.log('split tab reset work', { retained: rows, width, ...work, ms });
      }
    } finally { await page.close(); }
  }

  test('declared split indexes the returning tab’s scroller among retained rows', async () => {
    const browser = await suiteBrowser('chromium');
    try {
      for (const rows of [8, 64]) for (const width of [899, 900]) {
        for (const profile of profiles) await tabResetWork(browser, rows, width, profile);
      }
      await assert.rejects(() => tabResetWork(browser, 64, 900, 'dev', true),
        error => error.code === 'ERR_ASSERTION' && error.message.startsWith('tab return reads no ordinary detail row'));
      console.log('SEED unindexed tab reset refused by the ordinary row bound');
    } finally { await browser.close(); }
  }, 60_000);

  async function widthWork(browser, rows, scroll, tabs, profile, seed = false) {
    const name = `law-${rows}-${scroll}-${tabs}`;
    const server = serve(name + profile, site(name, profile));
    const page = await browser.newPage({ viewport: { width: 899, height: 760 } });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    try {
      if (seed) await page.addInitScript(() => {
        const match = window.matchMedia.bind(window);
        window.matchMedia = query => {
          const list = match(query);
          if (query !== '(min-width:900px)') return list;
          const listen = list.addEventListener.bind(list);
          list.addEventListener = (event, call, options) => listen(event, value => {
            call(value);
            if (event === 'change' && value.matches) {
              call({ matches: false });
              call(value);
            }
          }, options);
          return list;
        };
      });
      const work = () => page.evaluate(() => {
        const reading = document.body.turnWork ?? {};
        return [reading.splitRegions ?? 0, reading.splitRows ?? 0, reading.turns ?? 0];
      });
      if (tabs) {
        await page.goto(new URL('/first?cold', server.url).href);
        assert.equal(await page.locator('#panel-home').getAttribute('data-route-top'), 'true',
          'the cold selected stack carries its top');
        assert.equal(await page.locator('#panel-other').getAttribute('data-route-top'), 'false',
          'the cold inactive stack is non-top');
      }
      await page.goto(server.url.href);
      const initial = await work();
      await resizeAndPaint(page, 900);
      assert.deepEqual(await work(), initial, 'a width change with the list already shown does no region work');
      await resizeAndPaint(page, 899);
      assert.deepEqual(await work(), initial);
      await page.getByTestId('first-link').click();
      await page.getByTestId('rename').click();
      assert.equal(await page.getByTestId('list-label').textContent(), 'initial', 'the covered list skips its changed region');
      assert.equal(await page.locator('[data-testid^=retained-]').count(), rows, 'the retained detail has the requested size');
      const before = await work();
      const start = performance.now();
      await resizeAndPaint(page, 900);
      const end = performance.now();
      const [regions, touched, turns] = (await work()).map((value, i) => value - before[i]);
      const listRows = await page.getByTestId('list').locator('[data-k]').count();
      if (profile === 'dev') {
        assert.equal(regions, 1, 'one changed pane is reconsidered per width event');
        assert.ok(touched > 0 && touched <= listRows,
          `resize only patches rows in the changed list (touched ${touched}, present ${listRows}, ${name})`);
      }
      assert.equal(turns, 0, 'resize delivers zero application turns');
      assert.equal(await page.getByTestId('list-label').textContent(), 'updated');
      assert.equal(await page.getByTestId('list').evaluate(node => getComputedStyle(node).visibility), 'visible');
      const after = await work();
      await resizeAndPaint(page, 901);
      await resizeAndPaint(page, 899);
      assert.deepEqual(await work(), after, 'an unchanged width class and narrowing compute no list rows');
      assert.deepEqual(errors, []);
      return { rows, scroll, tabs, regions, touched, listRows, turns, ms: +(end - start).toFixed(2) };
    } finally { await page.close(); }
  }

  test('declared split width work follows the changed list across selections', async () => {
    await fixtures();
    const browser = await suiteBrowser('chromium');
    try {
      for (const rows of [8, 64]) for (const scroll of [false, true]) for (const tabs of [false, true]) {
        console.log('split width work', await widthWork(browser, rows, scroll, tabs, 'dev'));
        await widthWork(browser, rows, scroll, tabs, 'release');
      }
      await assert.rejects(() => widthWork(browser, 8, true, false, 'dev', true), error =>
        error.code === 'ERR_ASSERTION' && error.message.startsWith('one changed pane is reconsidered'));
      console.log('SEED repeated width delivery refused by the region bound');
    } finally { await browser.close(); }
  }, 90_000);
}
