export function implementation(context, host = globalThis) {
  const Recognizer = host.SpeechRecognition ?? host.webkitSpeechRecognition;
  let take = null, words = "", failure = null;

  /** Answers as `SpeechRecognition.available()` does, also in a browser without that call. */
  async function speechAvailability({locale, processLocally}) {
    if (!Recognizer) return "unavailable";
    if (!Recognizer.available) return processLocally ? "unavailable" : "available";
    return Recognizer.available({langs: [locale], processLocally: processLocally === true});
  }

  /** Turns the microphone off at once. Whatever the browser still sends for this take is ignored. */
  function finish(ended) {
    if (!ended || take !== ended) return;
    take = null;
    host.clearTimeout(ended.limit);
    host.document.removeEventListener("visibilitychange", ended.shown);
    ended.engine.abort();
    ended.settle(false);
    ended.end();
  }

  /** Whether the browser can hear this take on the device, after a download if it needs one. */
  async function local(locale, next) {
    const options = {langs: [locale], processLocally: true};
    const answer = await speechAvailability({locale, processLocally: true});
    // A browser says `downloadable` until this site installs the language, even if the device has it.
    return answer === "available" ||
      take === next && answer.startsWith("download") && Recognizer.install(options);
  }

  return {
    speechAvailability,
    async startListening({locale, processLocally}, {signal} = {}) {
      if (take || !Recognizer) return false;
      const engine = new Recognizer(), next = take = {engine, listening: false};
      const begun = new Promise(resolve => { next.settle = resolve; });
      next.ended = new Promise(resolve => { next.end = resolve; });
      const cancel = () => finish(next);
      next.shown = () => { if (host.document.hidden) cancel(); };
      host.document.addEventListener("visibilitychange", next.shown);
      signal?.addEventListener("abort", cancel, {once: true});
      words = "";
      failure = null;
      engine.lang = locale;
      engine.interimResults = true;
      engine.onstart = () => {
        next.listening = true;
        next.settle(true);
      };
      engine.onresult = ({results}) => {
        if (take === next) words = Array.from(results, ([best]) => best.transcript).join("").trim();
      };
      engine.onerror = ({error}) => {
        if (take === next && next.listening && !words && error !== "no-speech" && error !== "aborted")
          failure = Error(`Speech recognition failed: ${error}`);
        cancel();
      };
      engine.onend = cancel;
      try {
        if (processLocally) {
          // The end of the take does not wait for the download.
          if (!await Promise.race([local(locale, next), begun])) return false;
          engine.processLocally = true;
        }
        if (take === next) engine.start();
        return await begun;
      } catch {
        // The language could not be installed, or the recognizer did not start.
        return false;
      } finally {
        signal?.removeEventListener("abort", cancel);
        if (!next.listening) cancel();
      }
    },
    async stopListening() {
      const last = take;
      if (last?.listening) {
        // The recognizer sends its last words after the microphone is off.
        last.limit ??= host.setTimeout(() => finish(last), 5000);
        last.engine.stop();
        await last.ended;
      } else finish(last);
      if (failure) throw failure;
      return words;
    },
    destroy: () => finish(take),
  };
}
