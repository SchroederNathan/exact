//! Session storage shared by the selected UIKit entries and image companion.
pub type Session<E> = crate::SessionState<E>;

#[cfg(exact_native)]
pub use crate::native::native_input;

#[cfg(all(exact_native, exact_host_appkit))]
pub type DialogReceiver = extern "C" fn(*mut core::ffi::c_void, u32, u32, u32, u32, u32);
#[cfg(all(exact_native, not(exact_host_appkit)))]
pub type DialogReceiver = extern "C" fn(*mut core::ffi::c_void, u32, bool);

#[cfg(exact_native)]
pub fn deliver_dialog_commands(
    commands: Vec<exact_engine_api::DialogCommand>,
    context: *mut core::ffi::c_void,
    receive: DialogReceiver,
) -> Result<(), String> {
    #[cfg(not(exact_host_appkit))]
    {
        use exact_engine_api::DialogAction;
        if commands
            .iter()
            .any(|c| !matches!(c.action, DialogAction::ShowModal | DialogAction::Close))
        {
            return Err("UIKit requires showModal or close for a dialog command".into());
        }
        for c in commands {
            receive(context, c.target, c.action == DialogAction::ShowModal);
        }
    }
    #[cfg(exact_host_appkit)]
    for c in commands {
        let (action, generation, source, mount) = c.native_arguments();
        receive(context, c.target, action, generation, source, mount);
    }
    Ok(())
}

#[doc(hidden)]
pub unsafe fn read<'a>(bytes: *const u8, len: usize) -> Result<&'a str, String> {
    super::read(bytes, len)
}

/// The session checks that the host provided the buffers before borrowing its engine.
/// Source decoding remains deferred until the engine is available.
#[cfg(exact_canvas_images)]
pub struct ImageSizeBatch<'a> {
    records: &'a [exact_scene::NaturalImageSize],
    arena: &'a [u8],
}

#[cfg(exact_canvas_images)]
impl<'a> ImageSizeBatch<'a> {
    /// # Safety
    /// Non-null records and arena are aligned and readable for their lengths throughout `'a`.
    pub unsafe fn read(
        records: *const exact_scene::NaturalImageSize,
        count: usize,
        arena: *const u8,
        len: usize,
    ) -> Result<Self, String> {
        if records.is_null() || (arena.is_null() && len != 0) {
            return Err(
                "image size records and source arena must be present; report the shown source"
                    .into(),
            );
        }
        Ok(Self {
            records: std::slice::from_raw_parts(records, count),
            arena: if len == 0 {
                &[]
            } else {
                std::slice::from_raw_parts(arena, len)
            },
        })
    }

    pub fn decode(self) -> Result<Vec<crate::ImageSize>, String> {
        let mut decoded = Vec::with_capacity(self.records.len());
        for r in self.records {
            let source = self
                .arena
                .get(r.source_offset as usize..)
                .and_then(|b| b.get(..r.source_count as usize))
                .and_then(|b| core::str::from_utf8(b).ok())
                .ok_or("image size source is outside its UTF-8 arena; report the shown source")?;
            decoded.push(crate::ImageSize {
                session: r.session,
                revision: r.revision,
                node: r.node,
                generation: r.generation,
                width: r.width,
                height: r.height,
                source: source.into(),
            });
        }
        Ok(decoded)
    }

    pub fn apply(
        self,
        engine: &mut crate::CoreEngine,
    ) -> Result<exact_engine_api::Verdict, String> {
        use exact_engine_api::{Engine, Verdict};
        let verdict = engine.image_sizes(&self.decode()?);
        if verdict == Verdict::Accepted {
            let _ = engine.run();
        }
        Ok(verdict)
    }
}

#[doc(hidden)]
#[macro_export]
macro_rules! core_entries {
    ($prefix:literal, $engine:ty) => {
        /// # Safety
        /// All pointers belong to the current exclusive UIKit session turn.
        #[export_name = concat!($prefix, "identifiers")]
        pub unsafe extern "C" fn exact_session_identifiers(
            raw: *mut c_void,
            cursor: *mut $crate::identifiers::Cursor,
            context: *mut c_void,
            receive: $crate::identifiers::Receive,
        ) -> *mut $crate::identifiers::Cursor {
            let session = &mut *raw.cast::<$crate::captured_session::Session<$engine>>();
            if let Ok(loaded) = session.engine() {
                return $crate::identifiers::read(&loaded.engine, cursor, context, receive);
            }
            cursor
        }

        $crate::session_entries!($prefix, $crate::captured_session::Session<$engine>, all());

        /// # Safety
        /// Session is live and exclusive. The receiver must not reenter it.
        #[cfg(feature = "clipboard-writer")]
        #[export_name = concat!($prefix, "take_clipboard")]
        pub unsafe extern "C" fn exact_session_take_clipboard(
            raw: *mut $crate::Session,
            context: *mut c_void,
            emit: $crate::ClipboardEmit,
        ) {
            $crate::exact_session_take_clipboard(raw, context, emit)
        }
        /// # Safety
        /// The session is live and `out` is writable.
        #[cfg(exact_wakelock)]
        #[export_name = concat!($prefix, "wakelock")]
        pub unsafe extern "C" fn exact_session_wakelock(
            raw: *const $crate::Session,
            out: *mut $crate::WakeRecord,
        ) -> bool {
            $crate::exact_session_wakelock(raw, out)
        }
        /// # Safety
        /// The session is live and exclusive and `out` is writable.
        #[cfg(exact_orientationlock)]
        #[export_name = concat!($prefix, "orientationlock")]
        pub unsafe extern "C" fn exact_session_orientationlock(
            raw: *mut $crate::Session,
            sample: $crate::OrientationSample,
            out: *mut $crate::OrientationRecord,
        ) -> bool {
            $crate::exact_session_orientationlock(raw, sample, out)
        }
        // Canvas drains haptics from its drawing session through the unprefixed entry.
        #[cfg(not(exact_apple_canvas))]
        #[export_name = concat!($prefix, "take_haptics")]
        pub unsafe extern "C" fn exact_session_take_haptics(
            raw: *mut $crate::captured_session::Session<$engine>,
            context: *mut c_void,
            emit: $crate::HapticEmit,
        ) {
            $crate::exact_session_take_haptics(raw, context, emit)
        }
    };
}
