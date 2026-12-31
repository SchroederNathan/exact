//! The data formats exchanged with other Windows apps (LLP 1271.008 D12).

pub(crate) const MAX_UNITS: usize = 8 * 1024 * 1024;

pub(crate) fn lf(units: impl Iterator<Item = u16>) -> impl Iterator<Item = u16> {
    let mut cr = false;
    units.filter_map(move |u| {
        let skip = cr && u == 10;
        cr = u == 13;
        (!skip).then_some(if cr { 10 } else { u })
    })
}

pub(crate) fn unicode_size<'a>(
    chunks: impl Iterator<Item = &'a str>,
) -> Result<usize, &'static str> {
    let mut size = 1;
    for unit in lf(chunks.flat_map(str::encode_utf16)) {
        size += 1 + usize::from(unit == 10);
        if unit == 0 {
            return Err("INVALID_TEXT");
        }
        if size > MAX_UNITS {
            return Err("PAYLOAD_TOO_LARGE");
        }
    }
    Ok(size)
}

#[cfg(any(feature = "clipboard-kinds", test))]
pub(crate) fn changed<T: PartialEq>(
    last: &mut Option<T>,
    active: bool,
    snapshot: impl FnOnce() -> T,
) -> Option<&T> {
    let value = active.then(snapshot)?;
    if last.as_ref() == Some(&value) {
        return None;
    }
    Some(last.insert(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn only_a_read_reports_permission_denied_without_a_window() {
        assert_eq!(no_window("readText"), "PermissionDenied: No app window");
        assert_eq!(no_window("readImage"), "PermissionDenied: No app window");
        assert_eq!(no_window("writeImage"), "No app window");
    }

    #[test]
    fn a_late_owner_cannot_deliver_text_or_start_another_read() {
        let (release, owner) = std::sync::mpsc::channel();
        let mut reader = Reader::default();
        let result = reader.within(Duration::ZERO, move || {
            owner.recv_timeout(Duration::from_secs(5)).unwrap();
            Ok("tea")
        });
        let retry = reader.within(Duration::from_secs(5), || Ok(()));
        release.send(()).unwrap();
        reader.pending.take().unwrap().join().unwrap();
        assert_eq!(retry, Err(UNAVAILABLE));
        assert_eq!(result, Err("UNAVAILABLE"));
        assert_eq!(
            reader.within(Duration::from_secs(5), || Ok("tea")),
            Ok("tea")
        );
    }

    #[test]
    fn a_rich_copy_refuses_embedded_terminators() {
        assert_eq!(unicode_size(["a\0b"].into_iter()), Err("INVALID_TEXT"));
    }

    #[test]
    fn a_rich_copy_counts_the_terminator_and_windows_line_endings() {
        assert_eq!(unicode_size(["a\r", "\n🍵"].into_iter()), Ok(6));
        let lines = "\n".repeat(MAX_UNITS / 2);
        assert_eq!(
            unicode_size([lines.as_str()].into_iter()),
            Err("PAYLOAD_TOO_LARGE")
        );
    }

    #[test]
    fn formats_refresh_on_activation_and_only_change_while_active() {
        let mut last = None;
        let hidden = || panic!("checked another app's clipboard while inactive");
        assert_eq!(changed(&mut last, false, hidden), None);
        assert_eq!(changed(&mut last, true, || "text"), Some(&"text"));
        assert_eq!(changed(&mut last, true, || "text"), None);
        assert_eq!(changed(&mut last, true, || "url"), Some(&"url"));
        assert_eq!(changed(&mut last, false, hidden), None);
        assert_eq!(changed(&mut last, true, || "html"), Some(&"html"));
    }

    #[test]
    fn fragment_offsets_count_utf8_bytes() {
        let fragment = "<b>Thé 🍵</b>";
        let data = html_format(fragment, fragment.len()).unwrap();
        assert_eq!(
            html_format(fragment, fragment.len() - 1),
            Err("PAYLOAD_TOO_LARGE")
        );
        let offset = |key: &str| -> usize {
            data.lines()
                .find_map(|line| line.strip_prefix(key))
                .unwrap()
                .parse()
                .unwrap()
        };
        let body = &data[offset("StartHTML:")..offset("EndHTML:")];
        assert!(body.starts_with("<html>") && body.ends_with("</html>"));
        assert_eq!(
            &data[offset("StartFragment:")..offset("EndFragment:")],
            fragment
        );
        assert_eq!(&data[offset("EndHTML:")..], "\0");
    }

    #[test]
    fn capped_read_distinguishes_an_extra_pair_from_a_lone_surrogate() {
        const N: usize = 8;
        for prefix in ["\r\n".repeat(N - 1) + "a", "\r\n".repeat(N)] {
            let units = (prefix + "🍵\0").encode_utf16().collect::<Vec<_>>();
            assert_eq!(
                decode(&units[..units.len().min(read_units(N))], true, N),
                Err("PAYLOAD_TOO_LARGE")
            );
        }
        let mut units = "\r\n".repeat(N).encode_utf16().collect::<Vec<_>>();
        units.extend([0xd800, 0]);
        assert_eq!(decode(&units, true, N), Err("INVALID_TEXT"));
    }

    #[test]
    fn paste_requires_terminated_utf16_and_counts_utf8_bytes() {
        assert_eq!(decode(&[], true, 4), Err("UNAVAILABLE"));
        assert_eq!(decode(&[0xd800, 0], true, 4), Err("INVALID_TEXT"));
        assert_eq!(decode(&[0xdc00, 0], true, 4), Err("INVALID_TEXT"));
        assert_eq!(decode(&[65], true, 4), Err("INVALID_TEXT"));
        let units = "🍵\r\n\0padding".encode_utf16().collect::<Vec<_>>();
        assert_eq!(decode(&units, true, 5).unwrap(), "🍵\n");
        assert_eq!(decode(&units, true, 4), Err("PAYLOAD_TOO_LARGE"));
        assert_eq!(decode(&units, false, 4).unwrap(), "🍵");
    }
}

#[cfg(any(feature = "clipboard-read-text", test))]
pub(crate) fn read_units(limit: usize) -> usize {
    // Each LF can take two units. Keep the next surrogate pair whole.
    2 * limit + 2
}

#[cfg(any(feature = "clipboard-paste", test))]
pub(crate) fn decode(data: &[u16], multiline: bool, limit: usize) -> Result<String, &'static str> {
    if data.is_empty() {
        return Err("UNAVAILABLE");
    }
    let content = &data[..data.iter().position(|&u| u == 0).unwrap_or(data.len())];
    let wide = content.iter().filter(|&&u| u >= 128).count();
    let mut text = String::with_capacity(limit.min(content.len() + 2 * wide));
    let mut cr = false;
    for ch in char::decode_utf16(data.iter().copied()) {
        let ch = ch.map_err(|_| "INVALID_TEXT")?;
        match ch {
            '\0' => return Ok(text),
            '\r' | '\n' => {
                if multiline && !(cr && ch == '\n') {
                    text.push('\n');
                }
            }
            _ => text.push(ch),
        }
        if text.len() > limit {
            return Err("PAYLOAD_TOO_LARGE");
        }
        cr = ch == '\r';
    }
    Err("INVALID_TEXT")
}

#[cfg(any(feature = "clipboard-rich", test))]
pub(crate) fn html_format(fragment: &str, limit: usize) -> Result<String, &'static str> {
    if fragment.len() > limit {
        return Err("PAYLOAD_TOO_LARGE");
    }
    const BEFORE: &str = "<html><body><!--StartFragment-->";
    const AFTER: &str = "<!--EndFragment--></body></html>";
    let header = |start: usize| {
        let first = start + BEFORE.len();
        let last = first + fragment.len();
        let end = last + AFTER.len();
        format!("Version:1.0\r\nStartHTML:{start:010}\r\nEndHTML:{end:010}\r\nStartFragment:{first:010}\r\nEndFragment:{last:010}\r\n")
    };
    let header = header(header(0).len());
    Ok(format!("{header}{BEFORE}{fragment}{AFTER}\0"))
}

#[cfg(any(
    test,
    feature = "clipboard-read-image",
    feature = "clipboard-read-text"
))]
mod delayed {
    use std::time::Duration;
    pub(crate) const UNAVAILABLE: &str = "UNAVAILABLE";

    pub(crate) fn no_window(operation: &str) -> &'static str {
        use exact_core_plan::clipboard_identity::{READ_IMAGE, READ_TEXT};
        if matches!(operation, READ_IMAGE | READ_TEXT) {
            "PermissionDenied: No app window"
        } else {
            "No app window"
        }
    }

    /// A delayed owner can hold the clipboard beyond the caller's deadline.
    #[derive(Default)]
    pub(crate) struct Reader {
        pub(super) pending: Option<std::thread::JoinHandle<()>>,
    }

    impl Reader {
        pub(crate) fn within<T: Send + 'static>(
            &mut self,
            wait: Duration,
            read: impl FnOnce() -> Result<T, &'static str> + Send + 'static,
        ) -> Result<T, &'static str> {
            if self
                .pending
                .as_ref()
                .is_some_and(|thread| !thread.is_finished())
            {
                return Err(UNAVAILABLE);
            }
            self.pending = None;
            let (send, receive) = std::sync::mpsc::channel();
            let thread = std::thread::Builder::new()
                .spawn(move || {
                    let _ = send.send(read());
                })
                .map_err(|_| UNAVAILABLE)?;
            receive.recv_timeout(wait).map_err(|_| {
                self.pending = Some(thread);
                UNAVAILABLE
            })?
        }
    }
}
#[cfg(any(
    test,
    feature = "clipboard-read-image",
    feature = "clipboard-read-text"
))]
pub(crate) use delayed::*;
