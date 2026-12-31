import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {press, publishedPages} from './support/published-pages.mjs';

const {place, publish} = publishedPages();

const forma = `forma fragment

dials
  hue: number = 0  in 0..360  step=1  runtime

axes
  density = roomy | compact

theme
  mode.ink = #102030
    when density=compact: #405060
  dial.ink = oklch(0.5 0.1 hue)
  AccentColor = #0a7f5a
`;
// The two apps have the same shape, so their rules have the same selectors.
const app = (hint, size) => `component App:
  action compact:
    setMode("density", "compact")
  action turn:
    setDial("hue", 200)
  view:
    column:
      input placeholder="Example" aria-label="Hint":
        ::placeholder:
          color="${hint}"
          font-size=${size}
      text "Mode" color="mode.ink" testId="mode"
      text "Dial" color="dial.ink" testId="dial"
      button "Compact" press=compact
      button "Turn" press=turn
`;
const still = `component App:
  view:
    input placeholder="Example" aria-label="Hint":
      ::placeholder:
        color="#010203"
`;
const fragment = (name, source, id, ...flags) =>
  readFileSync(join(publish(name, source, '--fragment', id, ...flags).site, 'index.html'), 'utf8');
const shadow = (id, html) => `<div id="${id}"><template shadowrootmode="open">${html}</template></div>`;
const light = (id, html) => `<div id="${id}">${html}</div>`;

// What the rules of a fragment give its field and the element that holds it.
const look = (page, id) => page.locator('#' + id).evaluate(host => {
  const root = host.shadowRoot ?? host, hint = getComputedStyle(root.querySelector('input'), '::placeholder');
  const own = getComputedStyle(root.querySelector('style').parentElement ?? host);
  return [hint.color, hint.fontSize, own.fontFamily, own.accentColor];
});
const ink = (page, id, part) => page.locator('#' + id).getByTestId(part).evaluate(n => getComputedStyle(n).color);

for (const engine of ['chromium', 'firefox', 'webkit']) for (const mode of [[], ['--dev']]) {
  test(`${engine} ${mode[0] ?? 'release'}: a shadow host with the id gives a fragment all its rules`, async () => {
    for (const name of ['left', 'right']) place(name, {'app.forma': forma});
    const left = fragment('left', app('#010203', 13), 'left', ...mode);
    const right = fragment('right', app('#040506', 17), 'right', ...mode);
    const browser = await suiteBrowser(engine), page = await browser.newPage(), errors = [];
    page.on('pageerror', error => errors.push(error.message));
    try {
      for (const [one, two] of [[shadow, light], [light, shadow], [shadow, shadow]]) {
        const html = `<!doctype html><style>body{font-family:monospace}</style>${one('left', left)}${two('right', right)}
          <input id="outside" placeholder="Outside">`;
        await page.route('https://site.example/', route => route.fulfill({contentType: 'text/html', body: html}));
        await page.goto('https://site.example/');
        const accent = 'rgb(10, 127, 90)', font = 'system-ui, sans-serif';
        expect(await look(page, 'left')).toEqual(['rgb(1, 2, 3)', '13px', font, accent]);
        expect(await look(page, 'right')).toEqual(['rgb(4, 5, 6)', '17px', font, accent]);
        expect(await page.locator('#outside').evaluate(n => [getComputedStyle(n).accentColor,
          getComputedStyle(n.parentElement).fontFamily, getComputedStyle(n, '::placeholder').color === 'rgb(4, 5, 6)']))
          .toEqual(['auto', 'monospace', false]);

        // A mode and a dial change one fragment only.
        const dial = await ink(page, 'right', 'dial');
        expect(await ink(page, 'left', 'dial')).toBe(dial);
        expect(await ink(page, 'left', 'mode')).toBe('rgb(16, 32, 48)');
        await press(page.locator('#left'), 'Compact');
        await press(page.locator('#left'), 'Turn');
        expect(await ink(page, 'left', 'mode')).toBe('rgb(64, 80, 96)');
        expect(await ink(page, 'left', 'dial')).not.toBe(dial);
        expect(await ink(page, 'right', 'mode')).toBe('rgb(16, 32, 48)');
        expect(await ink(page, 'right', 'dial')).toBe(dial);
        if (mode.length) for (const [id, value] of [['left', 'compact'], ['right', 'roomy']]) {
          const selection = await page.locator('#' + id).evaluate(host =>
            (host.shadowRoot ?? host).sessionHost.styleTrace('mode', 'text_color')[0].selection);
          expect(selection?.inputs).toEqual([{kind: 'mode', axis: 'density', value}]);
        }
        await page.unroute('https://site.example/');
      }
      expect(errors).toEqual([]);
    } finally {
      await browser.close();
    }
  }, 120000);
}

for (const engine of ['chromium', 'firefox', 'webkit']) {
  test(`${engine}: a fragment without a script can be in several shadow roots, or in an element inside one`, async () => {
    const browser = await suiteBrowser(engine), page = await browser.newPage();
    try {
      const html = fragment('still', still, 'part');
      for (const inside of [html, light('part', html)]) {
        await page.goto('about:blank');
        await page.setContent(shadow('one', inside) + shadow('two', inside));
        for (const id of ['one', 'two']) {
          const [color, , font] = await look(page, id);
          expect([color, font]).toEqual(['rgb(1, 2, 3)', 'system-ui, sans-serif']);
        }
      }
    } finally {
      await browser.close();
    }
  }, 120000);
}
