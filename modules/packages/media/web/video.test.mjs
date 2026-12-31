import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {extname, join} from 'node:path';
import {suiteBrowser} from '../../../../tools/browser/launch.mjs';
import {webContentType} from '../../../../web/serve/serve.mjs';
import {policyOf} from '../../../../web/tests/route-loading/publication-host.mjs';
import {webPublisher} from '../../../../web/tests/support/browser.mjs';

const cli = webPublisher(process.env.EXACT_WEB_PUBLISHER);
// The cameras and microphones of the browsers themselves: a moving picture and a tone.
const engines = {
  chromium: {args: ['--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream']},
  firefox: {firefoxUserPrefs: {
    'media.navigator.streams.fake': true, 'media.navigator.permission.disabled': true, 'media.autoplay.default': 0,
  }},
};
const manifest = {
  app: {id: 'dev.exact.coach', name: 'Coach'}, packages: ['@exact/media'], grants: ['media.camera', 'media.microphone'],
};
const recorder = (names, view, more = '') => `use ${names}startVideoRecording, stopVideoRecording, setVideoRecordingMuted, RecordingOutput from "@exact/media"

component App:
  state open = false
  state front = false
  state on = true
  mutation started as shape unit
  mutation clip as shape RecordingOutput
${more}
  action begin:
    send started = startVideoRecording(width=1280, height=720)
  action timed:
    send started = startVideoRecording(maxDuration=1000)
  action mute:
    setVideoRecordingMuted(muted=true)
  action unmute:
    setVideoRecordingMuted(muted=false)
  action finish:
    send clip = stopVideoRecording()
  action toggle:
    open = !open
  action turn:
    front = !front
  action rest:
    on = !on
  view:
    column:
${view}
      button "Record" press=begin
      button "Timed" press=timed
      button "Mute" press=mute
      button "Unmute" press=unmute
      button "Stop" press=finish
      button "Toggle" press=toggle
      button "Turn" press=turn
      button "Rest" press=rest
      text (match started { case Ok(_) => "recording", case Failed(e) => e.code, case Pending => "asking", case Idle => "idle" }) testId="started"
      text (failure(clip)?.code ?? "") testId="code"
      match clip:
        case some(take):
          text \`\${take.width ?? 0} \${take.height ?? 0} \${take.frameRate ?? 0} \${take.durationMs} \${take.size ?? 0}\` testId="take"
          text (take.fragmentedMp4 ? "fragmented" : "whole") testId="kind"
          video take.path ?? "" controls=true width=320 height=180 testId="clip"
        case none:
          text "No clip yet"
`;
const preview = `      box position="relative" width=320 height=320:
        if open:
          camera-view active=on facingMode=(front ? "user" : "environment") width="100%" height="100%" testId="finder"
        box position="absolute" inset="20% 10%" background-color="#ff00ff"`;
const sources = {
  reports: recorder('Viewfinder as camera-view, CameraReport, ',
    preview.replace('active=on', 'active=on settingschange=describe') + '\n      text `Reported ${fps}`',
    `  state fps = 0
  action describe(info: CameraReport):
    fps = info.settings.frameRate ?? 0`)
    .replace('width=1280, height=720', 'width=1920, height=1080, frameRate=5'),
  rated: recorder('Viewfinder as camera-view, ', preview.replace('active=on', 'active=on frameRate=rate zoom=zoom') +
    `
      button "Slower" press=slower
      button "Reset" press=reset
      button "Invalid" press=invalid
      button "Zoom" press=closer
      text \`Rate \${rate}\``,
    `  state rate = 10
  state zoom = 1
  action closer:
    zoom = 2
  action slower:
    rate = 5
  action reset:
    rate = 10
  action invalid:
    rate = 0.5`),
  coach: recorder('Viewfinder as camera-view, ', preview),
  plain: recorder('', ''),
  booth: recorder('startAudioRecording, stopAudioRecording, ', '      button "Voice" press=voice\n      button "Quiet" press=quiet\n      text (failure(note)?.code ?? "") testId="note"\n      match sound:\n        case some(take):\n          audio take.path ?? "" testId="sound"\n        case none:\n          text "No sound yet"',
    `  mutation note as shape unit
  mutation sound as shape RecordingOutput
  action voice:
    send note = startAudioRecording()
  action quiet:
    send sound = stopAudioRecording()`),
  note: `use startAudioRecording, stopAudioRecording, RecordingOutput from "@exact/media"

component App:
  mutation sound as shape RecordingOutput
  action voice:
    startAudioRecording()
  action quiet:
    send sound = stopAudioRecording()
  view:
    column:
      button "Voice" press=voice
      button "Quiet" press=quiet
      match sound:
        case some(take):
          audio take.path ?? "" testId="sound"
        case none:
          text "No sound yet"
`,
};

let work;
const servers = {};
beforeAll(() => {
  work = mkdtempSync(join(tmpdir(), 'exact-video-'));
  for (const [name, text] of Object.entries(sources)) {
    publish(name, text);
    servers[name] = Bun.serve({
      hostname: '127.0.0.1', port: 0,
      async fetch(request) {
        const {pathname} = new URL(request.url), path = pathname === '/' ? '/index.html' : pathname;
        const file = Bun.file(join(work, name + '-site', path));
        if (!await file.exists()) return new Response('', {status: 404});
        const headers = {'content-type': webContentType(path)};
        if (extname(path) === '.html') headers['content-security-policy'] = policyOf(await file.text());
        return new Response(file, {headers});
      },
    });
  }
}, 120000);
afterAll(() => {
  for (const server of Object.values(servers)) server.stop(true);
  rmSync(work, {recursive: true, force: true});
});

function publish(name, text) {
  const app = join(work, name);
  mkdirSync(app, {recursive: true});
  writeFileSync(join(app, 'app.json'), JSON.stringify(manifest));
  writeFileSync(join(app, 'app.contract'), text);
  const built = Bun.spawnSync([cli, '--static-web', 'build', app, '--out', app + '-site', '--json']);
  expect(built.exitCode, built.stdout.toString().slice(0, 1200)).toBe(0);
}

const scripts = name => [...new Bun.Glob('exact-pkg/media/*/*.mjs').scanSync(join(work, name + '-site'))]
  .map(path => path.split('/').pop()).sort();

/** Keeps the streams that the page opens. `hold` leaves the next question open until `answer`. */
function watch() {
  const {getUserMedia} = MediaDevices.prototype, media = globalThis.media = {asks: [], tracks: []};
  MediaDevices.prototype.getUserMedia = async function (wish) {
    media.asks.push(wish);
    if (media.hold) await new Promise(done => { media.answer = done; });
    if (media.refuse && wish.audio) throw new DOMException('Refused', 'NotAllowedError');
    const stream = await getUserMedia.call(this, wish);
    media.tracks.push(...stream.getTracks());
    return stream;
  };
}

async function open(name, engine = 'chromium') {
  const page = await (await suiteBrowser(engine, engines[engine])).newPage({viewport: {width: 700, height: 900}});
  page.setDefaultTimeout(6000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.addInitScript(watch);
  await page.goto(servers[name].url.href);
  const press = name => page.getByRole('button', {name, exact: true}).click();
  const says = (id, text) => page.getByTestId(id).getByText(text, {exact: true}).waitFor();
  return {
    page, errors, press, says,
    /** The live tracks of a kind. The preview keeps its camera, and a recording its microphone. */
    live: (kind, count) => page.waitForFunction(([kind, count]) =>
      media.tracks.filter(track => track.kind === kind && track.readyState === 'live').length === count, [kind, count]),
    preview: size => page.waitForFunction(size => {
      const video = document.querySelector('[data-testid=finder] video');
      return video?.srcObject && !video.paused && video.videoWidth === size;
    }, size),
    async record(button = 'Record') {
      await press(button);
      await says('started', 'recording');
    },
    async stop() {
      const last = await page.evaluate(() => document.querySelector('[data-testid=clip]')?.src ?? '');
      await press('Stop');
      // The page shows the last clip until this one is finished.
      await page.waitForFunction(last => (document.querySelector('[data-testid=clip]')?.src ?? last) !== last, last);
      const [width, height, frameRate, durationMs, size] = (await page.getByTestId('take').textContent()).split(' ').map(Number);
      return {width, height, frameRate, durationMs, size};
    },
    /** Plays the clip in the app's own `video` to its end and reads its pictures and its sound. */
    play: () => page.evaluate(async () => {
      const video = document.querySelector('[data-testid=clip]');
      const canvas = document.createElement('canvas').getContext('2d', {willReadFrequently: true});
      const pictures = new Set();
      let overlay = 0;
      const look = () => {
        canvas.canvas.width = 64, canvas.canvas.height = 36;
        canvas.drawImage(video, 0, 0, 64, 36);
        const {data} = canvas.getImageData(0, 0, 64, 36);
        for (let i = 0; i < data.length; i += 4) if (data[i] > 200 && data[i + 1] < 60 && data[i + 2] > 200) overlay++;
        pictures.add(data.join());
        video.requestVideoFrameCallback(look);
      };
      video.requestVideoFrameCallback(look);
      video.muted = true;
      await video.play();
      await new Promise(done => { video.onended = done; });
      const bytes = await (await fetch(video.src)).arrayBuffer().catch(() => null) ?? await new Promise(done => {
        const request = new XMLHttpRequest();
        request.open('GET', video.src);
        request.responseType = 'arraybuffer';
        request.onload = () => done(request.response);
        request.send();
      });
      const size = bytes.byteLength;
      const sound = await new AudioContext().decodeAudioData(bytes), samples = sound.getChannelData(0);
      const peak = samples.reduce((peak, sample) => Math.max(peak, Math.abs(sample)), 0);
      // The level of the last second, after the press on Mute.
      const last = samples.slice(-sound.sampleRate).reduce((peak, sample) => Math.max(peak, Math.abs(sample)), 0);
      return {last, width: video.videoWidth, height: video.videoHeight, seconds: video.currentTime, pictures: pictures.size,
        overlay, size, sound: sound.duration, peak};
    }),
  };
}

test.each(Object.keys(engines))('%s: a clip of the live view has its picture and sound, and the view stays on', async engine => {
  const {page, press, says, live, preview, record, stop, play, errors} = await open('coach', engine);
  try {
    await press('Toggle');
    await preview(1920);
    await record();
    await live('audio', 1);
    // The fake camera of Firefox has one size.
    const [width, height] = engine === 'firefox' ? [1920, 1080] : [1280, 720];
    await preview(width);
    // The second start fails, and the first recording goes on.
    await press('Timed');
    await says('started', 'AlreadyRecording');
    await Bun.sleep(2000);
    const take = await stop();
    await live('audio', 0);
    await live('video', 1);
    await preview(1920);
    const clip = await play();
    expect([take.width, take.height, take.size]).toEqual([width, height, clip.size]);
    expect([clip.width, clip.height, clip.overlay]).toEqual([width, height, 0]);
    expect(take.durationMs).toBeGreaterThanOrEqual(2000);
    expect(Math.abs(clip.seconds * 1000 - take.durationMs)).toBeLessThan(300);
    expect(Math.abs(clip.sound * 1000 - take.durationMs)).toBeLessThan(300);
    expect(clip.pictures).toBeGreaterThan(10);
    expect(clip.peak).toBeGreaterThan(0.05);
    expect(take.frameRate).toBeGreaterThan(5);
    expect(await page.evaluate(() => media.asks.length)).toBe(2);
    expect(errors).toEqual([]);
  } finally { await page.close(); }
}, 60000);

test('a rate outside the preview range leaves the camera unconstrained', async () => {
  const {page, press, preview} = await open('rated');
  try {
    await press('Invalid');
    await press('Toggle');
    await preview(1920);
    expect(await page.evaluate(() => media.asks[0].video.frameRate)).toBeUndefined();
  } finally { await page.close(); }
}, 30000);

test('a slow preview change cannot overtake the latest preference', async () => {
  const {page, press, preview} = await open('rated');
  try {
    await press('Toggle');
    await preview(1920);
    await page.evaluate(() => {
      const track = media.tracks[0], apply = track.applyConstraints.bind(track);
      media.rates = [];
      track.applyConstraints = async wish => {
        media.rates.push(wish.frameRate);
        if (wish.frameRate === 5) await new Promise(done => { media.release = done; });
        await apply(wish);
      };
    });
    await press('Slower');
    await page.waitForFunction(() => media.release);
    await press('Reset');
    await page.getByText('Rate 10').waitFor();
    expect(await page.evaluate(() => media.rates)).toEqual([5]);
    await page.evaluate(() => media.release());
    await page.waitForFunction(() => media.rates.length === 2 && media.tracks[0].getSettings().frameRate === 10);
  } finally { await page.close(); }
}, 30000);

test('a refused rate can be retried on the next preview update', async () => {
  const {page, press, preview} = await open('rated');
  try {
    await press('Toggle');
    await preview(1920);
    await page.evaluate(() => {
      const track = media.tracks[0];
      track.applyConstraints = async () => {
        delete track.applyConstraints;
        media.refused = true;
        throw new DOMException('Busy', 'NotReadableError');
      };
    });
    await press('Slower');
    await page.waitForFunction(() => media.refused);
    await press('Zoom');
    await page.waitForFunction(() => media.tracks[0].getSettings().frameRate === 5);
  } finally { await page.close(); }
}, 30000);

test('a recorder changing only the rate updates a report without a preview preference', async () => {
  const {page, press, preview, record, stop} = await open('reports');
  try {
    await press('Toggle');
    await preview(1920);
    const initial = await page.evaluate(() => media.tracks[0].getSettings().frameRate);
    await page.getByText(`Reported ${initial}`).waitFor();
    await record();
    expect(await page.evaluate(() => media.tracks[0].getSettings().frameRate)).toBe(5);
    await page.getByText('Reported 5').waitFor();
    await page.locator('[data-testid=finder] video').evaluate(async video => {
      for (let i = 0; i < 3; i++) await new Promise(done => video.requestVideoFrameCallback(() => done()));
    });
    await stop();
    await page.getByText(`Reported ${initial}`).waitFor();
  } finally { await page.close(); }
}, 30000);

test('a live rate change waits for the recorder to release the camera', async () => {
  const {page, press, preview, record, stop} = await open('rated');
  try {
    await press('Toggle');
    await preview(1920);
    const rate = () => page.evaluate(() => media.tracks[0].getSettings().frameRate);
    expect(await rate()).toBe(10);
    await record();
    const recording = await rate();
    expect(recording).toBeGreaterThan(5);
    await press('Slower');
    await page.getByText('Rate 5').waitFor();
    await page.locator('[data-testid=finder] video').evaluate(video =>
      new Promise(done => video.requestVideoFrameCallback(() => done())));
    expect(await rate()).toBe(recording);
    await stop();
    await preview(1920);
    expect(await rate()).toBe(5);
  } finally { await page.close(); }
}, 30000);

test('a recording ends by itself after maxDuration and waits to be collected', async () => {
  const {page, press, says, live, preview, record, stop, play} = await open('coach');
  try {
    await press('Toggle');
    await preview(1920);
    await record('Timed');
    await live('audio', 1);
    await live('audio', 0);
    await preview(1920);
    await press('Record');
    await says('started', 'AlreadyRecording');
    const take = await stop(), clip = await play();
    expect(Math.abs(take.durationMs - 1000)).toBeLessThan(200);
    expect(Math.abs(clip.sound - 1)).toBeLessThan(0.3);
    await press('Stop');
    await says('code', 'NotRecording');
    // The next recording starts once the clip is collected.
    await record();
  } finally { await page.close(); }
}, 30000);

test.each([
  ['closing the view', 'Toggle', 0], ['turning the camera', 'Turn', 1], ['losing the camera', null, 0],
])('%s ends the recording and keeps what it has', async (_, button, cameras) => {
  const {page, press, live, preview, record, stop, play} = await open('coach');
  try {
    await press('Toggle');
    await preview(1920);
    await record();
    await Bun.sleep(1000);
    if (button) await press(button);
    else await page.evaluate(() => {
      const camera = media.tracks.find(track => track.kind === 'video');
      camera.stop();
      camera.dispatchEvent(new Event('ended'));
    });
    await live('audio', 0);
    await live('video', cameras);
    const take = await stop(), clip = await play();
    expect([take.width, take.height, clip.width, clip.height]).toEqual([1280, 720, 1280, 720]);
    expect(clip.sound).toBeGreaterThan(0.7);
  } finally { await page.close(); }
}, 30000);

test('without a view the recorder opens the front camera, mute silences the clip and every track stops', async () => {
  const {page, press, live, record, stop, play} = await open('plain');
  try {
    // The tone of the fake microphone comes once a second. Mute holds from the start of the clip.
    await record();
    await press('Mute');
    await page.waitForFunction(() => media.tracks.find(track => track.kind === 'audio').enabled === false);
    await Bun.sleep(1500);
    await stop();
    await live('audio', 0);
    await live('video', 0);
    const muted = await play();
    expect([muted.width, muted.height]).toEqual([1280, 720]);
    expect(muted.pictures).toBeGreaterThan(5);
    expect(await page.evaluate(() => media.asks.map(wish => [wish.audio, wish.video.facingMode]))).toEqual([[true, 'user']]);
    await record();
    await Bun.sleep(1500);
    await stop();
    const heard = await play();
    expect(heard.peak).toBeGreaterThan(0.05);
    expect(muted.last).toBeLessThan(1e-6);
    await record();
    await press('Mute');
    await page.waitForFunction(() => !media.tracks.at(-2).enabled || !media.tracks.at(-1).enabled);
    await press('Unmute');
    await page.waitForFunction(() => media.tracks.at(-2).enabled && media.tracks.at(-1).enabled);
    await Bun.sleep(1500);
    await stop();
    expect((await play()).last).toBeGreaterThan(0.05);
    // A page that nobody sees records nothing.
    await record();
    await page.evaluate(() => {
      Object.defineProperty(document, 'hidden', {get: () => true});
      document.dispatchEvent(new Event('visibilitychange'));
    });
    await live('video', 0);
    await live('audio', 0);
  } finally { await page.close(); }
}, 30000);

test('a refusal and a stop during the question leave nothing open', async () => {
  const {page, press, says, live, preview, record} = await open('coach');
  try {
    await press('Toggle');
    await preview(1920);
    await page.evaluate(() => { media.refuse = true; });
    await press('Record');
    await says('started', 'PermissionDenied');
    await preview(1920);
    await page.evaluate(() => { media.refuse = false; media.hold = true; });
    await press('Record');
    await page.waitForFunction(() => media.answer);
    await press('Stop');
    await says('started', 'Cancelled');
    await says('code', 'NotRecording');
    await page.evaluate(() => { media.hold = false; media.answer(); });
    await page.waitForFunction(() => media.tracks.length === 2);
    await live('audio', 0);
    await live('video', 1);
    // Mute during the question stops the start too.
    await page.evaluate(() => { media.hold = true; media.answer = null; });
    await press('Record');
    await page.waitForFunction(() => media.answer);
    await press('Mute');
    await says('started', 'Cancelled');
    await page.evaluate(() => { media.hold = false; media.answer(); });
    await page.waitForFunction(() => media.tracks.length === 3);
    await live('audio', 0);
    await record();
  } finally { await page.close(); }
}, 30000);

test('a camera that keeps its mode records at the size of the view', async () => {
  const {page, press, live, preview, record, stop} = await open('coach');
  try {
    await press('Toggle');
    await preview(1920);
    await page.evaluate(() => {
      MediaStreamTrack.prototype.applyConstraints = async () => { throw new DOMException('Refused', 'OverconstrainedError'); };
    });
    await record();
    await Bun.sleep(500);
    const take = await stop();
    expect([take.width, take.height]).toEqual([1920, 1080]);
    await live('audio', 0);
  } finally { await page.close(); }
}, 30000);

test('a view that is off leaves the camera to the recorder', async () => {
  const {page, press, live, preview, record, stop} = await open('coach');
  try {
    await press('Toggle');
    await preview(1920);
    await press('Rest');
    await live('video', 0);
    await record();
    await live('video', 1);
    await Bun.sleep(500);
    const take = await stop();
    expect([take.width, take.height]).toEqual([1280, 720]);
    await live('video', 0);
    await live('audio', 0);
  } finally { await page.close(); }
}, 30000);

test('a start during the return of the preview\'s mode does not take over the mode of the recording', async () => {
  const {page, press, says, preview, record, stop} = await open('coach');
  try {
    await press('Toggle');
    await preview(1920);
    // Each change of the camera waits for its turn, as a slow camera makes it wait.
    await page.evaluate(() => {
      const {applyConstraints} = MediaStreamTrack.prototype;
      media.turns = [];
      MediaStreamTrack.prototype.applyConstraints = async function (wish) {
        if (!media.free) await new Promise(done => media.turns.push(done));
        return applyConstraints.call(this, wish);
      };
    });
    await press('Record');
    await page.waitForFunction(() => media.turns.length === 1);
    await press('Stop');
    await says('started', 'Cancelled');
    await page.waitForFunction(() => media.turns.length === 2);
    await page.evaluate(() => media.turns[0]());
    await page.waitForFunction(() => media.tracks[0].getConstraints().width === 1280);
    await press('Record');
    await page.waitForFunction(() => media.tracks.length === 3);
    await page.evaluate(() => {
      media.free = true;
      for (const turn of media.turns) turn();
    });
    await says('started', 'recording');
    await Bun.sleep(500);
    expect((await stop()).width).toBe(1280);
    await preview(1920);
  } finally { await page.close(); }
}, 30000);

const box = (size, type) => [0, 0, 0, size, ...new TextEncoder().encode(type), 0, 0, 0, 0, 0, 0, 0, 0];
test.each([
  ['a file whose boxes have no length', 'whole', [0, 0, 0, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0]],
  ['an MP4 file in fragments', 'fragmented', [...box(16, 'ftyp'), ...box(16, 'moof')]],
])('%s is collected as %s', async (_, kind, bytes) => {
  const {page, says, record, stop} = await open('plain');
  try {
    await page.evaluate(bytes => {
      const file = new Blob([new Uint8Array(bytes)]);
      globalThis.MediaRecorder = class extends MediaRecorder {
        set ondataavailable(take) { super.ondataavailable = () => take({data: file}); }
      };
    }, bytes);
    await record();
    expect((await stop()).size % bytes.length).toBe(0);
    await says('kind', kind);
  } finally { await page.close(); }
}, 30000);

test('an app without pictures plays its voice note', async () => {
  const {page, press, live} = await open('note');
  try {
    await press('Voice');
    await live('audio', 1);
    await Bun.sleep(500);
    await press('Quiet');
    await page.waitForFunction(() => document.querySelector('[data-testid=sound]')?.readyState > 0);
    await live('audio', 0);
  } finally { await page.close(); }
}, 30000);

test('one recording runs at a time, with or without pictures', async () => {
  const {page, press, says, live, record} = await open('booth');
  try {
    await press('Voice');
    await live('audio', 1);
    await press('Record');
    await says('started', 'AlreadyRecording');
    await Bun.sleep(500);
    await press('Quiet');
    await live('audio', 0);
    // The page's own player opens the voice note.
    await page.waitForFunction(() => document.querySelector('[data-testid=sound]')?.readyState > 0);
    await record();
    await press('Voice');
    await says('note', 'AlreadyRecording');
    await live('audio', 1);
    await live('video', 1);
  } finally { await page.close(); }
}, 30000);

test('a page loads the recorder only when it records video, and nothing else of the package', () => {
  const photo = sources.coach.replace(/startVideo.*Output/, 'takePhoto')
    .replace(/  mutation[^]*?  action toggle/, '  mutation shot as shape string\n  action snap:\n    send shot = takePhoto()\n  action toggle')
    .replace(/      button "Record"[^]*?"Stop".*\n/, '      button "Snap" press=snap\n')
    .replace(/      text \(match started[^]*/, '      text (shot ?? "")\n');
  publish('photo', photo);
  expect(scripts('photo')).toEqual(['camera.mjs', 'viewfinder.mjs']);
  expect(scripts('coach')).toEqual(['camera.mjs', 'media.mjs', 'video.mjs', 'viewfinder.mjs']);
  expect(scripts('plain')).toEqual(['video.mjs']);
  expect(scripts('booth')).toEqual(['audio.mjs', 'media.mjs', 'video.mjs']);
  // Only a player shows a clip, so an image of the same page has no code for one.
  publish('poses', sources.plain.replace('      match clip:', '      image (front ? "/front.png" : "/back.png") alt="Pose"\n      match clip:'));
  const read = name => ['index.html', 'exact-modules.*.mjs', 'exact-pkg/media/*/*.mjs']
    .flatMap(files => [...new Bun.Glob(files).scanSync(join(work, name + '-site'))])
    .map(path => readFileSync(join(work, name + '-site', path), 'utf8')).join('');
  expect(read('coach')).toMatch(/_picked/);
  expect(read('poses').match(/_picked\?\.get\(s\)/g)).toHaveLength(1);
  expect(read('photo')).not.toMatch(/_picked|new MediaRecorder|VideoRecording/);
});
