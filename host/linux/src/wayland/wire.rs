//! Protocol events common to the panel and desktop windows. Each presenter
//! supplies its own Output and Input, with separate keyboard and frame policies.
use super::{Buffers, Input, Output};
use std::io::Read;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
pub(super) use std::time::{Duration, Instant};
pub(super) use wayland_client::globals::{registry_queue_init, GlobalListContents};
pub(super) use wayland_client::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_shm,
    wl_shm_pool, wl_surface, wl_touch,
};
pub(super) use wayland_client::{delegate_noop, Connection, Dispatch, QueueHandle, WEnum};
pub(super) use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1, wp_cursor_shape_manager_v1,
};
pub(super) use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

/// The pointer's first button (`BTN_LEFT` in `linux/input-event-codes.h`).
const BUTTON: u32 = 0x110;

// Wayland associates each event type with its protocol module. Keep the
// callback signature here so handlers name only the inputs they consume.
macro_rules! dispatch {
    ($module:ident::$proxy:ident, $data:ty,
        |$state:tt, $object:tt, $event:tt, $queue:tt| $body:block) => {
        impl Dispatch<$module::$proxy, $data> for Surface {
            fn event(
                $state: &mut Self,
                $object: &$module::$proxy,
                $event: $module::Event,
                _: &$data,
                _: &Connection,
                $queue: &QueueHandle<Self>,
            ) $body
        }
    };
}

pub(super) use dispatch;

pub(super) fn lost(error: impl std::fmt::Display) -> String {
    format!("the Wayland display was lost: {error}")
}

pub(super) struct Identity<'a> {
    pub title: &'a str,
    pub app_id: &'a str,
}

pub(super) struct Surface {
    pub(super) surface: wl_surface::WlSurface,
    pub(super) shm: wl_shm::WlShm,
    pub(super) output: Output,
    pub(super) buffers: Option<Buffers>,
    /// Pair the proposed size with its configure event before applying it.
    pub(super) asked: Option<(u32, u32)>,
    pub(super) configured: bool,
    /// A `xdg_surface::Configure` was acknowledged and needs a `wl_surface.commit()`.
    pub(super) pending_configure: bool,
    pub(super) input: Vec<Input>,
    /// The seat's devices, each while the seat has one.
    keyboard: Option<wl_keyboard::WlKeyboard>,
    mouse: Option<wl_pointer::WlPointer>,
    touch: Option<wl_touch::WlTouch>,
    /// Where the pointer is on the surface.
    pub(super) pointer: (f32, f32),
    /// What gives the pointer its image, where the compositor has it.
    shapes: Option<wp_cursor_shape_manager_v1::WpCursorShapeManagerV1>,
    cursor: Option<wp_cursor_shape_device_v1::WpCursorShapeDeviceV1>,
    /// The key held down, by its code, and when it next repeats.
    pub(super) held: Option<(u32, Instant)>,
    /// The compositor's repeat: how long a key is held before its first, and between each.
    pub(super) repeat: Option<(Duration, Duration)>,
    pub(super) closed: bool,
}

impl Surface {
    pub(super) fn open(
        identity: Identity<'_>,
        surface: wl_surface::WlSurface,
        shm: wl_shm::WlShm,
        base: xdg_wm_base::XdgWmBase,
        shapes: Option<wp_cursor_shape_manager_v1::WpCursorShapeManagerV1>,
        output: Output,
        handle: &QueueHandle<Self>,
    ) -> Self {
        let shell = base.get_xdg_surface(&surface, handle, ());
        let window = shell.get_toplevel(handle, ());
        window.set_title(identity.title.into());
        window.set_app_id(identity.app_id.into());
        surface.commit();
        Self {
            surface,
            shm,
            output,
            buffers: None,
            asked: None,
            configured: false,
            pending_configure: false,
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
        }
    }

    pub(super) fn wait(
        &mut self,
        queue: &mut wayland_client::EventQueue<Self>,
        mut woken: &UnixStream,
        wait: Option<rustix::time::Timespec>,
    ) -> Result<(), String> {
        if let Some(reading) = queue.prepare_read() {
            let (display, mail) = {
                let fd = reading.connection_fd();
                let readable = rustix::event::PollFlags::IN;
                let mut ready = [
                    rustix::event::PollFd::new(&fd, readable),
                    rustix::event::PollFd::new(woken, readable),
                ];
                #[cfg(feature = "wayland-fields")]
                let mut more = self.output.transfers().peekable();
                #[cfg(feature = "wayland-fields")]
                let mut extended;
                #[cfg(feature = "wayland-fields")]
                let mut ready = if more.peek().is_some() {
                    extended = ready.into_iter().chain(more).collect::<Vec<_>>();
                    &mut extended[..]
                } else {
                    &mut ready[..]
                };
                match rustix::event::poll(&mut ready, wait.as_ref()) {
                    Ok(_) => (
                        !ready[0].revents().is_empty(),
                        !ready[1].revents().is_empty(),
                    ),
                    Err(rustix::io::Errno::INTR) => (false, false),
                    Err(e) => return Err(lost(e)),
                }
            };
            match display {
                true => drop(reading.read().map_err(lost)?),
                false => drop(reading),
            }
            let mut wakes = [0; 64];
            while mail && woken.read(&mut wakes).is_ok_and(|read| read == wakes.len()) {}
        }
        queue.dispatch_pending(self).map_err(lost)?;
        Ok(())
    }

    pub(super) fn pool<const N: usize>(
        &self,
        size: (u32, u32),
        handle: &QueueHandle<Self>,
    ) -> Result<(std::fs::File, [(wl_buffer::WlBuffer, bool); N]), String> {
        let bytes = (size.0 * size.1 * 4) as usize;
        let fd: OwnedFd = rustix::fs::memfd_create("exact-frame", rustix::fs::MemfdFlags::CLOEXEC)
            .map_err(|e| format!("no memory for the frame: {e}"))?;
        let file = std::fs::File::from(fd);
        file.set_len(N as u64 * bytes as u64)
            .map_err(|e| format!("no memory for the frame: {e}"))?;
        let pool = self
            .shm
            .create_pool(file.as_fd(), N as i32 * bytes as i32, handle, ());
        let (width, height) = (size.0 as i32, size.1 as i32);
        let buffer = |index: usize| {
            let offset = (index * bytes) as i32;
            let format = wl_shm::Format::Xrgb8888;
            pool.create_buffer(offset, width, height, width * 4, format, handle, index)
        };
        let each = std::array::from_fn(|index| (buffer(index), false));
        pool.destroy();
        Ok((file, each))
    }
}

dispatch!(wl_registry::WlRegistry, GlobalListContents, |_, _, _, _| {});

delegate_noop!(Surface: ignore wl_compositor::WlCompositor);
delegate_noop!(Surface: ignore wp_cursor_shape_manager_v1::WpCursorShapeManagerV1);
delegate_noop!(Surface: ignore wp_cursor_shape_device_v1::WpCursorShapeDeviceV1);

delegate_noop!(Surface: ignore wl_shm::WlShm);
delegate_noop!(Surface: ignore wl_shm_pool::WlShmPool);

dispatch!(wl_buffer::WlBuffer, usize, |state, buffer, event, _| {
    // The compositor has finished with this buffer: it may be drawn into again.
    if let (wl_buffer::Event::Release, Some(buffers)) = (event, state.buffers.as_mut()) {
        for (held, busy) in &mut buffers.each {
            *busy &= held != buffer;
        }
    }
});

dispatch!(xdg_wm_base::XdgWmBase, (), |_, base, event, _| {
    if let xdg_wm_base::Event::Ping { serial } = event {
        base.pong(serial);
    }
});

dispatch!(wl_seat::WlSeat, (), |state, seat, event, handle| {
    let wl_seat::Event::Capabilities {
        capabilities: WEnum::Value(has),
    } = event
    else {
        return;
    };
    // A seat's devices come and go, and say so each time: one object is held for
    // each device while the seat has it, so no key or press is heard twice.
    match (
        has.contains(wl_seat::Capability::Keyboard),
        state.keyboard.take(),
    ) {
        (true, held) => {
            state.keyboard = held.or_else(|| Some(seat.get_keyboard(handle, ())));
        }
        (false, Some(gone)) => {
            gone.release();
            state.held = None;
            state.input.push(Input::KEYBOARD_LEFT);
        }
        (false, None) => {}
    }
    match (
        has.contains(wl_seat::Capability::Pointer),
        state.mouse.take(),
    ) {
        (true, None) => {
            let pointer = seat.get_pointer(handle, ());
            let shapes = state.shapes.as_ref();
            state.cursor = shapes.map(|shapes| shapes.get_pointer(&pointer, handle, ()));
            state.mouse = Some(pointer);
        }
        (true, held) => state.mouse = held,
        (false, Some(gone)) => {
            if let Some(cursor) = state.cursor.take() {
                cursor.destroy();
            }
            gone.release();
            state.input.push(Input::PointerLeave);
        }
        (false, None) => {}
    }
    match (has.contains(wl_seat::Capability::Touch), state.touch.take()) {
        (true, held) => state.touch = held.or_else(|| Some(seat.get_touch(handle, ()))),
        (false, Some(gone)) => {
            gone.release();
            state.input.push(Input::TouchCancel);
        }
        (false, None) => {}
    }
});

dispatch!(wl_pointer::WlPointer, (), |state, _, event, _| {
    let (x, y) = state.pointer;
    match event {
        wl_pointer::Event::Enter {
            serial,
            surface_x,
            surface_y,
            ..
        } => {
            state.pointer = (surface_x as f32, surface_y as f32);
            // The pointer has no image over a surface until the surface gives it one.
            if let Some(cursor) = &state.cursor {
                cursor.set_shape(serial, wp_cursor_shape_device_v1::Shape::Default);
            }
        }
        wl_pointer::Event::Leave { .. } => {
            state.input.push(Input::PointerLeave);
        }
        wl_pointer::Event::Motion {
            surface_x,
            surface_y,
            ..
        } => state.motion(surface_x as f32, surface_y as f32),
        wl_pointer::Event::Button {
            button: BUTTON,
            state: WEnum::Value(pressed),
            ..
        } => state.input.push(match pressed {
            wl_pointer::ButtonState::Pressed => Input::PointerDown(x, y),
            _ => Input::PointerUp(x, y),
        }),
        // The wheel's turn is a length on the surface, down when positive.
        wl_pointer::Event::Axis {
            axis: WEnum::Value(wl_pointer::Axis::VerticalScroll),
            value,
            ..
        } => state.input.push(Input::Wheel(x, y, value as f32)),
        _ => {}
    }
});

dispatch!(wl_touch::WlTouch, (), |state, _, event, _| {
    state.input.push(match event {
        wl_touch::Event::Down { id, x, y, .. } => Input::TouchDown(id, x as f32, y as f32),
        wl_touch::Event::Motion { id, x, y, .. } => Input::TouchMove(id, x as f32, y as f32),
        wl_touch::Event::Up { id, .. } => Input::TouchUp(id),
        wl_touch::Event::Cancel => Input::TouchCancel,
        _ => return,
    });
});

dispatch!(xdg_surface::XdgSurface, (), |state, shell, event, _| {
    if let xdg_surface::Event::Configure { serial } = event {
        shell.ack_configure(serial);
        if let Some((resize, (w, h))) = Input::RESIZE.zip(state.asked) {
            state.asked = None;
            state.input.push(resize(w, h));
        }
        state.configured = true;
        state.pending_configure = true;
    }
});

dispatch!(xdg_toplevel::XdgToplevel, (), |state, _, event, _| {
    // The panel keeps its size unless the compositor specifies both axes.
    let min = i32::from(Input::RESIZE.is_none());
    match event {
        xdg_toplevel::Event::Configure { width, height, .. } if width >= min && height >= min => {
            state.asked = Some((width as u32, height as u32));
        }
        xdg_toplevel::Event::Close => state.closed = true,
        _ => {}
    }
});

dispatch!(wl_keyboard::WlKeyboard, (), |state, _, event, _| {
    match event {
        wl_keyboard::Event::Key {
            key: code,
            #[cfg(feature = "wayland-fields")]
            serial,
            state: WEnum::Value(wl_keyboard::KeyState::Pressed),
            ..
        } => {
            #[cfg(feature = "wayland-fields")]
            state.input.push((Input::KEY_DOWN)(code, serial));
            #[cfg(not(feature = "wayland-fields"))]
            state.input.push(Input::KeyDown(code));
            // A modifier does not repeat, and does not end the repeat of the key held.
            if Input::repeats(code) {
                let first = state.repeat.map(|(first, _)| first);
                state.held = first.map(|first| (code, Instant::now() + first));
            }
        }
        wl_keyboard::Event::Key { key: code, .. } => {
            state.held = state.held.filter(|(key, _)| *key != code);
            if let Some(release) = Input::KEY_UP {
                state.input.push(release(code));
            }
        }
        // A rate of none turns repeat off.
        wl_keyboard::Event::RepeatInfo { rate, delay } => {
            state.repeat = crate::wayland::repeat_info(rate, delay, &mut state.held);
        }
        wl_keyboard::Event::Leave { .. } => {
            state.held = None;
            state.input.push(Input::KEYBOARD_LEFT);
        }
        other => state.keyboard_event(other),
    }
});
