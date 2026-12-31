// The `video` slice of `@exact/media` on the web (LLP 1172.008.000 §3.5). It records the camera of the
// live Viewfinder with the microphone, or opens a camera when no view is active.

export const MAX_RECORDING_DURATION_MS = 10 * 60 * 1000;

const refuse = (code, message) => Object.assign(new Error(message), { code });

// Every player opens H.264 and AAC in MP4. A browser without that encoder uses its own choice.
const PORTABLE = 'video/mp4;codecs=avc1,mp4a.40.2';

/** Whether an MP4 file has a `moof` box, a movie fragment, at its top level. */
async function fragmented(blob) {
  for (let at = 0; at + 16 <= blob.size; ) {
    const head = new DataView(await blob.slice(at, at + 16).arrayBuffer());
    if (head.getUint32(4) === 0x6d6f6f66) return true;
    let size = head.getUint32(0);
    if (size === 1) size = Number(head.getBigUint64(8));
    // The last box may give no length, and a file of another format can give any.
    if (size < 8) return false;
    at += size;
  }
  return false;
}

/** One recording, from the call that starts it until its clip is collected. */
class Take {
  /** Aborted when the capture ends, or when it is cancelled before it began. */
  life = new AbortController();
  /** The tracks that this recording opened itself. */
  tracks = [];
  recorder = null;
  chunks = [];

  get over() { return this.life.signal.aborted; }

  end() {
    if (this.over) return;
    if (this.recorder) {
      const { camera, video, delivered, startedAt } = this;
      const seconds = (performance.now() - startedAt) / 1000;
      // Only some browsers count the pictures. The others tell the rate of the camera.
      const pictures = camera.stats?.deliveredFrames - delivered;
      this.output = {
        durationMs: Math.round(seconds * 1000),
        width: video.videoWidth,
        height: video.videoHeight,
        frameRate: pictures > 1 ? pictures / seconds : camera.getSettings().frameRate,
      };
      if (this.recorder.state !== 'inactive') this.recorder.stop();
    }
    this.life.abort();
    for (const track of this.tracks) track.stop();
    this.restored = this.restore?.();
  }
}

/**
 * Creates the video recorder of a session. `finders` are its mounted views, and `busy` tells whether
 * it records sound.
 */
export function createVideoMediaSession(context = {}, { finders = new Set(), busy = () => false } = {}) {
  let take = null, destroyed = false;
  /** The return of the view's mode after a start that was dropped. */
  let returning;

  /** The view that has the camera or wants it. One that is off leaves the camera to the recorder. */
  const front = () => [...finders].find((f) => f.running) ?? [...finders].find((f) => f.visible());

  async function live() {
    const finder = front();
    const video = await finder?.open();
    if (!video?.srcObject) throw refuse('CameraUnavailable', 'The camera is off.');
    return finder;
  }

  async function open(mine, { facingMode, width, height, frameRate, maxDuration }) {
    const { signal } = mine.life, end = () => mine.end();
    if (!navigator.mediaDevices?.getUserMedia || !globalThis.MediaRecorder) {
      throw refuse('Unavailable', isSecureContext ? 'This browser cannot record video.' : 'Open this page over HTTPS to record.');
    }
    const ask = async (wish) => {
      const stream = await navigator.mediaDevices.getUserMedia(wish);
      if (mine.over) for (const track of stream.getTracks()) track.stop();
      signal.throwIfAborted();
      mine.tracks.push(...stream.getTracks());
      return stream;
    };
    // An option that the app leaves out is null.
    facingMode ??= 'user';
    frameRate ??= 30;
    width ??= height ? height * 4 / 3 : 640;
    height ??= width * 3 / 4;
    // Each is a wish. `none` asks for a size of the camera itself and not for a part of its picture.
    const wish = { width, height, frameRate, resizeMode: 'none' };
    let sound;
    if (front()) {
      await live();
      sound = await ask({ audio: true });
      // Until then `getConstraints` answers with the mode of the dropped recording.
      await returning;
      // The view can turn to another camera while the browser asks for the microphone.
      const finder = await live();
      signal.throwIfAborted();
      mine.video = finder.video;
      [mine.camera] = finder.video.srcObject.getVideoTracks();
      const run = finder.run;
      run.signal.addEventListener('abort', end, { signal });
      // A camera that cannot change while it runs keeps its mode.
      const change = () => mine.camera.applyConstraints(wish).catch(() => {});
      /*rate{*/
      run.recording = true;
      mine.restore = () => {
        run.recording = false;
        return run.updateRate(true);
      };
      run.pending = run.pending.then(() => signal.aborted ? undefined : change());
      await run.pending;
      /*}else{*/
      const before = mine.camera.getConstraints();
      mine.restore = async () => {
        await mine.camera.applyConstraints(before).catch(() => {});
        /*reports{*/
        if (!run.signal.aborted) run.report();
        /*}else{*//*}reports*/
      };
      await change();
      /*}rate*/
      /*reports{*/
      if (!signal.aborted) run.report();
      /*}else{*//*}reports*/
    } else {
      sound = await ask({ audio: true, video: { facingMode, ...wish } });
      [mine.camera] = sound.getVideoTracks();
      const video = (mine.video = document.createElement('video'));
      video.muted = video.playsInline = true;
      video.srcObject = sound;
      await video.play();
    }
    signal.throwIfAborted();
    const { camera } = mine;
    [mine.microphone] = sound.getAudioTracks();
    const settings = camera.getSettings();
    const bits = settings.width * settings.height * (settings.frameRate ?? 30) * 0.15;
    const recorder = new MediaRecorder(new MediaStream([camera, mine.microphone]), {
      ...(MediaRecorder.isTypeSupported(PORTABLE) && { mimeType: PORTABLE }),
      // Browsers use one rate for every size. This is the rate of the Android recorder.
      ...(bits && { videoBitsPerSecond: Math.min(1e8, Math.round(bits)) }),
    });
    recorder.ondataavailable = ({ data }) => mine.chunks.push(data);
    mine.stopped = new Promise((done) => { recorder.onstop = done; });
    // The browser ends a recording that fails, and what it wrote until then stays.
    recorder.addEventListener('stop', end);
    for (const track of [camera, mine.microphone]) track.addEventListener('ended', end, { signal });
    document.addEventListener('visibilitychange', () => { if (document.hidden) end(); }, { signal });
    mine.delivered = camera.stats?.deliveredFrames;
    // A part each second, so that a long recording does not wait in memory.
    recorder.start(1000);
    mine.startedAt = performance.now();
    mine.recorder = recorder;
    const timer = setTimeout(end, Math.min(maxDuration ?? Infinity, MAX_RECORDING_DURATION_MS));
    signal.addEventListener('abort', () => clearTimeout(timer));
  }

  function ensureAlive() {
    if (destroyed) throw refuse('SESSION_DESTROYED', 'The media session has ended.');
  }

  /** The recording that has started, or none. */
  function current() {
    ensureAlive();
    if (!take?.recorder || take.collected) throw refuse('NotRecording', 'Start a video recording first.');
    return take;
  }

  return {
    recording: () => take !== null,

    async startVideoRecording(options = {}, signal) {
      ensureAlive();
      if (take || busy()) throw refuse('AlreadyRecording', 'Stop the current recording first.');
      if (document.hidden) throw refuse('FOREGROUND_REQUIRED', 'Start a recording while the page is on screen.');
      const mine = (take = new Take());
      const drop = () => {
        mine.end();
        returning = mine.restored;
        if (take === mine) take = null;
      };
      // The next press replaces this call and starts again at once.
      signal?.addEventListener('abort', drop);
      try {
        await Promise.race([
          open(mine, options),
          new Promise((_, reject) => mine.life.signal.addEventListener('abort', () => {
            if (!mine.recorder) reject(refuse('Cancelled', 'The recording was stopped before it began.'));
          })),
        ]);
        signal?.throwIfAborted();
      } catch (error) {
        drop();
        // A `DOMException` has a number as its `code`.
        if (typeof error.code === 'string') throw error;
        if (error.name === 'NotAllowedError') {
          throw refuse('PermissionDenied', 'Allow the camera and the microphone for this page in the browser.');
        }
        throw refuse('Unavailable', `The camera or the microphone did not start: ${error.message}`);
      } finally {
        signal?.removeEventListener('abort', drop);
      }
    },

    async setVideoRecordingMuted({ muted }) {
      // As on iOS, mute cancels a recording that has not begun.
      if (muted && !take?.recorder) take?.end();
      const mine = current();
      if (mine.over) throw refuse('NotRecording', 'The recording has ended.');
      mine.microphone.enabled = !muted;
    },

    async stopVideoRecording() {
      if (!take?.recorder) take?.end();
      const mine = current();
      mine.collected = true;
      try {
        mine.end();
        await mine.stopped;
        await mine.restored;
        ensureAlive();
        const blob = new Blob(mine.chunks, { type: mine.recorder.mimeType });
        if (!blob.size) throw refuse('RecordingFailed', 'The browser recorded no picture.');
        const fragmentedMp4 = await fragmented(blob);
        ensureAlive();
        return { ...mine.output, fragmentedMp4, size: blob.size, path: context.temporaryFile(blob) };
      } finally {
        take = null;
      }
    },

    destroy() {
      destroyed = true;
      take?.end();
    },
  };
}

/** Web host module-loader entrypoint (`host/web-js/modules.js`). */
export function implementation(context = {}) {
  return createVideoMediaSession(context);
}
