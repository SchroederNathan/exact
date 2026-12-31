# Receive an incoming call on iOS

[Select a call transport](../../AUTHORING.md#bring-a-call-transport-to-ios)
that requires both `device.calls` and `media.microphone`. Keep those grants
and the microphone purpose. Add `@exact/calls` to the app's packages and
`app.launch` and `device.calls-push` to its grants. Enable Push Notifications
for the app ID and sign a new build with a matching provisioning profile.

Keep one resource on the root component. In the
[example transport](tests/ios/modules/transport/module.contract),
`signalCall` is an asynchronous operation that takes the call ID and kind.
Use it to start signaling on `answer`, reject the call on `decline` and release
media on `end`. Key the task on both fields so two incoming calls with
different IDs each reach the transport.

```contract
use callEvents, CallEvent from "@exact/calls"
use signalCall from "local/transport"

component App:
  resource event = callEvents() as shape CallEvent
  task follow when event.id != "" key=`${event.id}/${event.kind}`:
    change(forward)
  action forward:
    signalCall(id=event.id, kind=event.kind)
  view:
    text event.kind
```

Keep the transport in use in the same app. When `event.kind` is `token`,
send `event.token` to your server over an authenticated connection.
It is the hexadecimal VoIP token. An empty token revokes the registration.
Use the APNs environment for the build, push type `voip`, topic
`<bundle id>.voip` and expiration `0`. Send a fresh UUID for every call.

```json
{
  "aps": {},
  "exact-call": {
    "id": "04d6934d-e146-488f-b671-5bb609bfdf29",
    "displayName": "Front desk",
    "video": false
  }
}
```

The host [reports the call to CallKit](https://developer.apple.com/documentation/pushkit/responding-to-voip-notifications-from-pushkit)
inside the PushKit callback. In a standalone app, the first valid call
starts a session at `/` if no window has opened. The first window takes
over that session and its subscription. If the session fails to open, the
host logs the failure and ends the call as failed once CallKit accepts it.

With a local collection, the host opens the database after reporting the
call. The subscription waits for the initial read so the first event can
write a row, even if a scene connects without laying out its window.
The first window uses the same database and reader. Keep signalling in
the Swift module that requires `device.calls`. Other local providers
still require a standalone app. If file protection
prevents the open, the call fails and the app receives no actions from it.

For a single-window app with an account collection, follow the
[account history example](tests/ios/account.contract). Keep the app's
`auth` configuration and add `partition account keep-sealed` after
`order (id)`. The example uses the loopback sign-in server's origin.
Use your own HTTPS endpoint and return `{"ok":true}` after registration.

```text
  action subscribe:
    send registered = registerCalls(event.token, event.registration)
```

On each `token` event, store both fields for the authenticated recipient.
Replace any previous binding for that token. An empty token revokes the
registration. Copy the exact `registration` string into `exact-call` beside
`id` on each push. Never use it as a credential. It survives a restart or
token refresh and changes on a new sign-in, even to the same account.
Without an account partition, `event.registration` is the empty string.
Omit `registration` from the push in that case.

The host reports an unnamed call before reading the login. It shows the
caller and delivers queued actions only after the registration matches
the open account. If a credential update is in progress, the host waits
and rechecks the same login before forwarding events or audio changes.
The first window opens any link, quick action or saved page on the
existing session. A missing or stale registration, sign-out, inaccessible
credentials or a failed database open ends the call. Unlocking or signing
in later cannot replay it. If a credential read fails during a call, the
host deactivates audio. The same subscription can receive a new call
once the host can verify that login again. Changing logins cancels the
old reader and transport. Stop media and cancel any work your module
started in `destroy()`. Canvas apps still need a scene.

To keep a local call history, add this declaration above `component App`
and write the event in `forward`. The [complete example](tests/ios/history.contract)
shows the rows in a virtualized list.

```contract
type Entry = {
  id: string,
  kind: string,
}

collection history: Entry key id origin:
  order (id)
```

```contract
  action forward:
    write history.add(Entry(kind=event.kind))
    signalCall(id=event.id, kind=event.kind)
```

For standalone and local collection apps before the first scene, use a Contract action that calls the Swift module
directly, as above. Make any network request in that module. The carriers
for `app.ts`, app Rust queries and Contract HTTP requests start with the
scene. Wait for CallKit to activate audio before starting the microphone.
[Forward activation and deactivation](../../AUTHORING.md#bring-a-call-transport-to-ios)
to the media engine.

Each call event carries `id`, `displayName` and `video`.
An `incoming` event is followed by `decline` or by `answer` and then `end`.
A report failure or provider reset can also end a call before answer.
An invalid UUID, blank name, missing field, nonboolean video value or
duplicate UUID produces a separate failed report and no app event.
A UUID stays in use while the call is active or any of its events remain
unread. For example, if Answer and End arrive while the database opens,
a retry with the same UUID cannot start a second call.

Only one window can read `callEvents`. Another window or a second
subscription gets `busy`. After cancellation, the first window can
subscribe again and read the next queued event.

The queue holds 32 events, including space reserved for each active
call's remaining actions and one slot for a token. When full, a new token
supersedes the last unread token. If there is no room for a new call
and its actions, the host still reports it to CallKit and immediately
ends it as failed. The app receives no events for that call.

The queue lives in the launched process. Test on a signed iPhone with the
app process stopped and the phone locked. Try Answer and End, then Decline
on a second call. Check on your server that each action arrived once with
the expected ID before unlocking. Open the app and check that no action
runs again.
