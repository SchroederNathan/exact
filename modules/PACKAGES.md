<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Standard packages

Exact includes 23 standard packages, named `@exact/<name>`. Their
declarations ship with the toolchain. Check which operations your hosts can run
before adding a package to
[`packages` in `app.json`](../contract/reference/APP-JSON.md#packages-and-modules).

## Where packages run

On **iOS, Android, macOS and Linux**, Contract can call
`writeText(text=value)` from `@exact/clipboard` as a statement.

Where this page excludes `worlds`, leave out
[`surfaces`](../contract/reference/APP-JSON.md#packages-and-modules) too.

- Standalone iOS, Android and macOS apps without collections can call
  [`openBrowser`](#exactin-app-browser) from a button press. On iOS
  and macOS, the app must also omit `worlds`. On iOS, it must also omit
  app-defined Canvas drawers.
- Standalone iOS, macOS and Android apps without collections can record
  audio and read the level with [`@exact/media`](#exactmedia).
  On iOS this requires an app without Canvas drawers or `worlds`.
- Standalone iOS, macOS and Android apps without collections, and Linux
  apps without collections or `app.ts`, can read the clipboard's text with
  [`readText`](#exactclipboard). On iOS, the app must also omit Canvas
  drawers and `worlds`. The same Android and Linux apps can copy HTML
  with `writeHtml`. Android can also mark a copy as sensitive. Linux can copy
  addresses with `writeUrl` and report changes with `clipboardKinds`.
- Standalone iOS and Android apps without collections can read the device's
  position with [`@exact/location`](#exactlocation). On iOS, the app must
  also omit Canvas drawers and `worlds`.
- Standalone iOS and Android apps without collections can let a person
  choose contacts with [`@exact/contacts`](#exactcontacts). On iOS, the app
  must also omit Canvas drawers and `worlds`.
- Standalone iOS, macOS and Android apps without collections can read the
  device's details and follow its network with [`@exact/device`](#exactdevice).
  On iOS, the app must also omit Canvas drawers and `worlds`.
- Standalone iOS, macOS and Android apps without collections can ask for
  Face ID, a fingerprint or the device passcode with
  [`@exact/local-auth`](#exactlocal-auth). On iOS, the app must also omit
  Canvas drawers and `worlds`.
- Standalone iOS, macOS and Android apps without collections can find
  devices on the network with [`@exact/local-network`](#exactlocal-network).
  On iOS, the app must also omit Canvas drawers and `worlds`.
- Standalone iOS apps without collections, Canvas drawers or `worlds`
  can also record video with sound through [`@exact/media`](#exactmedia)
  and call `scheduleLocal`, `cancelLocal`, `subscribePush` and `unsubscribePush`
  from [`@exact/notifications`](#exactnotifications).
- The same iOS apps, standalone macOS apps without collections and web apps
  can [show a number on the app's icon](#show-a-number-on-the-apps-icon).
- Standalone iOS and Android apps without collections, and web apps, can scan
  codes with the camera through
  [`@exact/barcode-scanner`](#exactbarcode-scanner). On iOS, the app must also
  omit Canvas drawers and `worlds`.
- Standalone iOS and Android apps without collections, and web apps, can read
  the [level of a playing sound](#show-the-level-of-a-playing-sound). On iOS,
  the app must also omit Canvas drawers and `worlds`.
- Standalone iOS, macOS and Android apps without collections, and web apps,
  can use [`@exact/passkeys`](#exactpasskeys). On iOS, the app must also omit
  Canvas drawers and `worlds`.
- Standalone iOS and macOS apps without collections can use
  [`@exact/dictionary`](#exactdictionary). On iOS, the app must also omit
  Canvas drawers and `worlds`.
- Standalone macOS and Android apps without collections can call
  `scheduleLocal` and `cancelLocal`. Those Android apps can also call
  `subscribePush` and `unsubscribePush`.
- On Linux, ordinary apps and device-local collections can call
  `scheduleLocal` and `cancelLocal` with or without `app.ts`. Omit `host.linux.updates`
  and `host.linux.drawing`.

Standalone macOS apps without collections can display a [map](#exactmaps)
with MapKit, embed a [browser tab](#exactwebview) and [translate text](#exacttranslation)
on the device. On iOS, the app must also omit Canvas drawers and `worlds`.

On **Windows**, Contract cannot call any standard package.

For other device features, check the [built-ins](BUILTINS.md) or supply
an [app-owned module](AUTHORING.md) for each target. The built-ins table
omits Windows. Run `exact check windows` to find unsupported built-ins
in your app.

When `exact check ios` reports `modules.send`, it names each operation
the host cannot run, even if you imported it under an alias. Adding a
grant cannot supply a missing implementation. The JSON finding groups
the related command, send and completion errors under `consequences`.

On the **web**, use the operations in the last column. “Refused” means
that no Contract call from that package passes the web target check.
An explicit platform exclusion gives `contract-module-target-unsupported`.
Check each package's entry for browser requirements.

| Package | Declared purpose | On the web |
|---|---|---|
| [`@exact/auth-session`](#exactauth-session) | Sign in through the system browser | `openAuthSession` |
| [`@exact/background`](#exactbackground) | Recurring and one-shot background sync | Refused |
| [`@exact/barcode-scanner`](#exactbarcode-scanner) | Show the camera and report barcodes and QR codes | `barcode-scanner`, `getSupportedFormats` |
| [`@exact/clipboard`](#exactclipboard) | Read and write the clipboard | `readText`, `writeText`, `writeHtml`, `writeUrl` |
| [`@exact/contacts`](#exactcontacts) | Let a person choose contacts | `selectContacts` |
| [`@exact/device`](#exactdevice) | Device and network details | `getInfo`, `getNetwork`, `networkChanges` |
| [`@exact/dictionary`](#exactdictionary) | Look a word up in the system dictionary | Refused |
| [`@exact/in-app-browser`](#exactin-app-browser) | Read a link in the system browser | `openBrowser` |
| [`@exact/keyboard`](#exactkeyboard) | Hide the software keyboard | `dismiss` |
| [`@exact/local-auth`](#exactlocal-auth) | Biometric or passcode check | Refused |
| [`@exact/local-network`](#exactlocal-network) | Find devices on the local network | Refused |
| [`@exact/local-server`](#exactlocal-server) | Listen on a local port | Refused |
| [`@exact/location`](#exactlocation) | Find where the device is | `getCurrentPosition`, `geolocationPermission` |
| [`@exact/maps`](#exactmaps) | Draw routes, areas, markers and thousands of places and read the visible bounds | `Map` with MapLibre GL JS |
| [`@exact/media`](#exactmedia) | Record audio or video, take photos and read the level of a playing sound | `startAudioRecording`, `stopAudioRecording`, `audioLevel`, `takePhoto`, `playbackLevel` |
| [`@exact/notifications`](#exactnotifications) | Local reminders, push notifications and the number on the app's icon | `scheduleLocal`, `cancelLocal`, `subscribePush`, `unsubscribePush`, `pushEvents`, `setAppBadge`, `clearAppBadge` |
| [`@exact/oauth`](#exactoauth) | OAuth 2.0 and OpenID Connect | Refused |
| [`@exact/passkeys`](#exactpasskeys) | Create a passkey and sign in with it | `create`, `get`, `isSupported` |
| [`@exact/photos`](#exactphotos) | Pick photos and videos | `pickMedia` |
| [`@exact/shader`](#exactshader) | Draw a WGSL fragment shader in a canvas | The `shader` surface, with WebGPU |
| [`@exact/sign-in`](#exactsign-in) | Sign in with Apple or Google | `signInWithApple` and `signInWithGoogle` with the provider's SDK, plus `getAppleCredentialState` |
| [`@exact/translation`](#exacttranslation) | Check and prepare language pairs and translate offline | Refused |
| [`@exact/webview`](#exactwebview) | Private browser tabs and web view storage partitions | Refused |

Contract imports operations, result shapes, sets of names such as
`BarcodeFormat`, the `Map` view from `@exact/maps`, the iOS,
Android and web `barcode-scanner` view from `@exact/barcode-scanner`, the web
`shader` surface from `@exact/shader`, the macOS `Browser` view from `@exact/webview`, the
`audioLevel` and `playbackLevel` streams from `@exact/media`, the `networkChanges`
stream from `@exact/device`, the `clipboardKinds` stream from
`@exact/clipboard`, the `nearbyServices` stream from
`@exact/local-network` and, on the web, the `pushEvents`
stream from `@exact/notifications`.
For other standard streams and views, such as `transferProgress` or
`Viewfinder`, `exact check` reports
`contract-module-stream-unsupported` or
`contract-module-view-unsupported`.

## Call a package from TypeScript

`app.ts` can import a package's operations and types. Each operation takes
one options object and returns a promise. List the package and its grants in
`app.json`, as you would for Contract.

```ts
import { getCurrentPosition } from "@exact/location";

export async function whereAmI(): Promise<{ text: string }> {
  const place = await getCurrentPosition();
  return { text: place.coords ? `${place.coords.latitude}` : place.status };
}
```

| Host | Operations `app.ts` can call |
|---|---|
| Web | Those in the table above, except the ones that need a press, plus `writePng` |
| iOS | `canAuthenticate`, `getInfo`, `getNetwork`, `getCurrentPosition`, `geolocationPermission`, `isSupported`, `stopAudioRecording`, `stopVideoRecording`, `setVideoRecordingMuted`, `scheduleLocal`, `cancelLocal`, `setAppBadge`, `clearAppBadge`, `subscribePush`, `unsubscribePush`, `translate`, `translationStatus`, `hasDefinition` and `hasProbableWebURL` |
| Android | `canAuthenticate`, `getInfo`, `getNetwork`, `getCurrentPosition`, `geolocationPermission`, `isSupported`, `startAudioRecording`, `stopAudioRecording`, `scheduleLocal`, `cancelLocal`, `subscribePush`, `unsubscribePush` and `writeHtml` |
| macOS | `canAuthenticate`, `getInfo`, `getNetwork`, `isSupported`, `stopAudioRecording`, `scheduleLocal`, `cancelLocal`, `setAppBadge`, `clearAppBadge`, `translate`, `translationStatus`, `hasDefinition` and `hasProbableWebURL` |

An operation that needs a press runs only from a Contract action. Importing
one, such as `authenticate`, `openBrowser`, `readText` or `pickMedia`, reports
`contract-ts-press`. Streams, views and `getSupportedFormats` also stay in
Contract. On iOS,
Android, macOS and Linux, call `writeText` in Contract. On Linux, send and
dismiss reminders there too. On iOS and macOS, start an audio recording
there. Ask for permission to notify in Contract too: `scheduleLocal` with
`requestPermission: true` needs a press. `tapUrl`, `at`, `daily`,
`sensitive` and `expiresIn` are Contract options.

If a platform refuses one of a package's operations in `app.ts`, import the
others by name. `exact check` refuses `const m = media` after
`import * as media from "@exact/media"` for iOS, because `m` could start a
recording.

You can leave out an optional field. An absent field in a reply is
`undefined`. When a package refuses a call, its promise rejects.

In `exact test`, `answer call "getCurrentPosition" with …` answers the call
from either language. Clipboard calls work the same way, except a
`writeText` statement in Contract. For example,
`answer call "writeHtml" with "clean"` supplies a reply, and
`fail call "writeText" as error "PERMISSION_DENIED" times 1` refuses a
`writeText` call in `app.ts`.

A `writeText` statement in Contract needs no answer, and `fail call` cannot
refuse it. If no `writeText` call in `app.ts` uses the failure, the test
fails with `matched no release`.

## Add a package

Name the package under `packages` in `app.json`. Add the grants that the
operations you call require under `grants`.

```json
{
  "app": { "id": "com.example.notes", "name": "Notes" },
  "packages": ["@exact/clipboard"],
  "grants": ["clipboard.read", "clipboard.write"]
}
```

Put a package's settings under `config`, keyed by the package name.
For example, a web app that signs in with Google needs its client ID.

```json
{
  "app": { "id": "com.example.notes", "name": "Notes" },
  "packages": ["@exact/sign-in"],
  "grants": ["signin.google"],
  "config": {
    "@exact/sign-in": { "google.serverClientId": "1234-abcd.apps.googleusercontent.com" }
  }
}
```

`packages` lists the standard packages and the [app-owned
modules](AUTHORING.md) that Contract imports. The separate `modules` key
names code that the app ships in its own `modules/` folder, such as a
custom view tag or the browser code for its app sources. See the [web
data guide](../web/DATA.md).

For `app.contract`, `exact check` compares the operations the app calls
with the grants, settings and permissions in `app.json`. It checks each
of `web`, `ios`, `macos`, `android`, `linux` and `windows` listed under
`host`, even if the host's settings are empty. Run `exact check web`, for
example, to check only the web.

A package can be for some platforms only. List it in `packages` once, and
[call it on those platforms only](#call-a-package-on-some-platforms-only).

If the entry file has another name or none of those hosts is configured,
plain `exact check` can miss a required grant. Name the target you plan
to build. With no target, `exact check --strict` also checks the preview
used by `exact open` and `exact test`.

| Diagnostic | Cause |
|---|---|
| `manifest-package-unlisted` | Contract imports a package that `packages` does not list. |
| `manifest-package-unused` | `packages` lists a package that the app's files use on no platform. |
| `manifest-grant-missing` | A called operation needs a grant that `grants` does not list. |
| `manifest-config-missing` | A called operation needs a `config` value that is missing or empty. |
| `manifest-usage-description-missing` | An Apple target needs a usage description under `apple.permissions`. |
| `manifest-android-permission-missing` | Android needs a permission under `permissions`. |
| `contract-module-target-unsupported` | The package does not run on the selected target. |

## Call a package on some platforms only

Not every package runs on every platform. Put the call under a condition on
`page.platform`, in an action or in a view. `exact check` then judges it only
for the platforms that run it, and a build for another platform has nothing of
the package:

```contract
use setAppBadge from "@exact/notifications"
type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  state due = 3
  action review:
    let left = due - 1
    due = left
    if page.platform == "ios" || page.platform == "macos":
      setAppBadge(count=left)
  view:
    button "Review" press=review disabled=(due == 0)
```

- The comparison is `==` or `!=` with a platform's name. `&&`, `||` and `!`
  can join it to other conditions.
- An action that only such a condition starts is left out with it.
- Call the package from Contract. A build includes each package that `app.ts`
  imports, whatever condition a function there tests.
- For more than a few lines, give the platform its own file, such as
  `links.ios.contract`, chosen with
  [`by platform`](../docs/site/pages/contract.md#use-another-file-on-one-platform).

## Call an operation

This example reads device information. Import the operations
and result shapes you need with `use`. Send an operation that returns a
value to a mutation. The mutation's `then`
action runs after a successful reply. Call an operation that returns
nothing as a statement. Pass options by name.

```contract
use getInfo, DeviceInfo from "@exact/device"

component App:
  state summary = "Not read"
  mutation info as shape DeviceInfo then show
  action read:
    send info = getInfo()
  action show:
    match info:
      some(value):
        summary = value.os + " on " + value.arch
      none:
        summary = "No reply"
  view:
    column:
      button "Read device" press=read
      text (failed(info) ? "Read failed" : summary)
```

A refused or failed call leaves the mutation failed. Read its code with
`match failure(info) { case some(x) => x.code, case none => "" }`.

On the web, a call that waits for the person, such as a file picker or a
permission prompt, does not hold the calls of other packages. Set its mutation
to `none` to cancel it. A later answer is then dropped.

## Packages

The tables list all declared operations, including those a host refuses.
Each row includes the grants of the part of the package it belongs to.

### `@exact/auth-session`

Web only. Opens a sign-in page in a popup and returns the callback URL
after checking the `state` value.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `openAuthSession` | `url: string`, `callback: string`, `state: string`, `ephemeral?: bool` | `AuthResult` | `auth.callback` |

`AuthResult` is `{ callbackUrl: string, ephemeral: bool }`. The `url` must
use `https`, or `http` on a loopback address. On the web, also list the
callback in `grants` as `"auth.callback <callback URL>"`, or the call
fails with `GrantDenied`.

One window is open at a time, and other calls of the page go on meanwhile.

- If the person closes the window, the call stays pending: a browser can
  report an open sign-in page as closed. The next `openAuthSession` ends
  that call with `Cancelled` and opens a new window. So keep the sign-in button
  enabled while the call is pending.
- Set the mutation to `none` to cancel. This closes the window.
- While the window is open, a second call fails with `Busy`. Sending the same
  mutation again replaces the window, unless it is `parallel` or `queue`.
- A call without an answer fails with `Cancelled` after five minutes.

### `@exact/background`

All six targets refuse these Contract calls. Separately, a standalone
iOS build can register [background tasks](../contract/reference/APP-JSON.md#system-integration)
from `background_tasks` in `app.json`. Registration does not make
`registerSync` or `requestSync` callable.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `queryAvailability` | none | `BackgroundAvailability` | `background.sync` |
| `registerSync` | `taskId: string`, `minIntervalMs: number` | `bool` | `background.sync` |
| `requestSync` | `taskId: string`, `minDelayMs?: number` | `bool` | `background.sync` |
| `unregisterSync` | `taskId: string` | `bool` | `background.sync` |
| `enqueueTransfer` | `transferId: string`, `url: string` | `TransferReceipt` | `background.transfer`, `net.fetch` for the origin of `url` |

`BackgroundAvailability` is
`{ supported: bool, lifetime: "system-relaunch" | "while-running" | "none", minRecurringIntervalMs?: number, reason?: string }`.
`TransferReceipt` is `{ transferId: string, bytesTransferred: number }`.
Android and the web exclude `enqueueTransfer` with
`contract-module-target-unsupported`. On iOS, macOS, Linux and Windows
the check reports `manifest-grant-scope-owed` because the manifest cannot
scope a standard package grant to an origin.

### `@exact/barcode-scanner`

On iOS, Android and the web, `barcode-scanner` shows the picture of a camera
and reports the codes in it. Other targets refuse the package by name.

In `app.json`, add the package and the grant, and say why the app uses the
camera. iOS shows its text when it asks for permission. Android asks in words
of its own, and `exact check android` requires the text under `permissions`.
For the web, also run `npm install zxing-wasm@3.1.9` in the app.

```json
{
  "app": { "id": "com.example.tickets", "name": "Tickets" },
  "packages": ["@exact/barcode-scanner"],
  "grants": ["media.camera"],
  "permissions": {
    "android.permission.CAMERA": "Scan the code on a ticket."
  },
  "apple": {
    "permissions": {
      "NSCameraUsageDescription": "Scan the code on a ticket."
    }
  }
}
```

```contract
use barcode-scanner, DetectedBarcode, ScannerRefusal from "@exact/barcode-scanner"

component App:
  state open = false
  state lit = false
  state front = false
  state status = "Scan a ticket"
  action start:
    open = true
  action light:
    lit = !lit
  action turn:
    front = !front
  action found(code: DetectedBarcode):
    status = code.rawValue
    open = false
  action refuse(refusal: ScannerRefusal):
    status = refusal.message
    open = false
  view:
    column gap=12:
      barcode-scanner active=open facing=(front ? "user" : "environment") torch=lit formats=["qr_code", "ean_13"] detect=found unavailable=refuse width="100%" height=320 border-radius=24
      text status
      button "Scan" press=start
      button "Light" press=light
      button "Turn the camera" press=turn
```

Give the view a width and height. The picture fills it and is cropped to fit.

| Property | Value |
|---|---|
| `active` | `false` stops the camera. The default is `true`. The camera also stops while the view is not on screen. It keeps running under a dialog and with `visibility="hidden"`, so set `active` to `false` there. |
| `facing` | `"environment"` for the back camera, which is the default, or `"user"` for the front camera. A new value switches the camera while the view stays. A device without that camera uses another one, such as the webcam of a laptop. |
| `formats` | The kinds of code to report. The default is all of them: `aztec`, `codabar`, `code_39`, `code_93`, `code_128`, `data_matrix`, `ean_8`, `ean_13`, `itf`, `pdf417`, `qr_code`, `upc_a` and `upc_e`. The scan leaves out a kind that the camera cannot read. |
| `torch` | `true` lights the torch while the camera runs. A device without one ignores it. |

`detect` receives a `DetectedBarcode` for each new code. A code that stays in
the picture is reported once. It is reported again after it was out of the
picture for one second, or after the camera stopped and started or changed. The
fields have the names of the [Barcode Detection API](https://wicg.github.io/shape-detection-api/#detectedbarcode-section):

| Field | Value |
|---|---|
| `rawValue` | The text of the code |
| `format` | One of the names above |
| `boundingBox` | `{ x, y, width, height }` |
| `cornerPoints` | Points `{ x, y }`, normally four, clockwise. The first is the corner at the top left when the code is held upright |

As in the Barcode Detection API, the corners belong to the code, not to the
picture: the first corner of a code that is upside down is at the bottom right.
Coordinates are CSS pixels from the top left corner of the view. The picture of
the front camera is mirrored, because people expect a mirror. The box and the
corners follow the mirrored picture, so a frame that you draw with them lies
over the code. On the web, only `facing="user"` mirrors the picture. A webcam
that stands in for the back camera shows it as it is.

An `ean_13` code that starts with `0` is also a UPC-A code. It arrives as
`upc_a` with 12 digits when `formats` includes `upc_a`, and otherwise as
`ean_13`.

The view asks for the camera when it is first active on screen. `unavailable`
receives a `ScannerRefusal` when the camera cannot run. Its `message` can be
shown to a person, and its `reason` is `denied` (no permission), `missing` (no
camera, as in the iOS simulator) or `failed` (the camera did not start, it
stopped, or it can read none of the `formats`). The camera is then off. Change
`active` or `facing` to try again. After `denied`, iOS does not ask again.
Android asks again when `active` next becomes `true`, unless the person has
refused for good. The person can then allow the camera in Settings. Offer a
text field for the code in these cases.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `getSupportedFormats` | none | `BarcodeFormat[]` | none |

`getSupportedFormats` lists the formats that the device can read, with the
names above. Read it with a resource. It needs no grant, does not start the
camera and works without the view. All three hosts read all 13 today.
An iOS app with collections, Canvas drawers or `worlds` cannot call it, and
`exact check` says so.

```contract
use getSupportedFormats, BarcodeFormat from "@exact/barcode-scanner"

component App:
  resource formats = getSupportedFormats() as shape BarcodeFormat[]
  view:
    scroll width="100%" height="100%":
      for name in formats key=name:
        text name
```

On Android the build of an app with the view links
[ZXing](https://github.com/zxing/zxing), which reads the codes. It needs Gradle
on `PATH` and downloads the library once. A device without a camera can install
the app, and the view then reports `missing`. The first corner of an `aztec`
code is there the one nearest the top left of the picture.

On the web, serve the page over HTTPS. The page reads codes with the browser's
[`BarcodeDetector`](https://developer.mozilla.org/en-US/docs/Web/API/BarcodeDetector)
if that knows the `formats`. Otherwise it loads the decoder, about 340 KB
compressed, when the camera starts, and decodes in a worker. To use the
browser's detector in more places, list only the `formats` you need. If you set
a Content Security Policy, allow `worker-src 'self'`. If the server sends one
with `exact-pkg/barcode-scanner/*/decoder.mjs`, it must allow
`'wasm-unsafe-eval'` in `script-src`. The page itself does not need that.

### `@exact/clipboard`

The web, iOS, Android, macOS and Linux accept `writeText` as a statement.
Windows refuses it. Use the [`copyText` built-in](BUILTINS.md#copy-text)
with the `clipboard.write` grant on Windows.

Every host except Windows supports `readText`. On Windows, let a person
paste into a text field. To receive what a person pastes into a field, use its
[`paste` event](BUILTINS.md#read-the-html-of-a-paste), which needs no grant.

Android, Linux and the web support `writeHtml`. Linux and the web support
`writeUrl`, and only Linux supports `clipboardKinds`. On the other hosts,
`exact check` refuses each of these calls and says what to use instead. On
Linux, an app with collections or `app.ts` can use only `writeText`.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `readText` | none | `ClipboardText` | `clipboard.read` |
| `hasProbableWebURL` | none | `bool` | `clipboard.read` |
| `writeText` | `text: string`, `sensitive: boolean?`, `expiresIn: number?` | none | `clipboard.write` |
| `writeHtml` | `html: string`, `text: string?`, `sensitive: boolean?`, `expiresIn: number?` | `string` | `clipboard.write` |
| `writeUrl` | `url: string`, `title: string?` | none | `clipboard.write` |
| `writePng` | `png: bytes` | none | `clipboard.write` |

The [`clipboardKinds` stream](#show-paste-only-when-it-can-paste) follows
the kinds of content on the clipboard. It needs no grant.

`ClipboardText` is `{ text: string? }`, with no text when the clipboard
is empty or holds only pictures or files. Send `readText` to a mutation
from an action that a person starts, such as a button press.

```contract
use readText, ClipboardText from "@exact/clipboard"

component App:
  mutation pasted as shape ClipboardText
  derive address = match pasted { case some(c) => c.text ?? "Nothing to paste", case none => "" }
  action paste:
    send pasted = readText()
  view:
    column:
      button "Paste an address" press=paste
      text (failed(pasted) ? "Could not read the clipboard" : address)
```

A menu command is a press too. On macOS this one works while no field has
the focus:

```contract
button "Open URL from Clipboard" press=paste -exact-menu="file" aria-keyshortcuts="Meta+Shift+V"
```

A timer or a task at launch cannot read the clipboard: the call fails, and
the system shows the person nothing. Except on the web, the call also fails
for more than 1 MiB of text.

| Host | What the person can see |
|---|---|
| iOS | A question before the app reads text from another app, unless the person has set Paste from Other Apps for the app in Settings |
| macOS | A question, if the person has set Paste from Other Apps to Ask for the app in System Settings |
| Android 12 and later | A notice that the app pasted from the clipboard |
| Web | A question or a paste button, as the browser decides |

If the person does not allow it, the call fails and `failure(pasted)?.code` is
`PermissionDenied` on iOS and macOS, and `PERMISSION_DENIED` on the web. On
Linux, a read fails after five seconds when the app that copied the text does
not answer, and the app can open a dialog, copy or read again meanwhile.

On some Macs the iOS simulator cannot show the question, and the call fails
at once. After the first try, open Settings in the simulator, choose Apps,
your app and Paste from Other Apps, and select Allow.

All six targets refuse a Contract import of `writePng` with
`contract-module-bytes` because Contract cannot pass its `bytes` argument.
On the web, [call it from `app.ts`](#call-a-package-from-typescript) with a
`Uint8Array`.

#### Copy HTML or an address

`writeHtml` sanitizes the HTML, writes it and returns the sanitized HTML. A
plain-text field gets `text`, or the text of the HTML when you leave `text`
out. The HTML keeps `ruby`, `rt` and `rp` without their attributes. Its text
omits the contents of `rt` and `rp`, so `<ruby>日<rt>ひ</rt></ruby>` pastes
as `日`.

`writeUrl` writes an absolute address, such as `https://example.org/a` or
`mailto:ada@example.org`. A plain-text field gets the address. With a
`title`, formatted text gets a link that shows the title, for `http`,
`https` and `mailto` addresses. On Linux, apps that take addresses, such as
browsers, also get it as one. The call fails with `INVALID_URL` for an
address without a scheme, or with a space in it.

On Linux, the calls of a press run in their order, so its last write stays on
the clipboard. On Android and the web, make one copy per press. If you
make two, either can be the one that stays.

```contract
use writeHtml, writeUrl from "@exact/clipboard"

component App:
  mutation copied as shape string
  action message:
    send copied = writeHtml(html="<b>Tea</b> at four", text="*Tea* at four")
  action address:
    writeUrl(url="https://example.org/tea", title="Tea")
  view:
    column:
      button "Copy the message" press=message
      button "Copy the link" press=address
```

In a standalone Android app without collections, pass `sensitive=true` to
either write when a person copies a password or code. Android 13 and later
[hide the content in the copy preview](https://developer.android.com/develop/ui/views/touch-and-input/copy-paste#SensitiveContent).
Other apps can still read it and a keyboard may keep it. Earlier versions
have no system preview. The flag has no effect on Linux or the web. iOS
and macOS refuse it. In an app for those hosts too, use
[a platform condition](#call-a-package-on-some-platforms-only).

```contract
use writeText from "@exact/clipboard"
type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  action copy:
    if page.platform == "android":
      writeText(text="314159", sensitive=true)
    else:
      writeText(text="314159")
  view:
    button "Copy the code" press=copy
```

The `expiresIn` option specifies a lifetime in milliseconds. No host supports
it yet. Android offers no way to set it. Starting with Android 13 the system
clears the clipboard automatically after about an hour.

Android limits the text and HTML together to 1,000,000 bytes per copy. On
Android 10 each UTF-16 unit costs two bytes. Later versions can fit more
ASCII text. If the copy is too large, the previous clip stays in place.
A failed `writeHtml` reports `TooLarge` through `failure(copied)?.code`.
In `app.ts`, read the `code` of the error that it throws.
The `writeText` statement has no reply.

#### Show Paste only when it can paste

On iOS and macOS, `hasProbableWebURL` says whether the clipboard probably
holds a web address. It returns no text, needs no press, and the system shows
the person nothing. Ask when a menu opens, to offer a paste only for an
address:

```contract
use hasProbableWebURL, readText, ClipboardText from "@exact/clipboard"

component App:
  state open = false
  mutation linked as shape bool
  mutation pasted as shape ClipboardText
  derive offer = open && !pending(linked) && (linked ?? false)
  derive address = match pasted { case some(c) => c.text ?? "", case none => "" }
  action menu:
    if !open:
      send linked = hasProbableWebURL()
    open = !open
  action paste:
    open = false
    send pasted = readText()
  view:
    column:
      button "Import" press=menu
      if offer:
        button "Paste Article" press=paste
      if address != "":
        text (address.startsWith("https://") ? address : "This is not a web address")
```

The answer is true for text that starts with, or contains, an address, also
without `https://`, and for a copied link that has no text. A `mailto:`
address counts too. The clipboard can change before the person chooses to
paste, so check the text that `readText` returns. On Android, Windows and the
web, always offer to paste.

On Linux, `clipboardKinds` tells an app what the clipboard holds without
reading it. It has four bools: `text`, `url`, `html` and `image`. `url` is
also true for copied files. The values follow the clipboard while the window
is active, and update when it becomes active again.

```contract
use clipboardKinds, ClipboardKinds from "@exact/clipboard"

component App:
  resource kinds = clipboardKinds() as shape ClipboardKinds
  view:
    column:
      if kinds.text:
        text "There is text to paste"
```

The web refuses it, because a page can learn what the clipboard holds only
by asking to read it. In a test, answer it with
`answer events "kinds" with [at 0 {"text":true,"url":false,"html":false,"image":false}]`.

#### Test clipboard calls

In [`exact test`](../docs/site/pages/testing.md), `readText` returns what the
app copied with `writeText` or `copyText`, and never the computer's clipboard.
A test does not check for a press, so a timer's call succeeds there too.
To stand for text from another app, use
`answer call "readText" with {"text":"https://example.org"}`. A test that
calls `hasProbableWebURL` must answer it, as in
`answer call "hasProbableWebURL" with true`.

### `@exact/contacts`

Add `"@exact/contacts"` to `packages` in `app.json`. The app receives only
the contacts that the person chooses, so it needs no permission.
`exact check` refuses a contacts grant, `NSContactsUsageDescription` or
`READ_CONTACTS` in `app.json`, unless the app lists a module of its own.
Call `selectContacts` directly from a press.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `selectContacts` | `properties: ("name" \| "email" \| "tel")[]`, `multiple?: boolean` | `ContactInfo[]` | none |

The names follow the
[Contact Picker API](https://developer.mozilla.org/en-US/docs/Web/API/ContactsManager/select).
List at least one of the `properties`. `multiple` is `false` by default.
`ContactInfo` is `{ name: string[], email: string[], tel: string[] }`. A
property is empty if you did not request it or the contact does not have it.
Closing the picker returns an empty list. Numbers arrive as the person wrote
them, so `555-0100` has no country code.

| Host | What the person can choose |
|---|---|
| iOS | One or several contacts, each with all its addresses and numbers |
| Android 17 or later | One contact, or up to 50, each with its addresses and numbers. If you request only `tel` or only `email`, the person can leave some out |
| Android 10 to 16 | One contact, even with `multiple`: one number if you request `tel`, otherwise one address if you request `email` |
| Web | One or several contacts, in [browsers with the API](https://developer.mozilla.org/en-US/docs/Web/API/Contact_Picker_API#browser_compatibility), such as Chrome on Android |

If you request `email` or `tel`, iOS and Android 17 offer only contacts that
have at least one of the requested kinds, also when you request `name`. In
other browsers the call fails, and so does an empty `properties` list on
every host. Offer a text field as well, as here:

```contract
use selectContacts, ContactInfo from "@exact/contacts"
component App:
  state number = ""
  mutation picked as shape ContactInfo[]
  derive friend = match picked { case some(people) => first(people), case none => none }
  derive tel = match friend { case some(f) => (first(f.tel) ?? ""), case none => "" }
  action choose:
    send picked = selectContacts(properties=["name", "tel"])
  view:
    column:
      button "Choose from contacts" press=choose testId="choose"
      text (failed(picked) ? "Type the number below" : tel) testId="chosen"
      input bind=number type="tel" placeholder="Number" aria-label="Number"
```

In `app.test.contract`, supply the reply before the press.

```contract
test "Choose a friend":
  answer call "selectContacts" with [{"name":["Ada"],"email":[],"tel":["555-0100"]}]
  tap "choose"
  expect text "chosen" == "555-0100"
```

### `@exact/device`

On iOS, Android, macOS and the web, reads details about the device and
follows its network connection. Add `"@exact/device"` to `packages` in
`app.json`. On Android, an app with any of these operations also needs
`permissions["android.permission.ACCESS_NETWORK_STATE"]`, which Android
grants without asking the person.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `getInfo` | none | `DeviceInfo` | none |
| `getNetwork` | none | `NetworkState` | none |

The [`networkChanges` stream](#send-again-after-a-reconnect) follows
`NetworkState`. It needs no grant.

`DeviceInfo` is `{ os: string, arch: string, logicalCpus: number }`. On
the web, `os` is `"web"`. `NetworkState` has these fields:

| Field | Value |
|---|---|
| `connection` | `"unknown"`, `"none"`, `"wifi"`, `"cellular"` or `"ethernet"` |
| `isInternetReachable` | Whether the system has a route to the internet, or none if it cannot say |
| `saveData` | Whether the person asked to use less data |
| `revision` | A number that grows with each change the package sees. On iOS and macOS, that includes a change of the route that alters no other field |

#### Send again after a reconnect

`networkChanges()` gives the current state, then the latest state after each
change while its component is mounted. In a native app it stops watching the
network when the last such component leaves.

Several changes within one frame arrive as one value. If Wi-Fi drops and
returns within a frame, the new value differs from the old one only in
`revision`. Compare `revision` to notice the reconnect. Do not count with
it: a change can raise it by more than one, and it starts over when the app
restarts.

The state describes the device's path to the network and says nothing about
your server. Ask the server, and use a change as the moment to ask again.
This app checks whether an edit was saved. When a check fails, it asks
again, once for each `revision`. The delay lets a brief change settle.

```contract
use networkChanges, NetworkState from "@exact/device"

type Receipt = { saved: bool }

source receipt() -> Receipt:
  url "https://notes.example/edits/42"
  timeout 20000

component App:
  resource link = networkChanges() as shape NetworkState
  resource edit = receipt()
  state asked = 0
  derive reachable = current(link) && link.connection != "none"
  task wake when failed(edit) && reachable && link.revision != asked:
    after(1, ask)
  action ask:
    asked = link.revision
    refresh edit
  view:
    column:
      text link.connection testId="connection"
      text `${link.revision}` testId="revision"
      text (failed(edit) ? "Not confirmed" : pending(edit) ? "Checking" : edit.saved ? "Saved" : "Not saved") testId="edit"
```

In `app.test.contract`, send changes to the resource with
`answer events`. Times are milliseconds from the start of the test.

```contract
test "The network returns within one frame":
  answer events "link" with [at 0 {"connection":"wifi","isInternetReachable":true,"saveData":false,"revision":1}, at 100 {"connection":"wifi","isInternetReachable":true,"saveData":false,"revision":3}]
  fail fetch "https://notes.example/edits/42"
  clock +50
  expect text "connection" == "wifi"
  expect text "edit" == "Not confirmed"
  expect fetch "https://notes.example/edits/42" times == 2
  answer fetch "https://notes.example/edits/42" with 200 {"saved":true}
  clock +100
  expect text "revision" == "3"
  expect text "edit" == "Saved"
  expect fetch "https://notes.example/edits/42" times == 3
```

### `@exact/dictionary`

Look a word up in the system dictionary on iOS and macOS. Use a standalone
app without collections. On iOS, leave out Canvas drawers and `worlds` too.
Add `"packages": ["@exact/dictionary"]` in `app.json`.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `hasDefinition` | `term: string` | `bool` | none |
| `lookUp` | `term: string`, `element?: string` | `bool` | none |

```contract
use hasDefinition, lookUp from "@exact/dictionary"

component App:
  state word = "tide"
  mutation known as shape bool
  mutation shown as shape bool
  action turn(next: string):
    word = next
    send known = hasDefinition(term=next)
  action define:
    send shown = lookUp(term=word, element="headword")
  view:
    column:
      text word id="headword"
      button "Next word" press=turn("ephemeral")
      if known ?? false:
        button "Look up" press=define
```

`hasDefinition` searches the dictionaries that the person has installed.
Send it when the word changes.

Call `lookUp` from a press. On iPhone and iPad it opens the system's
dictionary over the screen, also for a word without a definition, because the
person can install more dictionaries there. It answers `true` when the person
closes the dictionary. If the screen that asked goes away, the dictionary goes
with it.

On macOS the definition opens beside the word, and `lookUp` answers `true` at
once. `element` is the `id` of the element that shows the word, which can be
one word or a whole sentence. Without it, the definition opens at the element
that was pressed. Nothing opens and `lookUp` answers `false` if the word is
scrolled out of sight, if no element has the `id`, or if several elements on
the open screen have it. An element on a covered screen of a navigation stack
or in an `inert` part of the view does not count, so it can use the same `id`.

### `@exact/in-app-browser`

Add `"@exact/in-app-browser"` to `packages` in `app.json`. Call
`openBrowser` directly from a press with an absolute `http` or `https`
URL of up to 4096 UTF-8 bytes. Use `send` to receive the result.

On iOS, macOS and Android, use a standalone app without collections.
On iOS and macOS, omit `worlds` and use a toolchain that includes the
package's Swift provider. On iOS, omit app-defined Canvas drawers.
On Android, build without `--host-pack` so the build can include the
Custom Tabs provider.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `openBrowser` | `url: string` | `BrowserResult` | none |

`BrowserResult` is `{ dismissed: bool }`. On iOS, a Safari sheet opens
over the calling screen. Android prefers the default browser if it supports
Custom Tabs. Otherwise it looks for another browser that handles the URL
scheme and supports Custom Tabs. Closing the sheet or tab returns
`dismissed: true`.

Cancelling the call retires the reply. iOS closes the sheet. Android asks
the system to finish only the activity started for that call. A browser
that runs the tab in a separate task may keep it open.

On the web, the call opens a new tab and returns `dismissed: true` when
the tab closes. A site's opener policy can cut the connection earlier.
The app then sees the tab as closed. Cancelling stops the wait and asks
the browser to close the tab. The browser may keep a cross-origin tab open.
On macOS the default browser takes over. The call returns
`dismissed: false` as soon as the browser accepts the URL.

An invalid URL, missing browser or blocked popup fails the mutation.

```contract
use openBrowser, BrowserResult from "@exact/in-app-browser"
component App:
  mutation reader as shape BrowserResult
  derive done = match reader { case some(r) => r.dismissed, case none => false }
  action read:
    send reader = openBrowser(url="https://example.org/")
  view:
    column:
      button "Source" press=read testId="source"
      text (failed(reader) ? "Failed" : done ? "Dismissed" : "Ready") testId="status"
```

In `app.test.contract`, supply the reply before the press.

```contract
test "Dismiss":
  answer call "openBrowser" with {"dismissed":true}
  tap "source"
  expect text "status" == "Dismissed"
```

### `@exact/keyboard`

Web only. Removes focus from a text field in the app.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `dismiss` | none | none | none |

### `@exact/local-auth`

Ask the person at the device for Face ID, a fingerprint or the device
passcode on iOS, Android and macOS. The web, Linux and Windows refuse the
package.

Add `"@exact/local-auth"` to `packages` and `"local-auth"` to `grants` in
`app.json`. Explain the request for each phone platform you ship. macOS needs
no explanation there.

```json
{
  "app": { "id": "com.example.wallet", "name": "Wallet" },
  "packages": ["@exact/local-auth"],
  "grants": ["local-auth"],
  "apple": { "permissions": { "NSFaceIDUsageDescription": "Shows your recovery phrase." } },
  "permissions": { "android.permission.USE_BIOMETRIC": "Shows your recovery phrase." }
}
```

| Operation | Options | Result | Grants |
|---|---|---|---|
| `canAuthenticate` | none | `LocalAuthCapabilities` | `local-auth` |
| `authenticate` | `reason: string` | `LocalAuthResult` | `local-auth` |

Call `authenticate` from a press. The system shows `reason`, which can take up
to 256 bytes. If the person cannot use biometry, the system offers the device
passcode.

```contract
use authenticate, LocalAuthResult from "@exact/local-auth"
component App:
  mutation result as shape LocalAuthResult
  derive status = match result { case some(r) => r.status, case none => "locked" }
  action unlock:
    send result = authenticate(reason="Show your recovery phrase")
  view:
    column:
      button "Show recovery phrase" press=unlock
      if status == "authenticated":
        text "correct horse battery staple"
      elif status == "unavailable":
        text "Set a passcode on this device first."
```

`LocalAuthResult` is `{ status: string, method?: string }`. Every way the
prompt can end is an answer, not an error.

| `status` | Meaning |
|---|---|
| `"authenticated"` | The person passed. |
| `"cancelled"` | The person or the system closed the prompt. |
| `"locked-out"` | Too many attempts failed. The person must wait or unlock the device with its passcode. |
| `"unavailable"` | The device has no passcode, or cannot ask now. |
| `"failed"` | The attempt ended for another reason. |

`method` is `"biometry"` or `"passcode"` on Android 11 and later. Other
systems do not say which one the person used, so it is absent there. A call
fails if the reason is blank, no press started it or a prompt is already open.
On iOS and Android, a prompt closes when the screen with the pressed button
goes away. The call then has no answer, so nothing unlocks.

`LocalAuthCapabilities` is `{ available: bool, biometry: string }`.
`available` is false on a device without a passcode. `biometry` is `"none"`,
`"weak-class2"` or `"strong-class3"` and describes what the person has set up
and lets this app use. Apple devices report `"strong-class3"`. On Android,
`"weak-class2"` includes face unlock that Android does not trust with keys,
and Android 10 reports it for all biometry. From Android 11, the prompt asks a
person with only weak biometry for the passcode. Reading the capabilities
shows nothing and needs no press.

A pass shows that someone could unlock this device just now. It does not tell
a server who they are, so keep your [sign-in](../docs/site/pages/sign-in.md).
It does not encrypt anything either: code that skips the check can still read
what the app stored. To protect a key, keep it in the Keychain or the Android
Keystore under a rule that asks for the person on every read, from an
[app-owned module](AUTHORING.md).

### `@exact/local-network`

On iOS, macOS and Android, finds the devices that announce a service on the
local network, such as a speaker or a sensor. This is the search that Apple
calls Bonjour and Android calls network service discovery
([RFC 6763](https://www.rfc-editor.org/rfc/rfc6763.html)). Other hosts refuse
the package.

Name each service type that the app looks for in `grants`, with `net.dns-sd`
before it. Explain the search for each platform you ship.

```json
{
  "app": { "id": "com.example.speakers", "name": "Speakers" },
  "packages": ["@exact/local-network"],
  "grants": ["net.dns-sd _speaker._tcp"],
  "apple": { "permissions": { "NSLocalNetworkUsageDescription": "Finds the speakers in your home." } },
  "permissions": { "android.permission.CHANGE_WIFI_MULTICAST_STATE": "Finds the speakers in your home." }
}
```

The build adds the types to
[`NSBonjourServices`](https://developer.apple.com/documentation/bundleresources/information-property-list/nsbonjourservices),
without which iOS finds nothing. `exact check` refuses a type that `grants` does
not name, so write the type as text in the call. A new type needs a new build.

`nearbyServices(type)` is a stream. It follows the services while its component
is mounted, and it rests while an Android app is in the background.

```contract
use nearbyServices, NearbyServices from "@exact/local-network"

component App:
  resource nearby = nearbyServices(type="_speaker._tcp") as shape NearbyServices
  view:
    column:
      if nearby.status == "denied":
        text "Allow the local network in Settings to find your speakers."
      if nearby.status == "unavailable":
        text "Connect to the Wi-Fi of your speakers."
      for speaker in nearby.services key=speaker.name:
        text `${speaker.name} at ${speaker.host}:${speaker.port}`
```

`NearbyServices` is `{ status, services }`.

| `status` | Meaning |
|---|---|
| `"searching"` | The search runs. An empty list means that nothing has answered yet. |
| `"denied"` | The app may not use the local network. While iOS or macOS asks the person, the answer is this or `"searching"` with an empty list. |
| `"unavailable"` | The device has neither Wi-Fi nor a wired network, and nothing is found. |

Each entry of `services` has these fields. The list is sorted by name.

| Field | Value |
|---|---|
| `name` | The name that the device announces, unique for the type |
| `host` | Its address, as a URL writes it: `192.0.2.20`, or `[fd00::2]` for IPv6. On iOS and macOS, the name of the device, which ends in `.local` |
| `port` | The port of the service |
| `txt` | The text that it announces beside, a list of `{ key, value }` sorted by key. A value that is not UTF-8 is left out. |

A service enters the list when its address is known. If a device goes away
without a word, it stays until the system stops waiting for it. Android 10 to 13
report no change, so the package asks for each address and its text every ten
seconds there.

iOS and macOS ask the person when the search starts. Android asks nothing. On
Android 17 a person can take the access away in Settings.

To talk to a device that you found, call a function in `app.ts` that requests
`http://${host}:${port}`, with the grant `net.fetch local-network`. See [Talk to
a device on the local
network](../docs/site/pages/typescript.md#talk-to-a-device-on-the-local-network).
A device that speaks something other than HTTP needs an [app-owned
module](AUTHORING.md).

In `app.test.contract`, send the services with `answer events`.

```contract
test "A speaker":
  answer events "nearby" with [at 0 {"status":"searching","services":[{"name":"Kitchen","host":"192.0.2.20","port":8080,"txt":[]}]}]
  expect text "Kitchen at 192.0.2.20:8080"
```

### `@exact/local-server`

All six targets refuse the listener operations.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `bindLoopback` | `host: string`, `port: number` | `ListenerInfo` | `net.listen.loopback` |
| `bindUnixSocket` | `path: string` | `ListenerInfo` | `ipc.listen` |
| `closeListener` | `listenerId: number` | `bool` | `net.listen.loopback` |

`ListenerInfo` is `{ listenerId: number, address: string }`. `host` is
`127.0.0.1`, `::1` or `localhost`, and port `0` picks a free port.

### `@exact/location`

Works on iOS, Android and the web. `exact check` refuses the package for
macOS, Linux and Windows with `contract-module-target-unsupported`. For the position
on a Mac, write [a module of your own](AUTHORING.md).

Add `"@exact/location"` to `packages` and `"geolocation"` to `grants`
in `app.json`. Explain the request for each platform you ship.

```json
{
  "app": { "id": "com.example.nearby", "name": "Nearby" },
  "packages": ["@exact/location"],
  "grants": ["geolocation"],
  "apple": { "permissions": { "NSLocationWhenInUseUsageDescription": "Shows what is near you." } },
  "permissions": { "android.permission.ACCESS_COARSE_LOCATION": "Shows what is near you." }
}
```

| Operation | Options | Result | Grants |
|---|---|---|---|
| `getCurrentPosition` | none | `GeolocationResult` | `geolocation` |
| `geolocationPermission` | none | `GeolocationPermission` | `geolocation` |

`getCurrentPosition` asks for permission if needed and reads the position
once. `GeolocationResult` is `{ status, coords? }`. `coords` is
`{ latitude, longitude, accuracy }` in degrees and metres. It is present
only when `status` is `"located"`.

| `status` | Meaning |
|---|---|
| `"located"` | `coords` holds the position. |
| `"prompt"` | Android could not open the permission dialog, or interrupted it without an answer. Call again from a button. |
| `"denied"` | The person or a device setting refused. |
| `"unavailable"` | The device cannot find its position, or the Android app is no longer on the screen. |
| `"timeout"` | No position arrived within 15 seconds. |

These outcomes are replies, so the mutation succeeds. iOS and the web can
ask when the app opens. Android asks only after a press, but reads the
position when the app opens if permission was given earlier.

`geolocationPermission` reads the current choice without asking.
`GeolocationPermission` is `{ state }`, which is `"prompt"`, `"granted"`
or `"denied"`. Android reports a refusal as `"prompt"`.

The position is approximate, typically within a few hundred metres. A
browser can answer with a reading up to a minute old. Android blurs the
position by a few kilometres and refreshes it at most every ten minutes, so
`coords` can lag behind someone who is moving. The package does not follow
movement, watch regions or read the position in the background.

```contract
use getCurrentPosition, GeolocationResult from "@exact/location"
component App:
  mutation place as shape GeolocationResult
  derive found = match place { case some(p) => p.status, case none => "waiting" }
  action locate:
    send place = getCurrentPosition()
  view:
    column:
      button "Find me" press=locate testId="locate"
      text found testId="status"
```

In `app.test.contract`, supply the reply before the press.

```contract
test "A refusal":
  answer call "getCurrentPosition" with {"status":"denied","coords":null}
  tap "locate"
  expect text "status" == "denied"
```

### `@exact/maps`

Add `"packages": ["@exact/maps"]` to `app.json`. On iOS and macOS,
`map` displays a MapKit view. It needs no API key or location permission.
On a Mac with Xcode, run `exact dev ios` to try the map in the iOS
simulator. Exact links the app again on every save. The command stops if
the app uses a feature that this preview cannot link, such as an HTTP data
source, `app.ts`, `share_target`, `dataActor`, `frame_health` in `"core"`
mode, an associated domain or background audio. For these, build a
[standalone Simulator app](https://exact.expo.dev/docs/platforms/ios#build-a-standalone-simulator-app)
from a clone of Exact. The
[simulator build plan](AUTHORING.md#build-for-a-phone) lists other features
that prevent linking.

On Android and the web, [MapLibre](https://maplibre.org) draws the map from a
[style](https://maplibre.org/maplibre-style-spec/) and tile sources that you
serve. Name the style in `app.json`:

```json
{ "config": { "@exact/maps": { "styleUrl": "https://example.com/style.json" } } }
```

On the web, run `npm install maplibre-gl@5.24.2` in the app. The address can
also start at your site, as `/style.json` does. The browser needs WebGL 2 and
permission to run blob workers.

On Android, build a standalone app. The build links MapLibre Native with
Gradle. It adds about 11 MB to the app and asks for no device permission.
Start the address with `https://`, or write the path of a file such as
`assets/style.json` and list that file under `assets` in `app.json`.

Other targets refuse the package by name.

```contract
use Map, MapCenter, MapRegion from "@exact/maps"

component App:
  state north = 0
  state selected = "Choose a price"
  derive a = MapCenter(latitude=37.78, longitude=-122.42)
  derive b = MapCenter(latitude=37.78, longitude=-122.40)
  derive c = MapCenter(latitude=37.80, longitude=-122.42)
  action select(id: string):
    selected = id
  action moved(region: MapRegion):
    north = region.bounds.north
  view:
    column:
      map center=a zoom=12 width="100%" height=320 onregionchange=moved markerpress=select unavailable=select:
        map-polygon id="area" coordinates=[a, b, c] color="#164985" fillColor="#64b5f680" width=2 zIndex=0
        map-polyline id="metro" coordinates=[a, b] color="#d42e12" width=4 zIndex=1
        map-marker id="flat" coordinate=a label="$249"
      text selected
      text `North: ${north}`
```

Give the map a width and height. The center uses degrees. Each increase
of one in `zoom` doubles the scale. Both the requested and reported zoom
are clamped to the range 0 to 22. MapKit may limit the scale further.

If a card covers the bottom of the map, bind
`cameraPaddingBottom=(card ? 88 : 0)` for an 88 px card. This lifts the
logo, legal link and bottom controls and centers the camera in the
remaining area. Use a nonnegative height in CSS pixels. If the bottom
34 px of the screen are unsafe, a map that reaches the screen edge
reserves 122 px. A map ending at the safe edge reserves 88 px. Omit the
prop or set it to zero to keep only the safe insets, which the web map
does not have. See the
[places example](packages/maps/tests/places/app.contract).

After a pan, pinch or camera update settles, `onregionchange` receives
the visible `center` and `bounds` along with `zoom`. The bounds have `north`,
`south`, `east` and `west` in degrees. When the map crosses the
antimeridian, `east` is less than `west`.

Filtering places or changing the padding preserves a pan. The bounds
describe the area above the card. To recenter, bind both values to state, update
them from each settled region, then set them to the starting values.

Keep each `id` unique within its kind. Keep it stable to edit a child in
place. Children can stand in `if` and `for`. In a loop, the `key` is the
`id` of a child without one:

```contract
for shop in shops key=shop.id:
  map-marker coordinate=shop.at label=shop.name image=(shop.id == chosen ? "assets/shop-on.png" : "assets/shop.png") anchor="bottom"
```

A list that is already in state can also be bound to `polylines`, `polygons`
or `markers` as `MapPolyline`, `MapPolygon` or `MapMarker` records.

A marker with an `image` is that picture in place of the pin and its text.
Write the path of a PNG, JPEG or WebP file under `assets/`, or on iOS and
macOS an SF Symbol such as `"symbol:sf/cup.and.saucer.fill"`. One pixel of
the file is one logical pixel. With `@2x` or `@3x` at the end of its name it
is a half or a third of one. The center of the picture is on the coordinate.
With `anchor="bottom"` it is the middle of the bottom edge. Assistive
technology reads the `title`, or the `label` when there is none.

`offsetX` and `offsetY` move a marker right and down in logical pixels, at
every zoom. When markers can cover each other, give the less important ones a
`collisionPriority` from 0 to 999. The map hides a marker while one with a
higher priority, or with none, covers it. A hidden marker takes no tap, and
assistive technology skips it, except on iOS, where MapKit lists every marker
to VoiceOver. It returns when the map has room for it. In this example the
station name gives way to the price:

```contract
map-marker id="station" coordinate=station label="Central Station" offsetY=28 collisionPriority=1
map-marker id="flat" coordinate=flat label="$249"
```

On iOS and macOS, `mapType` sets the look of the map: `"standard"`,
`"muted"` for a quiet map behind your own markers, `"satellite"` or
`"hybrid"`. On Android and the web the style file does this.

Use two distinct points for a line and three for a polygon. The map closes
the polygon. Use positive widths in logical pixels and `#rrggbb` or
`#rrggbbaa` colors. Higher `zIndex` draws later. Ties follow list order,
polygons first. Markers sit above both and send their ID to `markerpress`.
Invalid data on first use prevents the map from opening. Once the map is
open, an invalid center or child sends a message to `unavailable` and
leaves the last valid map in place. On Android, `unavailable` also says once
that the style did not load, and the map appears by itself when the network
returns. On a device without OpenGL ES 3 it says so, and no map appears.

#### Many places from one file

Each marker is a view of its own, so cap a list of markers at about 200. For a
directory of thousands of places, put them into one
[GeoJSON](https://datatracker.ietf.org/doc/html/rfc7946) file. On Android and
the web, `map-points` draws all of its points without a view for each:

```contract
use Map, MapCenter, MapFilter from "@exact/maps"

component App:
  state kinds: string[] = []
  state selected = ""
  action open(id: string):
    selected = id
  action cafes:
    kinds = ["cafe"]
  view:
    column:
      map center=MapCenter(latitude=47, longitude=8) zoom=5 width="100%" height=480 pointpress=open:
        map-points src="assets/places.geojson" cluster color="AccentColor" filter=(kinds.length == 0 ? none : some(MapFilter(property="kind", values=kinds)))
      button "Cafés" press=cafes
      text selected
```

- `src` is a file under `assets/` or an `https://` address. On Android, list
  the file under `assets` in `app.json`. On the web, another origin has to
  allow the request with
  [CORS](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/CORS).
- The file is a `FeatureCollection` of `Point` features. Each has its own
  `id` beside its `geometry`, a text or a whole number. `exact check` reads a
  file of the app and refuses another shape or a missing ID. The map reports
  such a file from a server, or one that does not arrive, through
  `unavailable`.
- `cluster` draws near points as one circle with their number. A press on it
  moves in until it opens and then sends `onregionchange`, as a pan does.
- `pointpress` receives the ID of a pressed point. With more than one
  `map-points`, use IDs that differ between the files.
- `color` is `AccentColor`, which is the default, `#rrggbb`, `#rrggbbaa` or a
  `light-dark()` of two of these. The points follow dark mode, and on the web
  the page does so once the app uses a color with a dark side elsewhere. On
  Android, `AccentColor` is the device's accent. For a color of the app, write
  it here.
- `filter` shows the points whose text property has one of the values. An
  empty list shows no point, and `none` shows all. A change sends only the name
  of the property and the values to the map, and leaves the camera alone.

Assistive technology does not find these points, since they are part of the
picture. Show the places in a list beside the map too, and let a row open the
same card.

iOS and macOS do not draw `map-points` yet, and `exact check` refuses it there.
Show `map-marker` for the places within the bounds of `onregionchange`.

### `@exact/media`

Records audio from the microphone, takes photos with the camera and
records video with sound. The web records audio and takes photos.
Standalone iOS, Android and macOS apps can use the two audio operations
[where packages run](#where-packages-run). The same iOS apps can use the
three video operations. All four hosts support the
[`audioLevel` stream](#show-a-live-recording-level). On the web, iOS and
Android, [`playbackLevel`](#show-the-level-of-a-playing-sound) follows a
playing `audio`.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `startAudioRecording` | none | none | `media.microphone` |
| `stopAudioRecording` | none | `RecordingOutput` | `media.microphone` |
| `startVideoRecording` | none | none | `media.camera`, `media.microphone` |
| `setVideoRecordingMuted` | `muted: bool` | none | `media.camera`, `media.microphone` |
| `stopVideoRecording` | none | `RecordingOutput` | `media.camera`, `media.microphone` |
| `takePhoto` | none | `string` | `media.camera` |

On iOS, add both `NSCameraUsageDescription` and `NSMicrophoneUsageDescription`
under `apple.permissions` for video. Call `startVideoRecording()` from a button
press to record the front camera at 640 × 480 and the microphone together.
The first video frame starts the file. On iOS 16, video follows the app
window’s orientation at the start of the take and defaults to portrait
when the orientation is unknown.
Use `setVideoRecordingMuted(muted=true)` for silence and `muted=false` to
restore sound. Finish with `send stopped = stopVideoRecording()`, where
`stopped` is a mutation of shape `RecordingOutput`. The result points to one
MP4 with H.264 video and AAC audio.

Stop before ten minutes and keep the app in the foreground. An interruption,
a clock failure or reaching the limit discards the take. You can start
again immediately. Muting or stopping a discarded take reports
`NotRecording`. Only one recording can run at a time.

`RecordingOutput` is `{ durationMs: number, fragmentedMp4: bool, path: string? }`.
On iOS and the web, match `result.path` and pass the string in `some(path)` to a
`local/` provider. Each finished clip has its own `app:/tmp/` file.
Cancelling before the microphone opens yields no file.

Declare `requires fs.read` in the provider's `module.contract` and add
`"fs.read app:/tmp"` to the app's `grants`. To discard a clip, declare `requires fs.write` and
grant `"fs.write app:/tmp"`. Each read returns a fresh copy. The session
deletes any remaining clips when it ends.

- On iOS, add `apple.permissions.NSMicrophoneUsageDescription` to
  `app.json` and start recording from a foreground user action. Capture
  stops after ten minutes or when iOS interrupts it. Call
  `stopAudioRecording()` to finish early or collect the finished clip
  before starting another. Its duration comes from the audio frames.
  An interruption can leave a shorter clip. If the encoder fails or
  the file has no frames, the call fails.
  In the Swift provider, use `try await self.context.readFile(path, for: call)`
  for the bytes and `try await self.context.removeFile(path, for: call)`
  to discard them. Pass the operation's `CallContext` as `call`.
- On the web, use `await storage.fs.readFile(path)` and
  `await storage.fs.rm(path)` in `implementation({storage})`.

`takePhoto` returns a `blob:` URL for the photo. It fails with
`CameraUnavailable` when the browser refuses camera access or finds no
camera.

#### Offer a recording control on iOS

For a standalone, single-window development build from source, copy the
[recording example](packages/media/tests/record-control/app.json). Set
`host.ios.minimumOS` to `"18.0"` or later and include `"audio"` in
`host.ios.backgroundModes`. The `controls` entry adds a WidgetKit button,
a recording intent and a Live Activity with elapsed time. With
`"authentication": "always"` the intent requests no unlock.

Use [both recording actions](packages/media/tests/record-control/app.contract).
Run `exact build ios --sdk simulator` in the app directory. Record and stop
once in the app to grant microphone access and clear the first take. A press
without permission starts a Live Activity that says to open the app, and the
app asks for the microphone there. Collect a control recording with the same
Stop action. It stays available if iOS closes the window in the background. An
`audioLevel()` reader can join a take in progress or follow the next press.
Recording while locked still needs verification on a signed phone.

#### Show a live recording level

Add `@exact/media` to `packages` and `media.microphone` to `grants`.
Explain the microphone use in `apple.permissions.NSMicrophoneUsageDescription`
on iOS and macOS and in `permissions["android.permission.RECORD_AUDIO"]`
on Android. Start recording from a foreground button press.

`audioLevel()` reads the recorder's linear peak amplitude every 60 ms.
Silence is 0 and full scale is 1. A slow view gets the latest peak.
Subscribing never opens the microphone. Stopping returns the level to 0,
and it stays 0 while a video records.
Cancelling the resource stops observation and leaves the recording alone.
If the browser blocks Web Audio, the level resource fails and the recorder
can still finish the clip.

The voice meter keeps the last 28 readings. Each tick keeps at most 27 old
bars and adds the latest peak. Starting a new recording clears the old bars.

```contract
use audioLevel, startAudioRecording, stopAudioRecording, RecordingOutput from "@exact/media"

component App:
  resource level = audioLevel() as shape number
  mutation clip as shape RecordingOutput
  state active = false
  state bars: number[28] = []
  action record:
    bars = []
    active = true
    startAudioRecording()
  action stop:
    active = false
    send clip = stopAudioRecording()
  action sample:
    bars = bars.slice(-27).concat([level])
  task history when active:
    every(60, sample)
  view:
    column:
      button "Record" disabled=active press=record
      button "Stop" disabled=(!active) press=stop
      text `Level ${level}`
      row testId="bars" align-items="center" gap=2 height=60:
        for peak, i in bars key=i:
          row width=6 height=max(2, peak * 60) background-color="AccentColor"
```

#### Show the level of a playing sound

On the web and in a standalone iOS or Android app without collections,
`playbackLevel(id="…")` reads how loud an `audio` is at the moment that is
heard, about every 60 ms. Silence is 0 and full scale is 1. On iOS, the app must
also omit Canvas drawers, `surfaces` and `worlds`. Add `@exact/media` to
`packages`. It needs no microphone and no grant.

```contract
use playbackLevel from "@exact/media"

component App:
  resource level = playbackLevel(id="note") as shape number
  state paused = true
  action toggle:
    paused = !paused
  action halted:
    paused = true
  view:
    column gap=20:
      audio "assets/note.m4a" id="note" paused=paused pause=halted ended=halted
      button (paused ? "Play" : "Pause") press=toggle
      row width=200 height=12:
        row width=(200 * level) height=12 background-color="AccentColor"
```

The level includes the element's `volume` and `muted`, but not the volume
of the device. It is 0 at a pause, at the end and while the sound waits for
its file. A slow view gets the latest value. In a list, give the `audio` of
each row its own `id`, such as `id=note.id`.

An iOS app that reads a level measures each of its sounds as the player decodes
it. For a live stream (HLS) the resource fails, and the sound plays on.

When a sound starts to play, a web page or an Android app also reads its file
for the level. Until it has that part of the file, the level is 0. The resource
fails, and the sound plays on, if

- the sound is longer than 10 minutes,
- it is a live stream, or
- on the web, the file comes from another site that does not allow the page to
  read it with [CORS](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/CORS).

After a failure, run `retry level` in an action, for example when it changes
the `src`. Other hosts refuse `playbackLevel`.

### `@exact/notifications`

The web supports local reminders and Web Push. Standalone macOS and Android
apps without collections support `scheduleLocal` and `cancelLocal`, and Android
[push through Firebase](#push-on-android). Linux also supports device-local
collections and an optional `app.ts` worker. Omit `app.ibc`, `rust.module.package`,
`host.linux.updates`, `host.linux.drawing`, kept secrets and live activity
calls such as `startActivity`. Linux reminder windows also exclude command
controls such as checkboxes and shortcuts, clipboard writes, `exactPage`,
network requests, remote images and other native modules or views. Without
collections or `app.ts`, they can use [`readText`](#exactclipboard).
Standalone iOS apps without
collections, Canvas drawers or `worlds` support `scheduleLocal`, `cancelLocal`
and registration with Apple Push Notification service (APNs).

| Operation | Options | Result | Grants |
|---|---|---|---|
| `scheduleLocal` | `id: string`, `title: string`, optional `body: string`, `requestPermission: bool`, `at: number` or `daily: string` (iOS and macOS), `tapUrl: string` (Android and Linux), and `channelId: string`, `group: string` and `groupSummary: bool` (Android) | none | `notifications.deliver` |
| `cancelLocal` | `id: string` (iOS, macOS, Android and Linux) | none | `notifications.deliver` |
| `subscribePush` | none | `PushSubscription` | `notifications.push` |
| `unsubscribePush` | none | none | `notifications.push` |
| `setAppBadge` | `count: int` (iOS, macOS and the web) | none | `notifications.deliver` |
| `clearAppBadge` | none (iOS, macOS and the web) | none | `notifications.deliver` |

`PushSubscription` is `{ token: string, apnsEnvironment: string?, provider: string? }`.

Add `@exact/notifications` to `packages` and `notifications.deliver` to
`grants` in `app.json`. To ask for permission and show a notification,
call the operation directly from a button press.

```contract
use scheduleLocal from "@exact/notifications"
component App:
  action remind:
    scheduleLocal(id="review", title="Read", body="Chapter 3", requestPermission=true)
  view:
    button "Notify" press=remind
```

The body can use up to 4096 UTF-8 bytes. Omit `requestPermission` to post
without asking. The person can change a prior denial in system or site
settings. On the web, use a [secure context](https://developer.mozilla.org/en-US/docs/Web/API/Notification/requestPermission_static)
with support for page notifications. Apple uses the app's
[notification authorization](https://developer.apple.com/documentation/usernotifications/unusernotificationcenter/requestauthorization%28options%3Acompletionhandler%3A%29).
A reminder without a time belongs to the current session. On Android and in
apps installed on Linux, one with a destination stays on screen after the
session ends. Use an id for one reminder at a time: a later call with the id
replaces it.

#### Remind at a set time

On iOS and macOS, pass `at` to show a reminder once, as epoch milliseconds, or
`daily` to show it every day at a local time.

```contract
use scheduleLocal, cancelLocal from "@exact/notifications"
component App:
  resource time = exactTime()
  action start:
    scheduleLocal(id="end", title="Fast complete", at=time.epochAtZero + performanceNow() + 16 * 3600000, requestPermission=true)
  action everyMorning:
    scheduleLocal(id="morning", title="Time to start your fast", daily="08:30", requestPermission=true)
  action stop:
    cancelLocal(id="end")
  view:
    column:
      button "Start a fast" press=start
      button "Remind me every morning" press=everyMorning
      button "End early" press=stop
```

The system keeps a reminder with a time after the window closes and after the
app ends. It waits until it shows, or until any window or a later run of the app
calls `cancelLocal` with its id or `scheduleLocal` with the same id. A reminder
also shows while the app is in front.

- A time in `at` that has passed shows the reminder at once.
- `daily` takes hours and minutes from `"00:00"` to `"23:59"`, as an `input`
  with `type="time"` gives them. It follows the device's clock, so the
  reminder stays at 08:30 when the time zone or daylight saving time changes.
- iOS keeps [the 64 reminders](https://developer.apple.com/documentation/uikit/uilocalnotification)
  of an app that are due first. One with `daily` counts once.

`exact check` refuses `at` and `daily` for Android, Linux and the web, where a
reminder shows when the call runs. Windows has no `scheduleLocal`. An app that
also ships for one of them makes the call under
`if page.platform == "ios" || page.platform == "macos":`, as
[Call a package on some platforms only](#call-a-package-on-some-platforms-only)
shows.

For `scheduleLocal` on Android, explain `android.permission.POST_NOTIFICATIONS`
under `permissions` in `app.json`. Android 13 and later show the
[system request](https://developer.android.com/develop/ui/compose/notifications/notification-permission)
after a press that passes `requestPermission=true`. Earlier versions allow
notifications from installation. The call fails while notifications are
off for the app or for the channel. A reminder shows at once. Reuse an id
to replace a reminder.

A reminder shows on an Android channel with the app's name. To give some
reminders their own importance and sound, declare a channel in `app.json`
and pass its id, as in `channelId="urgencies"`:

```json
{
  "host": {
    "android": {
      "notificationChannels": [
        { "id": "urgencies", "name": "Urgencies", "importance": "high", "sound": "assets/urgency.wav" }
      ]
    }
  }
}
```

`importance` is `min`, `low`, `default` or `high`, and defaults to
`default`. The last two make a sound: the one that `sound` names, or the
phone's own. The compiler refuses a literal id that `app.json` does not
declare, and a computed one fails the call.

Android [keeps a channel's importance and sound](https://developer.android.com/develop/ui/views/notifications/channels#UpdateChannel)
once the app has posted a reminder, and the person can change them in
Settings. To change them in an update, declare a channel with a new id.
You can replace the contents of the sound file. To change the channel with
the app's name, declare one with the id `default`. Other hosts ignore
`channelId`.

Pass `tapUrl=path("note", note.id)` to open a declared route when the
person taps the reminder. The path reaches the running app as an external
navigation, or starts the app there. If the installed version no longer has
the route, the app starts at its start page. Without `tapUrl`, a tap only
opens the app.

Android 16 shows two or more reminders of an app as one bundle, and a tap on
the closed bundle also opens only the app. To open a route from the closed
bundle, give its reminders one `group` and post a summary for them:

```contract
use scheduleLocal, cancelLocal from "@exact/notifications"
routes nav:
  home "/" Home:
    trip "/trip" Trip
component App:
  view:
    main width="100%" height="100%":
      outlet
component Home:
  action specimen(id: string, title: string, count: number):
    scheduleLocal(id=id, title=title, group="field-trip", requestPermission=true)
    scheduleLocal(id="trip", title="Field trip", body=`Specimens: ${count}`, tapUrl=path("trip"), group="field-trip", groupSummary=true)
  action finish:
    cancelLocal(id="trip")
  view:
    column:
      button "Add a fern" press=specimen("fern", "Fern", 1)
      button "End the trip" press=finish
component Trip:
  view:
    text "Field trip"
```

The summary is a reminder with its own id, text and `tapUrl`. Post it again
when the group changes. It makes no sound beside a new reminder. The closed
bundle lists the titles of its reminders, and the summary's own text shows
when no other reminder is left. Removing or tapping the summary removes
[its whole group](https://developer.android.com/develop/ui/views/notifications/group).
Removing the last other reminder leaves the summary, so call `cancelLocal`
for both. Calls made while the permission request is open wait for its answer,
so pass `requestPermission=true` in the first call of a press.

Other hosts ignore `group` and `groupSummary`, so a summary is one more
reminder there. In an app that also ships for iOS, macOS or the web, post it
under `if page.platform == "android":`. A Linux app that calls `scheduleLocal`
cannot call `exactPage`, so leave the summary out there.

On Linux, the [XDG notification portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Notification.html)
takes the title and optional body. The desktop controls whether to
display the reminder. `requestPermission` opens no prompt. A missing
portal fails the call with `Unavailable` and an explicit denial with
`PermissionDenied`.

Use an id with at least one non-whitespace character. The id, title and
body must be free of null characters. Reuse the exact id to replace a
reminder. For each id in an action, only the last valid post or
cancellation goes to the portal. Each session can post up to 128 distinct
ids. Linux does not support push registration.

On Linux, pass `tapUrl=path("note", note.id)` to open a declared route
when the user clicks the reminder. A running app presents its window
and handles the path as an external navigation. Install the Debian
package for launch after exit. Its desktop entry and D-Bus service
open the app directly at the path. This requires xdg-desktop-portal
1.20 or later. Each click target works once and expires after seven days
or when the desktop clears the user runtime directory. The installed app
keeps up to 128 of the newest targets across exits. If an upgrade removed the
destination, the app launches at its start page. On exit, the app withdraws
reminders without a destination and all reminders from uninstalled builds.

To dismiss a reminder on iOS, macOS, Android or Linux, import `cancelLocal`
from the same package and call `cancelLocal(id="review")`. It uses the same
grant and removes a reminder that waits or shows. On Android it also removes a
reminder that an earlier run of the app posted, and on iOS and macOS one [with
a time](#remind-at-a-set-time). A reminder without a time belongs there to the
window that posted it. On Linux it withdraws only the current session's post. An unknown or already withdrawn id has no effect. The app can
reuse the id to post again.

In `exact test`, put `prefer permission.notifications granted` or
`prefer permission.notifications denied` before the step that calls
`scheduleLocal`, `setAppBadge` or `clearAppBadge`. Put the preference above the
first test to set a default for the file. A denial fails the call with
`PermissionDenied`. You can also supply a reply with `answer call "scheduleLocal" with null` or
`fail call "scheduleLocal" as unavailable times 1`. Without a preference
or a reply, the test fails when the app makes one of these calls.

#### Show a number on the app's icon

`setAppBadge` puts a number on the app's icon, and `clearAppBadge` or a count
of zero takes it away. The two calls need the `notifications.deliver` grant and
no push setup.

```contract
use setAppBadge, clearAppBadge from "@exact/notifications"
component App:
  state due = 3
  action review:
    let left = due - 1
    due = left
    setAppBadge(count=left)
  action skip:
    due = 0
    clearAppBadge()
  view:
    column:
      button "Review" press=review disabled=(due == 0)
      button "Skip the rest" press=skip
```

| Host | What happens |
|---|---|
| iOS | The first call with a count above zero asks for permission to notify, so make it after a press. The system asks once for alerts, sounds and badges together. The number stays when the app ends. |
| macOS | The Dock shows the number while the app runs. No permission is needed. |
| Web | An installed app shows the number where the browser has the [Badging API](https://developer.mozilla.org/en-US/docs/Web/API/Navigator/setAppBadge#browser_compatibility): Chrome and Edge on macOS and Windows, and Safari on macOS and iOS. Safari on iOS needs permission to notify. Elsewhere, as in Firefox, the call fails with `Unavailable`. |

`exact check` refuses both calls on Android, where a launcher counts the app's
notifications itself, and on Linux and Windows. An app that also ships there
makes them [on the other platforms only](#call-a-package-on-some-platforms-only).

A refused permission fails the call with `PermissionDenied`. `app.ts` can catch
it and tell the page:

```ts
import { setAppBadge } from "@exact/notifications";

export async function showDue(count: number): Promise<{ shown: boolean }> {
  try {
    await setAppBadge({ count });
    return { shown: true };
  } catch {
    return { shown: false };
  }
}
```

A push can carry a number too, in `aps.badge`. The last one to arrive or to be
set is the one that shows, so after a push correct it with `setAppBadge` when
the app opens. `scheduleLocal` leaves the number as it is.

#### Register for push

Add `notifications.push` to `grants`. On iOS, enable push on the app identifier
and use a matching provisioning profile. On Android, add Firebase, and on the
web, set the public key, as described below. Request registration from a button
press.

```contract
use PushSubscription, subscribePush, unsubscribePush from "@exact/notifications"

source saveToken(token: string, provider: string, environment: string) -> bool:
  url "https://api.example.com/phones"
  method "POST"
  body json

component Alerts:
  state on = false persist
  mutation registered as shape PushSubscription then report
  mutation saved as shape bool
  action enable:
    on = true
    send registered = subscribePush()
  action disable:
    on = false
    unsubscribePush()
  action renew:
    if on:
      send registered = subscribePush()
  action report:
    match registered:
      case some(phone):
        send saved = saveToken(phone.token, phone.provider ?? "", phone.apnsEnvironment ?? "")
      case none:
        on = false
  task launch mount:
    after(1, renew)
  view:
    column:
      button "Enable alerts" press=enable
      button "Stop alerts" press=disable
      if (failure(registered)?.code ?? "") == "PermissionDenied":
        text "Notifications are off. Allow them in Settings."
```

A refused permission fails `subscribePush` with `PermissionDenied` on iOS,
Android and the web, whether the person refuses now or did so earlier. In
`exact test`, use
`fail call "subscribePush" as error "PermissionDenied" times 1` for that case.

Add the origin of your service to `grants`. A token can change, so this app
registers again at each launch while alerts are on. `provider` is `"apns"` on
iOS and `"fcm"` on Android, so your service knows which of them takes the
token.

On iOS, `token` is a hex string. The development build answers `sandbox` in
`apnsEnvironment` and a distribution build `production`.
Unregistering applies to the app on this device. Remove the token
from your server when the user opts out. The OS delivers visible alerts.
Silent background wakes and notification actions are outside this API.
See [Registering your app with APNs](https://developer.apple.com/documentation/usernotifications/registering-your-app-with-apns).

#### Push on Android

Messages arrive through [Firebase Cloud Messaging](https://firebase.google.com/docs/cloud-messaging),
on phones with Google Play services. Add the app to a Firebase project under
its package name, which is `host.android.applicationId` or `app.id`. Save the
`google-services.json` that Firebase gives you beside `app.json`, and explain
`android.permission.POST_NOTIFICATIONS` under `permissions`. The build needs
Gradle on `PATH` and downloads Firebase once. Only an app that calls
`subscribePush` or `unsubscribePush` contains it.

`subscribePush()` asks for permission if needed and returns the registration
token of this phone. Firebase can
[replace it](https://firebase.google.com/docs/cloud-messaging/manage-tokens),
and the next call returns the new one. `unsubscribePush()` deletes it.

Send messages with the [HTTP v1 API](https://firebase.google.com/docs/cloud-messaging/send/v1-api):

```json
{
  "message": {
    "token": "<token>",
    "notification": { "title": "Fire", "body": "House 12" },
    "data": { "navigate": "/alarms/12" },
    "android": { "priority": "high", "notification": { "channel_id": "urgencies", "tag": "house-12" } }
  }
}
```

The message shows whether the app is open, in the background or closed.
`channel_id` names a channel that `app.json` declares. Without one, or with one
that `app.json` lacks, the message shows on the channel `default`. A tap opens
the route in `navigate`, as `tapUrl` does for a reminder. A message replaces an
earlier one with the same `tag`. While the app is not open, the small icon is
your app icon, drawn in one color. Android delivers nothing to an app that the
person stopped in Settings, until they open it.

A message without `notification` can also show: put `title`, `body`,
`channelId`, `tag` and `navigate` in `data`. Without a title and a body it
shows nothing and does not run the app's code.

The app gets no event for a message. Read the new data in the route that the
tap opens, and when `page.visibilityState` becomes `"visible"`.

#### Web Push

Set `config["@exact/notifications"]["web.vapidPublicKey"]` in `app.json`
to your sender's public VAPID key, an uncompressed 65-byte P-256 point
encoded as base64url without padding. Keep the private key on the server.

Serve the app over HTTPS. If you set a Content Security Policy, allow
`worker-src 'self'`. Only a build that uses push registration ships
`exact-pkg/notifications/push-worker.js`. The worker's scope is that
directory, leaving the page's own worker in place.

`subscribePush()` requests permission if needed. A refusal gives
`PermissionDenied` and a browser without Web Push gives `Unavailable`.
Send `token` to your server over HTTPS. It holds the browser's
[subscription](https://developer.mozilla.org/en-US/docs/Web/API/PushManager/subscribe)
as JSON with an endpoint and keys. The web leaves `apnsEnvironment` and
`provider` empty.
When the user opts out, call `unsubscribePush()` and remove the subscription
on your server.

Send a [declarative payload](https://webkit.org/blog/16535/meet-declarative-web-push/)
such as this one.

```json
{
  "web_push": 8030,
  "notification": {
    "title": "Review", "body": "Chapter 3", "tag": "note",
    "navigate": "https://example.org/notes/3", "data": {"id": 3}
  }
}
```

The worker shows the notification even with the page closed. A click
focuses or opens the destination under the app's base URL. If the destination
is missing or outside the app, the worker uses the app root and leaves
`navigate` empty on both receipt and click.

In an open web page, import `PushEvent, pushEvents` and declare
`resource alert = pushEvents() as shape PushEvent` as in
[Alerts](packages/notifications/tests/alerts/app.contract).
`alert.kind` is `push` on display and `notificationclick` on a click.
The other fields are strings. Read `title`, `body`, `tag`, `action`,
`navigate` and the JSON text in `data`. The stream needs only the
`notifications.push` grant and never prompts for permission.

### `@exact/oauth`

All six targets refuse the OAuth sign-in and refresh operations.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `signIn` | `issuer: string` | `TokenBundle` | `net.fetch` for the origin of `issuer` |
| `refresh` | none | `TokenBundle` | `net.fetch` for the issuer's origin |

`TokenBundle` is `{ accessToken: string, expiresAtSecs: number }`.
`exact check` refuses both operations on every target with
`manifest-grant-scope-owed`, because `app.json` cannot yet scope a grant
to an origin. For an app that signs in to its own backend, see the
[account sign-in](BUILTINS.md#sign-in-to-an-account) built-ins.

### `@exact/passkeys`

Create a passkey for an account on your server, and sign in with it.
Standalone iOS, macOS and Android apps and the web can use this package.
`exact check` refuses it for other targets.

For iOS and macOS, set `passkeys.rpId` to the domain that the passkeys belong
to. WebAuthn calls it the relying party ID. Android and the web need no
setting.

```json
{
  "app": { "id": "com.example.notes", "name": "Notes" },
  "packages": ["@exact/passkeys"],
  "grants": ["passkeys"],
  "config": { "@exact/passkeys": { "passkeys.rpId": "example.com" } }
}
```

| Operation | Options | Result | Grants |
|---|---|---|---|
| `create` | `options: string` | `PasskeyResult` | `passkeys` |
| `get` | `options: string` | `PasskeyResult` | `passkeys` |
| `isSupported` | none | `bool` | `passkeys` |

A WebAuthn library on your server makes the `options` and checks the
answer. Both travel as the JSON text that
[WebAuthn defines](https://www.w3.org/TR/webauthn-3/#sctn-parseCreationOptionsFromJSON),
so the library needs no changes for Exact. Pass its creation options to
`create` and its request options to `get`. The challenge in them must come
from the server, which accepts it once. A challenge made in the app proves
nothing.

`PasskeyResult` is `{ status, credential?, prf?, message? }`. Send
`credential` to the server when `status` is `"completed"`.

| `status` | Meaning |
|---|---|
| `"completed"` | `credential` holds the response for the server. |
| `"cancelled"` | The person closed the sheet. Apple's systems and browsers also answer this when the device has no passkey for the account. |
| `"missing"` | Android has no passkey for the account. It can offer one from another device first, and closing that sheet is `"cancelled"`. |
| `"exists"` | A passkey in `excludeCredentials` is already on this device. Before iOS 17.4 the system does not check this list. |
| `"unsupported"` | This app or device cannot make a passkey that fits the options. |
| `"refused"` | The system refused the app, most often because the domain does not name it, or the browser refused the page's domain. `message` says why. |

These outcomes are replies, so the mutation succeeds. Options that the
package cannot read fail the call. In Contract, the code is
`invalidArgument` on iOS and macOS, `error` on Android and `refused` on the
web.

`create` and `get` need a press and show the system's sheet. Load the
options before the press, so that the button can pass them on. Load new ones
after each attempt.

```contract
use get, PasskeyResult from "@exact/passkeys"

type Challenge = { options: string }

type Session = { name: string }

source signInOptions() -> Challenge:
  url "https://example.com/passkeys/options"

source signIn(credential: string) -> Session:
  url "https://example.com/session"
  method "POST"
  body json

component App:
  resource challenge = signInOptions() as shape Challenge else empty()
  mutation signed as shape PasskeyResult then finish
  mutation session as shape Session
  derive credential = match signed { case some(s) => s.credential ?? "", case none => "" }
  action enter:
    send signed = get(options=challenge.options)
  action finish:
    refresh challenge
    if credential != "":
      send session = signIn(credential)
  view:
    column:
      button "Sign in with a passkey" press=enter disabled=(challenge.options == "")
      if failed(signed) || failed(session):
        text "Could not sign in. Try again." role="status"
      text (match session { case some(s) => `Hello, ${s.name}`, case none => "" })
```

Here the server answers `{"options": "…"}` with the library's options as
JSON text in the string. It receives `{"credential": "…"}` and parses that
string before it calls the library.

In an app, options need `rp.id` for `create` and `rpId` for `get`, because an
app has no page address to take them from. Apple's passkeys use ES256 (`-7`).
The package does not use security keys on iOS and macOS, so `create` answers
`"unsupported"` for `authenticatorAttachment: "cross-platform"` or when
`pubKeyCredParams` leaves out ES256. On Android and the web, the password
manager or the browser decides which authenticators it offers.

#### Derive a secret from a passkey

Add the WebAuthn
[`prf` extension](https://www.w3.org/TR/webauthn-3/#prf-extension) to the
options to derive 32 bytes that only this passkey can produce, such as a key
that encrypts the person's notes. This needs iOS 18, macOS 15, or a browser
or Android password manager that [supports `prf`](https://developer.mozilla.org/en-US/docs/Web/API/Web_Authentication_API/WebAuthn_extensions#browser_compatibility).

```json
{ "extensions": { "prf": { "eval": { "first": "bm90ZXMta2V5LXYx" } } } }
```

`result.prf` is `{ enabled, first?, second? }`. `enabled` is false when the
system, browser, password manager or passkey cannot derive values. `first` and
`second` are base64url. They stand beside `credential` and not inside it, because
`credential` goes to your server and the derived values must not
([WebAuthn 10.1.4](https://www.w3.org/TR/webauthn-3/#prf-extension)). Some
devices derive values only in `get`, so call it if `create` answers `enabled`
without `first`. `evalByCredential` works in `get`, for credentials that
`allowCredentials` names. Do not log the values or keep them outside
[`secret.keep`](../contract/reference/APP-JSON.md#grant-lines).

#### Connect your domain

The web needs no file. Serve the app over HTTPS from the domain in `rp.id`, or
from a subdomain of it, so that a passkey made in the iOS app also works on
the site. For development, open the page at `localhost` and use `localhost` as
the ID, because an IP address cannot own passkeys. `isSupported` answers false
before Chrome 129, Firefox 119 and Safari 18.4, and on any other page without
HTTPS.

For iOS and macOS, serve this file at
`https://example.com/.well-known/apple-app-site-association` with your team
and app ID.

```json
{ "webcredentials": { "apps": ["A1B2C3D4E5.com.example.notes"] } }
```

Enable
[Associated Domains](https://developer.apple.com/documentation/xcode/supporting-associated-domains)
for the app ID. The iOS build writes `webcredentials:example.com` into the
app's entitlements. Changing `passkeys.rpId` needs a new build.

Try `create` and `get` in an app signed by your team. The file names an app
by its team, which a Simulator build does not have, so the Simulator answers
`"refused"`.

A Mac app needs a provisioning profile for this entitlement. Run
`exact build macos --unsigned`, embed the profile and sign with the
entitlements file that the build writes beside the app. Without the
entitlement, as in `exact dev macos`, `isSupported` answers false and the
other operations answer `"unsupported"`.

For Android, serve this file at
`https://example.com/.well-known/assetlinks.json` with your app ID and the
[SHA-256 fingerprint](https://developer.android.com/training/app-links/configure-assetlinks#declare-website)
of the certificate that signs the app. For an app from Google Play, that is
the app signing key in the Play Console. Add the fingerprint of your debug
key to try a development build. If Android cannot match the app with this
file, the answer is `"refused"` and `message` says that the request cannot be
validated.

```json
[{
  "relation": ["delegate_permission/common.get_login_creds"],
  "target": {
    "namespace": "android_app",
    "package_name": "com.example.notes",
    "sha256_cert_fingerprints": ["14:6D:E9:…:44:E5"]
  }
}]
```

An answer from Android names the app and not your site as its origin. Let the
server also accept `android:apk-key-hash:` followed by
[the 32 bytes of the same fingerprint in base64url, without padding](https://developer.android.com/identity/passkeys/create-passkeys#verify).

Android needs version 14 or later and a password manager that keeps passkeys.
Before Android 14, `isSupported` answers false and the other operations answer
`"unsupported"`. `create` also answers that without a password manager.

### `@exact/photos`

On the web, use `pickMedia` to let the user choose photos and videos.
The browser picker returns only the selected files. `exact check web`
refuses `queryLibrary` even with the `photos.library` grant. The five
native targets refuse both calls.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `pickMedia` | none | `PhotoAsset[]` | none |
| `queryLibrary` | none | `PhotoAsset[]` | `photos.library` |

`PhotoAsset` is `{ id: string, kind: string }`, where `kind` is `"image"`
or `"video"`. `pickMedia` opens the system picker and needs no grant. Call
it from an action that a person starts. Closing the picker without choosing
a file fails the call with `Cancelled`.

On iOS, if the images are in Files, use
`input type="file" accept="image/*" multiple change=picked aria-label="Choose images"`.
The document picker passes the selected files to
`action picked(files: Picked[])`. To respond when a person cancels the
picker, add `cancel=stop` to the input and declare `action stop` without
parameters. The Photos library needs a separate picker.

### `@exact/shader`

Web only. `shader` draws one WGSL fragment shader in a `canvas`. Other targets
refuse the package by name. It needs no grant. The
[shader recipe](../contract/reference/docs/recipes/gpu-shader.md) has a complete
app, the uniforms and what each argument accepts.

```contract
use shader, ShaderState from "@exact/shader"

component App:
  resource fx = exactSurface("fog") as shape ShaderState
  view:
    column:
      canvas id="fog" surface=shader(src="assets/fog.wgsl", renderScale=0.5) width="100%" height=240 aria-hidden=true
      text fx.error
```

`ShaderState` is `{ ready: bool, error: string }`. `ready` is true once the canvas
has drawn, and `error` says why it cannot.

### `@exact/sign-in`

Web only. The sign-in operations return an identity token for the app's
server.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `signInWithApple` | `nonce: string` | `SignInCredential` | `signin.apple` |
| `getAppleCredentialState` | `userId: string` | `enum<"authorized", "revoked", "not-found", "transferred">` | `signin.apple` |
| `signInWithGoogle` | `nonce: string` | `SignInCredential` | `signin.google` |

`SignInCredential` is `{ provider: string, identityToken: string,
userId: string }`, where `provider` is `"apple"` or `"google"`. Pass a new
nonce of 16 to 256 bytes to each sign-in. The Apple operations need
`apple.clientId` under `config["@exact/sign-in"]`, and the Google operation
needs `google.serverClientId` in the same object.

On the web, load Sign in with Apple JS (`AppleID.auth`) or Google Identity
Services (`google.accounts.id`) before calling the corresponding operation.
The page includes the client ID for each provider the app uses. A sign-in
call fails with `Unavailable` if its SDK is missing, and with `Cancelled`
when the person closes the provider's prompt. Set the mutation to `none` to
cancel a call that is still open, or send it again to begin anew. This closes
Google's prompt; Apple's window stays open until the person closes it. A call
without an answer fails with `Timeout` after five minutes.
`getAppleCredentialState` reports `"authorized"` for a user who signed in
with Apple in this session and `"not-found"` for an unknown user.

### `@exact/translation`

Translate a sentence inline on iOS 26 and macOS 26 or later. Use a
standalone app without collections. On iOS, leave out Canvas drawers and
`worlds` too. Add `"packages": ["@exact/translation"]` in `app.json`.
Pass both languages as BCP 47 tags.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `translationStatus` | `source: string`, `target: string` | `string` | none |
| `prepareTranslation` | `source: string`, `target: string` | `string` | none |
| `translate` | `source: string`, `target: string`, `text: string`, `id: string` | `TranslatedText` | none |

```contract
use translationStatus, prepareTranslation, translate, TranslatedText from "@exact/translation"

component App:
  state status = ""
  state translation = ""
  mutation pair as shape string then checked
  mutation setup as shape string then checkPair
  mutation result as shape TranslatedText then translated
  action checkPair:
    send pair = translationStatus(source="ja", target="en")
  action checked:
    match pair:
      some(value):
        status = value
        if value == "installed":
          send result = translate(source="ja", target="en", text="お茶を飲む", id="tea")
      none:
        status = ""
  action prepare:
    send setup = prepareTranslation(source="ja", target="en")
  action translated:
    match result:
      some(value):
        if value.id == "tea":
          translation = value.text
      none:
        translation = ""
  view:
    column:
      text "お茶を飲む"
      button "Open card" press=checkPair
      if status == "supported":
        button "Set up" press=prepare
      text translation
```

`translationStatus` reads the pair without displaying anything.
`installed` means the pair is ready. `supported` means the languages
still need to finish installing. `unsupported` means inline translation
is unavailable for the pair or the OS is too old.

Call `prepareTranslation` from a press. Only this operation can request
a download. It returns the current status, which can still be `supported`
during a download. If setup fails or the reader declines, keep Set up
available. Check again when the card opens.

`translate` uses only installed languages. If a language disappears,
the mutation fails without a prompt. `TranslatedText` contains the
supplied `id` and the translated `text`. For a list of cards, use a
fresh ID per visit, clear the previous translation when switching cards
and display a reply only if its ID matches the current visit.

### `@exact/webview`

A standalone macOS app can mount a separate browser for each tab. Give each
mount an ID and keep it mounted to preserve its page and history. The
[two-page example](packages/webview/tests/panel/app.contract) uses a local
HTTP server on port 8080.

```contract
use Browser as browser-tab, BrowserState from "@exact/webview"

component App:
  state title = ""
  action changed(page: BrowserState):
    title = page.title
  action back:
    browser-tab.back(target="article")
  view:
    column:
      button "Back" press=back
      text title
      browser-tab id="article" src="https://example.org/" onstate=changed height=320
```

Change `src` to navigate. Use HTTPS or HTTP on `127.0.0.1`. Each tab has private
storage and admits navigation only to origins the app has supplied through
`src`. A repeated value preserves the page after a history move. Use
`back`, `forward`, `reload`, `stop` and `focus` with the same `target`.
`zoom` takes a `factor` from 0.25 through 5. `find` takes a `query` and
`backwards` flag and reports a match through `onfind`.

`onstate` reports `url`, `title`, `icon`, `loading`, `canGoBack` and
`canGoForward`. An absent or disallowed icon has an empty URL. Handle
`onpopup` to offer an allowed link in another tab and `onfailure` to show a
load error or a `src` that the tab refuses. A refused `src` leaves the page
in place, or opens an empty tab, and the next address loads. An empty `src`
does the same without an event. The app owns the tab bar.

A `Browser` tab cancels downloads, including a response that the server
marks as an attachment. To save files, show the page in a macOS
[native view of your own](AUTHORING.md#build-a-widget). Import
`ExactWebview` in its Swift provider and pass a `WKDownloadDelegate` to
`makeBrowser`:

```swift
let events = ExactNativeEvents(
  emit: { _, text in print(text) }, onIntrinsicSize: { _ in })
let browser = try makeBrowser(src: props.src, events: events, downloads: files)
```

- Add `browser.page`, a `WKWebView`, to your view.
- Handle the tab's own events, such as `onstate` and `onfailure`, in `emit`.
  Each arrives as JSON text. Do not pass your view's `events` here.
- `files` is your delegate. Keep a strong reference to it for as long as the
  tab accepts downloads. It receives them only from the main frame and only
  from origins supplied through `src`.
- Keep `browser.instance` and call its `destroy()` when your view closes.
- Show a `Browser` in the app's Contract too, so that the build links the
  package before your provider. An unused import does not link it.

All six targets refuse the storage partition operations.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `listPartitions` | none | `PartitionSummary[]` | `webview.partition.admin`, `webview.partition.attach` |
| `deletePartition` | `partitionId: string` | none | `webview.partition.admin`, `webview.partition.attach` |

`PartitionSummary` is `{ partitionId: string }`. The package's `WebView`
view cannot be imported from Contract.

## Features without a standard package

The Exact 2 docs name packages that are not in this list, such as
`@exact/geolocation`, `@exact/calendar`,
`@exact/health`, `@exact/nfc`, `@exact/payments`,
`@exact/purchases`, `@exact/push`, `@exact/speech-recognition` and
`@exact/widgets`. `exact check` refuses an import from one of them with
`contract-use-standard-unavailable`. To read one foreground position on
iOS, Android or the web, use the [location package](#exactlocation). For
push registration on iOS or Web Push, use the
[notifications package](#exactnotifications). Check each package's
[native app limits](#where-packages-run). Build an [app-owned
module](AUTHORING.md) for the other features.
