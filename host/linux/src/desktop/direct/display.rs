use super::{paint::Ground, Model, Rect, ONE};
use wayland_client::{globals::GlobalList, EventQueue};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3, zwp_text_input_v3,
};
use wayland_protocols::wp::{
    fractional_scale::v1::client::{wp_fractional_scale_manager_v1, wp_fractional_scale_v1},
    viewporter::client::{wp_viewport, wp_viewporter},
};

#[path = "../../wayland/wire.rs"]
mod wire;
use wire::*;
#[cfg(feature = "wayland-fields")]
mod clipboard;

/// What the seat reported, in the order it did, until the loop gives it to the session.
pub(super) enum Input {
    Resize(u32, u32),
    Scale(u32),
    Map(Option<super::keyboard::Keyboard>),
    Compose(Box<zwp_text_input_v3::Event>),
    Modifiers(u32, u32, u32, u32),
    WindowFocus(bool),
    KeyDown(u32, #[cfg(feature = "wayland-fields")] u32),
    #[cfg(feature = "wayland-fields")]
    Selection(
        Option<wayland_client::protocol::wl_data_offer::WlDataOffer>,
        Option<String>,
    ),
    PointerDown(f32, f32),
    PointerUp(f32, f32),
    PointerLeave,
    PointerMove(f32, f32),
    Wheel(f32, f32, f32),
    TouchDown(i32, f32, f32),
    TouchMove(i32, f32, f32),
    TouchUp(i32),
    TouchCancel,
}

/// A third slot lets one input frame follow a pending commit without reusing busy storage.
struct Buffers {
    edit: u64,
    pages: memmap2::MmapMut,
    last: Option<(usize, i32)>,
    controls: Option<Footprint>,
    size: (u32, u32),
    each: [(wl_buffer::WlBuffer, bool); 3],
}

type Footprint = (usize, [u8; 4], Rect);
fn span(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(
        x,
        y,
        (a.x + a.w).max(b.x + b.w) - x,
        (a.y + a.h).max(b.y + b.h) - y,
    )
}
fn redraw(last: Option<Footprint>, next: Option<Footprint>) -> Option<Rect> {
    let (page, bg, old) = last?;
    let (free, color, new) = next?;
    (page == free && bg == color).then(|| span(old, new))
}

impl Model {
    // Every control, including focus and scroll indicators, paints inside its clip.
    fn footprint(&self, page: usize) -> Option<Footprint> {
        if self.first.is_some() || self.scale != ONE || self.bar_height() != 0 {
            return None;
        }
        let Ground::Solid(color) = self.ground else {
            return None;
        };
        let area = self
            .placed
            .iter()
            .map(|p| p.clip)
            .filter(|r| !r.is_empty())
            .reduce(span)?;
        Some((page, color, area))
    }
}

struct Output {
    #[cfg(feature = "wayland-fields")]
    clipboard: Option<Box<clipboard::Clipboard>>,
    viewport: Option<wp_viewport::WpViewport>,
    /// A frame is with the compositor, which has not yet asked for the next.
    waiting: usize,
    urgent: bool,
}

impl Output {
    // Only combine focus with activation when the entire click arrived together.
    fn defer_focus(&self, click: bool, configure: bool, reply: bool) -> bool {
        click && self.waiting == 0 && !self.urgent && !configure && !reply
    }

    fn ready(&self, holding_focus: bool, reply: bool) -> bool {
        self.waiting == 0 && (!holding_focus || reply) || self.urgent && self.waiting < 2
    }

    fn on_reply(&mut self, previous_edit: u64, edit: u64, busy: bool) {
        self.urgent |= edit > previous_edit && !busy;
    }
}

pub(in crate::desktop) struct Display {
    globals: GlobalList,
    queue: EventQueue<Surface>,
    compositor: wl_compositor::WlCompositor,
    shm: wl_shm::WlShm,
    base: xdg_wm_base::XdgWmBase,
}

// Decide before starting the worker. Retain the negotiated objects so
// presenting the first surface never needs another registry round trip.
pub(in crate::desktop) fn prepare(connection: Connection) -> Option<Display> {
    let (globals, queue) = registry_queue_init(&connection).ok()?;
    let handle = queue.handle();
    Some(Display {
        compositor: globals.bind(&handle, 4..=6, ()).ok()?,
        shm: globals.bind(&handle, 1..=1, ()).ok()?,
        base: globals.bind(&handle, 1..=1, ()).ok()?,
        globals,
        queue,
    })
}

pub(super) fn run(
    display: Display,
    host: &mut Model,
    app_id: &str,
    text_input: bool,
) -> Result<(), String> {
    let Display {
        globals,
        mut queue,
        compositor,
        shm,
        base,
    } = display;
    let handle = queue.handle();
    // A display with no seat shows the app and sends it no input. From version 3 a
    // device that leaves the seat can be let go.
    let seat: Option<wl_seat::WlSeat> = globals.bind(&handle, 3..=5, ()).ok();
    // Some compositors send enter only at surface focus. Bind before mapping,
    // but enable only for the lifetime of a focused editor.
    #[cfg(feature = "wayland-fields")]
    let clipboard = seat
        .as_ref()
        .filter(|_| text_input)
        .and_then(|s| clipboard::Clipboard::bind(&globals, s, &handle));
    let mut method = seat.filter(|_| text_input).and_then(|seat| {
        let manager: zwp_text_input_manager_v3::ZwpTextInputManagerV3 =
            globals.bind(&handle, 1..=1, ()).ok()?;
        Some(super::composition::Method::new(manager.get_text_input(
            &seat,
            &handle,
            (),
        )))
    });
    let shapes = globals.bind(&handle, 1..=1, ()).ok();
    let surface = compositor.create_surface(&handle, ());
    let fractions: Option<wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1> =
        globals.bind(&handle, 1..=1, ()).ok();
    let viewports: Option<wp_viewporter::WpViewporter> = globals.bind(&handle, 1..=1, ()).ok();
    let units = fractions.zip(viewports).map(|(manager, views)| {
        let density = manager.get_fractional_scale(&surface, &handle, ());
        (views.get_viewport(&surface, &handle, ()), density)
    });
    let output = Output {
        #[cfg(feature = "wayland-fields")]
        clipboard,
        viewport: units.map(|(view, _)| view),
        waiting: 0,
        urgent: false,
    };
    let identity = Identity {
        title: &host.name,
        app_id,
    };
    let mut state = Surface::open(identity, surface, shm, base, shapes, output, &handle);

    let mut focus_until = None;
    loop {
        host.receive()?;
        let output = &mut state.output;
        if let Some(b) = &state.buffers {
            output.on_reply(b.edit, host.frame.edit, b.each[0].1);
        }
        #[cfg(feature = "wayland-fields")]
        if let Some(c) = &mut output.clipboard {
            c.pump(host)
        }
        focus_until = focus_until.filter(|&at| at > Instant::now());
        let ready = output.ready(focus_until.is_some(), host.ack.is_some());
        if state.configured && (state.pending_configure || ready) {
            if host.dirty {
                focus_until = None;
                state.show(host, &handle)?;
            } else if state.pending_configure {
                state.pending_configure = false;
                state.surface.commit();
            }
        }
        if let Some(m) = &mut method {
            m.sync(host.editor.as_mut());
        }
        queue.flush().map_err(wire::lost)?;
        let deadline = state
            .held
            .map(|(_, at)| at)
            .into_iter()
            .chain(host.access_deadline())
            .chain(focus_until)
            .min();
        #[cfg(feature = "wayland-fields")]
        let deadline = deadline
            .into_iter()
            .chain(state.output.clipboard.as_ref().and_then(|c| c.deadline()))
            .min();
        let wait = deadline.map(|at| {
            let left = at.saturating_duration_since(Instant::now());
            rustix::time::Timespec {
                tv_sec: left.as_secs() as _,
                tv_nsec: left.subsec_nanos() as _,
            }
        });
        state.wait(&mut queue, &host.woken, wait)?;
        if state.closed {
            return Ok(());
        }
        if host.first.is_none() && !host.delayed.is_empty() {
            host.delayed.append(&mut state.input);
            std::mem::swap(&mut state.input, &mut host.delayed);
        }
        let mut pressed = false;
        let mut click = false;
        for event in state.input.drain(..) {
            focus_until = None;
            if host.first.is_some() && !matches!(event, Input::Resize(..) | Input::Scale(_)) {
                if host.delayed.len() >= 512 {
                    return Err("input overflow before startup".into());
                }
                host.delayed.push(event);
                continue;
            }
            match event {
                Input::Resize(w, h) => host.resize(w, h, host.scale)?,
                Input::Scale(scale) => host.resize(0, 0, scale)?,
                Input::PointerDown(x, y) => {
                    pressed = !host.dirty;
                    host.press(x, y, true);
                }
                Input::PointerUp(x, y) => {
                    click = pressed && host.held.is_some() && host.editor.is_none();
                    pressed = false;
                    host.press(x, y, false);
                }
                Input::Wheel(x, y, dy) => {
                    host.wheel(x, y, dy);
                    state.output.urgent = host.dirty;
                }
                Input::PointerLeave => {
                    host.held = None;
                    host.thumb = None;
                }
                Input::PointerMove(x, y) => {
                    if host.thumb.is_some() {
                        host.drag_thumb(y);
                    } else if host.held.is_some() {
                        host.point_field(x, true);
                    }
                }
                #[cfg(not(feature = "wayland-fields"))]
                Input::KeyDown(code) => host.key(code, false),
                #[cfg(feature = "wayland-fields")]
                Input::KeyDown(code, serial) => {
                    if !state
                        .output
                        .clipboard
                        .as_mut()
                        .is_some_and(|c| c.shortcut(host, code, serial, &handle))
                    {
                        host.key(code, false);
                    }
                }
                #[cfg(feature = "wayland-fields")]
                Input::Selection(offer, mime) => {
                    if let Some(c) = &mut state.output.clipboard {
                        c.select(offer, mime)
                    }
                }
                Input::Compose(event) => {
                    if let Some(m) = &mut method {
                        m.receive(host, *event);
                    }
                }
                Input::Map(map) => host.keyboard = map,
                Input::Modifiers(d, l, k, g) => {
                    if let Some(map) = &mut host.keyboard {
                        map.masks(d, l, k, g)
                    }
                }
                Input::WindowFocus(active) => {
                    #[cfg(feature = "wayland-fields")]
                    if let Some(c) = state.output.clipboard.as_mut().filter(|_| !active) {
                        c.select(None, None)
                    }
                    host.window_focus(active);
                }
                Input::TouchDown(id, x, y) if host.touch.is_none() => {
                    host.touch = Some((id, x, y));
                    host.press(x, y, true);
                }
                Input::TouchMove(id, x, y) if host.touch.is_some_and(|t| t.0 == id) => {
                    let (_, _, old) = host.touch.replace((id, x, y)).unwrap();
                    if (y - old).abs() > 1. || host.held.is_none() {
                        host.held = None;
                        host.wheel(x, y, old - y);
                    }
                }
                Input::TouchUp(id) if host.touch.is_some_and(|t| t.0 == id) => {
                    let (_, x, y) = host.touch.take().unwrap();
                    host.press(x, y, false);
                }
                Input::TouchCancel => {
                    host.touch = None;
                    host.held = None;
                }
                _ => {}
            }
        }
        if host.dirty
            && state
                .output
                .defer_focus(click, state.pending_configure, host.ack.is_some())
        {
            // An idle compositor can answer an empty commit before the worker.
            // Let the reply wake us, with a deadline for slow or no-op actions.
            focus_until = Some(Instant::now() + Duration::from_millis(4));
        }
        if let (Some((code, at)), Some((_, period))) = (state.held, state.repeat) {
            if Instant::now() >= at {
                host.key(code, true);
                state.held = Some((code, Instant::now() + period));
            }
        }
    }
}
impl Input {
    #[cfg(feature = "wayland-fields")]
    const KEY_DOWN: fn(u32, u32) -> Self = Self::KeyDown;
    const RESIZE: Option<fn(u32, u32) -> Self> = Some(Self::Resize);
    const KEY_UP: Option<fn(u32) -> Self> = None;
    fn repeats(code: u32) -> bool {
        !matches!(
            code,
            15 | 28 | 29 | 42 | 54 | 56 | 58 | 96 | 97 | 100 | 125 | 126
        )
    }
    const KEYBOARD_LEFT: Self = Self::WindowFocus(false);
}

impl Surface {
    fn keyboard_event(&mut self, event: wl_keyboard::Event) {
        match event {
            wl_keyboard::Event::Keymap { fd, format, size } => {
                let keyboard = match format {
                    WEnum::Value(wl_keyboard::KeymapFormat::XkbV1) => {
                        super::keyboard::Keyboard::read(fd, size)
                    }
                    _ => None,
                };
                self.input.push(Input::Map(keyboard));
            }
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                self.input.push(Input::Modifiers(
                    mods_depressed,
                    mods_latched,
                    mods_locked,
                    group,
                ));
            }
            wl_keyboard::Event::Enter { .. } => self.input.push(Input::WindowFocus(true)),
            _ => {}
        }
    }
    fn motion(&mut self, x: f32, y: f32) {
        self.pointer = (x, y);
        self.input.push(Input::PointerMove(x, y));
    }

    /// Paint the session into a buffer the compositor is not reading and commit it. With
    /// all slots held, the frame waits for one to come back.
    fn show(&mut self, host: &mut Model, handle: &QueueHandle<Self>) -> Result<(), String> {
        let size = host.physical()?;
        let bytes = (size.0 * size.1 * 4) as usize;
        if self.buffers.as_ref().map(|b| b.size) != Some(size) {
            let (file, each) = self.pool(size, handle)?;
            // SAFETY: this pool owns a fresh file of fixed length. Write only
            // released buffers. Replacing the pool also replaces the mapping.
            let pages = unsafe { memmap2::MmapMut::map_mut(&file) }
                .map_err(|e| format!("could not map the window buffers: {e}"))?;
            if let Some(old) = self.buffers.replace(Buffers {
                edit: 0,
                pages,
                size,
                each,
                last: None,
                controls: None,
            }) {
                for (buffer, _) in old.each {
                    buffer.destroy();
                }
            }
        }
        let buffers = self.buffers.as_mut().expect("the buffers were just made");
        let Some(free) = buffers.each.iter().position(|(_, held)| !held) else {
            return Ok(());
        };
        let page = &mut buffers.pages[free * bytes..(free + 1) * bytes];
        // The layout slots describe only the last committed buffer.
        let prior = buffers.last.and_then(|(index, top)| {
            (free == index && host.passive_scroll && host.ack.is_none()).then_some(top)
        });
        let next = host.footprint(free);
        let full = Rect::new(0, 0, size.0 as i32, size.1 as i32);
        let damage = redraw(buffers.controls, next)
            .map(|r| r.intersect(full))
            .filter(|r| !r.is_empty() && *r != full);
        buffers.last = host.write(page, prior, damage)?.map(|top| (free, top));
        buffers.controls = next;
        buffers.edit = host.frame.edit;
        buffers.each[free].1 = true;
        if let Some(view) = &self.output.viewport {
            view.set_destination(host.viewport.0 as i32, host.viewport.1 as i32);
        } else {
            self.surface.set_buffer_scale((host.scale / ONE) as i32);
        }
        self.surface.attach(Some(&buffers.each[free].0), 0, 0);
        let r = damage.unwrap_or(full);
        self.surface.damage_buffer(r.x, r.y, r.w, r.h);
        if self.output.waiting < 2 {
            self.surface.frame(handle, ());
            self.output.waiting += 1;
        }
        self.surface.commit();
        self.pending_configure = false;
        self.output.urgent = false;
        host.present()
    }
}

delegate_noop!(Surface: ignore zwp_text_input_manager_v3::ZwpTextInputManagerV3);
dispatch!(
    zwp_text_input_v3::ZwpTextInputV3,
    (),
    |state, _, event, _| {
        state.input.push(Input::Compose(Box::new(event)));
    }
);
dispatch!(wl_surface::WlSurface, (), |state, _, event, _| {
    if let wl_surface::Event::PreferredBufferScale { factor } = event {
        if state.output.viewport.is_none() {
            state
                .input
                .push(Input::Scale((factor.max(1) as u32).saturating_mul(ONE)));
        }
    }
});
delegate_noop!(Surface: ignore wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1);
delegate_noop!(Surface: ignore wp_viewporter::WpViewporter);
delegate_noop!(Surface: ignore wp_viewport::WpViewport);
dispatch!(
    wp_fractional_scale_v1::WpFractionalScaleV1,
    (),
    |state, _, event, _| {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            state.input.push(Input::Scale(scale));
        }
    }
);
dispatch!(wl_callback::WlCallback, (), |state, _, event, _| {
    if let wl_callback::Event::Done { .. } = event {
        state.output.waiting -= 1;
    }
});

#[cfg(test)]
#[path = "display_tests.rs"]
mod tests;
