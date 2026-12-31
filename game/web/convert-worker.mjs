// Converts one GLB away from the page and the world (LLP 1183.007 L6). `convert.mjs` ends this worker.
import { tickRate } from './schema.mjs';

onmessage = async ({ data }) => {
  try {
    const response = await fetch(new URL('./convert.wasm', import.meta.url));
    if (!response.ok) throw Error(`the model converter answered ${response.status}; fix: serve convert.wasm beside host.mjs`);
    const { exports: wasm } = (await WebAssembly.instantiate(await response.arrayBuffer(), {})).instance;
    const converter = wasm.convert_new();
    // An address past 2 GiB arrives negative.
    const put = bytes => {
      const at = wasm.convert_input(converter, bytes.length) >>> 0;
      new Uint8Array(wasm.memory.buffer, at, bytes.length).set(bytes);
    };
    const answer = done => {
      const bytes = new Uint8Array(wasm.memory.buffer, wasm.convert_output(converter) >>> 0, wasm.convert_output_len(converter) >>> 0);
      if (!done) throw Error(new TextDecoder().decode(bytes));
      return bytes.slice().buffer;
    };
    put(new TextEncoder().encode(GLB_LIMITS));
    answer(wasm.convert_limit(converter));
    postMessage({ ready: true });
    put(new Uint8Array(data));
    const file = answer(wasm.convert_run(converter, tickRate));
    postMessage({ file }, [file]);
  } catch (error) {
    // The module stops without words when the browser gives it no more memory.
    const stopped = error instanceof WebAssembly.RuntimeError || error instanceof RangeError;
    postMessage({ error: stopped ? `the model converter stopped (${error.message}); fix: export a smaller model` : error.message });
  }
};
