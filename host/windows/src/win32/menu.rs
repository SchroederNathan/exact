use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(super) struct Popup(pub(super) HMENU);

impl Popup {
    pub(super) fn new() -> Option<Self> {
        let raw = unsafe { CreatePopupMenu() };
        (!raw.is_null()).then_some(Self(raw))
    }

    pub(super) fn add(&self, id: usize, name: &str, flags: MENU_ITEM_FLAGS) -> Option<()> {
        append(self.0, id, &name.replace('&', "&&"), flags)
    }

    /// Add the rows of a menu that the page wrote. The command of a row is its place, from 1.
    #[cfg(feature = "tray")]
    pub(super) fn fill(&self, rows: &[Option<display::host::status::Row>]) -> Option<()> {
        for (at, row) in rows.iter().enumerate() {
            match row {
                None => self.add(0, "", MF_SEPARATOR)?,
                Some(row) => {
                    self.row(at + 1, row, 0)?;
                }
            }
        }
        Some(())
    }

    #[cfg(feature = "tray")]
    fn row(
        &self,
        id: usize,
        row: &display::host::status::Row,
        flags: MENU_ITEM_FLAGS,
    ) -> Option<()> {
        let gray = if row.enabled { 0 } else { MF_GRAYED };
        let check = if row.checked { MF_CHECKED } else { 0 };
        self.add(id, &row.name, gray | check | flags)
    }

    /// Command numbers identify leaves across the whole tree. Windows handles
    /// hover, Left, Right and Enter on each MF_POPUP row.
    #[cfg(feature = "tray")]
    pub(super) fn commands(
        &self,
        menu: &display::host::menus::Opened,
        choices: &mut Vec<(u32, u32)>,
    ) -> Option<()> {
        for row in &menu.rows {
            let Some(row) = row else {
                self.add(0, "", MF_SEPARATOR)?;
                continue;
            };
            if let Some(child) = menu.child(row.node) {
                let popup = Self::new()?;
                popup.commands(child, choices)?;
                self.row(popup.0 as usize, row, MF_POPUP)?;
                // DestroyMenu on the parent now releases the child too.
                std::mem::forget(popup);
            } else {
                choices.push((row.node, row.generation));
                self.row(choices.len(), row, 0)?;
            }
        }
        Some(())
    }

    #[cfg(feature = "shortcut-menu")]
    pub(super) fn build(actions: &[(String, bool)]) -> Option<Self> {
        let menu = Self::new()?;
        for (index, (name, enabled)) in actions.iter().enumerate() {
            menu.add(index + 1, name, if *enabled { 0 } else { MF_GRAYED })?;
        }
        Some(menu)
    }
}

/// Add a row whose text can mark an access key with `&`.
pub(super) fn append(menu: HMENU, id: usize, text: &str, flags: MENU_ITEM_FLAGS) -> Option<()> {
    let text: Vec<_> = text.encode_utf16().chain([0]).collect();
    (unsafe { AppendMenuW(menu, flags, id, text.as_ptr()) } != 0).then_some(())
}

impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            DestroyMenu(self.0);
        }
    }
}
