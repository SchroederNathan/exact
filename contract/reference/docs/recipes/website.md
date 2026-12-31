# Recipe: a website

[The site starter](../patterns/site/app.contract) (`contract vocab site`) shows a tested
multi-page site: a list built ahead, a page per item rendered per request, and an API's
origin as a setting. See also `web/AUTHORING.md`.

## Which policy fits which data

A route's `render` says when its page is made:

| Policy | Made | Fits |
|---|---|---|
| `render=build` | by `exact --static-web build` / `exact build web` | what the build has: docs, a landing page, `data` + `pages=` |
| `render=request` | per request (HTML shell for parameterized routes) | a live API's data, at each visit |
| `render=cached` | cached per request (60 s) | an API's answer every reader may share for a while |
| `render=client`, the default | in the browser, after its script | one reader's own, behind a sign-in |

The starter's planet page is `render=request`: its figures are a live API's, and a static build
makes a parameterized route's pages at build time only from a `pages=` list.

## Serving

`exact --static-web build . --out dist` (or `exact build web --out dist`) writes the site to
`dist/`. `exact build web --plan` reports source errors without writing the site, and
`exact dev` serves it locally on loopback with live reload. From a checkout,
either command with `--json > dist.json` followed by
`bun web/serve/serve.mjs --publication dist` serves the built publication with its recorded
per-document Content Security Policy (see `web/AUTHORING.md`). Add
`--page-data https://example.com`, with the origin visitors open, to send the JSON a page asks for
first in the page itself, where that JSON is the same for every visitor who isn't signed in. Configure static hosts to serve
`404.html` with HTTP status 404 for unknown paths. An address with a parameter, such as `/entries/one`,
also needs a rewrite to the document that `routes.json` names for its pattern. A plain file server
such as `python3 -m http.server` answers it with 404. See
[routes with parameters](https://github.com/expo/exact/blob/main/web/AUTHORING.md#routes-with-parameters).

## The markup

Each tag is the HTML element it names, so the landmarks and roles are the browser's: `main`,
`nav aria-label`, a `header` and `footer` beside `main` (banner, contentinfo), `section
aria-labelledby` (a region), `h1`–`h6`, `table` with `caption`, `th scope` and `aria-sort`,
`dl`, `select`, `input type="search"`, `link href` (an `a`), `image "src" alt=""` (an
`img`). Use `list` for links or cards: it supplies the item roles and keeps each link's
role. A field's label is a `text id=` the field names with `aria-labelledby`.
For an inline link in a `text` paragraph, put `href` on the `text` run.
Inspect the built HTML directly under `dist/`.

For verification, feeds, analytics and JSON-LD, put one tag per entry in
`app.json` under `host.web.head`. Every web page gets the entries in order.
Use `{"meta":{"name":"google-site-verification","content":"abc"}}` for verification.
Give a JSON-LD script its object as `text`. For analytics requests, add the receiving
origin to `host.web.csp.connect-src`. On server-driven screens, omit `host.web.csp`
and keep only metadata, discovery links and scripts from `assets/` files in `host.web.head`.
See [the complete example](../../APP-JSON.md#add-tags-to-every-page).
To count `utm_source` and the like, send
`performance.getEntriesByType("navigation")[0].name` as the address of the first page view.
`location` loses such parameters when the page's router starts.

## A setting

An API's origin is read at build:

```text
app.json  "env": ["API_BASE_URL"]
app.ts    export const API = import.meta.env.API_BASE_URL;
          export const grants = `net.fetch ${API}`;
.env      API_BASE_URL=http://127.0.0.1:8787
```

The value is the environment's, else `.env.local`'s (out of git), else `.env`'s, else a
default written after the read (`?? 'https://…'`); with none the build fails. Every host
inlines it in the module: it is public, never a secret. A value changed since the
build makes `exact test`, `exact dev`, and `exact build web` rebuild.

## A deep link

`/planet/7#details` opens the page at its `id="details"` once its data arrives. Write
it `path("planet", id) + "#details"`, or `link href="#details"` on that page;
`fragment(top(nav))` reads it, and a test opens there with `at "/planet/7#details"`. A query
follows the path: `` path("home") + `?q=${encodeURIComponent(v)}` `` (raw, `A&B` reads back
`A`), read with `searchParam(top(nav), "q")`. Or declare it on the route:
`home "/" ?q: string = ""`. The router takes any other parameter out of the address, so a web
module does not find it in `location.search`.
