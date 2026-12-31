// Reads pictures with the app's `IMAGE_DECODER` (LLP 1172.008.003 D3), in the worker that shows what
// `decode` gives.
import address from "./rust-decoder.wasm";
let module;
const load = () => module ??= fetch(new URL(address, import.meta.url)).then(reply => {
  if (!reply.ok) throw Error("HTTP " + reply.status + " for the decoder");
  return reply.arrayBuffer();
}).then(bytes => WebAssembly.compile(bytes)).catch(error => { module = undefined; throw error; });

export async function decode(file, box) {
  // Each picture gets an instance of its own. Memory does not shrink, and a panic can leave it damaged.
  const {exports: core} = await WebAssembly.instantiate(await load());
  const input = core.exact_input(file.length);
  new Uint8Array(core.memory.buffer, input).set(file);
  let trap;
  try { core.exact_decode(box.width, box.height); } catch (error) { trap = error; }
  const [kind, across, down, width, height, start, length] = new Uint32Array(core.memory.buffer, core.exact_answer(), 7);
  const data = new Uint8ClampedArray(core.memory.buffer, start, length);
  if (kind === 2) throw Error(new TextDecoder().decode(data));
  if (trap) throw trap;
  return kind ? {width, height, data, natural: {width: across, height: down}} : null;
}
