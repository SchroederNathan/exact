//! A playlist can only permute a window's explicit file selection (LLP 1197 D1).
use std::path::Path;

#[derive(Clone)]
pub struct PlaylistNames(Vec<String>);

impl PlaylistNames {
    /// Return no export grant when filenames cannot be represented unambiguously.
    pub fn new(paths: &[&Path]) -> Option<Self> {
        if !(1..=32).contains(&paths.len()) {
            return None;
        }
        let mut keys = Vec::with_capacity(paths.len());
        let mut names = Vec::with_capacity(paths.len());
        for path in paths {
            let name = path.file_name()?.to_str()?;
            let ext = path.extension()?;
            if !["wav", "mp3", "mp4"]
                .iter()
                .any(|e| ext.eq_ignore_ascii_case(e))
                || name.trim() != name
                || name.encode_utf16().count() > 255
                || name
                    .chars()
                    .any(|c| c.is_control() || r#"<>:"/\|?*#%"#.contains(c) || c == '\u{feff}')
            {
                return None;
            }
            let key = name.to_uppercase();
            if keys.contains(&key) {
                return None;
            }
            keys.push(key);
            names.push(name.to_owned());
        }
        Some(Self(names))
    }

    pub fn names(&self) -> &[String] {
        &self.0
    }

    /// Indices refer to the original selection. Match spelling and case exactly.
    pub fn order(&self, text: &str) -> Option<Vec<usize>> {
        if text.len() > 65536 {
            return None;
        }
        let mut order = Vec::with_capacity(self.0.len());
        for line in text.strip_prefix('\u{feff}').unwrap_or(text).lines() {
            let index = self.0.iter().position(|name| name == line)?;
            if order.contains(&index) {
                return None;
            }
            order.push(index);
        }
        (order.len() == self.0.len()).then_some(order)
    }
}
