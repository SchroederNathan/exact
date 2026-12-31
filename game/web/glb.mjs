// What a page that takes a person's GLB files adds to its build: `glb` in page.mjs (LLP 1183.007 L6).
import assert from 'node:assert/strict';

/** The files that a page fetches with a person's first GLB. */
export const CONVERTER_FILES = ['convert.mjs', 'convert-worker.mjs', 'convert.wasm'];
/** Holds what those files take under brotli. The stable toolchain's standard library holds its panic messages. */
export function assertConverterSize(bytes, nightly) {
  const ceiling = (nightly ? 160 : 176) * 1024;
  assert(bytes <= ceiling, `the model converter is ${bytes} bytes under brotli, over ${ceiling}; fix: remove the bytes`);
}

/** The limits of `glb` in page.mjs: those of the page, and the converter's as lines of a name and a value. */
export function glbLimits(glb, file) {
  if (glb === undefined || glb === false) return;
  assert(glb === true || (glb && typeof glb === 'object' && !Array.isArray(glb)), `${file}'s glb is invalid; fix: write glb: true, or an object of limits such as { picture_side: 2048 }`);
  const { file_bytes = 64 << 20, seconds = 30, ...budget } = glb === true ? {} : glb;
  assert(Number.isSafeInteger(file_bytes) && file_bytes > 0 && file_bytes <= 0x7fffffff, `${file}'s glb.file_bytes is invalid; fix: write a whole number of bytes under 2 GiB`);
  assert(Number.isFinite(seconds) && seconds > 0 && seconds <= 3600, `${file}'s glb.seconds is invalid; fix: write a number of seconds up to 3600`);
  for (const [name, value] of Object.entries(budget)) assert(!/\s/.test(name + value), `${file}'s glb.${name} is invalid; fix: write a whole number, or 'refuse' or 'shrink' for large_pictures`);
  return { file_bytes, seconds, budget: Object.entries(budget).map(([name, value]) => `${name} ${value}\n`).join('') };
}

/** Puts the page's limits into the two scripts. */
export function converterSource(source, { file_bytes, seconds, budget }) {
  return source.replace('GLB_BYTES', () => String(file_bytes)).replace('GLB_SECONDS', () => String(seconds)).replace('GLB_LIMITS', () => JSON.stringify(budget));
}

/** The converter names its own limits, so it reads the page's before they ship. */
export async function assertConverter(bytes, { budget }, file) {
  const module = await WebAssembly.compile(bytes);
  assert.deepEqual(WebAssembly.Module.imports(module), [], 'convert.wasm has no imports');
  const { exports: wasm } = await WebAssembly.instantiate(module);
  const converter = wasm.convert_new(), text = Buffer.from(budget), at = wasm.convert_input(converter, text.length);
  new Uint8Array(wasm.memory.buffer, at, text.length).set(text);
  if (wasm.convert_limit(converter)) return;
  const why = Buffer.from(wasm.memory.buffer, wasm.convert_output(converter), wasm.convert_output_len(converter));
  assert.fail(`${file}'s glb is invalid: ${why}`);
}
