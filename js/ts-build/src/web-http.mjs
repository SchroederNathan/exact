import { __exactStoredFile as storedFile } from './__exact_storage.mjs';

const { origins, prefixes } = __EXACT_UPLOAD_GRANTS__;

function checkOrigin(url) {
  if (!['http:', 'https:'].includes(url.protocol) ||
      !origins.some(origin => url.origin === (origin === 'self' ? location.origin : origin))) {
    throw new TypeError('Grant net.fetch for ' + url.origin);
  }
}
/*rust*/
// Only a page with Rust sources gets the text between these marks. `web-rust.mjs` gives its own `send`.
export { checkOrigin };
/*rust*/
/*progress*/
// Only a page that imports `uploadProgress` gets the text between these marks.
const sending = new Set();
export function uploadProgress() {
  if (!sending.size) return;
  let loaded = 0, total = 0;
  for (const part of sending) {
    loaded += part.loaded;
    total += part.total;
  }
  return {loaded, total};
}
// `fetch` tells no progress. XMLHttpRequest does, but it would send the cookies of the page's origin.
async function counted(target, options) {
  const {method, headers, body, signal} = options, part = {loaded: 0, total: body.size};
  signal?.throwIfAborted();
  sending.add(part);
  try {
    if (target.origin === location.origin) return await globalThis.fetch(target, options);
    return await new Promise((resolve, reject) => {
      const request = new XMLHttpRequest();
      request.open(method, target);
      for (const [name, value] of headers) request.setRequestHeader(name, value);
      request.responseType = 'arraybuffer';
      request.upload.onprogress = event => { part.loaded = event.loaded; };
      // The browser's stop button aborts a request too.
      request.onerror = request.onabort = () =>
        reject(signal?.reason ?? new TypeError('Failed to send to ' + target.origin));
      request.onload = () => {
        const {status, statusText, response, responseURL} = request;
        const fields = request.getAllResponseHeaders().trim().split('\r\n').filter(Boolean)
          .map(line => [line.slice(0, line.indexOf(':')), line.slice(line.indexOf(':') + 1).trim()]);
        const empty = [204, 205, 304].includes(status);
        const reply = new Response(empty ? null : response, {status, statusText, headers: fields});
        resolve(Object.defineProperty(reply, 'url', {value: responseURL}));
      };
      const stop = () => request.abort();
      signal?.addEventListener('abort', stop);
      request.onloadend = () => signal?.removeEventListener('abort', stop);
      request.send(body);
    });
  } finally {
    sending.delete(part);
  }
}
/*progress*/
export async function fetch(url, {method = 'GET', headers, exactBodyFrom, body, exactBodyTo} = {}/*rust*/, send/*rust*/) {
  const target = new URL(url, location.href);
  checkOrigin(target);
  method = method.toUpperCase();
  if (method === 'GET' || method === 'HEAD') throw new TypeError(method + ' cannot send exactBodyFrom');
  if (body !== undefined || exactBodyTo !== undefined) {
    throw new TypeError('Use exactBodyFrom alone for a web upload');
  }
  const {path, start = 0, end} = typeof exactBodyFrom === 'string' ? {path: exactBodyFrom} : exactBodyFrom ?? {};
  for (const [name, value] of [['start', start], ['end', end]]) {
    if (value !== undefined && (!Number.isSafeInteger(value) || value < 0)) {
      throw new TypeError(`exactBodyFrom: ${name} must be a whole number of bytes`);
    }
  }
  if (end !== undefined && end < start) {
    throw new RangeError(`exactBodyFrom: start ${start} is after end ${end}`);
  }
  if (typeof path !== 'string' || !prefixes.some(prefix => path === prefix || path.startsWith(prefix + '/'))) {
    throw new TypeError('Grant fs.read for the exactBodyFrom path');
  }
  const fields = new Headers(headers);
  if (fields.has('content-length')) throw new TypeError('The browser sets Content-Length');
  const blob = /*temporary*/__exactLogin.temporary?.(path) ?? /*temporary*/await storedFile(path);
  const stop = end === undefined ? blob.size : end;
  if (stop < start || stop > blob.size) {
    throw new RangeError(`exactBodyFrom: ${path} has ${blob.size} bytes, not the bytes from ${start} to ${stop}`);
  }
  const response = await (/*rust*/send ?? /*rust*//*progress*/counted ?? /*progress*/globalThis.fetch)(target, {
    method, headers: fields, body: blob.slice(start, stop), credentials: 'omit',
    /*login*/signal: __exactLogin.signal,/*login*/
  });
  /*login*/__exactLogin.signal.throwIfAborted();/*login*/
  checkOrigin(new URL(response.url));
  return response;
}
