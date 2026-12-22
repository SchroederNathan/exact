use super::{c_void, Session};

#[macro_export]
macro_rules! controller_entry {
    (@direct $export:meta) => {
        $crate::controller_entry!(Session, $export, $export, $export, $export);
    };
    (@forward $export:meta, $name:ident($($arg:ident: $ty:ty),*) => $($value:expr),+) => {
        /// # Safety
        /// The session is live and exclusive. Non-null inputs are readable during this call.
        #[$export]
        pub unsafe extern "C" fn $name(
            raw: *mut c_void,
            owner: $crate::ContentOwnerId,
            sample: *const $crate::OwnerSample,
            left: f32,
            right: f32,
            keyboard: *const f32,
            $($arg: $ty,)*
        ) -> i32 {
            exact_session_update_controller_native(
                raw, owner, sample, left, right, keyboard, $($value,)+ ::core::ptr::null(),
            )
        }
    };
    ($session:ty, $export:meta, $regions:meta, $chain:meta, $native:meta) => {
        $crate::controller_entry!(@forward $export,
            exact_session_update_controller() => ::core::ptr::null(), ::core::ptr::null(), 0
        );
        $crate::controller_entry!(@forward $regions,
            exact_session_update_controller_regions(regions: *const $crate::LayoutRegions)
                => regions, ::core::ptr::null(), 0
        );
        $crate::controller_entry!(@forward $chain,
            exact_session_update_controller_chain(
                regions: *const $crate::LayoutRegions, chain: *const $crate::NativeBand, count: usize
            ) => regions, chain, count
        );

        /// # Safety
        /// The session is exclusive. Non-null samples and all count rows are readable for this call.
        #[$native]
        pub unsafe extern "C" fn exact_session_update_controller_native(
            raw: *mut c_void,
            owner: $crate::ContentOwnerId,
            sample: *const $crate::OwnerSample,
            left: f32,
            right: f32,
            keyboard: *const f32,
            regions: *const $crate::LayoutRegions,
            chain: *const $crate::NativeBand,
            count: usize,
            reserved: *const $crate::ReservedRegions,
        ) -> i32 {
            #[cfg(not(exact_apple_canvas))]
            {
                let s = &mut *raw.cast::<$session>();
                let Some(&report) = sample.as_ref() else {
                    return -1;
                };
                let Some(entries) = $crate::native_report(chain, count, reserved) else {
                    return -1;
                };
                let result = s.engine().map(|loaded| {
                    loaded.engine.update_controller_native(
                        owner,
                        report,
                        keyboard.as_ref().copied(),
                        [left, right],
                        regions.as_ref().copied().unwrap_or_default(),
                        entries,
                    )
                });
                s.record_resize_with_insets(result)
            }
            #[cfg(exact_apple_canvas)]
            {
                let _ = (
                    raw, owner, sample, left, right, keyboard, regions, chain, count, reserved,
                );
                -1
            }
        }
    };
}

controller_entry!(@direct cfg_attr(
    any(not(feature = "captured-archive"), exact_apple_canvas),
    no_mangle
));
