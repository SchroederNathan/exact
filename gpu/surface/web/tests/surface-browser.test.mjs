// An app's own surfaces in Chromium (LLP 1009 D17): apps/surface-meter, and a probe that tells what
// it hears. The builds need wasm-bindgen's tool, since the probe wakes from a timer.
import {afterAll, beforeAll, expect, setDefaultTimeout, test} from 'bun:test';
import {cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {staticPublication} from '../../../../web/serve/static-publication.mjs';
import {cdpBrowser} from '../../../../tools/browser/launch.mjs';
import {fixtureReady, webPublisher} from '../../../../web/tests/support/browser.mjs';

const ROOT=fileURLToPath(new URL('../../../..',import.meta.url));
// The headless shell presents a WebGPU canvas only when Skia draws with Vulkan too.
const SOFTWARE=['--enable-unsafe-webgpu','--use-webgpu-adapter=swiftshader','--use-angle=swiftshader','--enable-features=Vulkan','--use-vulkan=swiftshader','--disable-vulkan-surface'];
const NO_GPU=`Object.defineProperty(Navigator.prototype,'gpu',{value:undefined});`;
// The worker tells the page of each animation frame and each device that it asks for, and loses its
// device when the page says so. Its first frame has a time before its own start, as a browser can give.
const COUNTED=`const channel=new BroadcastChannel('asked'),ask=self.requestAnimationFrame.bind(self);
let first=-5;
self.requestAnimationFrame=f=>{
  channel.postMessage('frames');
  return ask(now=>{
    f(first??now);
    first=undefined;
  });
};
const make=GPUAdapter.prototype.requestDevice;
GPUAdapter.prototype.requestDevice=async function(...args){
  const device=await make.apply(this,args);
  new BroadcastChannel('lose').onmessage=()=>device.destroy();
  channel.postMessage('devices');
  return device;
};`;
/** Keeps every size from the page until `resize()`. */
const UNSIZED=`const late=[];let sizes=false;
window.ResizeObserver=class extends ResizeObserver{
  constructor(heard){super((...given)=>sizes?heard(...given):late.push(()=>heard(...given)));}
};
window.resize=()=>{sizes=true;late.forEach(heard=>heard());};`;
const COUNT=`window.frames=window.devices=0;new BroadcastChannel('asked').onmessage=({data})=>window[data]++;`;

const tmp=mkdtempSync(join(tmpdir(),'exact-surface-')),sites={},policies={};
let browser;
setDefaultTimeout(30000);

async function freePort() {
  const server=Bun.serve({hostname:'127.0.0.1',port:0,fetch:()=>new Response()}),{port}=server;
  await server.stop(true);
  return port;
}

async function publish(name,app) {
  const out=join(tmp,name,'site');
  const build=Bun.spawn([webPublisher(process.env.EXACT_WEB_PUBLISHER),'--static-web','build',app,'--out',out,'--json'],{stdout:'pipe',stderr:'pipe'});
  const [text,errors]=await Promise.all([new Response(build.stdout).text(),new Response(build.stderr).text()]);
  const built=JSON.parse(text);
  expect(built.verdict,JSON.stringify(built.findings)+errors).toBe('pass');
  sites[name]=out;
  writeFileSync(out+'.json',text);
  staticPublication(out);
  policies[name]=built.result.head_policies?.['index.html'];
}

beforeAll(async()=>{
  const probe=join(tmp,'probe-app');
  cpSync(new URL('./probe',import.meta.url),probe,{recursive:true});
  const manifest=join(probe,'Cargo.toml');
  writeFileSync(manifest,readFileSync(manifest,'utf8').replace('ENGINE/',ROOT));
  mkdirSync(join(probe,'assets'));
  // A script in the head gives the page a policy.
  writeFileSync(join(probe,'assets/head.js'),'');
  cpSync(join(ROOT,'web/tests/fixtures/InterVariable.ttf'),join(probe,'assets/Term.ttf'));
  [browser]=await Promise.all([
    cdpBrowser({args:SOFTWARE}),
    publish('meter',join(ROOT,'apps/surface-meter')),
    publish('probe',probe),
  ]);
},300000);
afterAll(async()=>{
  await browser?.close();
  rmSync(tmp,{recursive:true,force:true});
});

async function open(name,setup='',serve=text=>text) {
  const server=Bun.serve({hostname:'127.0.0.1',port:0,async fetch(request){
    const {pathname}=new URL(request.url),file=Bun.file(join(sites[name],pathname==='/'?'index.html':pathname));
    if(!await file.exists())return new Response(null,{status:404});
    const headers=policies[name]&&pathname==='/'?{'Content-Security-Policy':policies[name]}:{};
    if(pathname==='/')return new Response(serve(await file.text()),{headers:{...headers,'Content-Type':'text/html'}});
    if(!pathname.endsWith('/worker.mjs'))return new Response(file,{headers});
    return new Response(COUNTED+await file.text(),{headers:{'Content-Type':'text/javascript'}});
  }});
  const {targetId,sessionId}=await browser.page();
  const send=(method,params={})=>browser.cdp.send(method,params,sessionId);
  const evaluate=async expression=>{
    const {result,exceptionDetails}=await send('Runtime.evaluate',{expression,awaitPromise:true,returnByValue:true});
    if(exceptionDetails)throw Error(exceptionDetails.exception?.description??exceptionDetails.text);
    return result.value;
  };
  await send('Page.enable');
  await send('Emulation.setFocusEmulationEnabled',{enabled:true});
  await send('Page.addScriptToEvaluateOnNewDocument',{source:COUNT+setup});
  await send('Page.navigate',{url:server.url.href});
  const page={
    send,evaluate,
    until:(what,signal)=>fixtureReady({evaluate},what,signal),
    text:id=>evaluate(`document.querySelector('[data-testid=${id}]').textContent`),
    press:id=>evaluate(`document.querySelector('[data-testid=${id}]').click()`),
    /** What the probe has told the app. */
    heard:async()=>(await page.text('heard')).split(';').slice(0,-1),
    says:(id,text)=>page.until(`${id} ${text}`,`document.querySelector('[data-testid=${id}]').textContent.includes(${JSON.stringify(text)})`),
    box:()=>evaluate(`(({x,y,width,height})=>({x,y,width,height}))(document.querySelector('canvas').getBoundingClientRect())`),
    /** What the screen shows at parts of the canvas's width, halfway down. */
    async colors(...parts){
      const clip={...await page.box(),scale:1};
      const {data}=await send('Page.captureScreenshot',{format:'png',clip});
      return evaluate(`(async()=>{
        const image=await createImageBitmap(await (await fetch('data:image/png;base64,${data}')).blob());
        const c=new OffscreenCanvas(image.width,image.height).getContext('2d');
        c.drawImage(image,0,0);
        return ${JSON.stringify(parts)}.map(part=>c.getImageData(Math.floor(image.width*part),image.height/2,1,1).data.slice(0,3).join());
      })()`);
    },
    async shows(parts,colors){
      let now;
      for(let end=Date.now()+10000;Date.now()<end;){
        now=await page.colors(...parts);
        if(now.join(' ')===colors.join(' '))return;
        await Bun.sleep(50);
      }
      expect(now).toEqual(colors);
    },
    async mouse(type,x,y,more={}){
      const at=await page.box();
      await send('Input.dispatchMouseEvent',{type,x:at.x+x,y:at.y+y,...more});
    },
    async touch(type,...points){
      const at=await page.box();
      await send('Input.dispatchTouchEvent',{type,touchPoints:points.map(([x,y],id)=>({x:at.x+x,y:at.y+y,id}))});
    },
    async close(){
      await browser.cdp.send('Target.closeTarget',{targetId});
      server.stop(true);
    },
  };
  await page.until('the canvas',`!!document.querySelector('canvas')`);
  return page;
}
const using=(name,setup,run,serve)=>async()=>{
  const page=await open(name,setup,serve);
  try{await run(page);}finally{await page.close();}
};

const GREEN='40,180,90',GREY='204,204,204';

test('the meter draws each level that the canvas passes, and nothing between them',using('meter','',async page=>{
  await page.shows([0.35,0.45],[GREEN,GREY]);
  await page.press('high');
  await page.shows([0.7,0.8],[GREEN,GREY]);
  await page.press('low');
  await page.shows([0.2,0.3],[GREEN,GREY]);
  expect(await page.evaluate(`document.querySelector('canvas').getAttribute('aria-description')`)).toBe('25 percent');
  const before=await page.evaluate('frames');
  await Bun.sleep(10000);
  expect(await page.evaluate('frames')).toBe(before);
}));

test('a surface that asks for every frame gets them, which the count at rest would show',using('probe','',async page=>{
  await page.shows([0.5],['128,0,0']);
  const before=await page.evaluate('frames');
  await page.press('busy');
  await page.until('frames',`frames>${before}+10`);
}));

test('a tap runs message=, and a pinch of a trackpad zooms',using('meter','',async page=>{
  await page.shows([0.35,0.45],[GREEN,GREY]);
  await page.mouse('mousePressed',50,20,{button:'left',clickCount:1});
  await page.mouse('mouseReleased',50,20,{button:'left',clickCount:1});
  await page.says('taps','Taps 1');
  await page.mouse('mouseWheel',50,20,{deltaX:0,deltaY:-50,modifiers:2});
  await page.says('zoom','Zoom 1.6');
  await page.shows([0.6,0.7],[GREEN,GREY]);
}));

test('a resize draws the new size',using('meter','',async page=>{
  await page.shows([0.35,0.45],[GREEN,GREY]);
  await page.send('Emulation.setDeviceMetricsOverride',{width:500,height:400,deviceScaleFactor:2,mobile:false});
  await page.until('the new size',`document.querySelector('canvas').getBoundingClientRect().width<500`);
  await page.shows([0.35,0.45],[GREEN,GREY]);
}));

test('without WebGPU error= hears why once, and the page works',using('meter',NO_GPU,async page=>{
  await page.says('failure','no WebGPU');
  expect(await page.text('failure')).toBe('This browser has no WebGPU. Show another view from error=.');
  await page.press('high');
  await page.says('level','Level 0.75');
  expect(await page.evaluate(`performance.getEntriesByType('resource').filter(({name})=>/worker|wasm/.test(name)).length`)).toBe(0);
}));

test('the mouse, the wheel, keys and focus arrive in their order',using('probe','',async page=>{
  await page.shows([0.5],['128,0,0']);
  await page.mouse('mouseMoved',10,20);
  await page.says('heard','Hover');
  await page.mouse('mousePressed',10,20,{button:'right',buttons:2,clickCount:1});
  await page.mouse('mouseMoved',30,40,{button:'right',buttons:2});
  await page.mouse('mouseReleased',30,40,{button:'right',clickCount:1});
  await page.says('heard','Up');
  await page.mouse('mouseWheel',30,40,{deltaX:0,deltaY:120});
  await page.says('heard','Wheel');
  await page.send('Input.dispatchKeyEvent',{type:'rawKeyDown',code:'KeyA',key:'a'});
  await page.says('heard','KeyA true');
  await page.evaluate(`document.activeElement.blur()`);
  await page.says('heard','KeyA false');
  expect(await page.heard()).toEqual(['args é 0.5','Hover 0 0 [10.0, 20.0]','Down 0 2 [10.0, 20.0]','Move 0 2 [30.0, 40.0]',
    'Up 0 2 [30.0, 40.0]','Wheel [0.0, 120.0] false','KeyA true','KeyA false']);
}));

test('two fingers end their contacts and pinch',using('probe','',async page=>{
  await page.shows([0.5],['128,0,0']);
  await page.touch('touchStart',[80,50]);
  await page.touch('touchStart',[80,50],[120,50]);
  await page.touch('touchMove',[60,50],[140,50]);
  await page.touch('touchMove',[20,50],[180,50]);
  await page.touch('touchEnd');
  await page.says('heard','Pinch Up');
  const heard=await page.heard(),kinds=heard.map(text=>text.split(' ').slice(0,2).join(' '));
  expect(kinds.slice(0,3)).toEqual(['args é','Down 0','Down 1']);
  expect(kinds.filter(kind=>kind.startsWith('Cancel')).sort()).toEqual(['Cancel 0','Cancel 1']);
  expect(kinds.lastIndexOf('Cancel 1')).toBeLessThan(kinds.indexOf('Pinch Down'));
  const scale=heard.filter(text=>text.startsWith('Pinch Move')).reduce((all,text)=>all*text.split(' ')[2],1);
  expect(scale).toBeGreaterThan(1.9);
  expect(kinds.at(-1)).toBe('Pinch Up');
}));

test('text comes from the system and from a font of the Contract, in its own faces',using('probe','',async page=>{
  await page.shows([0.5],['128,0,0']);
  await page.press('glyphs');
  await page.says('heard','Term');
  await page.says('count','1');
  const [mono,term]=(await page.heard()).slice(-2).map(text=>text.split('|'));
  for(const [metrics,h,emoji,space] of [mono,term]){
    expect(metrics).toMatch(/ true true$/);
    const [kind,w,height,,top,bytes,full]=h.split(' ');
    expect([kind,Number(bytes),full]).toEqual(['alpha',w*height,'true']);
    expect(Math.abs(top-height)).toBeLessThanOrEqual(1);
    const [colors,ew,eh,,,size]=emoji.split(' ');
    if(colors==='color')expect(Number(size)).toBe(ew*eh*4);
    expect(space).toBe('alpha 0 0 0 0 0 false');
  }
  // The probe asks for bold, and gets the only face, unchanged.
  const width=await page.evaluate(`(async()=>{
    await document.fonts.load('40px Term');
    const context=new OffscreenCanvas(1,1).getContext('2d');
    context.font='40px Term';
    return context.measureText('0').width.toFixed(2);
  })()`);
  expect(term[0]).toStartWith(`Term ${width} `);
  expect(mono[0]).not.toContain(width);
}));

test('a page with a policy lets the worker of its surface start',()=>{
  expect(policies.probe).toContain("; worker-src 'self';");
});

test('a timer of the browser wakes a surface that rests',using('probe','',async page=>{
  await page.shows([0.5],['128,0,0']);
  await page.press('timer');
  await page.shows([0.5],['128,255,0']);
}));

test('a message from a timer of the browser arrives while the surface rests',using('probe','',async page=>{
  await page.shows([0.5],['128,0,0']);
  await page.press('tell');
  await page.says('heard','from a timer');
}));

test.each([['fail','The probe failed.'],['panic','The probe panicked.']])('%s ends the surface and tells error= once',(id,why)=>
  using('probe','',async page=>{
    await page.shows([0.5],['128,0,0']);
    await page.press(id);
    await page.says('failure',why);
    await page.press('glyphs');
    await Bun.sleep(200);
    expect(await page.text('failures')).toBe('1');
    expect(await page.text('heard')).not.toContain('Term');
  })());

test('a lost device is asked for again, and the picture comes back',using('meter','',async page=>{
  await page.shows([0.35,0.45],[GREEN,GREY]);
  await page.evaluate(`new BroadcastChannel('lose').postMessage(1)`);
  await page.until('a second device','devices===2');
  await page.press('high');
  await page.shows([0.7,0.8],[GREEN,GREY]);
  expect(await page.text('failure')).toBe('');
}));

test('a surface waits for its size with no frame, then draws',using('probe',UNSIZED,async page=>{
  await page.until('the device','devices===1');
  await Bun.sleep(500);
  expect(await page.evaluate('frames')).toBe(0);
  expect(await page.text('failure')).toBe('');
  await page.evaluate('resize()');
  await page.shows([0.5],['128,0,0']);
}));

test('a surface that cannot start says so before it has a size',using('probe',UNSIZED,async page=>{
  await page.press('broken');
  await page.says('failure','The probe cannot start.');
  expect(await page.text('failures')).toBe('1');
}));

const HIDE=`Object.defineProperty(document,'hidden',{value:true,configurable:true});document.dispatchEvent(new Event('visibilitychange'))`;
const SHOW=`delete document.hidden;document.dispatchEvent(new Event('visibilitychange'))`;
test.each([
  ['with no height',`document.head.insertAdjacentHTML('beforeend','<style id="flat">canvas{height:0!important}</style>')`,`document.getElementById('flat').remove()`],
  ['on a hidden page',HIDE,SHOW],
])('a surface %s asks for no frame, and draws the newest argument when it is seen',(_,away,back)=>
  using('meter','',async page=>{
    await page.shows([0.35,0.45],[GREEN,GREY]);
    await page.evaluate(away);
    await Bun.sleep(300);
    const before=await page.evaluate('frames');
    for(const level of ['low','high']){
      await page.press(level);
      await Bun.sleep(200);
    }
    expect(await page.evaluate('frames')).toBe(before);
    await page.evaluate(back);
    await page.shows([0.7,0.8],[GREEN,GREY]);
  })());

test('a surface that draws nothing outlives any number of lost devices',using('probe','',async page=>{
  await page.shows([0.5],['128,0,0']);
  await page.press('still');
  for(let made=2;made<9;made++){
    await Bun.sleep(200);
    await page.evaluate(`new BroadcastChannel('lose').postMessage(1)`);
    await page.until('device '+made,`devices===${made}`);
  }
  await Bun.sleep(200);
  expect(await page.text('failure')).toBe('');
}));

test('a wheel with steps is told from a trackpad, also where reading the mode first turns pixels to lines',using('probe','',async page=>{
  await page.shows([0.5],['128,0,0']);
  const turn=async(event,heard)=>{
    await page.evaluate(`(()=>{const event=${event};document.querySelector('canvas').dispatchEvent(event);})()`);
    await page.says('heard',heard);
  };
  const pixels=down=>`new WheelEvent('wheel',{deltaY:${down},cancelable:true})`;
  await turn(pixels(100),'Wheel [0.0, 100.0] false');
  await turn(pixels(-240),'Wheel [0.0, -240.0] false');
  await turn(pixels(37),'Wheel [0.0, 37.0] true');
  await turn(`(()=>{
    let read=false,lines=false;
    return Object.defineProperties(${pixels(49)},{
      deltaMode:{get(){lines||=!read;return Number(lines);}},
      deltaY:{get(){read=true;return lines?3:49;}},
    });
  })()`,'Wheel [0.0, 48.0] false');
}));

test('an argument whose type the build does not know goes by its value',using('meter','',async page=>{
  await page.shows([0.35,0.45],[GREEN,GREY]);
  expect(await page.text('failure')).toBe('');
},html=>{
  // The options are in the page's elements and in its script.
  const untyped=html.replaceAll('[[&quot;level&quot;,&quot;number&quot;]]','[[&quot;level&quot;,&quot;&quot;]]')
    .replaceAll('[[\\"level\\",\\"number\\"]]','[[\\"level\\",\\"\\"]]');
  expect(untyped).not.toMatch(/level[^,]*,[^,]*number/);
  return untyped;
}));

test('exact dev web builds a crate beside the app again after each edit, also after a first build that failed',async()=>{
  const dir=join(tmp,'dev'),app=join(dir,'app'),crate=join(dir,'crate'),meter=join(ROOT,'apps/surface-meter');
  mkdirSync(app,{recursive:true});
  for(const file of ['app.json','app.contract'])cpSync(join(meter,file),join(app,file));
  writeFileSync(join(app,'Cargo.toml'),'[dependencies]\nmeter-view = { path = "../crate" }\n');
  cpSync(join(meter,'src'),join(crate,'src'),{recursive:true});
  writeFileSync(join(crate,'Cargo.toml'),`[workspace]\n[package]\nname = "meter-view"\nversion = "0.1.0"\nedition = "2024"\n[dependencies]\nexact-gpu-surface = { path = "${ROOT}gpu/surface" }\n`);
  const shader=join(crate,'src/bar.wgsl'),wgsl=readFileSync(shader,'utf8');
  writeFileSync(shader,wgsl+'\nfn broken(');
  const port=await freePort();
  const dev=Bun.spawn([webPublisher(process.env.EXACT_WEB_PUBLISHER),'dev','web','--port',String(port),'--no-interactive'],{cwd:app,stdin:'pipe',stdout:'ignore',stderr:'ignore'});
  const shown=async(what,signal)=>{
    for(let end=Date.now()+60000;Date.now()<end;await Bun.sleep(100)){
      const page=await fetch(`http://127.0.0.1:${port}/`).then(answer=>answer.text()).catch(()=>'');
      const found=signal(page);
      if(found)return found;
    }
    throw Error('No '+what);
  };
  try{
    await shown('refusal',page=>page.includes('bar.wgsl'));
    writeFileSync(shader,wgsl);
    let module;
    const next=page=>{
      const [found]=page.match(/worlds\/[0-9a-f]{64}/)??[];
      return found&&found!==module&&(module=found);
    };
    await shown('page after the repair',next);
    writeFileSync(shader,wgsl+'\n// Edited.\n');
    await shown('page after an edit to the WGSL',next);
    const rust=join(crate,'src/lib.rs');
    writeFileSync(rust,readFileSync(rust,'utf8').replace('0.8, 0.8, 0.8','0.7, 0.7, 0.7'));
    await shown('page after an edit to the Rust',next);
  }finally{
    dev.kill();
    await dev.exited;
  }
},240000);
