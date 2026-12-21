//! Protocol events common to the panel and desktop windows. Each presenter
//! supplies its own Surface and Input, with separate keyboard and frame policies.
use super::*;
use std::io::Read;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;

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

impl Surface {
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
