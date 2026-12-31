import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {tool} from '../../tools/browser/paths.mjs';

const engines = ['chromium', 'firefox', ...(process.platform === 'darwin' ? ['webkit'] : [])];

const states = origin => `component App:
  state here = true
  state order = ["a", "b", "c", "d"]
  state draft = "words"
  action leave:
    here = false
  action last:
    order = ["b", "c", "d", "a"]
  action first:
    order = ["a", "b", "c", "d"]
  action edit(value: string):
    draft = value
  view:
    column:
      button "Last" press=last testId="last"
      button "First" press=first testId="first"
      column testId="order":
        for name in order key=name:
          button name press=first testId=\`row-\${name}\`
      column:
        if here:
          button "Leave" press=leave testId="leave"
        if here:
          text "Leaves too"
        scroll height=40 testId="scroller":
          text "one"
          text "two"
          text "three"
          text "four"
        iframe src="${origin}/frame.html" sandbox="allow-scripts" testId="frame"
        video src="/sound.wav" loop=true muted=true playsinline=true testId="player"
        column id="tip" popover="manual" testId="tip":
          text "Tip"
        input value=draft input=edit testId="draft" aria-label="Draft"
`;

const list = (rows, {actions = '', more = ''} = {}) => `component App:
  state order = ["a", "b", "c", "d"]
${actions}  action go:
    order = ["c", "d"]
  action last:
    order = ["b", "c", "d", "a"]
  action first:
    order = ["a", "b", "c", "d"]
  view:
    column:
      button "Go" press=go testId="go"
      button "Last" press=last testId="last"
      button "First" press=first testId="first"
${more}      column testId="order":
        for name in order key=name:
          ${rows}
`;
const pick = '  state picked = ""\n  action pick(name: string):\n    picked = name\n';
const viewport = (row, actions = '') => 'type Facts = { width: number }\n' + list(row, {
  actions:actions + '  resource window = exactViewport() as shape Facts\n  derive wide = window.width > 600\n',
  more:'      text (wide ? "wide" : "narrow")\n',
});
const filler = Array.from({length:60}, (_, i) => `      text "Line ${i}"\n`).join('');
// Each source gets another form of the patcher; \`has\` is text of that form alone.
const forms = {
  conditions:{source:`component App:
  state all = true
  action go:
    all = false
  view:
    column:
      button "Go" press=go testId="go"
      if all:
        text "a" testId="row"
      if all:
        text "b" testId="row"
      text "c" testId="row"
      text "d" testId="row"
`, has:'function patch(parent,rows){const old=new Map(rows'},
  repeated:{source:list('button name press=pick(name) testId="row"', {actions:pick}), has:'if(parent._rows===rows)return;parent._rows=rows;const old=new Map(rows'},
  large:{source:list('button name press=pick(name) testId="row"', {actions:pick, more:filler}), has:'coldPatch'},
  filtered:{source:`routes nav
  tab home "/"
  tab other "/other"

component App:
  state draft = ""
  derive found = ["a", "b", "c.", "d."].filter(word => word.includes(draft))
  action edit(value: string):
    draft = value
  view:
    column:
      textarea value=draft input=edit aria-label="Draft" testId="draft"
      text \`Looking for \${draft}\`
      for word in found key=word:
        text word testId="row"
`, has:'remainingRows'},
  viewport:{source:viewport('button (picked == name ? name + "!" : name) press=pick(name) testId="row"', pick), has:'viewportOld'},
  answer:{source:`source load() -> string[]:
  url "https://rows.example/rows.json"

component App:
  resource names = load() as shape string[]
  action go:
    refresh names
  view:
    column:
      button "Go" press=go testId="go"
      column:
        for name in names key=name:
          text name testId="row"
`, has:'[name,value] of Object'},
  request:{source:`source load() -> string:
  url "https://rows.example/word"

source write() -> string:
  url "https://rows.example/word"
  method "POST"

component App:
  resource word = load() as shape string
  mutation saved as shape string refreshes word
  action go:
    send saved = write()
  view:
    column:
      button "Go" press=go testId="go"
      if word == "a":
        text "a" testId="row"
      if word == "a":
        text "b" testId="row"
      text "c" testId="row"
      text "d" testId="row"
`, has:'for(let node=parent.firstElementChild,next;'},
};

// Nothing on this page takes the focus, so its walk does not look for it.
const plain = `component App:
  state order = ["a", "b", "c", "d"]
  action last(e: PointerEvent):
    order = ["b", "c", "d", "a"]
  action first(e: PointerEvent):
    order = ["a", "b", "c", "d"]
  view:
    column:
      column pointerdown=last testId="last":
        text "Last"
      column pointerdown=first testId="first":
        text "First"
      column testId="order":
        for name in order key=name:
          text name
`;
// The address alone changes this page.
const address = `routes nav:
  tab home "/"

component App:
  derive order = fragment(top(nav)) == "last" ? ["b", "c", "d", "a"] : ["a", "b", "c", "d"]
  view:
    column testId="order":
      for name in order key=name:
        column tabindex=0 testId=\`row-\${name}\`:
          text name
`;
// A role gives these rows their tab stop.
const roles = `component App:
  state order = ["a", "b", "c", "d"]
  action last:
    order = ["b", "c", "d", "a"]
  view:
    column testId="order":
      for name in order key=name:
        row role="button" press=last testId=\`row-\${name}\`:
          text name
`;

let work, server, answers = 0, word;
const pages = {}, browsers = {};
beforeAll(async () => {
  const exact = tool(resolve(import.meta.dir, '../..'), 'exact', ['-p', 'exact-cli', '--bin', 'exact']);
  work = mkdtempSync(join(tmpdir(), 'row-moves-'));
  // Twenty seconds of silence.
  const samples = 8000*20, sound = Buffer.alloc(44+samples, 128);
  sound.write('RIFF', 0); sound.writeUInt32LE(36+samples, 4); sound.write('WAVEfmt ', 8);
  sound.writeUInt32LE(16, 16); sound.writeUInt16LE(1, 20); sound.writeUInt16LE(1, 22);
  sound.writeUInt32LE(8000, 24); sound.writeUInt32LE(8000, 28);
  sound.writeUInt16LE(1, 32); sound.writeUInt16LE(8, 34);
  sound.write('data', 36); sound.writeUInt32LE(samples, 40);
  server = Bun.serve({hostname:'127.0.0.1', port:0, fetch(request) {
    const {pathname:path, search} = new URL(request.url);
    const html = body => new Response(body, {headers:{'content-type':'text/html'}});
    if (path === '/frame.html') return html('<p>frame</p>');
    if (path === '/rows.json') return Response.json(answers++ ? ['c', 'd'] : ['a', 'b', 'c', 'd']);
    if (path === '/word') return Response.json(word = request.method === 'POST' ? 'b' : word);
    if (path === '/sound.wav') {
      const [, from, to] = /bytes=(\d+)-(\d*)/.exec(request.headers.get('range') ?? '') ?? [];
      const start = Number(from ?? 0), end = Number(to || sound.length-1);
      return new Response(sound.subarray(start, end+1), {status:from ? 206 : 200, headers:{
        'content-type':'audio/wav', 'accept-ranges':'bytes',
        ...(from && {'content-range':`bytes ${start}-${end}/${sound.length}`}),
      }});
    }
    return path === '/' ? html(pages[search.slice(1)]) : new Response(null, {status:404});
  }});
  const origin = server.url.origin;
  const row = `column testId=\`box-\${name}\`:
            iframe src="${origin}/frame.html" sandbox="" title=name
            column popover="manual":
              text name
            scroll height=30:
              text name height=90
            input aria-label=name`;
  const frames = list(row);
  const ranges = 'type Facts = { width: number }\n' + list(row, {
    actions:'  resource window = exactViewport() as shape Facts\n',
    more:'      text `${window.width}`\n',
  });
  const scroller = 'scroll height=30 testId=`box-${name}`:';
  const shared = list('Pane(name=name)', {more:'      Pane(name="outside")\n'}) + `
component Pane(name: string):
  view:
    ${scroller}
      text name height=90
`;
  const linked = address.replace('column tabindex=0 testId=`row-${name}`:', scroller).replace('text name', 'text name height=90');
  const reply = forms.answer.source.replace('text name testId="row"', scroller+'\n            text name height=90');
  const fading = list('text name testId=`box-${name}` transition="opacity 60s linear"');
  const pressed = list('button name appearance="none" press=last:\n            :active:\n              opacity=0.5');
  const buttons = list('button name appearance="none" press=last');
  const fixed = shared.replace('in order key', 'in ["a", "b"] key');
  const sources = {
    viewportText:viewport('text name testId="row"'),
    frames, ranges, shared, linked, reply, fading, pressed, buttons, fixed, states:states(origin), plain, address, roles,
    ...Object.fromEntries(Object.entries(forms).map(([name, form]) => [name, form.source])),
  };
  for (const [name, source] of Object.entries(sources)) {
    const app = join(work, name);
    mkdirSync(app);
    writeFileSync(join(app, 'app.json'), JSON.stringify({name:'Rows', app:{id:'rows.'+name, name:'Rows'}}));
    writeFileSync(join(app, 'app.contract'), source.replaceAll('https://rows.example', origin));
    const publish = (out, ...flags) => {
      const built = Bun.spawnSync([exact, '--static-web', 'build', app, '--out', join(work, out), ...flags]);
      if (built.exitCode) throw Error(`${name}: ${built.stdout}${built.stderr}`);
      return readFileSync(join(work, out, 'index.html'), 'utf8');
    };
    pages[name] = publish('out-'+name);
    if (name === 'address') {
      pages.fragment = `<!doctype html><section id="mount">${publish('fragment', '--fragment', 'mount')}</section>`;
    }
  }
}, 600000);
afterAll(async () => {
  for (const browser of Object.values(browsers)) await (await browser).close();
  server?.stop(true);
  if (work) rmSync(work, {recursive:true, force:true});
});

async function open(engine, name, body) {
  const browser = await (browsers[engine] ??= suiteBrowser(engine)), page = await browser.newPage(), errors = [];
  page.on('pageerror', error => errors.push(error.message));
  try {
    await page.addInitScript(() => {
      window.at = id => document.querySelector(`[data-testid=${id}]`);
      // Runs an action and counts the elements it takes out and puts back.
      window.moves = async (act, done) => {
        const records = [], observer = new MutationObserver(list => records.push(...list));
        observer.observe(document.body, {childList:true, subtree:true});
        act();
        while (!done()) await new Promise(requestAnimationFrame);
        await new Promise(requestAnimationFrame);
        records.push(...observer.takeRecords());
        observer.disconnect();
        const taken = new Set(records.flatMap(record => [...record.removedNodes]));
        return records.flatMap(record => [...record.addedNodes]).filter(node => taken.has(node)).length;
      };
    });
    await page.goto(server.url.href+'?'+name);
    await body(page);
    expect(errors).toEqual([]);
  } finally { await page.close(); }
}
// Publishes a page under another name with every occurrence of these texts changed.
function seed(name, ...changes) {
  let html = pages[name];
  for (const [from, to] of changes) {
    if (!html.includes(from)) throw Error(`${name} has no ${from}`);
    html = html.replaceAll(from, to);
  }
  pages[name+'-seeded'] = html;
  return name+'-seeded';
}
const nearby = ['||node===cursor?.nextElementSibling&&!cursor.contains(focus)', ''];
const late = remove => [remove, `queueMicrotask(()=>${remove.replace(/;$/, '')});`];

async function seen(page) {
  await page.evaluate(async () => {
    // A frame that is taken out gets another window when it is back.
    window.framed = at('frame').contentWindow;
    await at('player').play();
    at('tip').showPopover();
    at('scroller').scrollTop = 30;
    at('draft').focus();
    at('draft').setSelectionRange(1, 3);
  });
  const moved = await page.evaluate(() => moves(() => at('leave').click(), () => !at('leave')));
  return page.evaluate(moved => ({moved, frame:at('frame').contentWindow === framed, popover:at('tip').matches(':popover-open'), scroll:at('scroller').scrollTop,
    playing:!at('player').paused, focus:document.activeElement === at('draft'),
    selection:[at('draft').selectionStart, at('draft').selectionEnd]}), moved);
}
const kept = {moved:0, frame:true, popover:true, scroll:30, playing:true, focus:true, selection:[1, 3]};

for (const engine of engines) test(`${engine} keeps the state of the elements after a removed one`, async () => {
  await open(engine, 'states', async page => expect(await seen(page)).toEqual(kept));
  // Reinsert the siblings while the cursor stays on the element that will leave.
  const waiting = seed('states', nearby, late('{mediaUnmount(node);node.remove();}'),
    ['placeRow(parent,node,cursor)', 'parent.insertBefore(node,cursor)']);
  await open(engine, waiting, async page => {
    const lost = await seen(page);
    expect([lost.moved > 0, lost.frame, lost.popover, lost.scroll]).toEqual([true, false, false, 0]);
  });
}, 90000);

for (const engine of engines) test(`${engine} keeps a frame and open popover where rows can move in place`, async () => {
  for (const name of ['frames', 'ranges']) {
    await open(engine, name, async page => {
      const result = await page.evaluate(() => {
        const box = at('box-a');
        const frame = box.querySelector('iframe').contentWindow;
        const tip = box.querySelector('[popover]');
        const draft = at('box-c').querySelector('input');
        const scroll = tip.nextElementSibling;
        scroll.scrollTop = 20;
        draft.value = 'words';
        draft.focus();
        draft.setSelectionRange(1, 3, 'backward');
        tip.showPopover();
        const steps = ['last', 'first'].map(id => {
          at(id).click();
          const order = [...at('order').children].map(el => el.dataset.testid.at(-1)).join('');
          return {
            order,
            draft:[draft === document.activeElement, draft.value, draft.selectionStart, draft.selectionEnd, draft.selectionDirection],
            moved:[at('box-a').querySelector('iframe').contentWindow === frame, tip.matches(':popover-open'), scroll.scrollTop],
          };
        });
        return {steps, supportsMove:typeof Element.prototype.moveBefore === 'function'};
      });
      expect(result.steps.map(step => step.order), name).toEqual(['bcda', 'abcd']);
      for (const step of result.steps) {
        expect(step.draft, name).toEqual([true, 'words', 1, 3, 'backward']);
        if (result.supportsMove) expect(step.moved, name).toEqual([true, true, 20]);
      }
    });
  }
}, 60000);

test('only rows that can move browser state need moveBefore', () => {
  for (const name of ['plain', 'buttons', 'fixed', 'answer', 'viewportText']) expect(pages[name].includes('moveBefore'), name).toBe(false);
  for (const name of ['shared', 'linked', 'reply', 'fading', 'pressed', 'viewport']) expect(pages[name].includes('moveBefore'), name).toBe(true);
});

test('a pressed viewport button stays active when it moves', async () => {
  for (const name of ['viewport', seed('viewport', ['p.moveBefore(n,b)', 'p.insertBefore(n,b)'])]) {
    await open('chromium', name, async page => {
      const row = page.getByTestId('row').first();
      // A focused row stays in place while its siblings move around it.
      await row.evaluate(button => button.addEventListener('mousedown', e => e.preventDefault()));
      await row.hover();
      await page.mouse.down();
      const state = await row.evaluate(button => {
        const pressed = button.matches(':active');
        at('last').click();
        return [pressed, at('order').textContent, button.matches(':active')];
      });
      await page.mouse.up();
      expect(state).toEqual([true, 'bcda', name === 'viewport']);
    });
  }
});

for (const engine of engines) test(`${engine} moves scroll boxes in shared components, on navigation and on refresh`, async () => {
  for (const name of ['shared', 'linked', 'reply']) {
    answers = 0;
    await open(engine, name, async page => {
      await page.waitForFunction(() => at('box-a'));
      if (name === 'reply') await page.route('**/rows.json', route => route.fulfill({json:['b', 'c', 'd', 'a']}));
      const result = await page.evaluate(async name => {
        const box = at('box-a'), list = box.parentNode;
        box.scrollTop = 20;
        const count = await moves(() => {
          if (name === 'linked') location.hash = 'last';
          else at(name === 'reply' ? 'go' : 'last').click();
        }, () => list.textContent === 'bcda');
        return [count, box === at('box-a'), typeof list.moveBefore !== 'function' || box.scrollTop === 20];
      }, name);
      expect(result, name).toEqual([1, true, true]);
    });
  }
}, 60000);

for (const engine of engines) test(`${engine} keeps a running transition during a connected move`, async () => {
  await open(engine, 'fading', async page => {
    const result = await page.evaluate(() => {
      const box = at('box-a');
      getComputedStyle(box).opacity;
      box.style.opacity = '0.2';
      const [running] = box.getAnimations();
      at('last').click();
      return [!!running, at('order').textContent, !box.moveBefore || box.getAnimations().includes(running)];
    });
    expect(result).toEqual([true, 'bcda', true]);
  });
}, 60000);

for (const engine of engines) test(`${engine} uses ordinary insertion in detached parents`, async () => {
  const pageName = seed('frames', ['function placeRow(', 'window.placeRow=placeRow;function placeRow(']);
  await open(engine, pageName, async page => {
    expect(await page.evaluate(() => {
      const parent = document.createElement('div');
      parent.append(document.createElement('a'), document.createElement('b'));
      parent.moveBefore = () => { throw Error('detached'); };
      window.placeRow(parent, parent.firstChild, null);
      return parent.innerHTML;
    })).toBe('<b></b><a></a>');
  });
});

test('one row that changes place is the only one that moves', async () => {
  const order = async page => {
    const go = (id, text) => page.evaluate(([id, text]) =>
      moves(() => {
        at(id).dispatchEvent(new PointerEvent('pointerdown', {bubbles:true, isPrimary:true}));
        at(id).click();
      }, () => at('order').textContent === text), [id, text]);
    return [await go('last', 'bcda'), await go('first', 'abcd')];
  };
  expect(pages.plain).not.toContain('activeElement');
  for (const [name, next] of [['states', nearby], ['plain', ['||node===cursor?.nextElementSibling', '']]]) {
    await open('chromium', name, async page => expect(await order(page)).toEqual([1, 1]));
    await open('chromium', seed(name, next), async page => expect(await order(page)).toEqual([3, 1]));
  }
  // The others go around a row that holds the focus. A walk that steps over it leaves it in front.
  const held = page => page.evaluate(async () => {
    at('row-a').focus();
    // A press is patched at once, a new address after its event.
    const last = at('last') ?? at('row-a').closest('[role=button]');
    let patched = Boolean(last);
    addEventListener('hashchange', () => setTimeout(() => patched = true));
    const moved = await moves(() => last ? last.click() : location.hash = 'last', () => patched);
    return [moved, at('order').textContent, document.activeElement === at('row-a')];
  });
  for (const name of ['states', 'address', 'roles', 'fragment']) {
    await open('chromium', name, async page => expect(await held(page), name).toEqual([3, 'bcda', true]));
  }
  const sheets = page => page.evaluate(() => document.querySelectorAll('#mount>style').length);
  await open('chromium', 'fragment', async page => expect(await sheets(page)).toBe(1));
  await open('chromium', seed('fragment', ["if(node.localName!=='style')", '']),
    async page => expect(await sheets(page)).toBe(0));
  await open('chromium', seed('states', ['&&!cursor.contains(focus)', '']),
    async page => expect(await held(page)).toEqual([0, 'abcd', true]));
}, 60000);

async function removal(page) {
  await page.waitForFunction(() => document.querySelectorAll('[data-testid=row]').length === 4);
  const moved = page.evaluate(() => {
    const rows = () => Array.from(document.querySelectorAll('[data-testid=row]'), node => node.textContent[0]).join('');
    return moves(() => at('go')?.click(), () => rows() === 'cd');
  });
  if (await page.getByTestId('draft').count()) await page.getByTestId('draft').fill('.');
  return moved;
}
for (const [name, form] of Object.entries(forms)) test(`rows that stay do not move: ${name}`, async () => {
  expect(pages[name]).toContain(form.has);
  answers = 0;
  word = 'a';
  await open('chromium', name, async page => expect(await removal(page)).toBe(0));
}, 60000);

test('unkeyed siblings stay ahead of the remaining viewport rows', async () => {
  const skip = ['while(node&&node!==parent.end&&!node._viewportEdge&&!node.dataset?.k)', 'while(false)'];
  for (const name of ['viewport', seed('viewport', skip)]) {
    await open('chromium', name, async page => {
      // A single sibling could also be skipped by the one-place move check.
      await page.evaluate(() => at('row').before(document.createElement('aside'), document.createElement('aside')));
      expect(await removal(page) === 0).toBe(name === 'viewport');
    });
  }
});

test('editing a viewport row keeps the ordered slots and focus', async () => {
  await open('chromium', 'viewport', async page => {
    expect(await page.evaluate(() => {
      const row = at('row'), order = at('order'), slots = order._slots;
      row.focus();
      row.click();
      const kept = !!slots && slots === order._slots;
      at('last').click();
      return [kept, order.textContent, document.activeElement === row];
    })).toEqual([true, 'bcda!', true]);
  });
});

test('a refused write to a viewport row leaves each row on the page once', async () => {
  await open('chromium', 'viewport', async page => {
    expect(await page.evaluate(() => {
      const data = Object.getOwnPropertyDescriptor(CharacterData.prototype, 'data');
      Object.defineProperty(CharacterData.prototype, 'data', {...data, set() { throw Error('refused'); }});
      try { at('row').click(); }
      finally { Object.defineProperty(CharacterData.prototype, 'data', data); }
      const refused = at('order').textContent;
      at('row').click();
      return [refused, at('order').textContent];
    })).toEqual(['abcd', 'a!bcd']);
  });
});

test('rows removed after the others are placed would move them', async () => {
  for (const name of ['conditions', 'repeated']) {
    await open('chromium', seed(name, late('node.remove();')), async page => expect(await removal(page)).toBeGreaterThan(0));
  }
}, 60000);

test('a refused first patch discards cached rows without a journal', async () => {
  const name = seed('large',
    ['commitView();verdict=', 'commitView();if(coldPatch){window.before=bindingCache.size;throw Error("refuse");}verdict='],
    ['turn.error=error;', 'turn.error=error;window.after=bindingCache.size;']);
  await open('chromium', name, async page => {
    await page.getByTestId('last').click();
    expect(await page.evaluate(() => window.before)).toBeGreaterThan(0);
    expect(await page.evaluate(() => window.after)).toBe(0);
  });
});
