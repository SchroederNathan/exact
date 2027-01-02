import {expect, test} from 'bun:test';
import {decodePng} from '../../tools/browser/png.mjs';
import {press, publishedPages} from './support/published-pages.mjs';

const {published, holdScripts, publish, newPage} = publishedPages(process.env.EXACT_WINDOW_BROWSER ?? 'chromium');

const earlyMenu = `component App:
  state log = ""
  action toggled(e: ToggleEvent):
    log = \`\${log}[\${e.oldState}-\${e.newState}]\`
  view:
    column:
      text log testId="log"
      button "Menu" popovertarget="menu"
      column id="menu" popover="auto" toggle=toggled:
        if log != "":
          text "Item" testId="item"`;

async function openBeforeScript(page) {
  await page.addInitScript(() => {
    globalThis.heard = [];
    addEventListener('toggle', e => heard.push(e.newState), true);
  });
  const start = holdScripts();
  try {
    await page.reload({waitUntil: 'commit'});
    await press(page, 'Menu');
    await page.waitForFunction(() => heard.length);
  } finally {
    start();
  }
  await page.waitForLoadState();
  await page.getByTestId('item').waitFor();
  expect(await page.evaluate(() => heard)).toEqual(['open']);
  expect(await page.getByTestId('log').textContent()).toBe('[closed-open]');
}

published('a popover opened before startup tells its app once and ignores a repeated toggle for that opening',
  'early-popover', earlyMenu, '/', async page => {
    await openBeforeScript(page);
    await page.evaluate(() => document.querySelector('[popover]').dispatchEvent(
      new ToggleEvent('toggle', {oldState: 'closed', newState: 'open'})));
    await page.keyboard.press('Escape');
    await page.waitForFunction(() => heard.length === 3);
    expect(await page.getByTestId('log').textContent()).toBe('[closed-open][open-closed]');
  });

published('a popover opened in the task that starts the page tells its app once',
  'same-task-popover', earlyMenu, '/', async page => {
    await page.addInitScript(() => {
      globalThis.heard = [];
      addEventListener('toggle', e => heard.push(document.querySelector('[data-testid=log]').textContent), true);
      // The parser delivers these records just before it runs the script that it inserted.
      new MutationObserver((records, observer) => {
        const menu = document.querySelector('[popover]');
        if (!menu || !records.some(r => [...r.addedNodes].some(n => n.localName === 'script'))) return;
        observer.disconnect();
        menu.showPopover();
      }).observe(document, {childList: true, subtree: true});
    });
    const start = holdScripts();
    try {
      await page.reload({waitUntil: 'commit'});
      await page.locator('[popover]').waitFor({state: 'attached'});
    } finally {
      start();
    }
    await page.waitForFunction(() => heard.length);
    // The app had the opening before the browser's own event came.
    expect(await page.evaluate(() => heard)).toEqual(['[closed-open]']);
    expect(await page.getByTestId('log').textContent()).toBe('[closed-open]');
  });

published('a popover moved after startup tells its app when it opens again',
  'moved-popover', earlyMenu, '/', async page => {
    await openBeforeScript(page);
    // Moving the element closes it without sending a toggle event.
    await page.evaluate(() => {
      const menu = document.querySelector('[popover]');
      menu.parentNode.insertBefore(menu, menu.nextSibling);
    });
    await press(page, 'Menu');
    await page.waitForFunction(() => heard.length === 2);
    expect(await page.getByTestId('log').textContent()).toBe('[closed-open][closed-open]');
  });

published('each row of a component with a drawing opens its own popover',
  'popover-rows', `component App:
  view:
    column:
      for name in ["First", "Second"] key=name:
        Tip(name=name, size=4)
      for name in ["Third"] key=name:
        Tip(name=name, size=8)
component Tip(name: string, size: number):
  state n = 0
  action more:
    n = n + 1
  view:
    column:
      button name popovertarget="tip"
      svg width=20 height=20 viewBox="0 0 20 20" aria-hidden=true:
        circle cx=10 cy=10 r=size + n
      column id="tip" popover="auto" testId="tip":
        button "More" press=more
        text \`\${name} \${n}\` testId="count"
`, '/', async page => {
    const seen = () => page.evaluate(() => ({
      open: [...document.querySelectorAll('[data-testid=tip]')].map(tip => tip.matches(':popover-open')),
      text: [...document.querySelectorAll('[data-testid=count]')].map(count => count.textContent),
      radius: [...document.querySelectorAll('circle')].map(shape => shape.getBoundingClientRect().width / 2),
    }));
    expect(await seen()).toEqual(
      {open: [false, false, false], text: ['First 0', 'Second 0', 'Third 0'], radius: [4, 4, 8]});
    await press(page, 'Third');
    await press(page, 'More');
    expect(await seen()).toEqual(
      {open: [false, false, true], text: ['First 0', 'Second 0', 'Third 1'], radius: [4, 4, 9]});
    await page.keyboard.press('Escape');
    await press(page, 'Second');
    await press(page, 'More');
    expect(await seen()).toEqual(
      {open: [false, true, false], text: ['First 0', 'Second 1', 'Third 1'], radius: [4, 5, 9]});
  }, [], {'app.json': JSON.stringify({app: {id: 'dev.exact.popovers', name: 'Popovers'}, web_mounted_references: true})});

function controls(shared, target) {
  const inside = target === 'inside';
  const calls = ['one', 'two', 'three', 'four'];
  const suffix = name => shared ? '' : name;
  const body = name => `component Wrapper${suffix(name)}(value: string):
  view:
    row:
      Item${suffix(name)}(name=value)
component Item${suffix(name)}(name: string):
  state count = 0
  derive panel = \`menu-\${name}\`
  action open:
    count = count + 1
    showPopover(panel, source=\`source-\${name}\`)
  action close:
    hidePopover(panel)
  view:
    column gap=8:
      text \`\${name} \${count}\` color="#123456" testId=\`count-\${name}\`
      button "Open" id=\`source-\${name}\` testId=\`open-\${name}\` ${inside ? 'press=open' : target} appearance="none"
      button "Close" testId=\`close-\${name}\` press=close appearance="none"${inside ? `
      column id=\`menu-\${name}\` popover="manual":
        text name` : ''}`;
  return `component App:
  view:
    column:
${calls.map(name => `      Wrapper${suffix(name)}(value="${name}")`).join('\n')}
${inside ? '' : calls.map(name => `      column id="menu-${name}" popover="manual":
        text "${name}"`).join('\n')}
${(shared ? ['one'] : calls).map(body).join('\n')}`;
}

for (const target of ['inside', 'press=open', 'popovertarget=panel', 'commandfor=panel command="show-popover"']) {
  test(`shared popover controls match their copies with ${target}`, async () => {
    const run = async shared => {
      const {site} = publish(`panels-${shared}`, controls(shared, target));
      const page = await newPage();
      const errors = [];
      page.on('pageerror', e => errors.push(e.message));
      try {
        const html = await Bun.file(site + '/index.html').text();
        expect(/function _c\d+\(/.test(html)).toBe(shared);
        await page.setContent(html);
        const state = () => page.evaluate(() => [...document.querySelectorAll('[data-testid],[popover]')].map(node => {
          const {x, y, width, height} = node.getBoundingClientRect();
          const {color, display, fontSize} = getComputedStyle(node);
          return [node.textContent, x, y, width, height, color, display, fontSize,
            node === document.activeElement, node.matches(':popover-open')];
        }));
        const states = [await state()];
        for (const [button, panels] of [['open-two', ['menu-two']], ['open-one', ['menu-one', 'menu-two']],
          ['close-two', ['menu-one']], ['close-one', []]]) {
          const control = page.getByTestId(button);
          await control.focus();
          await control.press('Enter');
          await page.waitForFunction(ids =>
            [...document.querySelectorAll(':popover-open')].map(n => n.id).join() === ids.join(), panels,
            {timeout: 5000});
          states.push(await state());
        }
        expect(errors).toEqual([]);
        return states;
      } finally {
        await page.close();
      }
    };
    expect(await run(true)).toEqual(await run(false));
  }, 60000);
}

// Read the ink between each button's leading edge and its first word or picture.
async function menuMarks(menu, dir, checked) {
  const rows = await menu.evaluate((menu, dir) => {
    const panel = menu.getBoundingClientRect();
    return [...menu.querySelectorAll('button')].map(row => {
      const box = row.getBoundingClientRect();
      const face = row.querySelector(':scope > :not([aria-hidden=true])');
      const rect = face.getBoundingClientRect();
      return {
        start: dir === 'rtl' ? box.right - rect.right : rect.left - box.left,
        edge: dir === 'rtl' ? box.right - panel.left : box.left - panel.left,
        y: box.top + box.height / 2 - panel.top
      };
    });
  }, dir);
  const {data, width} = decodePng(await menu.screenshot());
  const starts = rows.map(r => Math.round(r.start));
  expect(new Set(starts).size).toBe(1);
  expect(starts[0]).toBeGreaterThan(20);
  expect(rows.map(({start, edge, y}) => {
    let ink = 0;
    for (let dy = -8; dy <= 8; dy++) {
      const sample = dx => data[4 * ((Math.round(y) + dy) * width + Math.round(edge + (dir === 'rtl' ? -dx : dx)))];
      for (let dx = 6; dx < start - 2; dx++) {
        if (Math.abs(sample(dx) - sample(5)) > 48) ink++;
      }
    }
    return ink > 6;
  })).toEqual(checked);
}

published('popover menu rows share a leading check column and yield to author styles', 'menu-look', `component App:
  state active = false
  action change:
    active = !active
  view:
    column:
      button "Options" popovertarget="menu"
      column id="menu" role="menu" popover="auto" aria-label="Options":
        button "Rename" role="menuitem"
        hr
        button "Auto-Save" role="menuitemcheckbox" aria-checked=true
        button "Backup" role="menuitemcheckbox" aria-checked=true disabled=true destructive=true
        button role="menuitemradio" aria-checked=(!active) press=change:
          image "assets/icon.svg" alt="" width=16 height=16
          text "All"
        button role="menuitemradio" aria-checked=active press=change:
          image "assets/icon.svg" alt="" width=16 height=16
          text "Active"
        button "Delete" role="menuitem" destructive=true
        column role="group" aria-label="Tools":
          button role="menuitemcheckbox" aria-checked=true padding="8px 10px":
            text "Preview"
            image "assets/icon.svg" alt="" width=16 height=16
      button "Erase" destructive=true
`, '/', async page => {
  await page.emulateMedia({colorScheme: 'light'});
  await page.getByRole('button', {name: 'Options'}).focus();
  await page.keyboard.press('Enter');
  const menu = page.getByRole('menu');
  await menu.locator('button:focus-visible').waitFor();
  await page.waitForFunction(() => [...document.images].every(image => image.complete && image.naturalWidth));
  const row = menu.locator('button');
  const css = (node, key) => node.evaluate((n, key) => getComputedStyle(n)[key], key);
  await menuMarks(menu, 'ltr', [false, true, true, true, false, false, true]);
  const light = await css(menu, 'backgroundColor');
  expect(await row.last().evaluate(row =>
    row.firstElementChild.getBoundingClientRect().right < row.querySelector('img').getBoundingClientRect().left)).toBe(true);
  expect(await css(menu, 'boxShadow')).not.toBe('none');
  expect((await menu.locator('hr').boundingBox()).height).toBe(1);
  const idle = await css(row.nth(1), 'backgroundColor');
  expect(await css(row.first(), 'backgroundColor')).not.toBe(idle);
  expect(await css(row.first(), 'borderTopWidth')).toBe('0px');
  await row.nth(1).hover();
  expect(await css(row.nth(1), 'backgroundColor')).not.toBe(idle);
  await row.nth(2).hover();
  expect(await css(row.nth(2), 'backgroundColor')).toBe(idle);
  expect(await css(row.nth(2), 'color')).not.toBe(await css(row.first(), 'color'));
  const destructive = await css(row.nth(5), 'color');
  expect(await css(page.getByRole('button', {name: 'Erase'}), 'color')).toBe(destructive);
  expect(await css(row.nth(2), 'color')).not.toBe(destructive);
  const red = destructive.match(/\d+/g).map(Number);
  expect(red[0]).toBeGreaterThan(Math.max(red[1], red[2]));
  await row.nth(4).click();
  await page.evaluate(() => document.documentElement.dir = 'rtl');
  await page.emulateMedia({colorScheme: 'dark'});
  expect(await css(menu, 'backgroundColor')).not.toBe(light);
  await menuMarks(menu, 'rtl', [false, true, true, false, true, false, true]);
  if (page.context().browser().browserType().name() === 'chromium') {
    await page.emulateMedia({forcedColors: 'active'});
    await menuMarks(menu, 'rtl', [false, true, true, false, true, false, true]);
  }
  await page.emulateMedia({forcedColors: 'none'});
  await page.addStyleTag({content: '[popover]{border-radius:2px}button{padding:7px;color:rgb(3, 4, 5)}'});
  expect(await css(menu, 'borderRadius')).toBe('2px');
  expect(await css(row.first(), 'paddingTop')).toBe('7px');
  expect(await css(row.nth(5), 'color')).toBe('rgb(3, 4, 5)');
  expect(await css(row.last(), 'paddingTop')).toBe('8px');
  await page.setViewportSize({width: 180, height: 480});
  expect((await menu.boundingBox()).width).toBeLessThanOrEqual(180);
}, [], {'assets/icon.svg': '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><circle cx="8" cy="8" r="6"/></svg>'});

published('popover menu rows keep one look with a symbol, a subtitle, a shared component and a mode', 'menu-rows', `component App:
  state total = 0
  action add:
    total = total + 1
  view:
    column color="ink":
      button \`Total \${total}\` press=add
      button "Options" popovertarget="menu"
      column id="menu" role="menu" popover="auto" aria-label="Options":
        button "Plain"
        button:
          image "symbol:add"
          text "Symbol"
        button appearance="none" disabled=true:
          text "Off"
        button padding-block="8px":
          text "Hi"
          text "A longer subtitle"
        Item(name="one", off=false)
        Item(name="two", off=true)
        column role="group" aria-label="More":
          Item(name="three", off=false)
          Item(name="four", off=false)
          Pair(name="five")
          Pair(name="six")
      Item(name="seven", off=false)
      Item(name="eight", off=false)
      Pair(name="nine")
      Pair(name="ten")
      column -exact-mode="density=roomy":
        text "Roomy"
component Item(name: string, off: bool):
  state count = 0
  action bump:
    count = count + 1
  view:
    button appearance="none" disabled=off press=bump:
      image "symbol:add"
      text \`\${name} \${count}\`
component Pair(name: string):
  state count = 0
  action bump:
    count = count + 1
  view:
    button appearance="none" press=bump:
      image "symbol:add"
      text \`\${name} \${count}\`
      text "A longer subtitle"
`, '/', async page => {
  expect(await page.evaluate(async () => (await fetch(location.href)).text())).toMatch(/function _c\d+\(/);
  await press(page, 'Options');
  const rows = await page.getByRole('menu').locator('button').evaluateAll(rows => rows.map(row => {
    const {left, height} = row.getBoundingClientRect(), {opacity, paddingLeft} = getComputedStyle(row);
    const words = [], walk = document.createTreeWalker(row, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) {
      const range = document.createRange();
      range.selectNodeContents(walk.currentNode);
      const {left: x, top} = range.getBoundingClientRect();
      words.push({x: Math.round(x - left), top});
    }
    return {start: Math.round(row.firstElementChild?.getBoundingClientRect().left - left), words,
      height: Math.round(height), opacity, paddingLeft};
  }));
  const pairs = rows.filter(row => row.words.length === 2), {height} = rows[0];
  expect(pairs.length).toBe(3);
  for (const {words: [title, subtitle]} of pairs) {
    expect(subtitle.top).toBeGreaterThan(title.top);
    expect(subtitle.x).toBe(title.x);
  }
  expect(rows.map(({words, ...row}) => row)).toEqual(rows.map(row =>
    ({start: 10, height: pairs.includes(row) ? row.height : height, opacity: '1', paddingLeft: '10px'})));
}, [], {'app.forma': `forma ink
axes
  density = compact | roomy
theme
  ink = light-dark(#112233, #aabbcc)
    when density=roomy: #334455
`});
