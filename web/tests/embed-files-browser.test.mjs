/** The files of an app that stands in another folder than the page, or on another origin. */
import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname, join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import clips from './fixtures/clear-clip.json';
import {until, webPublisher} from './support/browser.mjs';

const contract = `routes nav:
  home "/" Home:
    detail "/detail/:name" Detail
  notfound render=build

sound "assets/tick.wav"

component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      outlet

component Home:
  resource said = label("app") as shape string else empty()
  state other = false
  action swap:
    other = !other
  action play:
    playSound("assets/tick.wav")
  action open:
    nav = push(nav, path("detail", "row"))
  view:
    column:
      image "assets/hero.svg" alt="Hero" width=40 height=40 testId="hero"
      image (other ? "assets/next.svg" : "assets/hero.svg") alt="Choice" width=40 height=40 testId="choice"
      image "badge" alt="Badge" width=40 height=40 -exact-tint-color="#ff00ff" testId="badge"
      image "symbol:icon.leaf" alt="Leaf" width=40 height=40 color="#00ffff" testId="leaf"
      image "https://photos.example/assets/hero.svg" alt="Full" width=40 height=40 testId="full"
      image "/photos/slow.svg" placeholder="assets/stand.svg" alt="Slow" width=40 height=40 testId="slow"
      for name in ["assets/row.svg", "assets/next.svg"] key=name:
        image name alt="Row" width=40 height=40 testId="row"
      video "assets/clip.webm" poster="assets/poster.svg" muted=true width=40 height=40 testId="clip"
      video muted=true width=40 height=40 testId="film":
        source "assets/film.webm" type="video/webm"
      text said
      button "Swap" press=swap
      button "Play" press=play
      button "Open" press=open

component Detail(name: string):
  action home:
    nav = back(nav)
  view:
    column:
      image (name == "row" ? "assets/detail.svg" : "assets/next.svg") alt="Detail" width=40 height=40 testId="detail"
      button "Back" press=home
`;
const square = fill => `<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40" viewBox="0 0 40 40"><path fill="${fill}" d="M0 0h40v40H0z"/></svg>`;
const pictures = ['next', 'row', 'detail', 'stand', 'badge', 'poster', 'icons/leaf'];
const files = hero => ({
  'app.json': JSON.stringify({app: {name: 'Files', id: 'org.example.files'}, web_image_templates: {badge: 'assets/badge.svg'}}),
  'app.contract': contract,
  'app.ts': 'export async function label(name: string): Promise<string> { return name + " code"; }',
  'app.forma': 'forma files\n\nicons\n  icon.leaf = icon(sf "leaf.fill", svg "icons/leaf.svg")\n',
  'assets/hero.svg': square(hero),
  ...Object.fromEntries(pictures.map(name => [`assets/${name}.svg`, square('black')])),
  'assets/clip.webm': Buffer.from(clips.webm, 'base64'),
  'assets/film.webm': Buffer.from(clips.webm, 'base64'),
  'assets/tick.wav': readFileSync(join(import.meta.dir, '../../semantics/corpus/actions/assets/tick.wav')),
});
// The second folder has every character that HTML or CSS could read as its own.
const FIRST = '/apps/files/v1/', SECOND = "/apps/it's (v2)&copy/";
const engine = process.env.EXACT_WINDOW_BROWSER ?? 'chromium';
let root, browser, sites;
beforeAll(async () => {
  root = mkdtempSync(join(tmpdir(), 'exact-embed-files-'));
  browser = await suiteBrowser(engine);
  sites = Object.fromEntries([[FIRST, 'red'], [SECOND, 'blue']].map(([folder, hero]) => {
    const app = join(root, hero), site = join(root, hero + '-site');
    for (const [file, bytes] of Object.entries(files(hero))) {
      mkdirSync(dirname(join(app, file)), {recursive: true});
      writeFileSync(join(app, file), bytes);
    }
    const build = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site, '--embed']);
    if (build.exitCode !== 0) throw new Error(build.stdout.toString() + build.stderr.toString());
    return [folder, site];
  }));
}, 120_000);
afterAll(async () => {
  await browser?.close();
  if (root) rmSync(root, {recursive: true, force: true});
});

/** Serves each site from its folder and records every address that a page asks for. */
function serve(folders, asked) {
  return Bun.serve({hostname: '127.0.0.1', port: 0, idleTimeout: 60, fetch(request) {
    const path = decodeURIComponent(new URL(request.url).pathname);
    if (path === '/shop/item') return new Response('<!doctype html><main></main><main></main>', {headers: {'content-type': 'text/html'}});
    // The stand-in stays, because this picture never comes.
    if (path === '/photos/slow.svg') return new Promise(() => {});
    asked.push(path);
    const folder = Object.keys(folders).find(folder => path.startsWith(folder));
    const headers = {'access-control-allow-origin': '*'};
    return folder ? new Response(Bun.file(join(folders[folder], path.slice(folder.length))), {headers}) : new Response(null, {status: 404});
  }});
}

async function open(server) {
  const page = await browser.newPage(), errors = [];
  page.setDefaultTimeout(10_000);
  page.on('pageerror', error => errors.push(error.message));
  await page.route('https://photos.example/**', route => route.fulfill({contentType: 'image/svg+xml', body: square('lime')}));
  await page.goto(server.url.href + 'shop/item');
  const colour = async item => {
    const shot = (await item.screenshot()).toString('base64');
    return page.evaluate(async shot => {
      const image = new Image();
      image.src = 'data:image/png;base64,' + shot;
      await image.decode();
      const canvas = new OffscreenCanvas(1, 1).getContext('2d');
      canvas.drawImage(image, -20, -20);
      return [...canvas.getImageData(0, 0, 1, 1).data].slice(0, 3).join();
    }, shot);
  };
  /** Waits until the middle of `item` has the colour. */
  const shows = async (item, wanted) => {
    let seen;
    await until(async () => (seen = await colour(item)) === wanted, 'colour').catch(() => {});
    expect(seen).toBe(wanted);
  };
  return {page, errors, shows};
}

test.each(['its own origin', 'another origin'])('two apps from folders of %s show their own files', async place => {
  const asked = [], stray = [];
  const store = serve(sites, asked), host = place === 'another origin' ? serve({}, stray) : store;
  const {page, errors, shows} = await open(host);
  try {
    await page.evaluate(async addresses => {
      const hosts = document.querySelectorAll('main');
      window.apps = [];
      for (const [i, address] of addresses.entries()) apps.push((await import(address)).mount(hosts[i], {shadow: i === 0}));
    }, [FIRST, SECOND].map(folder => new URL(encodeURI(folder) + 'index.js', store.url).href));
    for (const [i, [folder, hero]] of [[FIRST, '255,0,0'], [SECOND, '0,0,255']].entries()) {
      const app = page.locator('main').nth(i), at = id => app.getByTestId(id);
      const own = name => asked.some(path => path.startsWith(`${folder}assets/${name}.`));
      await app.getByText('app code', {exact: true}).waitFor();
      for (const id of ['hero', 'choice']) await shows(at(id), hero);
      await shows(at('badge'), '255,0,255');
      await shows(at('leaf'), '0,255,255');
      await shows(at('slow'), '0,0,0');
      for (const row of await at('row').all()) await shows(row, '0,0,0');
      await shows(at('full'), '0,255,0');
      expect(await at('full').getAttribute('src')).toBe('https://photos.example/assets/hero.svg');
      expect(await at('clip').getAttribute('poster')).toContain('/assets/poster.');
      await until(() => ['poster', 'clip', 'film'].every(own), 'poster and videos');

      await app.getByRole('button', {name: 'Swap'}).click();
      await shows(at('choice'), '0,0,0');
      await app.getByRole('button', {name: 'Play'}).click();
      await until(() => own('tick'), 'sound');
      await app.getByRole('button', {name: 'Open'}).click();
      await shows(at('detail'), '0,0,0');
      await app.getByRole('button', {name: 'Back'}).click();
      await shows(at('hero'), hero);
    }
    expect([...asked, ...stray].filter(path => ![FIRST, SECOND].some(folder => path.startsWith(folder)) && path !== '/favicon.ico')).toEqual([]);
    expect(errors).toEqual([]);
  } finally {
    await page.context().close();
    store.stop(true);
    host.stop(true);
  }
}, 60_000);

test('an app from a script without an address keeps the root of the page', async () => {
  const asked = [], server = serve({'/': sites[FIRST]}, asked);
  const {page, errors, shows} = await open(server);
  try {
    await page.evaluate(async () => {
      const script = await (await fetch('/index.js')).blob();
      const address = URL.createObjectURL(new Blob([script], {type: 'text/javascript'}));
      (await import(address)).mount(document.querySelector('main'));
    });
    await shows(page.getByTestId('hero'), '255,0,0');
    expect(errors).toEqual([]);
  } finally {
    await page.context().close();
    server.stop(true);
  }
}, 60_000);
