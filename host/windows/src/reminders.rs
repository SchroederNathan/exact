//! Local reminders as Windows toasts (LLP 1271.008 D14).
use crate::modules::{Context, Fields, Json, Service};
use sha2::{Digest, Sha256};

mod ahead;
#[cfg(windows)]
mod toasts;
pub use ahead::{Ahead, Scheduler};
#[cfg(windows)]
pub use toasts::{allowed, LocalTime, Toasts};

/// The button argument and its input. Both are empty for a click on the body.
pub type Click = Box<dyn FnOnce(&str, &str) + Send>;

/// The part of the system that shows toasts. A tag names one toast of the app.
pub trait Notifier: Send {
    /// Show the toast in place of the one with the same tag.
    fn show(&mut self, context: &Context, tag: &str, xml: &str, click: Click)
        -> Result<(), String>;
    fn remove(&mut self, tag: &str) -> Result<(), String>;
}

/// What Windows says about the sender of toasts: its
/// [setting](https://learn.microsoft.com/en-us/uwp/api/windows.ui.notifications.notificationsetting)
/// or the code of the failure. `None` where Windows shows no toasts.
#[cfg_attr(not(windows), allow(dead_code))]
fn shows(setting: Result<i32, i32>) -> Option<bool> {
    match setting {
        Ok(enabled) => Some(enabled == 0),
        // Windows keeps a choice only for a sender that it knows.
        Err(NOT_FOUND) => Some(true),
        Err(_) => None,
    }
}

/// `HRESULT_FROM_WIN32(ERROR_NOT_FOUND)`: Windows has no sender or toast of this app.
const NOT_FOUND: i32 = 0x8007_0490_u32 as i32;

/// Answers `scheduleLocal` and `cancelLocal`. The host has checked their arguments.
pub struct Reminders<N>(pub N);

impl<N: Notifier> Service for Reminders<N> {
    fn invoke(
        &mut self,
        context: &Context,
        operation: &str,
        args: &Fields,
    ) -> Result<Json, String> {
        let text = |name| args.get(name).and_then(Json::as_str);
        let id = text("id").ok_or("Missing reminder id")?;
        let tag = tag(id);
        if operation == "cancelLocal" {
            return self.0.remove(&tag).map(|()| Json::Null);
        }
        let title = text("title").ok_or("Missing reminder title")?;
        let body = text("body");
        let buttons = args
            .get("actions")
            .and_then(Json::as_array)
            .map_or(&[][..], Vec::as_slice);
        let xml = xml(title, body, buttons);
        let opener = context.opener()?;
        let path = text("tapUrl").map(str::to_owned);
        let event = if path.is_none() {
            context.reminder_event(id, title, body)
        } else {
            None
        };
        // Only a position travels through Windows. The action id belongs to this post.
        let actions: Vec<_> = buttons
            .iter()
            .enumerate()
            .map(|(i, b)| (argument(i, b), b["action"].clone()))
            .collect();
        if context.cancelled() {
            return Err("Cancelled".into());
        }
        let click: Click = Box::new(move |argument, reply| {
            let Some(mut event) = event else {
                if argument.is_empty() {
                    opener.open(path);
                }
                return;
            };
            if !argument.is_empty() {
                let Some((_, action)) = actions.into_iter().find(|(key, _)| key == argument) else {
                    return;
                };
                event["action"] = action;
                if argument.starts_with("reply-") {
                    event["reply"] = reply.into();
                }
            }
            opener.activate(event);
        });
        self.0.show(context, &tag, &xml, click)?;
        Ok(Json::Null)
    }
}

/// A [tag](https://learn.microsoft.com/en-us/uwp/api/windows.ui.notifications.toastnotification.tag)
/// has at most 64 characters, and an id can be longer.
fn tag(id: &str) -> String {
    if id.encode_utf16().count() <= 64 {
        return id.into();
    }
    let digest = Sha256::digest(id);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            // XML 1.0 cannot hold these, even as a reference.
            '\0'..='\x1f' | '\u{fffe}' | '\u{ffff}' => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

fn argument(index: usize, button: &Json) -> String {
    if button["placeholder"].is_string() {
        format!("reply-{index}")
    } else {
        index.to_string()
    }
}

fn xml(title: &str, body: Option<&str>, buttons: &[Json]) -> String {
    use std::fmt::Write;
    let mut out = String::from("<toast><visual><binding template=\"ToastGeneric\">");
    for text in [Some(title), body].into_iter().flatten() {
        write!(out, "<text>{}</text>", escaped(text)).unwrap();
    }
    out.push_str("</binding></visual>");
    if !buttons.is_empty() {
        out.push_str("<actions>");
        // The toast schema puts every input before the first action.
        for (i, button) in buttons.iter().enumerate() {
            if let Some(hint) = button["placeholder"].as_str() {
                let key = argument(i, button);
                let label = escaped(button["title"].as_str().unwrap());
                let hint = escaped(hint);
                write!(
                    out,
                    r#"<input id="{key}" type="text" title="{label}" placeHolderContent="{hint}"/>"#
                )
                .unwrap();
            }
        }
        for (i, button) in buttons.iter().enumerate() {
            let key = argument(i, button);
            let title = button["textInputButtonTitle"]
                .as_str()
                .or_else(|| button["title"].as_str())
                .unwrap();
            write!(
                out,
                r#"<action content="{}" arguments="{key}""#,
                escaped(title)
            )
            .unwrap();
            if button["placeholder"].is_string() {
                write!(out, r#" hint-inputId="{key}""#).unwrap();
            }
            out.push_str("/>");
        }
        out.push_str("</actions>");
    }
    out + "</toast>"
}

#[test]
fn seeded_text_of_a_reminder_stays_text() {
    let shown = xml("Tea & <b>milk</b>\u{1}", Some("at 5\nor 6"), &[]);
    assert!(
        shown.contains(
            "<text>Tea &amp; &lt;b&gt;milk&lt;/b&gt; </text><text>at 5\nor 6</text></binding>"
        ),
        "{shown}"
    );
    assert_eq!(xml("Tea", None, &[]).matches("<text>").count(), 1);
}

#[test]
fn seeded_long_ids_keep_tags_of_their_own() {
    assert_eq!(tag("review 42"), "review 42");
    let long = |end: &str| tag(&("n".repeat(100) + end));
    assert_ne!(long("1"), long("2"));
    assert_eq!(long("1").len(), 64);
}

#[test]
fn seeded_only_an_enabled_or_unknown_sender_may_show_toasts() {
    assert_eq!(shows(Ok(0)), Some(true));
    // The app, the user, a group policy and the app's manifest.
    for disabled in 1..=4 {
        assert_eq!(shows(Ok(disabled)), Some(false));
    }
    assert_eq!(shows(Err(NOT_FOUND)), Some(true));
    // `E_ACCESSDENIED` gives no setting to report.
    assert_eq!(shows(Err(0x8007_0005_u32 as i32)), None);
}
