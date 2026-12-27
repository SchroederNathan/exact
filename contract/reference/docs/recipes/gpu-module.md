# Recipe: a canvas that you draw with the GPU

An app can draw a `canvas` in Rust with its own WGSL shaders: a meter, a waveform, a
terminal. You write a type that implements `Surface` and name it in `app.json`. The build
compiles the shaders and links the type into the app.

macOS, [Linux](#build-for-linux), [the web](#build-for-the-web) and
[standalone iOS builds](../../../../docs/site/pages/platforms/ios.md#build-a-standalone-simulator-app)
have this today. `exact check` refuses `surfaces` for Android and Windows.

For a game with a simulation, use `worlds` and the [game guide](../../../../game/GUIDE.md).

## The files

[`apps/surface-meter`](../../../../apps/surface-meter) is a whole app: a bar whose width
follows a number that the canvas passes. `app.json` names the crate and the type for each
canvas surface:

```json
{ "app": { "id": "org.example.meter", "name": "Meter" }, "surfaces": { "meter": "meter_view::Meter" } }
```

The Contract places the canvas, passes it the level and counts the taps that it reports:

```text
component MeterApp:
  state level = 0.4
  state taps = 0

  action set(next: number):
    level = next
  action heard(message: string):
    taps = taps + 1

  view:
    column gap=12:
      canvas surface=meter(level=level) message=heard width=320 height=48 aria-label="Input level"
      button press=set(0.75) min-height=44:
        text "High"
      text `Taps ${taps}`
```

`Cargo.toml` beside `app.json` is the crate itself, as here, or lists the crate as a path
dependency. `exact-gpu-surface` is a path into your Exact checkout.

```toml
[package]
name = "meter-view"
version = "0.1.0"
edition = "2024"

[dependencies]
exact-gpu-surface = { path = "../exact/gpu/surface" }
```

`src/lib.rs` draws, and `src/bar.wgsl` holds the `corner` and `fill` shaders:

```rust
use exact_gpu_surface::*;

pub struct Meter {
    level: f32,
    bar: Option<VertexBuffer>,
}

impl Surface for Meter {
    const ARGS: &'static [Arg] = &[Arg::number("level")];
    const PIPELINES: &'static [Pipeline] = &[Pipeline {
        wgsl: wgsl!("bar.wgsl"),
        vertex: "corner",
        fragment: "fill",
        instance: &[VertexFormat::Float32x4, VertexFormat::Unorm8x4],
        bindings: &[],
        topology: Topology::TriangleStrip,
        blend: Blend::Over,
    }];

    fn new(_cx: &mut Cx) -> Result<Self, Refusal> {
        Ok(Self { level: 0.0, bar: None })
    }

    fn device(&mut self, gpu: &mut Gpu<'_>) -> Result<(), Refusal> {
        self.bar = Some(gpu.vertex_buffer(20)?);
        Ok(())
    }

    fn args(&mut self, args: &Args, _cx: &mut Cx) -> Result<(), Refusal> {
        self.level = args.number("level")? as f32;
        Ok(())
    }

    fn input(&mut self, input: Input<'_>, cx: &mut Cx) {
        match input {
            Input::Pointer(p) if p.phase == Phase::Down => {
                // A tap that finds the queue full is not worth waiting for.
                let _ = cx.send("tap");
            }
            _ => {}
        }
    }

    fn draw(&mut self, _view: &View, gpu: &mut Gpu<'_>) -> Result<Next, Refusal> {
        let bar = self.bar.ok_or("device runs before draw")?;
        // The corners in clip space, then the colour.
        let mut one = Vec::with_capacity(20);
        for edge in [-1.0, -1.0, self.level * 2.0 - 1.0, 1.0] {
            one.extend(edge.to_le_bytes());
        }
        one.extend([40, 180, 90, 255]);
        gpu.write(bar, 0, &one)?;
        gpu.pass([0.8, 0.8, 0.8, 1.0], |pass| {
            pass.pipeline(0);
            pass.vertices(bar);
            pass.draw(4, 1);
        })?;
        Ok(Next::Rest)
    }
}
```

Run `exact check macos`, then `exact build macos`.

For iOS, install the CLI from an Exact checkout and run `exact dev ios` in the app's folder. It
[links the whole app](../../../../docs/site/pages/platforms/ios.md#link-the-whole-app-from-a-checkout),
with your crate, at every build. An installed toolchain cannot link your crate, and neither can
`exact build ios`. To build the app without starting it, run this in the checkout:

```sh
cargo run --locked -p exact-apple-tool --bin exact-apple-tool -- build simulator core development --app ../meter/app.contract
```

For the web, run `exact build web`. The page needs [a little more](#build-for-the-web).

### Build for Linux

Linux needs a presenter with the `surfaces` feature. Install it from your
Exact checkout, with the other features that [your apps use](../../../../docs/site/pages/platforms/linux.md#install-the-tools):

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,surfaces,wayland-desktop --bins
```

The build checks your shaders with `spirv-val` of SPIRV-Tools 2025.1. Put it on the `PATH` or its path in
`EXACT_SPIRV_VAL`. On Ubuntu 24.04, this installs that version for one shell, from your Exact checkout:

```sh
eval "$(bun gpu/scripts/vulkan-environment.mjs)"
```

Then run `exact check linux` and `exact build linux` in the app's folder. Start the app from another
shell, because that one uses a software driver. The build writes your crate and its shaders to
`surface.so`. Keep that file beside `app` when you copy the app; the package that `--release` writes
holds it already.

The app draws with Vulkan 1.3 in a GTK window. An app with a collection, an account, Rust packages or
queries, live activities, build facts, signed updates, server regions or a game cannot have such a
canvas on Linux. `exact dev linux` builds the crate too, and starts the app again after an edit to it.

## When each method runs

| Item | When |
|---|---|
| `ARGS`, `PIPELINES` | The build reads them, checks each `canvas` and compiles each shader. Declare the same lists for every target. |
| `new(cx)` | Once each time the canvas is mounted. There is no GPU yet. |
| `device(gpu)` | Before the first `draw`, and again after the system takes the GPU away. Make every buffer and texture here. |
| `args(args, cx)` | Before the first `draw`, and when an argument changed. Values that changed again before a frame are skipped. |
| `input(input, cx)` | For each pointer event, wheel or pinch step, key, focus change and message. |
| `draw(view, gpu)` | Once after new arguments, an input, a resize or a wake, and when the last `draw` asked for it. |

`draw` returns `Next::Rest` to wait for the next event, `Next::At(time)` to draw at a time on
`view.time`'s clock, or `Next::Frame` to draw at the display's next update, up to 120 Hz.
Return `Rest` when nothing moves: a surface at rest does no work. If `draw` calls no `gpu.pass`,
the picture stays as it is.

Give `gpu.pass` an opaque colour. The canvas does not show what is behind it, so transparent
parts of a picture can come out black.

All methods run on the surface's own thread. The state lives as long as the `canvas` node,
including while it is hidden, and nothing saves it.

An `Err` ends the surface and leaves the rest of the app running. The reason goes to the action
that `error=` names on the `canvas`, to the system log on iOS and to standard error on macOS and Linux.
On the web a panic does the same:

```text
canvas surface=meter(level=level) message=heard error=failed width=320 height=48
```

`failed` takes the reason as a string. The canvas stays as it is; remove it and add it again to
start a new surface.

## Draw when your own data arrives

A crate that reads a socket keeps the bytes to itself and wakes the surface. Give the thread
that reads a waker from `new`:

```rust
let waker = cx.waker();
std::thread::spawn(move || {
    // Store the new data where `draw` reads it, then ask for a frame.
    waker.wake();
});
```

A browser gives a surface no threads. There a [timer or a promise](#wake-from-a-timer-or-a-promise)
wakes it.

Many wakes before a frame give one `draw`. A wake during a `draw` gives one more, and a wake
after the canvas is gone does nothing.

The same handle tells the app what the thread heard, such as a new title or the end of the
connection: `waker.send(text)` runs the action that `message=` names, as `cx.send` does. It asks
for no `draw`, and it also arrives while the canvas is hidden.

End the thread when the surface goes. The surface is dropped with its canvas, so a channel that
it holds the other end of is enough: `recv_timeout` gives the thread its pace and answers
`Disconnected` then.

## Draw a grid of text

[`apps/surface-terminal`](../../../../apps/surface-terminal) is a whole app with such a grid: a
thread writes its lines and titles, and you scroll through the last 10,000 and pinch for the size.

`exact-gpu-cells` draws a terminal's or an editor's cells, so that you write no shader for
them. Add it beside `exact-gpu-surface`, from `gpu/cells` in your Exact checkout. The
surface lists the grid's pipelines, uploads what changed and paints it in its pass:

```rust
use exact_gpu_cells::{Cell, Cursor, Grid, PIPELINES, Shape};
use exact_gpu_surface::*;

pub struct Terminal {
    grid: Grid,
    glyphs: Box<dyn Glyphs>,
}

impl Terminal {
    fn fill(&mut self) {
        let cells: Vec<Cell> = "$ ls".chars().map(|c| Cell {
            glyph: c.into(),
            foreground: [220, 220, 220, 255],
            ..Cell::default()
        }).collect();
        self.grid.set(0, 0, &cells);
        self.grid.cursor = Some(Cursor {
            row: 0,
            column: cells.len(),
            shape: Shape::Block,
            blinks: true,
            color: [220, 220, 220, 255],
        });
    }
}

impl Surface for Terminal {
    const PIPELINES: &'static [Pipeline] = &PIPELINES;

    fn new(cx: &mut Cx) -> Result<Self, Refusal> {
        let mut terminal = Self { grid: Grid::new(80, 24), glyphs: cx.glyphs() };
        terminal.fill();
        Ok(terminal)
    }

    fn device(&mut self, _gpu: &mut Gpu<'_>) -> Result<(), Refusal> {
        Ok(())
    }

    fn draw(&mut self, view: &View, gpu: &mut Gpu<'_>) -> Result<Next, Refusal> {
        let mut next = self.grid.upload(view, gpu, &mut self.glyphs)?;
        // The first upload measures the font, which says how many cells fit.
        let [width, height] = self.grid.cell().ok_or("upload measures the font")?;
        let [columns, rows] = [view.size[0] / width, view.size[1] / height].map(|n| n.max(1) as usize);
        if [columns, rows] != [self.grid.columns(), self.grid.rows()] {
            self.grid.resize(columns, rows);
            self.fill();
            next = self.grid.upload(view, gpu, &mut self.glyphs)?;
        }
        gpu.pass([0.0, 0.0, 0.0, 1.0], |pass| self.grid.paint(pass))?;
        Ok(next)
    }
}
```

`cx.glyphs()` draws one character at a time in the platform's fonts, on the surface's own thread. A
character that the font lacks comes from the fonts that the platform falls back to, and an emoji comes
in its colours.

- **Font:** set `grid.family`, `grid.size` in points and `grid.weight`. The family is `ui-monospace`,
  `system-ui`, the name of a [`font` declaration](../../../../docs/site/pages/styles.md#bundled-fonts)
  in your Contract, or a font that the device has. A name that is none of these draws in `system-ui`.
  Linux does not load the files of `font` declarations yet, so such a name needs an installed font there.
- **Bold and italic:** a family that has no such face draws them in the nearest one, so declare a file
  for each style that your text uses:

  ```text
  font "Term":
    400 = "assets/fonts/Term-Regular.ttf"
    700 = "assets/fonts/Term-Bold.ttf"
    400 italic = "assets/fonts/Term-Italic.ttf"
  ```
- **Your own atlas:** without the grid, `glyphs.metrics(&font)` gives the width of a `0` and the height
  of a line in pixels, and `glyphs.rasterize("é", &font)` a bitmap, as coverage or in colour. Multiply
  the font's size by `view.scale`.
- **Your own shaders:** to draw them in the same pass, list `PIPELINES[0]` and `PIPELINES[1]` next to
  each other among your pipelines, and set `grid.first` to the place of the first.
- **New output:** call `grid.scroll(1)` and then `grid.set` for the last row. That uploads one
  row, whatever the size of the grid.
- **Smooth scrolling:** set `grid.offset` in pixels, and give the grid one row more than fits.
- **Style:** `Cell::flags` takes the bits of `cell_flag`: bold, faint, italic, underline, strike,
  reverse and wide. A wide character also covers the next cell.
- **Emoji and accents:** `grid.cluster(text)` gives the glyph number for several `char`s that
  a reader sees as one.
- **Box and block characters** (U+2500 to U+259F) need no font. The grid draws them so that
  they join.

## Talk to the app

| Direction | With | What it is for |
|---|---|---|
| In | `surface=meter(level=level)` | A setting. `ARGS` declares each argument as `Arg::number` or `Arg::string`, and the `canvas` passes all of them by name. |
| In | `postMessage(text, "meter")` | An event, which arrives as `Input::Message`. Send it once the canvas is on the screen; a message sent earlier is dropped. |
| Out | `cx.send(text)`, or `waker.send(text)` from another thread | An event. Each text runs the action that `message=` names, in the order sent. |
| Out | `cx.publish(json)` | The current state: one JSON object of up to 64 KiB, which `exactSurface("meter")` reads. The app sees the newest object. |

`cx.send` never waits for the app. Up to 64 messages and 64 KiB can wait together; `send` answers
`Err(Full)` for one more. Keep large data, such as a terminal's output, in your crate, and send
small events such as a new title or an ended session.

## Hear fingers, the mouse and keys

| `Input` | What it says |
|---|---|
| `Pointer(p)` | A finger or the mouse: `p.phase`, `p.at` in points, `p.contact` for each finger, `p.button` and `p.modifiers`. The mouse also sends `Hover` while no button is down, and `Leave`. |
| `Wheel(w)` | Points to scroll by in `w.delta`. `w.precise` tells a trackpad from a wheel with steps, and `w.momentum` marks a scroll that runs out by itself on a Mac. |
| `Pinch(p)` | Two fingers: multiply your zoom by `p.scale`, around `p.at`. The fingers' own contacts end with `Cancel`. |
| `Key(k)` | A physical key. |
| `Focus(on)` | Whether the window takes input. |

Wheel and pinch steps that come before a frame arrive as one, with their sum or product. Every
contact ends with `Up` or `Cancel`.

A gesture that starts on the canvas is yours, also inside a page that scrolls. To leave scrolls up
and down to the page, write `touch-action="pan-y"` on the `canvas`; `pan-x` leaves the ones to the
sides, and `auto` both.

In a browser the canvas hears keys while it has the focus, which a tap or Tab gives it. Tab also
leaves it, and the browser keeps its own shortcuts, so do not count on a key with Control or Command.
A pinch comes from two fingers, or from a trackpad in a browser that sends it as a wheel with
`ctrlKey`; Safari on a Mac does not. A browser does not say which device scrolled, so there `w.precise`
is a guess from the size of the step: a mouse wheel on a Mac or on a zoomed page counts as a trackpad.

## Say what the picture shows

A screen reader reads the canvas's `aria-label`, then the text that you gave last with
`cx.describe("Level 40 %")`.

On iOS and macOS, give a grid an `aria-label` such as `"Shell"`. While VoiceOver or Switch
Control runs, `grid.upload` supplies the visible lines for you. Return the `Next` it gives you
unless you need to draw sooner. This lets the reader get the last change when output stops,
even if the grid has already sent an update in the past second.

On iOS, the reader moves from line to line and marks the row with the cursor or the selected
rows. On macOS, the canvas gives the reader the text, the range of each line and the selected
range. An empty selection marks the cursor. The text can hold up to 65,536 bytes of UTF-8.

On Linux, the screen reader reads both when the canvas has no elements inside it.

## Show several at once

On iOS and macOS, up to four of these canvases can run at a time, as the panes of a terminal. Each
has its own thread and GPU device, and removing one leaves the others as they are. One more shows
nothing, and its `error=` hears why:

```text
At most 4 app surfaces can be mounted at a time. Remove one before showing "terminal".
```

A canvas on a page behind the one in front still counts. Linux runs one at a time. On the web each
canvas has a worker of its own, and several at once have not been tried.

Canvases can share a name. Some things then belong to each canvas, and some to the name:

| | |
|---|---|
| `surface=terminal(name=…)`, `message=`, `error=`, input | Each canvas has its own. |
| `postMessage(text, "terminal")` | Every canvas of the name hears it. |
| `exactSurface("terminal")` | One object: the newest that any of them published. |

To speak to one pane alone, change its arguments. To hear from one, put its canvas in a component
with an action of its own, as `apps/surface-terminal` does. To read two records, give one Rust type
two names in `app.json`.

On a Mac, a canvas hears keys after a click on it. While nothing has the focus, the one that was
added first hears them.

`apps/surface-terminal` measures itself: press Measure, and for a minute each canvas changes every cell of
200 by 60 in each frame. Then it rests. This is a release build in the simulator of iOS 27.3, on a Mac
mini with an M6:

| Canvases | Frames of each in the minute | CPU time of the app in the minute | Memory of the app | CPU time in a minute at rest |
|---|---|---|---|---|
| 1 | 2,709 | 3.1 s | 18 MB | 0.0 s |
| 2 | 2,690 | 5.4 s | 22 MB | 0.0 s |
| 4 | 2,626 | 9.4 s | 28 MB | 0.0 s |

The simulator itself skips a quarter of a display's 3,600 updates: a canvas with one changing cell drew
2,775 frames. Measured against that, one canvas misses 2 % of the updates and each of four 5 %. At rest the
whole app wakes two to five times in a minute. A phone with a 120 Hz display and a window on a Mac are not
measured.

## Build for the web

`exact build web` compiles the crate to WebAssembly and puts it beside the page. It needs the Rust
target once:

```sh
rustup target add wasm32-unknown-unknown
```

The surface runs in a worker of its own, which the page loads when the canvas first comes on the
screen. The browser compiles the WGSL as you wrote it. `apps/surface-meter` adds 61 KB of compressed
files to its page, of which its own crate and the Rust half of the host are 31 KB. The page must be a
whole document that runs scripts: a build with `--embed` refuses `surfaces`.

**Without WebGPU** the canvas stays empty, and `error=` hears
`This browser has no WebGPU. Show another view from error=.` Browsers offer WebGPU on
[secure pages](https://developer.mozilla.org/en-US/docs/Web/API/WebGPU_API) alone: HTTPS or
`localhost`.

```text
if failure == "":
  canvas surface=meter(level=level) error=failed width=320 height=48
else:
  text `Level ${level}`
```

**Fonts:** `cx.glyphs()` draws with the browser's fonts and with each `font` of your Contract. A
browser does not say that no font has a character, so such a character draws as the browser's box.

### Wake from a timer or a promise

`std::thread::spawn` fails in a browser. Call the browser with
[wasm-bindgen](https://wasm-bindgen.github.io/wasm-bindgen/) instead, and wake the surface from the
callback. Declare it for this target alone, because the crate also builds on your machine:

```toml
[target.'cfg(target_arch = "wasm32")'.dependencies]
wasm-bindgen = "0.2"
```

```rust
#[cfg(target_arch = "wasm32")]
fn later(waker: Waker) {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_name = setTimeout)]
        fn set_timeout(run: JsValue, milliseconds: i32);
    }
    let run = Closure::once_into_js(move || {
        // Store the new data where `draw` reads it, then ask for a frame.
        waker.wake();
    });
    set_timeout(run, 50);
}
```

A `WebSocket`'s `onmessage` and a future of `wasm-bindgen-futures` call `wake()` or `send(…)` in the same
way. A
crate that uses wasm-bindgen needs its tool in the version of your `Cargo.lock`; the build prints the
command that installs it.

## Test without a GPU

`Stage` runs the surface in `cargo test` with a clock that the test moves. It checks each
frame as a device would and keeps its commands:

```rust
#[test]
fn a_new_level_moves_the_bar_once() {
    let level = |level| Args::default().with_number("level", level);
    let mut stage = Stage::<Meter>::new().unwrap();
    stage.args(&level(0.25)).unwrap();
    stage.run(Duration::from_secs(1)).unwrap();
    stage.args(&level(0.75)).unwrap();
    stage.run(Duration::from_secs(60)).unwrap();
    assert_eq!(stage.frames().len(), 2);
}
```

`stage.message()` takes the oldest message that the surface sent, and `stage.description()` its last
described text. Call `stage.lose()` to check
that `device` makes everything again.

## When the build refuses

| Message | What to do |
|---|---|
| `surface "terminal" has no drawer. …` | Add the canvas's name to `surfaces`. |
| `"terminal" is in "surfaces" and in "worlds". Keep one.` | Remove one of the two keys. |
| `surface "garden" raises no error. …` | Remove `error=`. Only a canvas under `surfaces` raises it. |
| `surface terminal takes frame and font, not fnt.` | Correct the name, or declare it in `ARGS`. |
| `surface terminal takes font as a number, not a string.` | Pass a number, or declare `Arg::string`. |
| `terminal_view must also build on this machine, which bakes its shaders. …` | Move device-only dependencies under `[target.…dependencies]`. |
| `terminal_view PIPELINES[0], cells.wgsl:14: …` | Fix the shader at that line. |
| `The app's surfaces use wasm-bindgen, whose tool did not run. …` | Run the `cargo install` command that the message ends with. |
| `The app's surfaces did not build for the web. …` | Correct what Cargo printed above it, or install the Rust target. |
| `Declare this shader in PIPELINES. …` | Move a shader made with raw commands into `PIPELINES`. An app holds no WGSL. |
