use super::{Model, ONE};
use std::time::{Duration, Instant};
use wayland_client::globals::{registry_queue_init, GlobalList, GlobalListContents};
use wayland_client::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_shm,
    wl_shm_pool, wl_surface, wl_touch,
};
use wayland_client::{delegate_noop, Connection, Dispatch, EventQueue, QueueHandle, WEnum};
use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1, wp_cursor_shape_manager_v1,
};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3, zwp_text_input_v3,
};
use wayland_protocols::wp::{
    fractional_scale::v1::client::{wp_fractional_scale_manager_v1, wp_fractional_scale_v1},
    viewporter::client::{wp_viewport, wp_viewporter},
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

#[path = "../../wayland/wire.rs"]
mod wire;
use wire::dispatch;

// Wait for the worker or one frame callback, whichever comes first.
// Only combine focus with activation when the entire click arrived together.
fn defer_focus(click: bool, waiting: usize, immediate: bool, reply: bool) -> bool {
    click && waiting == 0 && !immediate && !reply
}

fn ready(waiting: usize, wheel: bool, feedback: bool, reply: bool) -> bool {
    waiting == 0 || waiting == 1 && (wheel || feedback && reply)
}

/// What the seat reported, in the order it did, until the loop gives it to the session.
pub(super) enum Input {
    Resize(u32, u32),
    Scale(u32),
    Map(Option<super::keyboard::Keyboard>),
    Compose(Box<zwp_text_input_v3::Event>),
    Modifiers(u32, u32, u32, u32),
    WindowFocus(bool),
    KeyDown(u32),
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
    pages: memmap2::MmapMut,
    last: Option<(usize, i32)>,
    size: (u32, u32),
    each: [(wl_buffer::WlBuffer, bool); 3],
}

struct Surface {
    surface: wl_surface::WlSurface,
    shm: wl_shm::WlShm,
    viewport: Option<wp_viewport::WpViewport>,
    buffers: Option<Buffers>,
    /// Pair the proposed size with its configure event before applying it.
    asked: Option<(u32, u32)>,
    configured: bool,
    /// A `xdg_surface::Configure` was acknowledged and needs a `wl_surface.commit()`.
    pending_configure: bool,
    /// A frame is with the compositor, which has not yet asked for the next.
    waiting: usize,
    urgent: bool,
    feedback: bool,
    input: Vec<Input>,
    /// The seat's devices, each while the seat has one.
    keyboard: Option<wl_keyboard::WlKeyboard>,
    mouse: Option<wl_pointer::WlPointer>,
    touch: Option<wl_touch::WlTouch>,
    /// Where the pointer is on the surface.
    pointer: (f32, f32),
    /// What gives the pointer its image, where the compositor has it.
    shapes: Option<wp_cursor_shape_manager_v1::WpCursorShapeManagerV1>,
    cursor: Option<wp_cursor_shape_device_v1::WpCursorShapeDeviceV1>,
    /// The key held down, by its code, and when it next repeats.
    held: Option<(u32, Instant)>,
    /// The compositor's repeat: how long a key is held before its first, and between each.
    repeat: Option<(Duration, Duration)>,
    closed: bool,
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
    name: &str,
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
    let shell = base.get_xdg_surface(&surface, &handle, ());
    let window = shell.get_toplevel(&handle, ());
    window.set_title(name.into());
    window.set_app_id(name.into());
    surface.commit();
    let mut state = Surface {
        surface,
        shm,
        viewport: units.map(|(view, _)| view),
        buffers: None,
        asked: None,
        configured: false,
        pending_configure: false,
        waiting: 0,
        urgent: false,
        feedback: false,
        input: Vec::new(),
        keyboard: None,
        mouse: None,
        touch: None,
        pointer: (0.0, 0.0),
        shapes,
        cursor: None,
        held: None,
        repeat: None,
        closed: false,
    };

    loop {
        host.receive()?;
        if state.configured
            && (state.pending_configure
                || ready(
                    state.waiting,
                    state.urgent,
                    state.feedback,
                    host.ack.is_some(),
                ))
        {
            if host.dirty {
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
                    state.urgent = host.dirty;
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
                Input::KeyDown(code) => host.key(code),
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
                Input::WindowFocus(active) => host.window_focus(active),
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
            && defer_focus(
                click,
                state.waiting,
                state.pending_configure || state.urgent,
                host.ack.is_some(),
            )
        {
            // Request a callback without attaching a second full-size buffer.
            // Even a no-op action must leave focus visible.
            state.surface.frame(&handle, ());
            state.waiting = 1;
            state.feedback = true;
            state.surface.commit();
        }
        if let (Some((code, at)), Some((_, period))) = (state.held, state.repeat) {
            if Instant::now() >= at {
                host.key(code);
                state.held = Some((code, Instant::now() + period));
            }
        }
    }
}
impl Input {
    const KEYBOARD_LEFT: Self = Self::WindowFocus(false);
}

impl Surface {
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
                pages,
                size,
                each,
                last: None,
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
        buffers.last = host.write(page, prior)?.map(|top| (free, top));
        buffers.each[free].1 = true;
        if let Some(view) = &self.viewport {
            view.set_destination(host.viewport.0 as i32, host.viewport.1 as i32);
        } else {
            self.surface.set_buffer_scale((host.scale / ONE) as i32);
        }
        self.surface.attach(Some(&buffers.each[free].0), 0, 0);
        self.surface
            .damage_buffer(0, 0, size.0 as i32, size.1 as i32);
        if self.waiting < 2 {
            self.surface.frame(handle, ());
            self.waiting += 1;
        }
        self.surface.commit();
        self.pending_configure = false;
        self.urgent = false;
        self.feedback = false;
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
        if state.viewport.is_none() {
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
        state.waiting -= 1;
    }
});

dispatch!(xdg_surface::XdgSurface, (), |state, shell, event, _| {
    if let xdg_surface::Event::Configure { serial } = event {
        shell.ack_configure(serial);
        if let Some((w, h)) = state.asked.take() {
            state.input.push(Input::Resize(w, h));
        }
        state.configured = true;
        state.pending_configure = true;
    }
});

dispatch!(xdg_toplevel::XdgToplevel, (), |state, _, event, _| {
    match event {
        // A zero dimension leaves that choice to the app.
        xdg_toplevel::Event::Configure { width, height, .. } if width >= 0 && height >= 0 => {
            state.asked = Some((width as u32, height as u32));
        }
        xdg_toplevel::Event::Close => state.closed = true,
        _ => {}
    }
});

dispatch!(wl_keyboard::WlKeyboard, (), |state, _, event, _| {
    match event {
        wl_keyboard::Event::Keymap { fd, format, size } => {
            let keyboard = match format {
                WEnum::Value(wl_keyboard::KeymapFormat::XkbV1) => {
                    super::keyboard::Keyboard::read(fd, size)
                }
                _ => None,
            };
            state.input.push(Input::Map(keyboard));
        }
        wl_keyboard::Event::Modifiers {
            mods_depressed,
            mods_latched,
            mods_locked,
            group,
            ..
        } => {
            state.input.push(Input::Modifiers(
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
            ));
        }
        wl_keyboard::Event::Key {
            key: code,
            state: WEnum::Value(wl_keyboard::KeyState::Pressed),
            ..
        } => {
            state.input.push(Input::KeyDown(code));
            // A modifier does not repeat, and does not end the repeat of the key held.
            if !matches!(
                code,
                15 | 28 | 29 | 42 | 54 | 56 | 58 | 96 | 97 | 100 | 125 | 126
            ) {
                let first = state.repeat.map(|(first, _)| first);
                state.held = first.map(|first| (code, Instant::now() + first));
            }
        }
        wl_keyboard::Event::Key { key: code, .. } => {
            if state.held.is_some_and(|(held, _)| held == code) {
                state.held = None;
            }
        }
        // A rate of none turns repeat off.
        wl_keyboard::Event::RepeatInfo { rate, delay } => {
            state.repeat = crate::wayland::repeat_info(rate, delay, &mut state.held);
        }
        wl_keyboard::Event::Enter { .. } => state.input.push(Input::WindowFocus(true)),
        wl_keyboard::Event::Leave { .. } => {
            state.held = None;
            state.input.push(Input::KEYBOARD_LEFT);
        }
        _ => {}
    }
});

#[cfg(test)]
#[path = "display_tests.rs"]
mod tests;
