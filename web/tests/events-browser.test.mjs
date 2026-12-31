import {afterAll,beforeAll,expect,test} from 'bun:test';
import {mkdtempSync,readFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import clipboardPackage from '../../modules/registry/declarations/clipboard.json' with {type: 'json'};
import {cdpBrowser,closePage} from '../../tools/browser/launch.mjs';
import {fixtureReady} from './support/browser.mjs';
import {clipboardOf,engine,published,replaceOnce} from './support/event-pages.mjs';
import './support/event-files.mjs';
const root=resolve(import.meta.dir,'../..');
let browser,server,temp,data,html,requests=0,sourcePage=true;
beforeAll(async()=>{
  temp=mkdtempSync(resolve(tmpdir(),'exact-events-'));
  const out=resolve(temp,'cases.json');
  const p=Bun.spawn(['cargo','test','-q','-p','exact-static-web','--test','events','events_browser_cases'],{cwd:root,env:{...process.env,EXACT_EVENTS_CASES:out},stdout:'inherit',stderr:'inherit'});
  expect(await p.exited).toBe(0);
  data=JSON.parse(readFileSync(out,'utf8'));
  expect(data.accepted_kinds).toBe(12);
  expect(data.awaited_kinds).toEqual(['navigate','submit']);
  const pages = new Map([['/toggle', data.toggle_html], ['/wheel', data.wheel_html]]);
  server=Bun.serve({hostname:'127.0.0.1',port:0,fetch(req){
    const {pathname} = new URL(req.url);
    if (pages.has(pathname)) return new Response(pages.get(pathname), {headers:{'content-type':'text/html'}});
    if(pathname==='/rows'){requests++;return Response.json([]);}
    return new Response(sourcePage?(expect(html).toContain('https://events.example'),html.replaceAll('https://events.example',server.url.origin)):html,{headers:{'content-type':'text/html'}});
  }});
  browser=await cdpBrowser();
},120000);
afterAll(async()=>{await browser?.close();server?.stop(true);if(temp)rmSync(temp,{recursive:true,force:true});});
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
async function openPage() {
  const {targetId, sessionId} = await browser.page();
  const call = (method, params) => browser.cdp.send(method, params, sessionId);
  const evaluate = async expression => {
    const {result, exceptionDetails} = await call('Runtime.evaluate', {expression, returnByValue:true, awaitPromise:true});
    if (exceptionDetails) throw Error(JSON.stringify(exceptionDetails));
    return result.value;
  };
  return {sessionId, call, evaluate, close: () => browser.cdp.send('Target.closeTarget', {targetId})};
}

async function compare(mutate=s=>s,active=false,retire=false){
  sourcePage=!active;const expectedRequests=active?0:1;html=mutate(active?data.active_html:data.html);requests=0;
  const {sessionId, call, evaluate, close} = await openPage();
  const errors=[];
  const listener=m=>{if(m.sessionId===sessionId&&m.method==='Runtime.exceptionThrown')errors.push(m.params.exceptionDetails);};
  browser.cdp.listeners.push(listener);
  const find=id=>`document.querySelector('[data-testid="${id}"]')`;
  const capture=()=>evaluate("document.querySelector('[data-testid=state]').textContent");
  const states=[];
  const keys=async(id,key,code)=>{await evaluate(`${find(id)}.focus()`);for(const type of ['keyDown','keyUp'])await call('Input.dispatchKeyEvent',{type,key,code,windowsVirtualKeyCode:key==='Enter'?13:key==='Escape'?27:9});};
  try{
    await call('Page.enable');await call('Runtime.enable');await call('Page.navigate',{url:server.url.href});
    for(let i=0;i<200&&!(requests===expectedRequests&&await evaluate("!!document.querySelector('[data-testid=focus]')?._eventAttached"));i++)await sleep(10);
    expect(requests).toBe(expectedRequests);
    states.push(await capture());
    await evaluate(`${find('press')}.click()`);states.push(await capture());
    if(!active){await evaluate(`${find('input')}.focus()`);await call('Input.insertText',{text:'typed'});states.push(await capture());}
    await evaluate(`${find('focus')}.focus()`);states.push(await capture());
    await evaluate(`${find('blur')}.focus();${find('blur')}.blur()`);states.push(await capture());
    await keys('key','Enter','Enter');states.push(await capture());
    await keys('keyup','Escape','Escape');states.push(await capture());
    await keys('keycapture','Tab','Tab');states.push(await capture());
    await evaluate(`${find('change')}.focus()`);await call('Input.insertText',{text:'committed'});await evaluate(`${find('change')}.blur()`);states.push(await capture());
    await evaluate(`${find('focusin')}.focus()`);states.push(await capture());
    await evaluate(`${find('focusout')}.focus();${find('focusout')}.blur()`);states.push(await capture());
    if(!active){await evaluate(`new Promise(done=>requestAnimationFrame(()=>{const n=${find('scroll')};n.scrollLeft=30;n.scrollTop=80;for(let i=0;i<3;i++)n.dispatchEvent(new Event('scroll'));requestAnimationFrame(()=>requestAnimationFrame(done));}))`);states.push(await capture());}
    expect(errors).toEqual([]);
    expect(requests).toBe(expectedRequests);
    expect(states).toEqual(active?data.active_states:data.states);
    if(retire){const result=await evaluate(`new Promise(done=>{const state=${find('state')},before=state.textContent;${find('scroll')}.dispatchEvent(new Event('scroll'));document.body.remove();requestAnimationFrame(()=>done({before,after:state.textContent}));})`);expect(result.after).toBe(result.before);}
    return states.length;
  }finally{browser.cdp.listeners.splice(browser.cdp.listeners.indexOf(listener),1);await close();}
}
test('page listeners and native frames match eleven runner inputs without injected timers',async()=>{
  expect(await compare()).toBe(12);
  console.info('events: 11 accepted kinds, 12 observations, one real source request, no exceptions');
},30000);
test('comparison refuses duplicate frames, canceled typing and a wrong key',async()=>{
  const seeds=[
    ['scroll more than once per frame','if(pending)return;',''],
    ['beforeinput cancels typing','n.oninput=e=>{','n.onbeforeinput=()=>false;n.oninput=e=>{'],
    ['wrong carried value','const p0=e.key;write(4,p0);','const p0="wrong";write(4,p0);'],
  ];
  for(const [name,from,to]of seeds){
    const seeded=replaceOnce(data.html,from,to);
    await expect(compare(()=>seeded),name).rejects.toThrow();
    console.info('events seed refused: '+name);
  }
},60000);
test('seed hooks refuse absent and duplicate anchors',()=>{
  expect(()=>replaceOnce('absent','hook','attached')).toThrow();
  expect(()=>replaceOnce('hook hook','hook','attached')).toThrow();
});

test('scalar activation listeners match the runner and reject a wrong key',async()=>{
  expect(await compare(s=>s,true)).toBe(10);
  const from='value:raw.key},stopPropagation:()=>raw.stopPropagation()};e.stopPropagation();s4=';
  await expect(compare(s=>replaceOnce(s,from,from.replace('raw.key','"wrong"')),true)).rejects.toThrow();
  console.info('events active: 9 inputs, 10 observations, zero requests; wrong key refused');
},30000);

test('queued frame drops after its mount is detached',async()=>{
  expect(await compare(s=>s,false,true)).toBe(12);
  await expect(compare(s=>replaceOnce(s,'r.isConnected&&',''),false,true)).rejects.toThrow();
  console.info('events seed refused: detached mount delivers a queued frame');
},30000);

test('a plain toggle button exposes each pressed state to Chrome', async () => {
  expect(data.toggle_html).toContain('aria-pressed="false"');
  const {call, evaluate, close} = await openPage();
  try {
    await call('Page.navigate', {url:new URL('/toggle', server.url).href});
    await fixtureReady({evaluate}, 'toggle button', "document.readyState === 'complete' && !!document.querySelector('button')");
    for (const [presses, expected] of ['false', 'true', 'false'].entries()) {
      if (presses) await evaluate("document.querySelector('button').click()");
      expect(await evaluate("document.querySelector('button').ariaPressed")).toBe(expected);
      const {nodes} = await call('Accessibility.getFullAXTree');
      const button = nodes.find(n => n.role?.value === 'button' && n.name?.value === 'Mute');
      expect(button?.properties.find(p => p.name === 'pressed')?.value.value).toBe(expected);
    }
  } finally {
    await close();
  }
}, 30000);

test('wheel actions preserve units and only a mounted, zoomed editor asks before leaving', async () => {
  const {sessionId, call, evaluate, close} = await openPage();
  try {
    await call('Page.enable');
    await call('Page.navigate', {url:new URL('/wheel', server.url).href});
    const point = await evaluate(`new Promise(resolve => {
      function ready() {
        const track = document.querySelector('[data-testid=track]');
        if (!track || document.readyState !== 'complete') return requestAnimationFrame(ready);
        const box = track.getBoundingClientRect();
        resolve({x: box.left + 32, y: box.top + 17});
      }
      ready();
    })`);
    const attempts = "document.querySelector('[data-testid=attempts]').textContent";
    const unload = () => evaluate(`(() => {
      const event = new Event('beforeunload', {cancelable:true});
      dispatchEvent(event);
      return [event.defaultPrevented, ${attempts}];
    })()`);
    expect(await unload()).toEqual([false, '1']);
    const send = async options => evaluate(`(() => {
      const event = new WheelEvent('wheel', {bubbles:true, cancelable:true, clientX:${point.x},
        clientY:${point.y}, deltaX:-0.5, deltaY:1.25, ...${JSON.stringify(options)}});
      document.querySelector('[data-testid=label]').dispatchEvent(event);
      return [event.defaultPrevented, document.querySelector('[data-testid=sample]').textContent,
        document.querySelector('[data-testid=zoom]').textContent];
    })()`);
    expect(await send({deltaMode:1, shiftKey:true, altKey:true})).toEqual(
      [false, '32 17 -0.5 1.25 1 true false true false changed false', '0 1']);
    expect(await send({deltaMode:2, ctrlKey:true})).toEqual(
      [true, '32 17 -0.5 1.25 2 false true false false changed false', '-32 2']);
    expect(await send({deltaMode:0, metaKey:true})).toEqual(
      [true, '32 17 -0.5 1.25 0 false false false true changed false', '-96 4']);
    // A refused turn rolls back its zoom and its request to consume the event.
    expect(await send({deltaY:0, ctrlKey:true})).toEqual(
      [false, '32 17 -0.5 1.25 0 false false false true changed false', '-96 4']);
    const scale = await evaluate('visualViewport.scale');
    await evaluate(`window.handledWheel = new Promise(resolve => {
      document.querySelector('[data-testid=track]').addEventListener('wheel',
        event => resolve([event.isTrusted, event.defaultPrevented]), {once:true});
    }); void 0`);
    await call('Input.dispatchMouseEvent', {type:'mouseWheel', ...point, modifiers:2, deltaX:0, deltaY:-60});
    expect(await evaluate('handledWheel')).toEqual([true, true]);
    expect(await evaluate("[scrollY, visualViewport.scale, document.querySelector('[data-testid=zoom]').textContent]"))
      .toEqual([0, scale, '-224 8']);
    await call('Input.dispatchMouseEvent', {type:'mouseWheel', ...point, deltaX:0, deltaY:60});
    await evaluate('new Promise(done => { function moved(){if(scrollY>0)done();else requestAnimationFrame(moved)}moved() })');
    expect(await evaluate("document.querySelector('[data-testid=zoom]').textContent")).toBe('-224 8');
    expect(await unload()).toEqual([true, '2']);

    // A real click gives Chrome the user activation it requires for the close prompt.
    const button = await evaluate(`(() => {
      const box = document.querySelector('button').getBoundingClientRect();
      return {x:box.left + box.width / 2, y:box.top + box.height / 2};
    })()`);
    for (const type of ['mousePressed','mouseReleased']) {
      await call('Input.dispatchMouseEvent', {type, ...button, button:'left', clickCount:1});
    }
    expect(await evaluate("document.querySelector('[data-testid=track]') === null")).toBe(true);
    const {result} = await call('Runtime.evaluate', {expression:'window'});
    const {listeners} = await call('DOMDebugger.getEventListeners', {objectId:result.objectId});
    await call('Runtime.releaseObject', {objectId:result.objectId});
    expect(listeners.filter(l => l.type === 'beforeunload')).toHaveLength(0);
    expect(await unload()).toEqual([false, '2']);
    await evaluate("document.querySelector('button').click()");
    const frame = () => evaluate('new Promise(resolve => requestAnimationFrame(resolve))');
    const outcome = await closePage({close:true}, {cdp:browser.cdp, sessionId, call, frame});
    expect(outcome.closed).toBe(false);
    expect(await evaluate(attempts)).toBe('3');
  } finally {
    await close();
  }
}, 15000);

const picture = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';

test('paste reaches the action before the field, and files stay out of the field', async () => {
  await published(`component App:
  state draft = ""
  state notes = "# Notes"
  state seen = ""
  state shut = false
  state shown = false
  action edit(value: string):
    draft = value
  action note(value: string):
    notes = value
  action pasted(field: string, e: ClipboardEvent):
    let html = match e.html { case some(h) => h, case none => "none" }
    seen = field + "|" + e.text + "|" + e.files.map(f => f.path).join(",") + "|" + html + "|" + (field == "plain" ? draft : notes)
    if e.text == "stop":
      preventDefault()
  action toggle:
    shut = !shut
  action open:
    shown = true
  view:
    column:
      textarea value=draft input=edit paste=pasted("plain") readonly=shut aria-label="Plain"
      if shown:
        textarea value=notes input=note paste=pasted("notes") markup="markdown" aria-label="Notes"
      button "Open" press=open
      button "Shut" press=toggle
      text seen testId="seen"
`, async page => {
    const seen = page.getByTestId('seen');
    const saw = text => page.waitForFunction(text => document.querySelector('[data-testid=seen]').textContent === text, text);
    const paste = async (field, items) => {
      await field.focus();
      await page.evaluate(items => navigator.clipboard.write([new ClipboardItem(Object.fromEntries(
        Object.entries(items).map(([type, value]) => [type, type === 'image/png'
          ? fetch(value).then(reply => reply.blob()) : new Blob([value], {type})])))]), items);
      await page.keyboard.press('ControlOrMeta+v');
    };
    // Sends what a file manager or an office app copies, which a page cannot put on the clipboard.
    const copied = (field, names, data) => field.evaluate((node, [names, data]) => {
      const clipboardData = new DataTransfer();
      for (const name of names) clipboardData.items.add(new File(['x'], name));
      for (const type in data) clipboardData.setData(type, data[type]);
      // Firefox ignores `clipboardData` in the constructor. In a real paste it gives the files.
      const event = new ClipboardEvent('paste', {bubbles: true, cancelable: true});
      Object.defineProperty(event, 'clipboardData', {value: clipboardData});
      node.dispatchEvent(event);
      return event.defaultPrevented;
    }, [names, data]);
    const plain = page.getByRole('textbox', {name: 'Plain'}), notes = page.getByRole('textbox', {name: 'Notes'});
    const value = field => field.evaluate(node => node.value);
    // The server's page holds a native field. One that opens later is the styled editor.
    await page.getByRole('button', {name: 'Open'}).click();
    expect(await notes.evaluate(node => node.contentEditable)).toBe('plaintext-only');
    for (const [name, field, first] of [['plain', plain, ''], ['notes', notes, '# Notes']]) {
      await field.focus();
      await page.keyboard.press('ControlOrMeta+End');
      await paste(field, {'text/plain': 'one'});
      await saw(`${name}|one||none|${first}`);
      const now = first + 'one';
      await page.waitForFunction(([label, now]) => document.querySelector(`[aria-label=${label}]`).value === now,
        [name === 'plain' ? 'Plain' : 'Notes', now]);
      await paste(field, {'text/plain': 'stop'});
      await saw(`${name}|stop||none|${now}`);
      expect(await value(field)).toBe(now);
      await paste(field, {'image/png': picture});
      await saw(`${name}||picked:image.png|none|${now}`);
      expect(await copied(field, ['a.pdf', 'b.png'], {'text/plain': 'a.pdf\nb.png'})).toBe(true);
      await seen.filter({hasText: 'picked:a.pdf,picked:b.png'}).waitFor();
      expect(await value(field)).toBe(now);
      // An office app adds a picture of the copied text. The text is what the person copied.
      await copied(field, ['image.png'], {'text/plain': 'cell', 'text/html': '<td>cell</td>'});
      expect(await seen.textContent()).toBe(`${name}|cell||<td>cell</td>|${now}`);
      await copied(field, ['image.png', 'c.png'], {'text/plain': 'cell'});
      await seen.filter({hasText: 'picked:image.png,picked:c.png'}).waitFor();
      await copied(field, ['image.png'], {'text/plain': 'https://a.test/i', 'text/html': '<img src="https://a.test/i">'});
      await seen.filter({hasText: `${name}|https://a.test/i|picked:image.png|`}).waitFor();
    }
    await page.getByRole('button', {name: 'Shut'}).click();
    const before = await seen.textContent();
    await paste(plain, {'text/plain': 'late'});
    expect([await seen.textContent(), await value(plain)]).toEqual([before, 'one']);
  }, `export const implementation = () => ({
    pickFiles: files => files.map(f => ({path: 'picked:' + f.name, name: f.name, type: f.type, size: f.size})),
  });`, [
    ['stopPropagation() {},});}, true);', 'stopPropagation() {},});});'],
    ['if (files.length) e.preventDefault();', ''],
    ['drawn ? [] : ', ''],
    ['data.files.length === 1 && ', ''],
    ['n.readOnly || ', ''],
  ]);
}, 60000);

for (const record of [false, true]) {
  test(`drag actions cancel the browser event ${record ? 'with' : 'without'} a DragEvent`, async () => {
    await published(`component App:
  state log = ""
  action enter${record ? '(e: DragEvent)' : ''}:
    preventDefault()
    log = log + ${record ? 'e.types.join(",")' : '"enter"'}
  action leave:
    preventDefault()
    log = log + " leave"
  action receive${record ? '(e: DragEvent)' : ''}:
    preventDefault()
    log = log + " drop"
  view:
    column:
      column testId="zone" dropAccept="text/plain" dragenter=enter dragleave=leave drop=receive:
        text "Here"
      text log testId="log"
`, async page => {
      const canceled = await page.getByTestId('zone').evaluate(node => {
        const dataTransfer = new DataTransfer();
        dataTransfer.setData('text/plain', 'text');
        return ['dragenter', 'dragleave', 'dragenter', 'drop'].map(type =>
          !node.dispatchEvent(new DragEvent(type, {dataTransfer, bubbles: true, cancelable: type !== 'dragleave'})));
      });
      expect(canceled).toEqual([true, false, true, true]);
      const entry = record ? 'text/plain' : 'enter';
      expect(await page.getByTestId('log').textContent()).toBe(`${entry} leave${entry} drop`);
    });
  }, 60000);
}

test('beforeinput reaches the action before the field, which can cancel the edit', async () => {
  await published(`atom mention prefix="@"
component App:
  state draft = ""
  state notes = ""
  state tagged = ""
  state faces: AtomFace[] = []
  state seen = ""
  state shown = false
  action open:
    shown = true
  action edit(value: string):
    draft = value
  action note(value: string):
    notes = value
  action tag(value: string):
    tagged = value
  action before(e: InputEvent):
    seen = e.inputType + "|" + (match e.data { case some(d) => d, case none => "none" }) + "|" + e.value + "|" + e.selectionStart.toString()
    if e.inputType == "historyUndo" || e.inputType == "historyRedo" || e.data == some("#") || e.data == some("no") || e.inputType == "deleteByCut" && e.value == "keep" || e.data == some("x") && e.value == "- [ ] keep":
      preventDefault()
  view:
    column:
      textarea value=draft input=edit beforeinput=before aria-label="Plain"
      if shown:
        textarea value=notes input=note beforeinput=before markup="markdown" aria-label="Notes"
      textarea value=tagged input=tag beforeinput=before atoms="mention" atomFaces=faces aria-label="Tags"
      button "Open" press=open
      text seen testId="seen"
`, async page => {
    const {put} = await clipboardOf(page);
    const shows = (label, value, seen) => page.waitForFunction(([label, value, seen]) =>
      document.querySelector(`[aria-label=${label}]`).value === value
      && document.querySelector('[data-testid=seen]').textContent === seen, [label, value, seen]);
    await page.getByRole('button', {name: 'Open'}).click();
    // A press on the box of a task is an edit that the editor makes by itself.
    const notes = page.getByRole('textbox', {name: 'Notes'});
    await notes.focus();
    for (const [text, left] of [['- [ ] keep', '- [ ] keep'], ['- [ ] go', '- [x] go']]) {
      await page.keyboard.press('ControlOrMeta+a');
      await page.keyboard.insertText(text);
      await notes.locator('[data-exact-marker]').click();
      await shows('Notes', left, `insertReplacementText|x|${text}|${text.length}`);
    }
    // The limit counts as it is after the action.
    await notes.evaluate(node => node.addEventListener('beforeinput', () => node.setAttribute('maxlength', 3), {once: true}));
    await notes.locator('[data-exact-marker]').click();
    await shows('Notes', '- [x] go', 'insertReplacementText| |- [x] go|8');
    await notes.evaluate(node => node.removeAttribute('maxlength'));
    await page.keyboard.press('ControlOrMeta+a');
    await page.keyboard.press('Backspace');
    for (const label of ['Plain', 'Notes']) {
      const field = page.getByRole('textbox', {name: label});
      // The editor of Notes answers its own Undo, Redo and paste.
      const styled = label === 'Notes';
      expect(await field.evaluate(node => node.contentEditable === 'plaintext-only')).toBe(styled);
      await field.focus();
      await page.keyboard.type('ab');
      await shows(label, 'ab', 'insertText|b|a|1');
      await page.keyboard.type('#');
      await shows(label, 'ab', 'insertText|#|ab|2');
      for (const keys of ['ControlOrMeta+z', 'ControlOrMeta+Shift+z']) {
        // A browser proposes Redo only after an Undo.
        if (keys.includes('Shift') && !styled) continue;
        await page.keyboard.press(keys);
        await shows(label, 'ab', `history${keys.includes('Shift') ? 'Redo' : 'Undo'}|none|ab|2`);
      }
      for (const [text, value] of [['no', 'ab'], ['cd', 'abcd']]) {
        await put(text);
        await page.keyboard.press('ControlOrMeta+v');
        await shows(label, value, `insertFromPaste|${text}|ab|2`);
      }
      await field.press('End');
      await page.keyboard.type('e');
      await shows(label, 'abcde', 'insertText|e|abcd|4');
      if (!styled) {
        if (engine === 'chromium') {
          // The Edit menu runs this command of the browser. The key itself has no meaning.
          const client = await page.context().newCDPSession(page);
          await client.send('Input.dispatchKeyEvent', {type: 'rawKeyDown', key: 'F20', commands: ['undo']});
        } else await page.keyboard.press('ControlOrMeta+z');
        await shows(label, 'abcde', 'historyUndo|none|abcde|5');
      }
    }
    // The editor of a field with atoms also cuts by itself.
    const tags = page.getByRole('textbox', {name: 'Tags'});
    await tags.focus();
    for (const [text, value, left] of [['keep', 'keep', 'keep'], ['s', 'keeps', '']]) {
      // A cancelled cut leaves the word selected. Collapse to its end before appending.
      if (value !== text) await page.keyboard.press('ArrowRight');
      await page.keyboard.type(text);
      await page.keyboard.press('ControlOrMeta+a');
      await page.keyboard.press('ControlOrMeta+x');
      await shows('Tags', left, `deleteByCut|none|${value}|0`);
    }
  }, undefined, [
    ['raw.preventDefault()', '0'],
    ['stopPropagation(){}}),true);', 'stopPropagation(){}}));'],
    ["if(type==='insertFromPaste'&&!propose(type,data))return;", ''],
    ["propose('deleteByCut')&&", ''],
    ['if(!propose(type,data)||!runs.includes(run))return;', ''],
    ['if(closed()||overLimit(text))return false;', 'if(closed()||!box&&overLimit(text))return false;'],
    ["propose(k==='z'&&!e.shiftKey?'historyUndo':'historyRedo')", "history(k==='z'&&!e.shiftKey)"],
  ]);
}, 60000);

test('a focus action stops the event, a hover shares an action, and an image reports its size', async () => {
  // 40 by 30 pixels.
  const dot = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACgAAAAeAQAAAAB2pmFwAAAADElEQVR42mNgGHoAAAC0AAGxr1xMAAAAAElFTkSuQmCC';
  await published(`component App:
  state width = 0
  state height = 0
  state primary = "none"
  state left = 0
  state opened = ""
  action loaded(e: ImageLoadEvent):
    width = e.naturalWidth
    height = e.naturalHeight
  action down(e: PointerEvent):
    primary = e.isPrimary ? "yes" : "no"
  action away(e: FocusEvent):
    if !e.within:
      left = left + 1
  action stay:
    preventDefault()
    stopPropagation()
  action pass:
    opened = opened + "."
  action typed(key: string):
    opened = opened + "key"
  action claim(name: string):
    opened = opened + name
    preventDefault()
    stopPropagation()
  action over(on: bool):
    if on:
      claim("hover")
  view:
    column:
      image "${dot}" alt="Dot" load=loaded
      column focusout=away:
        column focusout=stay:
          button "Kept" pointerdown=down
        column focusout=pass:
          button "Passed"
      Item(name="Item", open=claim)
      Item(name="Twin", open=claim)
      a "Direct" href="#direct" hover=over press=claim("press")
      text \`\${width}x\${height} \${primary} \${left}\` testId="seen"
      text opened testId="opened"
      column focusout=away keydown=typed:
        Box(name="Keeps", act=stay)
        Box(name="Lets go", act=pass)
        Wrap(name="Hands on", act=pass)
component Wrap(name: string, act: action()):
  view:
    Box(name=name, act=act)
component Box(name: string, act: action()):
  action key(name: string):
    act()
  view:
    column focusout=act:
      button name keydown=key
component Item(name: string, open: action(string)):
  action over(on: bool):
    if on:
      open("item")
  view:
    column tabindex=0 aria-label=name hover=over focusout=open("out"):
      text name
`, async page => {
    const seen = text => page.waitForFunction(text => document.querySelector('[data-testid=seen]').textContent === text, text);
    const opened = text => page.waitForFunction(text => document.querySelector('[data-testid=opened]').textContent === text, text);
    await seen('40x30 none 0');
    await page.getByRole('button', {name: 'Kept'}).click();
    await seen('40x30 yes 0');
    // The column around both buttons hears the focus leave only from the second one.
    await page.getByLabel('Item').focus();
    await page.getByRole('button', {name: 'Passed'}).focus();
    await opened('out');
    await seen('40x30 yes 0');
    await page.getByLabel('Item').focus();
    await opened('out.');
    await seen('40x30 yes 1');
    await page.getByLabel('Item').hover();
    await opened('out.item');
    await page.getByRole('link', {name: 'Direct'}).hover();
    await opened('out.itemhover');
    await page.getByRole('link', {name: 'Direct'}).click();
    await opened('out.itemhoveroutpress');
    expect(new URL(page.url()).hash).toBe('');
    // Callers share the component. The column around them hears the focus leave from the ones that
    // let the event go, and a key from none.
    const leave = async name => {
      await page.getByRole('button', {name}).focus();
      await page.keyboard.press('x');
      await page.getByRole('link', {name: 'Direct'}).focus();
    };
    await leave('Keeps');
    await seen('40x30 yes 1');
    await leave('Lets go');
    await seen('40x30 yes 2');
    await leave('Hands on');
    await seen('40x30 yes 3');
    await opened('out.itemhoveroutpress....');
  }, undefined, [
    ['e.target.naturalWidth', 'e.target.offsetTop'],
    ['!!e.isPrimary', 'false'],
    ['turn(()=>{;browserCommands.push([()=>e.stopPropagation()]);', 'turn(()=>{;'],
  ]);
}, 60000);

test('a focused grid copies its own text and takes a paste, and its fields keep theirs', async () => {
  await published(`component App:
  state seen = ""
  state draft = "draft"
  action copied(where: string):
    preventDefault()
    copyText("1\\t2")
    seen = where + " copied"
  action pasted(where: string, e: ClipboardEvent):
    seen = where + "|" + e.text + "|" + e.files.map(f => f.path).join(",")
  action edit(value: string):
    draft = value
  view:
    column:
      text "Outside words" testId="words" user-select="text"
      input type="email" value="a@b.example" copy=copied("mail") aria-label="Mail"
      column copy=copied("around") paste=pasted("around"):
        button "Around"
        column role="group" tabindex=0 aria-label="Cells" copy=copied("grid") paste=pasted("grid"):
          text "One"
          text "Inside words" testId="inside" user-select="text"
          input type="color" value="#112233" aria-label="Color"
          input value=draft input=edit aria-label="Cell"
          input value="fixed" readonly=true aria-label="Fixed"
          input value="own" copy=copied("field") aria-label="Own"
      text seen testId="seen"
`, async page => {
    const seen = () => page.getByTestId('seen').textContent();
    const saw = text => page.waitForFunction(text => document.querySelector('[data-testid=seen]').textContent === text, text);
    const {clipboard, put} = await clipboardOf(page);
    const press = key => page.keyboard.press(`ControlOrMeta+${key}`);
    const drag = async id => {
      const box = await page.getByTestId(id).boundingBox(), y = box.y + box.height / 2;
      await page.mouse.move(box.x + 1, y);
      await page.mouse.down();
      await page.mouse.move(box.x + box.width - 1, y, {steps: 4});
      await page.mouse.up();
      expect(await page.evaluate(() => getSelection().anchorNode.nodeType)).toBe(3);
    };
    const cells = page.getByRole('group', {name: 'Cells'}), cell = page.getByLabel('Cell', {exact: true});
    // The keyboard puts the focus on the grid and leaves the selection where it was.
    await page.getByRole('button', {name: 'Around'}).focus();
    await page.keyboard.press('Tab');
    expect(await cells.evaluate(node => node === document.activeElement)).toBe(true);
    await press('c');
    await saw('grid copied');
    expect(await clipboard()).toBe('1\t2');
    await press('v');
    await saw('grid|1\t2|');
    await page.getByText('One', {exact: true}).click();
    await press('c');
    await saw('grid copied');
    // The nearest action hears the event, and the ones around it do not.
    await page.getByRole('button', {name: 'Around'}).focus();
    await press('v');
    await saw('around|1\t2|');
    const prevented = await cells.evaluate(node => {
      node.focus();
      const clipboardData = new DataTransfer();
      clipboardData.items.add(new File(['x'], 'a.csv'));
      const event = new ClipboardEvent('paste', {bubbles: true, cancelable: true});
      Object.defineProperty(event, 'clipboardData', {value: clipboardData});
      document.body.dispatchEvent(event);
      return event.defaultPrevented;
    });
    expect(prevented).toBe(true);
    await saw('grid||picked:a.csv');
    // A field keeps its own copy and paste. A read-only one takes no paste, and copies only a selection.
    await cell.focus();
    await press('a');
    await press('c');
    expect(await clipboard()).toBe('draft');
    // On a Mac, `End` does not move the caret in WebKit.
    await page.keyboard.press('ArrowRight');
    await press('c');
    await press('v');
    await page.waitForFunction(() => document.querySelector('[aria-label=Cell]').value === 'draftdraft');
    expect(await seen()).toBe('grid||picked:a.csv');
    // WebKit selects the text of a field at its first focus.
    const caret = async field => {
      await field.focus();
      await field.evaluate(node => node.setSelectionRange(1, 1));
    };
    await caret(page.getByLabel('Own'));
    await press('c');
    await saw('field copied');
    await caret(page.getByLabel('Fixed'));
    await put('late');
    await press('v');
    await saw('grid|late|');
    await press('c');
    await saw('grid copied');
    await press('v');
    await saw('grid|1\t2|');
    await press('a');
    await press('c');
    expect(await clipboard()).toBe('fixed');
    await press('v');
    await saw('grid|fixed|');
    // A color has no text to copy, so the grid around it hears the event.
    await put('late');
    await page.getByLabel('Color').focus();
    await press('c');
    expect(await clipboard()).toBe('1\t2');
    // The browser copies selected text wherever it is, and no action hears the event.
    await cells.focus();
    await put('sheet');
    await press('v');
    await saw('grid|sheet|');
    for (const [id, words] of [['words', 'Outside words'], ['inside', 'Inside words']]) {
      await drag(id);
      await press('c');
      expect((await clipboard()).trim()).toBe(words);
    }
    // Firefox does not tell a page what is selected in an email field.
    const fields = [['Own', 'own'], ...engine === 'firefox' ? [] : [['Mail', 'a@b.example']]];
    for (const [name, words] of fields) {
      await page.evaluate(() => getSelection().removeAllRanges());
      await page.getByLabel(name).focus();
      await press('a');
      await press('c');
      expect(await clipboard()).toBe(words);
    }
    expect(await seen()).toBe('grid|sheet|');
  }, `export const implementation = () => ({
    pickFiles: files => files.map(f => ({path: 'picked:' + f.name, name: f.name, type: f.type, size: f.size})),
  });`, [
    ['!r.contains(active) ? target : active;', '!r.contains(active) ? target : target;'],
    ['(!getSelection().isCollapsed', '(false'],
    ['|| active?.selectionStart !== active?.selectionEnd', ''],
    ['email|number', 'number'],
    [',[type=color]', ''],
    ['if (n._clipboard?.[type]) return n;', 'if (n._clipboard?.[type] && n.parentElement === r) return n;'],
    ['if (!n.readOnly && ', 'if ('],
    ["r._copying.clipboardData.setData('text/plain',text)", 'null'],
  ], {grants: ['clipboard.write']});
}, 60000);

test('the last copy of a press stays on the clipboard', async () => {
  const cases = {
    'send, copyText': ['send copied = writeHtml(html="<b>html</b>")', 'copyText("text")'],
    'copyText, send': ['copyText("text")', 'send copied = writeHtml(html="<b>html</b>")'],
    'send, writeText': ['send copied = writeHtml(html="<b>html</b>")', 'writeText(text="text")'],
    'writeText, send': ['writeText(text="text")', 'send copied = writeHtml(html="<b>html</b>")'],
    'writeUrl, copyText': ['writeUrl(url="https://a.example/", title="A")', 'copyText("text")'],
    'copyText, writeUrl': ['copyText("text")', 'writeUrl(url="https://a.example/", title="A")'],
    // The second send leaves the queue when the first has its answer, after the rest of the action.
    'queue, copyText': ['send queued = writeHtml(html="<b>first</b>")', 'send queued = writeHtml(html="<b>second</b>")', 'copyText("text")'],
    'queue, copyText, send': ['send queued = writeHtml(html="<b>first</b>")', 'send queued = writeHtml(html="<b>second</b>")', 'copyText("text")', 'send copied = writeHtml(html="<b>html</b>")'],
  };
  const last = ['text', 'html', 'text', 'html', 'text', 'https://a.example/', 'second', 'second'];
  const names = Object.keys(cases);
  await published(`use writeHtml, writeText, writeUrl from "${clipboardPackage.name}"
component App:
  mutation copied as shape string
  mutation queued as shape string queue
${names.map((name, i) => `  action copy${i}:\n    ${cases[name].join('\n    ')}\n`).join('')}  view:
    column:
${names.map((name, i) => `      button "${name}" press=copy${i}\n`).join('')}`, async page => {
    const {clipboard} = await clipboardOf(page);
    // The provider is ready at once on the second press.
    for (const round of ['first', 'second']) for (const [i, name] of names.entries()) {
      await page.evaluate(() => { window.ended = []; });
      await page.getByRole('button', {name, exact: true}).click();
      await page.waitForFunction(count => window.ended.length === count, cases[name].length);
      expect(await clipboard(), `${name}, ${round} press`).toBe(last[i]);
      // The send that waits in the queue takes no place from the send after `copyText`.
      if (name === 'queue, copyText, send') expect(await page.evaluate(() => window.ended.join())).toBe('write,writeText,write,write');
    }
  }, null, [
    ['copyNext(()=>new Promise(', '(write=>write())(()=>new Promise('],
    ['if(entry)entry.copy=copyPlace();', ''],
    ['e.args===args&&', ''],
    ['ready?ready.then(start):start();', 'start();'],
  ], {grants: ['clipboard.write'], packages: [clipboardPackage.name], init: () => {
    for (const name of ['write', 'writeText']) {
      const write = Clipboard.prototype[name];
      Clipboard.prototype[name] = function (...args) {
        return write.apply(this, args).finally(() => { window.ended.push(name); });
      };
    }
  }});
}, 60000);

test('a focused grid cuts once, and selected text and the fields inside it stay with the browser', async () => {
  await published(`component App:
  state cell = "42"
  state draft = "draft"
  state cuts = 0
  action removed:
    preventDefault()
    copyText(cell)
    cell = ""
    cuts = cuts + 1
  action edit(value: string):
    draft = value
  view:
    column cut=removed:
      column role="grid" tabindex=0 aria-label="Cells" cut=removed:
        text cell testId="cell"
        text "Inside words" testId="inside" user-select="text"
        input value=draft input=edit aria-label="Cell"
        input value="fixed" readonly=true aria-label="Fixed"
      text cuts.toString() testId="cuts"
`, async page => {
    const saw = (cell, cuts) => page.waitForFunction(expected =>
      ['cell', 'cuts'].map(id => document.querySelector(`[data-testid=${id}]`).textContent).join() === expected, `${cell},${cuts}`);
    const plain = await page.context().newPage();
    await plain.setContent('<textarea></textarea>');
    // Reads the clipboard and leaves "none" on it.
    const clipboard = async () => {
      await plain.bringToFront();
      const area = plain.locator('textarea');
      await area.fill('');
      await area.press('ControlOrMeta+v');
      const value = await area.inputValue();
      await area.fill('none');
      await area.selectText();
      await area.press('ControlOrMeta+c');
      await page.bringToFront();
      return value;
    };
    await clipboard();
    const cut = () => page.keyboard.press('ControlOrMeta+x');
    const cells = page.getByRole('grid', {name: 'Cells'}), field = page.getByLabel('Cell', {exact: true});
    // A person's selection in the text of the grid is not the grid's to remove.
    await cells.focus();
    await page.getByTestId('inside').evaluate(node => getSelection().selectAllChildren(node));
    await cut();
    await saw('42', 0);
    expect(await page.getByTestId('inside').textContent()).toBe('Inside words');
    await page.evaluate(() => getSelection().removeAllRanges());
    await clipboard();
    await field.focus();
    await field.selectText();
    await cut();
    await page.waitForFunction(() => document.querySelector('[aria-label=Cell]').value === '');
    expect(await clipboard()).toBe('draft');
    await saw('42', 0);
    // Safari sends the event only after this answer.
    expect(await cells.evaluate(node => {
      node.focus();
      return !document.body.dispatchEvent(new Event('beforecut', {bubbles: true, cancelable: true}));
    })).toBe(true);
    await cut();
    await saw('', 1);
    expect(await clipboard()).toBe('42');
    // A read-only field has nothing to cut, so the grid hears the event.
    await page.getByLabel('Fixed').focus();
    await page.getByLabel('Fixed').evaluate(node => node.setSelectionRange(1, 1));
    await cut();
    await saw('', 2);
  }, undefined, [
    ["if (type !== 'paste' && (", 'if (false && ('],
    ["r._copying.clipboardData.setData('text/plain',text)", 'null'],
    ["document.addEventListener('beforecut', clipboardReady);", ''],
    ['if (n._clipboard?.[type]) return n;', 'if (n._clipboard?.[type]) n._clipboard[type](e);'],
  ], {grants: ['clipboard.write']});
}, 60000);

test('a press is told to each element that hears it, and only a drag takes the pointer', async () => {
  await published(`component App:
  state log = ""
  state left = 0
  action pressed(name: string):
    log = log + name + "+ "
  action lifted(name: string, e: PointerEvent):
    log = log + name + (e.buttons == 0 ? "- " : "? ")
    left = e.clientX - e.offsetX
  action note(name: string):
    log = log + name + " "
  action stopped:
    log = log + "stop "
    stopPropagation()
  action pressStopped:
    log = log + "quiet "
    stopPropagation()
  action moved(name: string, e: PointerEvent):
    if e.buttons == 1:
      log = log + name + "~ "
  action slid(dx: number, dy: number):
    log = log + "pan "
  view:
    column width=600:
      column width=400 height=520 margin-left=50 pointerdown=pressed("page") pointerup=lifted("page"):
        text "Title" height=40
        text "Some words to select" height=40 testId="words"
        button "Save" height=40 press=note("save")
        column width=200 height=40 pointerup=note("around") testId="around":
          view width=100 height=40 pointerup=stopped testId="stop"
        column height=40 pointerup=note("outside"):
          column height=40 pointerdown=pressed("shut") pointerup=stopped:
            view height=40 pointerup=note("inside") testId="inside"
        view height=40 margin-left=20 pointerdown=pressed("tip") pointerup=lifted("tip") testId="tip"
        view height=40 pointerdown=pressStopped testId="quiet"
        column height=80 pan=slid pointerup=note("group"):
          view height=40 pointerdown=pressed("held") pointerup=lifted("held") testId="held"
          button "Drag" height=40 pointerdown=pressed("drag") pointermove=moved("drag") pointerup=lifted("drag") press=note("click")
        column pointerdown=pressed("wrap") pointermove=moved("wrap") pointerup=lifted("wrap"):
          column height=40 pointerdown=pressed("grab") pointermove=moved("grab") pointerup=lifted("grab"):
            view width=100 height=40 pointermove=moved("inner") testId="inner"
        view height=40 pointermove=moved("over") pointerup=note("over") testId="over"
      text log testId="log"
      text left.toString() testId="left"
`, async page => {
    const at = async (target, dx = 0) => {
      const box = await target.boundingBox();
      return [box.x + 30 + dx, box.y + 20];
    };
    let before = '';
    const heard = async (words, message) => {
      const wanted = before + words;
      await page.waitForFunction(([log]) => document.querySelector('[data-testid=log]').textContent.trim() === log.trim(), [wanted])
        .catch(async () => expect((await page.getByTestId('log').textContent()).slice(before.length), message).toBe(words));
      before = wanted;
    };
    const down = async (target, dx) => { await page.mouse.move(...await at(target, dx)); await page.mouse.down(); };
    const move = async (target, dx) => page.mouse.move(...await at(target, dx));
    const id = name => page.getByTestId(name), button = name => page.getByRole('button', {name});

    const words = await id('words').evaluate(node => {
      const range = document.createRange(), text = node.firstChild;
      range.setStart(text, 5);
      range.setEnd(text, 10);
      const {left, right, top, height} = range.getBoundingClientRect();
      return {left, right, y: top + height / 2};
    });
    // Firefox numbers the mouse 0, the others 1.
    await page.evaluate(() => addEventListener('pointerdown', event => { globalThis.pressed = event.pointerId; }, true));
    await page.mouse.move(words.left, words.y);
    await page.mouse.down();
    for (const x of [10, 20, 30]) await page.mouse.move(words.left + x, words.y);
    await page.mouse.move(words.right, words.y);
    expect(await id('words').evaluate(node => node.parentElement.hasPointerCapture(pressed))).toBe(false);
    await page.mouse.up();
    expect(await page.evaluate(() => getSelection().toString())).toBe('words');
    await heard('page+ page- ', 'a selection');
    await page.evaluate(() => getSelection().removeAllRanges());

    await down(button('Save'));
    await move(button('Save'), 5);
    await page.mouse.up();
    await heard('page+ page- save ', 'a press that moves');

    await down(id('around'), 100);
    await page.mouse.up();
    await heard('page+ page- around ', 'a listener for the lift alone');

    await down(id('tip'));
    await page.mouse.up();
    await heard('tip+ page+ tip- page- ', 'a pair in a pair');
    expect(await id('left').textContent()).toBe(String(await id('words').evaluate(node => node.getBoundingClientRect().x)));

    await down(id('words'));
    await move(id('stop'));
    await page.mouse.up();
    await heard('page+ page- stop ', 'a lift that another element stops');

    await down(id('inside'));
    await page.mouse.up();
    await heard('shut+ page+ stop page- inside ', 'a pair that stops its lift');

    await down(id('words'));
    await move(id('words'), 450);
    await page.mouse.up();
    await heard('page+ page- ', 'a lift outside');

    await down(id('quiet'));
    await page.mouse.up();
    await heard('quiet ', 'a press that is stopped');

    await down(id('words'));
    await page.evaluate(() => document.body.dispatchEvent(new PointerEvent('pointercancel', {pointerId: pressed, bubbles: true})));
    await heard('page+ page- ', 'a cancelled press');
    await page.mouse.up();

    await down(id('held'));
    await move(id('held'), 5);
    await page.mouse.up();
    await heard('held+ page+ pan held- page- group ', 'a pair in a pan');

    await down(button('Drag'));
    await move(button('Drag'), 3);
    await page.mouse.up();
    await heard('drag+ page+ drag~ drag- page- group click ', 'a press that does not drag');

    await down(button('Drag'));
    await move(button('Drag'), 5);
    await move(id('over'));
    await page.mouse.up();
    await heard('drag+ page+ drag~ drag~ drag- page- ', 'a drag');

    await down(id('inner'));
    await move(id('inner'), 3);
    await move(id('inner'), 10);
    await page.mouse.up();
    await heard('grab+ wrap+ page+ inner~ grab~ grab- wrap- page- ', 'a drag over an element that hears moves');

    const [x, y] = await at(id('over'), 100);
    await page.mouse.move(x, y - 21);
    await page.mouse.down();
    await page.mouse.move(x, y - 19);
    await page.mouse.up();
    await heard('grab+ wrap+ page+ over~ grab- wrap- page- over ', 'a move to another element before the drag');

    await down(id('inner'), -29);
    await move(id('inner'), -32);
    await page.mouse.up();
    await heard('grab+ wrap+ page+ grab~ grab- wrap- page- ', 'a move outside before the drag');
    await move(id('words'));
  }, undefined, [
    // A pair that takes the pointer as a drag does.
    ['||!handlers.pointermove||', '||'],
    // A press that only the node's own lift ends.
    ["window.addEventListener(type,lift,{capture:true,...options})", 'node.addEventListener(type,lift,options)'],
    // A stop that takes effect at the window.
    ['e.stopPropagation=()=>{handlers.stopped=e;};', ''],
    // A drag that leaves the press to itself, and one that shares its lift.
    ['for(let p=node.parentElement;p&&!e.cancelBubble', 'for(let p=null;p&&!e.cancelBubble'],
    ['if(draggedNode===node)handlers.stopped=e;', ''],
    // A drag that an element inside can keep from starting.
    ['if(!draggedNode&&moved(e)){', 'if(!draggedNode&&moved(e)&&outside(e)){'],
    // An element that is not dragged yet and hears a move that another one took.
    ['if(draggedNode===node&&outside(e))', 'if(outside(e))'],
    ['||e.cancelBubble||!outside(e)', '||!outside(e)'],
  ]);
}, 60000);

test('a page preview ends once, and a cancelled drag returns to the saved page', async () => {
  await published(`component App:
  state page = 2
  state saved = 2
  state previewing = false
  state log = ""
  action begin(e: PointerEvent):
    previewing = true
    log = log + (e.buttons == 1 ? "begin " : "? ")
  action preview(n: number):
    page = n
    log = log + \`\${n} \`
  action commit(n: number):
    saved = n
    log = log + \`saved \${n} \`
  action finish:
    previewing = false
    log = log + "finish "
  action cancel(e: PointerEvent):
    previewing = false
    page = saved
    log = log + (e.buttons == 0 ? "cancel " : "? ")
  action note(name: string):
    log = log + name + " "
  view:
    column width=400 pointerdown=note("down") pointerup=note("up"):
      input type="range" min=1 max=5 value=page pointerdown=begin pointerup=finish pointercancel=cancel input=preview change=commit aria-label="Page" width=400 height=40 touch-action="none"
      column pointercancel=note("lone"):
        view height=40 pointerdown=note("in") pointercancel=note("out") testId="pair"
      if previewing:
        text "Preview" testId="preview"
      text \`\${page}, \${saved}\` testId="pages"
      text log testId="log"
`, async page => {
    const id = name => page.getByTestId(name), slider = page.getByRole('slider');
    const at = async page => {
      const box = await slider.boundingBox();
      return [box.x + 8 + (page - 1) / 4 * (box.width - 16), box.y + box.height / 2];
    };
    let before = '';
    const heard = async words => {
      const wanted = before + words;
      await page.waitForFunction(log => document.querySelector('[data-testid=log]').textContent.trim() === log.trim(), wanted)
        .catch(async () => expect((await id('log').textContent()).slice(before.length)).toBe(words));
      before = wanted;
    };
    const drag = async (...pages) => {
      await page.mouse.move(...await at(pages[0]));
      await page.mouse.down();
      for (const next of pages.slice(1)) await page.mouse.move(...await at(next));
    };

    await drag(2, 4, 2);
    await heard('begin down 4 2 ');
    expect(await id('preview').count()).toBe(1);
    await page.mouse.up();
    await heard('finish up ');
    expect(await id('preview').count()).toBe(0);
    await drag(2, 3);
    await page.mouse.up();
    await heard('begin down 3 finish up saved 3 ');

    const pair = await id('pair').boundingBox();
    await page.mouse.move(pair.x + 5, pair.y + 5);
    await page.mouse.down();
    await page.mouse.up();
    await heard('in down up ');

    if (engine !== 'chromium') return;
    const cdp = await page.context().newCDPSession(page);
    const touch = (type, ...points) => cdp.send('Input.dispatchTouchEvent', {type, touchPoints: points.map(([x, y]) => ({x, y}))});
    await touch('touchStart', await at(3));
    await touch('touchMove', await at(4));
    await heard('begin down 4 ');
    expect(await id('preview').count()).toBe(1);
    await touch('touchCancel');
    await heard('cancel up ');
    await page.waitForFunction(() => document.querySelector('input').value === '3');
    expect(await id('preview').count()).toBe(0);
    expect(await id('pages').textContent()).toBe('3, 3');
    await touch('touchStart', [pair.x + pair.width / 2, pair.y + 30]);
    await touch('touchCancel');
    await heard('in down out up lone ');
  }, undefined, [
    // A cancelled press that ends as a lift, and a lift that ends as a cancelled press.
    ["(e.type!=='pointerup'&&handlers.pointercancel)||", ''],
    ["(e.type!=='pointerup'&&handlers.pointercancel)", 'handlers.pointercancel'],
    // A cancelled press for an element that hears no press.
    ["||type==='pointercancel')return handlers", ')return handlers'],
  ]);
}, 60000);

test('a key, a press and a pointer say what they were meant for and what sent them', async () => {
  await published(`component App:
  state seen = ""
  state prevents = true
  action heard(key: string, e: KeyboardEvent):
    seen = \`\${key} \${e.target}\${e.defaultPrevented ? " prevented" : ""}\${e.getModifierState("CapsLock") ? " caps" : ""}\${e.getModifierState("Shift") ? " shift" : ""}\`
  action used(key: string, e: KeyboardEvent):
    if e.target == "first" && key == "ArrowDown":
      preventDefault()
  action pressed(e: MouseEvent):
    seen = \`press \${e.target}[\${e.pointerType}]\${e.defaultPrevented ? " prevented" : ""}\${e.getModifierState("NumLock") ? " num" : ""}\`
  action down(e: PointerEvent):
    seen = \`\${seen}|\${e.target} \${e.isPrimary ? "first" : "other"} \${e.width}x\${e.height}\${e.getModifierState("CapsLock") ? " caps" : ""}\`
  action clear:
    seen = ""
  action moved(e: PointerEvent):
    seen = \`\${e.movementX},\${e.movementY}\`
  view:
    column:
      column keydown=heard:
        column keydown=used:
          input id="first" aria-label="First"
          input id="second" aria-label="Second"
          button "Unnamed"
      button id="save" press=pressed:
        text "Save" id="label"
        text "now"
      button "Clear" press=clear
      box id="pad" aria-label="Pad" role="group" width=300 height=200 pointerdown=down
      box aria-label="Track" role="group" width=300 height=100 pointermove=moved
      text seen testId="seen"
`, async page => {
    const seen = text => page.waitForFunction(text => document.querySelector('[data-testid=seen]').textContent === text, text);
    const client = await page.context().newCDPSession(page);
    const key = (type, name, modifiers = 0) => client.send('Input.dispatchKeyEvent', {type, key: name, code: name, modifiers});
    await page.getByLabel('First').focus();
    await page.keyboard.press('ArrowUp');
    await seen('ArrowUp first');
    await page.keyboard.press('ArrowDown');
    await seen('ArrowDown first prevented');
    await page.getByLabel('Second').focus();
    await page.keyboard.press('Shift+ArrowDown');
    await seen('ArrowDown second shift');
    await page.getByRole('button', {name: 'Unnamed'}).focus();
    await page.keyboard.press('ArrowDown');
    await seen('ArrowDown ');
    await page.getByRole('button', {name: 'Save now'}).focus();
    await page.keyboard.press('Enter');
    await seen('press save[]');
    await page.getByText('Save', {exact: true}).click();
    await seen('press label[mouse]');
    await page.getByText('now', {exact: true}).click();
    await seen('press save[mouse]');
    const touch = (type, points) => client.send('Input.dispatchTouchEvent', {type, touchPoints: points});
    const at = async label => {
      const {x, y} = await page.getByLabel(label).boundingBox();
      return [x, y];
    };
    const label = await page.getByText('Save', {exact: true}).boundingBox();
    const [lx, ly] = [label.x + label.width / 2, label.y + label.height / 2];
    await touch('touchStart', [{x: lx, y: ly}]);
    await touch('touchEnd', []);
    await seen('press label[touch]');
    await page.getByRole('button', {name: 'Clear'}).click();
    await seen('');
    const [x, y] = await at('Pad');
    const one = {x: x + 40, y: y + 40, id: 1, radiusX: 8, radiusY: 6}, two = {x: x + 160, y: y + 60, id: 2, radiusX: 5, radiusY: 5};
    await touch('touchStart', [one]);
    await touch('touchStart', [one, two]);
    await touch('touchEnd', []);
    await seen('|pad first 16x12|pad other 10x10');
    const [tx, ty] = await at('Track');
    await page.mouse.move(tx + 20, ty + 20);
    await page.mouse.move(tx + 50, ty + 27);
    await seen('30,7');
    // The protocol cannot turn on a lock key.
    await page.evaluate(() => {
      const send = (id, event) => document.getElementById(id).dispatchEvent(event);
      send('second', new KeyboardEvent('keydown', {key: 'a', bubbles: true, modifierCapsLock: true}));
    });
    await seen('a second caps');
    // Other code of the page can answer a click first.
    await page.evaluate(() => {
      const save = document.getElementById('save');
      save.addEventListener('click', e => e.preventDefault(), {capture: true, once: true});
      save.dispatchEvent(new PointerEvent('click', {bubbles: true, cancelable: true, detail: 1, pointerType: 'pen', modifierNumLock: true}));
    });
    await seen('press save[pen] prevented num');
    // Other code can also send a click to a text node, which has no `closest`.
    await page.evaluate(() => {
      const text = document.createTreeWalker(document.getElementById('label'), NodeFilter.SHOW_TEXT).nextNode();
      text.dispatchEvent(new MouseEvent('click', {bubbles: true, cancelable: true}));
    });
    await seen('press []');
  }, undefined, [
    ['!!e.isPrimary', 'true'],
    ['if(every&&!e.isPrimary', 'if(false'],
    ["pointerType??(e.detail?'mouse':'')", "pointerType||'mouse'"],
    ["closest?.('[id]')?.id??'',e.defaultPrevented", "id??'',e.defaultPrevented"],
    ['e.width??1', '1'],
    ['e.height??1', '1'],
    [',e.movementX', ',0'],
    [',e.movementY', ',0'],
  ]);
}, 60000);
