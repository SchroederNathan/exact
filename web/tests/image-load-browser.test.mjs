import {expect} from 'bun:test';
import {press, publishedPages} from './support/published-pages.mjs';

const {published, holdScripts} = publishedPages();

const word = n => [n >> 8, n & 255];
const segment = (marker, ...bytes) => [255, marker, ...word(bytes.length + 2), ...bytes];
// A grey JPEG of 4032 by 3024 pixels. Its EXIF orientation 6 turns it upright by a quarter turn.
// Both Huffman tables hold the single code 0, so each block of 8 by 8 pixels is two zero bits.
const photo = Buffer.concat([Buffer.from([
  255, 0xd8,
  ...segment(0xe1, ...Buffer.from('Exif\0\0MM'), 0, 42, 0, 0, 0, 8, 0, 1, 1, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0),
  ...segment(0xdb, 0, ...Array(64).fill(1)),
  ...segment(0xc0, 8, ...word(3024), ...word(4032), 1, 1, 0x11, 0),
  ...[0x00, 0x10].flatMap(table => segment(0xc4, table, 1, ...Array(15).fill(0), 0)),
  ...segment(0xda, 1, 1, 0, 0, 63, 0),
]), Buffer.alloc(4032 * 3024 / 64 / 4), Buffer.from([255, 0xd9])]);
const plain = '<svg xmlns="http://www.w3.org/2000/svg"><rect width="9" height="9"/></svg>';
const sized = plain.replace('<svg', '<svg width="40" height="20"');

const app = `component App:
  state source = "assets/photo.jpg"
  state told = ""
  state count = 0
  action loaded(e: ImageLoadEvent):
    told = \`\${told}\${e.naturalWidth}x\${e.naturalHeight} \`
  action counted:
    count = count + 1
  action change(to: string):
    source = to
  view:
    column align-items="start":
      image source alt="Photo" width=100 load=loaded testId="photo"
      image "assets/photo.jpg" alt="Counted" width=100 load=counted
      button "Plain" press=change("assets/plain.svg")
      button "Sized" press=change("assets/sized.svg")
      text told testId="told"
      text \`\${count}\` testId="count"
`;

published('a load tells the size of the file of each source, once', 'image-load', app, '/', async (page, mode) => {
  const told = async text => {
    await page.waitForFunction(text => document.querySelector('[data-testid=told]').textContent.trim() === text, text)
      .catch(async () => expect(await page.getByTestId('told').textContent(), mode).toBe(text));
    // An action that ran twice would add to the text by the next frame.
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    expect((await page.getByTestId('told').textContent()).trim(), mode).toBe(text);
    expect(await page.getByTestId('count').textContent(), mode).toBe('1');
  };
  await told('3024x4032');
  expect((await page.getByTestId('photo').boundingBox()).width).toBe(100);

  // The browser has both images before the page starts, so no listener of the app heard them load.
  const start = holdScripts();
  try {
    await page.reload({waitUntil: 'commit'});
    await page.waitForFunction(() => {
      const images = [...document.images];
      return images.length === 2 && images.every(image => image.complete && image.naturalWidth === 3024);
    });
    expect(await page.getByTestId('told').textContent(), mode).toBe('');
  } finally {
    start();
  }
  await told('3024x4032');
  await page.getByRole('button', {name: 'Plain'}).click();
  await told('3024x4032 300x150');
  await page.getByRole('button', {name: 'Sized'}).click();
  await told('3024x4032 300x150 40x20');
}, [], {'assets/photo.jpg': photo, 'assets/plain.svg': plain, 'assets/sized.svg': sized});

const asset = {'assets/photo.svg': sized};
const retry = `component App:
  state source = "assets/photo.svg"
  action show(path: string):
    source = path
  view:
    column:
      button "Alias" press=show("./assets/photo.svg")
      button "Retry" press=show("assets/photo.svg")
      button "Change" press=show("/other.svg")
      text source
      image source alt="Photo" loading="eager" width=40 height=20
      image \`\${source}?lazy\` alt="Later" margin-top=50000 width=40 height=20
`;

for (const engine of ['chromium', 'firefox', 'webkit']) {
  published(`${engine} keeps a pending image and retries a failed one`, 'image-retry', retry, null, async (page, mode, html) => {
    const started = Promise.withResolvers(), release = Promise.withResolvers();
    const requests = [];
    let broken = true;
    const server = Bun.serve({hostname: '127.0.0.1', port: 0, async fetch(request) {
      const {pathname, search} = new URL(request.url);
      if (pathname === '/') return new Response(html, {headers: {'content-type': 'text/html'}});
      if (!pathname.endsWith('.svg')) return new Response(null, {status: 404});
      requests.push(pathname + search);
      started.resolve();
      await release.promise;
      return new Response(broken ? null : sized, {
        status: broken ? 404 : 200, headers: {'content-type': 'image/svg+xml', 'cache-control': 'no-store'},
      });
    }});
    try {
      await page.goto(server.url.href, {waitUntil: 'domcontentloaded'});
      await started.promise;
      const [photo] = requests;
      await press(page, 'Alias');
      await page.getByText('./assets/photo.svg', {exact: true}).waitFor();
      // The load event waits for the eager image even if the browser replaced its request.
      release.resolve();
      await page.waitForLoadState('load');
      expect(requests, mode).toEqual([photo]);
      await press(page, 'Alias');
      await page.waitForFunction(() => document.images[0].complete && document.images[0].currentSrc);
      expect(requests, mode).toEqual([photo]);
      broken = false;
      await press(page, 'Retry');
      await page.waitForFunction(() => document.images[0].naturalWidth === 40);
      expect(requests, mode).toEqual([photo, photo]);
      await press(page, 'Alias');
      await press(page, 'Change');
      await page.waitForFunction(() => document.images[0].currentSrc.endsWith('/other.svg') && document.images[0].naturalWidth);
      expect(requests, mode).toEqual([photo, photo, '/other.svg']);
      await page.getByAltText('Later').evaluate(image => image.style.marginTop = '0');
      await page.waitForFunction(() => document.images[1].naturalWidth === 40);
      expect(requests, mode).toEqual([photo, photo, '/other.svg', '/other.svg?lazy']);
    } finally {
      release.resolve();
      server.stop(true);
    }
  }, [], asset, engine);
}

const routed = `routes nav:
  home "/" render=build
  other "/other" render=build
  notfound render=build

component App:
  state source = "assets/photo.svg"
  state count = 0
  action alias:
    source = "./assets/photo.svg"
  action tick:
    count = count + 1
  action visit:
    nav = go(nav, path("other"))
  view:
    column:
      button "Go" press=visit
      button "Tick" press=tick
      button "Alias" press=alias
      text count.toString()
      if top(nav).name == "home":
        image source alt="Photo" loading="eager" width=40 height=20
`;

// At 48 nodes the release page can adopt and patch in one pass.
for (const labels of [0, 48]) {
  const source = routed + '      text "Label"\n'.repeat(labels);
  published(`a 404 before activation waits for a new spelling (${labels} labels)`,
    'failed-route-' + labels, source, '/', async (page, mode) => {
      let requests = 0;
      await page.route('**/*.svg', route => ++requests === 1
        ? route.fulfill({status: 404})
        : route.fulfill({contentType: 'image/svg+xml', body: sized}));
      // A fresh visit has no saved route to restore during activation.
      const url = page.url();
      await page.goto('about:blank');
      const start = holdScripts();
      const finished = () => page.waitForFunction(() => document.images[0]?.complete && document.images[0].currentSrc);
      try {
        await page.goto(url, {waitUntil: 'commit'});
        await finished();
      } finally {
        start();
      }
      await page.waitForLoadState();
      expect(requests, mode).toBe(1);
      await press(page, 'Tick');
      await page.getByText('1', {exact: true}).waitFor();
      await finished();
      expect(requests, mode).toBe(1);
      await press(page, 'Alias');
      await page.waitForFunction(() => document.images[0].naturalWidth === 40);
      expect(requests, mode).toBe(2);
    }, [], asset);
}

const recycled = `component App:
  state source = "assets/photo.svg"
  action alias:
    source = "./assets/photo.svg"
  view:
    column width=300:
      button "Alias" press=alias
      list id="rows" testId="rows" virtualized=true listStyle="none" height=200 estimated-item-height=40:
        for n in range(500) key=n:
          column height=40:
            if n < 250:
              image source alt=\`Row \${n}\` loading="eager" width=40 height=20
            else:
              image "assets/photo.svg" alt=\`Row \${n}\` loading="eager" width=40 height=20
`;

published('a recycled image keeps a failed file when its next row uses a literal',
  'failed-list', recycled, '/', async page => {
    await page.route('**/*.svg', route => route.fulfill({status: 404}));
    await page.reload();
    const move = async index => {
      await page.getByTestId('rows').evaluate((node, i) => node.scrollTop = i * 40, index);
      await page.getByAltText('Row ' + index, {exact: true}).waitFor();
    };
    await move(150);
    await page.waitForFunction(() => [...document.images].every(n => n.complete && n.currentSrc && !n.naturalWidth));
    await page.evaluate(() => {
      window.seen = new Set(document.images);
      window.writes = 0;
      const observer = new MutationObserver(rows => window.writes += rows.length);
      for (const image of seen) observer.observe(image, {attributeFilter: ['src']});
    });
    await move(300);
    expect(await page.evaluate(() => [...document.images].some(n => seen.has(n)))).toBe(true);
    expect(await page.evaluate(() => window.writes)).toBe(0);
  }, [], asset);
