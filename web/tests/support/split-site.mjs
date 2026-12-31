import { join } from 'node:path';
import { routeScripts } from './route-scripts.mjs';

/** Serve one published split. `/mount` is an empty page with room for two embeds. */
export function splitSite(directory, mutate) {
  const scripts = routeScripts();
  return Bun.serve({
    hostname: '127.0.0.1', port: 0,
    async fetch(req) {
      const url = new URL(req.url);
      if (url.pathname === '/index.js') return new Response(Bun.file(join(directory, 'index.js')));
      if (url.pathname === '/mount') return new Response(
        '<!doctype html><div id="a" style="width:699px"></div><div id="b" style="width:700px"></div>',
        { headers: { 'content-type': 'text/html' } });
      if (url.pathname.startsWith('/regions/')) return scripts.region(directory, url.pathname);
      const file = Bun.file(join(directory, url.pathname, 'index.html'));
      if (!await file.exists()) return new Response('', { status: 404 });
      const headers = { 'content-type': 'text/html' };
      if (url.searchParams.has('cold')) headers['content-security-policy'] = "script-src 'none'";
      const body = mutate ? scripts.edit(directory, await file.text(), mutate) : file;
      return new Response(body, { headers });
    },
  });
}
