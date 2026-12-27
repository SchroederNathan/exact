<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Recipe: subscribe to a WebSocket on the web

Open a declared WebSocket on a web page, subscribe to a feed, and show the latest price it sends.

**Targets** Web

Use a declared WebSocket when a feed waits for a subscription before it sends
the first price. Only the web opens one. iOS, macOS, Android, Linux and Windows
read [server-sent events](../../../../web/DATA.md#follow-a-declared-stream) and
refuse a `wss:` source.

In `app.contract`, point the subscription at the **source** `book`.
The resource `last` starts empty. Each text message must contain one
JSON value of type `Book`, for example `{"price":42}`.

```contract
type Book = { price: number }
source book() -> Book:
  url "wss://stream.example.com/ws"
source subscribe(method: string, params: string[]) -> bool:
  socket book
  body json

component App:
  resource last = book() as shape Book?
  mutation joined as shape bool queue
  state status = "Connecting"
  action opened:
    status = "Waiting for a price"
    send joined = subscribe("SUBSCRIBE", ["depth.200ms.SOL_USDC", "trade.SOL_USDC"])
  action record:
    status = "Live"
  action closed:
    status = failed(last) ? "Feed failed" : "Closed"
  action reconnect:
    refresh last
  view:
    column:
      text (failed(joined) ? "Subscription failed" : status)
      text (match last { case some(book) => book.price.toString(), case none => "No price" })
      button "Reconnect" press=reconnect
```

In `app.json`, grant the origin and name the resource that receives messages.

```json app.json
{
  "app": {"id": "dev.example.feed", "name": "Feed"},
  "grants": ["net.websocket wss://stream.example.com"],
  "event_streams": {
    "last": {"on_open": "opened", "on_event": "record", "on_end": "closed", "idle_ms": 60000}
  }
}
```

`send` writes one JSON object with the parameter names as keys. The mutation
returns `true` when the browser accepts the message. An acknowledgement from
the service arrives separately on the stream. Use `queue` for several sends
in order. Each send belongs to the connection open during its action.
If there is no open connection, or it closes before the send leaves the
queue, the send fails with `InvalidStateError`. This includes a send in the
same action as `refresh last` or closing the resource gate. To send on the
new connection, use `on_open`.
More than 1 MiB waiting in the browser fails the send with `QuotaExceededError`.

Each message renews the idle deadline. Silence for 60 seconds, a binary
message, invalid data or a message over 64 KiB ends this stream with a
failure. `refresh last` opens a new connection. Each new connection runs
`opened` again. Closing the resource gate or leaving the page also closes
the connection.

## Reconnect after a drop

Add `"reconnect": true` to the stream in `app.json`.

```json app.json
{
  "app": {"id": "dev.example.feed", "name": "Feed"},
  "grants": ["net.websocket wss://stream.example.com"],
  "event_streams": {
    "last": {"on_open": "opened", "on_event": "record", "on_end": "closed", "idle_ms": 60000, "reconnect": true}
  }
}
```

When the connection fails, goes silent or is closed by the server, Exact opens
another one after 1, 2, 4, 8, 16 and then 30 seconds. A message, or a
connection that lasted 30 seconds, starts the delay at 1 second again.
`opened` runs on each connection, so the subscription is sent again.

`last` keeps its price and `pending(last)` is true until the next message. To
tell a first connection from a later one, match on `last`:

```text
text (!pending(last) ? "Live" : match last { case some(book) => "Reconnecting", case none => "Connecting" })
```

`closed` runs only if the stream ends for good, after a message that the app
cannot read or an update that it refuses. A send while no connection is open
still fails with `InvalidStateError`.

To choose the delays yourself, leave `reconnect` out. Set a state in `closed`,
and refresh the resource from a task that waits longer each time. This also
works for server-sent events on iOS, macOS and Android.

```contract
type Book = { price: number }
source book() -> Book:
  url "wss://stream.example.com/ws"

component App:
  state down = false
  state wait = 1000
  resource last = book() as shape Book?
  action record:
    wait = 1000
  action closed:
    down = true
  action again:
    down = false
    wait = min(30000, wait * 2)
    refresh last
  task retry when down:
    after(wait, again)
  view:
    text (down ? "Reconnecting" : match last { case some(book) => book.price.toString(), case none => "No price" })
```

```json app.json
{
  "app": {"id": "dev.example.feed", "name": "Feed"},
  "grants": ["net.websocket wss://stream.example.com"],
  "event_streams": {"last": {"on_event": "record", "on_end": "closed"}}
}
```

A price sets the delay back to one second. A button can run `again` to connect
at once.

## Follow one market at a time

The URL can take arguments. When `market` changes, Exact closes the first
connection with code 1000, `last` returns to `none`, and an `on_open` action
runs on the new connection. No later price of the first market arrives.

```contract
type Book = { price: number }
source book(market: string) -> Book:
  url "wss://stream.example.com/ws/{market}"

component App:
  state market = "SOL_USDC"
  state prices = 0
  resource last = book(market) as shape Book?
  action record:
    prices = prices + 1
  action choose(next: string):
    market = next
  view:
    column:
      text (match last { case some(book) => book.price.toString(), case none => "No price" })
      button "BTC" press=choose("BTC_USDC")
```

```json app.json
{
  "app": {"id": "dev.example.feed", "name": "Feed"},
  "grants": ["net.websocket wss://stream.example.com"],
  "event_streams": {"last": {"on_event": "record"}}
}
```

If the service has one URL for all markets, pass the market in an argument that
the URL does not use. Name an action in `on_open` that subscribes to it on each
new connection.

## Authenticate the connection

If the service selects a subprotocol, add
`header "Sec-WebSocket-Protocol" "graphql-transport-ws"` to `book`.
The browser cannot attach an Authorization header. For a service you control,
you can authenticate in the first JSON message.

If the service requires a single-use ticket in the upgrade URL, use a
[trusted browser source](../../../../web/DATA.md#trusted-browser-sources).
A refresh of a declared stream sends the same URL again, which would reuse the
ticket. Request a fresh ticket over authenticated HTTPS for each connection, consume it once
on the server and redact it from logs.

`exact check web` and release builds require `wss:`. To test a loopback
server over `ws:`, use `exact --static-web build . --dev --out dist` with
a matching grant. A page with these declarations
cannot be a fragment or use snapshots, and its app cannot use client navigation.
