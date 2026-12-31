import assert from "node:assert/strict";
import test from "node:test";
import {implementation} from "./index.mjs";

const settled = () => new Promise(done => setImmediate(done));

/** A page whose recognizer and timer the test drives. `local` is what the device says of a language. */
function page({local, install = async () => true} = {}) {
  const engines = [], shown = new Set(), installed = [];
  let timer;
  class SpeechRecognition {
    calls = [];
    constructor() { engines.push(this); }
    start() { this.calls.push(this.processLocally ? "start locally" : "start"); }
    stop() { this.calls.push("stop"); }
    abort() { this.calls.push("abort"); }
    hear(...parts) { this.onresult({results: parts.map(transcript => [{transcript}])}); }
  }
  if (local) Object.assign(SpeechRecognition, {
    available: async ({processLocally}) => processLocally ? local : "available",
    install: options => { installed.push(options); return install(); },
  });
  const host = {
    SpeechRecognition,
    document: {
      hidden: false,
      addEventListener: (_, listener) => shown.add(listener),
      removeEventListener: (_, listener) => shown.delete(listener),
    },
    setTimeout: (run, ms) => { timer = {run, ms}; return timer; },
    clearTimeout: () => {},
  };
  const speech = implementation({}, host);
  return {host, speech, engines, shown, installed, timer: () => timer,
    async listen(options) {
      const started = speech.startListening({locale: "en-US", ...options});
      await settled();
      engines.at(-1).onstart();
      assert.equal(await started, true);
      return engines.at(-1);
    },
    hide() {
      host.document.hidden = true;
      for (const listener of [...shown]) listener();
      host.document.hidden = false;
    }};
}

test("Stop waits for the last words, but not for ever", async () => {
  const {speech, shown, listen, timer} = page();
  const first = await listen();
  assert.deepEqual([first.lang, first.interimResults], ["en-US", true]);
  assert.equal(await speech.startListening({locale: "en-US"}), false, "one take at a time");
  first.hear("play", " a");
  const stops = [speech.stopListening(), speech.stopListening()];
  await settled();
  first.hear("play again");
  first.onend();
  assert.deepEqual(await Promise.all(stops), ["play again", "play again"]);
  assert.equal(shown.size, 0);

  const second = await listen();
  first.hear("late");
  first.onend();
  second.hear("slower");
  const stop = speech.stopListening();
  await settled();
  assert.equal(timer().ms, 5000);
  timer().run();
  assert.equal(await stop, "slower");
  assert.equal(second.calls.at(-1), "abort");
});

// The page cancels the first Stop when the person presses Stop again.
test("a second press on Stop still gets the last words", async () => {
  const {speech, listen} = page();
  const engine = await listen(), first = new AbortController();
  engine.hear("play");
  speech.stopListening({}, {signal: first.signal});
  first.abort();
  const second = speech.stopListening();
  engine.hear("play again");
  engine.onend();
  assert.equal(await second, "play again");
});

test("a take that ended by itself keeps its words", async () => {
  const {speech, listen} = page();
  const engine = await listen();
  engine.hear("next");
  engine.onend();
  assert.equal(await speech.stopListening(), "next");
  (await listen()).onerror({error: "no-speech"});
  assert.equal(await speech.stopListening(), "");
});

test("a failed service fails Stop only when no words were heard", async () => {
  const {speech, listen} = page();
  (await listen()).onerror({error: "network"});
  await assert.rejects(speech.stopListening(), /network/);
  const engine = await listen();
  engine.hear("play");
  engine.onerror({error: "network"});
  assert.equal(await speech.stopListening(), "play");
});

test("a refusal, Stop, a cancelled call and a hidden page end a start that waits", async () => {
  const {speech, engines, shown, hide} = page();
  const cancelled = new AbortController();
  for (const end of [() => engines.at(-1).onerror({error: "not-allowed"}), () => speech.stopListening(),
    () => cancelled.abort(), hide, () => speech.destroy()]) {
    const started = speech.startListening({locale: "en-US"}, {signal: cancelled.signal});
    await settled();
    await end();
    assert.equal(await started, false);
    assert.equal(engines.at(-1).calls.at(-1), "abort");
    assert.equal(shown.size, 0);
    assert.equal(await speech.stopListening(), "");
  }
});

test("a recognizer that cannot start is an answer", async () => {
  const {speech, host, shown} = page();
  host.SpeechRecognition.prototype.start = () => { throw Error("InvalidStateError"); };
  assert.equal(await speech.startListening({locale: "en-US"}), false);
  assert.equal(shown.size, 0);
});

test("on-device recognition never falls back to a server", async () => {
  const none = page();
  assert.equal(await none.speech.speechAvailability({locale: "en-US"}), "available");
  assert.equal(await none.speech.speechAvailability({locale: "en-US", processLocally: true}), "unavailable");
  for (const {speech, engines} of [none, page({local: "unavailable"}), page({local: "downloadable", install: async () => false}),
    page({local: "downloadable", install: async () => { throw Error("network"); }})]) {
    assert.equal(await speech.startListening({locale: "en-US", processLocally: true}), false);
    assert.ok(!engines[0].calls.some(call => call.startsWith("start")));
  }

  const ready = page({local: "available"});
  assert.deepEqual((await ready.listen({processLocally: true})).calls, ["start locally"]);
  assert.deepEqual(ready.installed, []);
  const download = page({local: "downloadable"});
  assert.equal(await download.speech.speechAvailability({locale: "en-US", processLocally: true}), "downloadable");
  assert.deepEqual((await download.listen({processLocally: true})).calls, ["start locally"]);
  assert.deepEqual(download.installed, [{langs: ["en-US"], processLocally: true}]);
});

test("Stop and a hidden page end a start that waits for the language", async () => {
  for (const wait of ["answer", "download"]) for (const end of ["stop", "hide"]) {
    let answer;
    const {speech, engines, installed, hide, host} = page({local: "downloadable", install: () => new Promise(() => {})});
    if (wait === "answer") host.SpeechRecognition.available = () => new Promise(done => { answer = done; });
    const started = speech.startListening({locale: "en-US", processLocally: true});
    await settled();
    if (end === "stop") await speech.stopListening(); else hide();
    assert.equal(await Promise.race([started, settled()]), false);
    answer?.("downloadable");
    await settled();
    assert.equal(installed.length, wait === "answer" ? 0 : 1);
    assert.deepEqual(engines[0].calls, ["abort"]);
  }
});
