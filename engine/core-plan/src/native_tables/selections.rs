//! The selections that hosts, tools and tests start from.

use super::NativeTables;

impl NativeTables {
    pub const fn with_windows_display(mut self, forms: bool) -> Self {
        self.windows_display = Some(forms);
        self
    }

    pub const fn with_uniform_renderer(mut self, draws: bool) -> Self {
        self.uniform_renderer = draws;
        self
    }

    /// Standalone Apple windows can replace their session in place.
    pub const UIKIT_WINDOW: Self = Self::DYNAMIC.with_session_restart().with_vertical_text();
    pub const APPKIT_WINDOW: Self = Self::UIKIT_WINDOW;

    /// Select only when the window owner can install a fresh engine and provider graph.
    pub const fn with_session_restart(mut self) -> Self {
        self.restart_session = true;
        self
    }

    pub const DYNAMIC: Self = Self::select::<{ u8::MAX }>()
        .with_selection(true, true)
        .with_sheet_headers();

    /// The hostless style reader observes authored values through DevStyleSnapshot.
    pub const STYLE_SNAPSHOT: Self = Self {
        style_snapshot: true,
        ..Self::DYNAMIC
    };

    /// A portable development session records commands without a presenter.
    pub const PREVIEW: Self = Self {
        preview: true,
        ..Self::DYNAMIC
    };

    /// A session that a test or a walk drives also accepts styles that only a presenter reads.
    pub const UNPAINTED: Self = Self {
        unpainted: true,
        ..Self::PREVIEW
    };

    pub const fn with_vertical_text(mut self) -> Self {
        self.vertical_text = true;
        self
    }

    pub const fn with_sheet_headers(mut self) -> Self {
        self.sheet_headers = Some(crate::tags::prepare_headers);
        self
    }

    pub const fn with_selection(mut self, paragraphs: bool, groups: bool) -> Self {
        self.selectable_paragraphs = paragraphs;
        self.selection_groups = groups;
        self
    }

    /// The semantics comparison reads committed commands without an output device.
    pub const COMMAND_OBSERVER: Self = Self {
        record_commands: true,
        ..Self::DYNAMIC
    };

    /// A portable command observer that also schedules one sequence's sounds.
    #[cfg(not(any(exact_core_no_std, exact_core_product)))]
    pub const SEQUENCE_OBSERVER: Self = Self::COMMAND_OBSERVER.silent();

    /// A resident UIKit session observes commands but cannot replace its listener.
    pub const UIKIT_OBSERVER: Self = Self::COMMAND_OBSERVER.with_vertical_text();

    /// A resident UIKit session whose page schedules one sequence's sounds.
    #[cfg(not(any(exact_core_no_std, exact_core_product)))]
    pub const UIKIT_SEQUENCE_OBSERVER: Self = Self {
        sequence_observer: true,
        ..Self::UIKIT_OBSERVER
    };
}
