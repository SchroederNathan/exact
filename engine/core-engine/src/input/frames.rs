//! What an `iframe` reports of its page (LLP 1020.002 D2).
use super::*;
use exact_plan::Value;
#[cfg(all(exact_native, exact_android_frames))]
use exact_scene::NativeEvent;

/// The `navigationType` and `destination` of what a person followed. The host puts `form` on a line
/// before the address of a form. A link starts with its scheme.
#[cfg(any(exact_reader_links, exact_reader_lost, feature = "document-reader"))]
pub(crate) fn followed(to: &str) -> (&'static str, &str) {
    match to.strip_prefix("form\n") {
        Some(action) => ("form", action),
        None => ("push", to),
    }
}

/// A `FrameNavigation`. `state` says whether the page can go back, can go forward and is loading.
pub(crate) fn navigation(request: u64, kind: &str, state: [bool; 3], texts: [&str; 5]) -> Value {
    let [url, destination, title, error, message] = texts.map(Value::str);
    let [back, forward, loading] = state.map(Value::Bool);
    Value::record(vec![
        url,
        destination,
        Value::Number(request as f64),
        Value::str(kind),
        title,
        Value::list(vec![]),
        back,
        forward,
        loading,
        Value::Bool(false),
        Value::str(""),
        error,
        message,
        Value::Bool(false),
    ])
}

#[cfg(all(exact_native, exact_android_frames))]
impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Deliver a page's report. `None` leaves every other native event to its own receiver.
    pub(super) fn frame_event(
        &mut self,
        target: Target,
        kind: NativeEvent,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Option<Verdict> {
        if kind == NativeEvent::IntrinsicSize {
            let session = self.view.scene.session();
            let (_, resource) = self.webview_target(session, target)?;
            let Some((width, height, source)) = fit(value) else {
                return Some(Verdict::AppRefused);
            };
            let fits = self.webview_source_matches(session, target, source)
                && self.webview_size(session, target, resource, width, height);
            return Some(if fits {
                Verdict::Accepted
            } else {
                Verdict::Dropped
            });
        }
        let read = match kind {
            NativeEvent::Navigate => report,
            NativeEvent::Message => message,
            _ => return None,
        };
        let session = self.view.scene.session();
        let (slot, _) = self.webview_target(session, target)?;
        let Some((event, source, record)) = read(value) else {
            return Some(Verdict::AppRefused);
        };
        let listens = |s: &Session<DATA, SELECT>| s.handler(slot, event).is_some();
        if !self.webview_source_matches(session, target, source)
            || !self.session.as_ref().is_some_and(listens)
        {
            return Some(Verdict::Dropped);
        }
        if event == EventKind::Navigate {
            return Some(self.deliver_reader_action(slot, event, record, writes));
        }
        Some(self.deliver_action(slot, event, Some(record), writes))
    }
}

/// Three lines: the width of the frame, the height of its document at that width, and the
/// declared source, which can hold line breaks.
#[cfg(all(exact_native, exact_android_frames))]
fn fit(value: &str) -> Option<(f32, f32, &str)> {
    let (width, rest) = value.split_once('\n')?;
    let (height, source) = rest.split_once('\n')?;
    Some((width.parse().ok()?, height.parse().ok()?, source))
}

/// The id of the message, the origin that the platform gives, the declared source and the text.
#[cfg(all(exact_native, exact_android_frames))]
fn message(value: &str) -> Option<(EventKind, &str, Value)> {
    let mut lines = value.splitn(4, '\n');
    let [id, origin, source, data] = core::array::from_fn(|_| lines.next());
    let record = [data?, origin?, id?].map(Value::str).to_vec();
    Some((EventKind::Message, source?, Value::record(record)))
}

/// Eight lines: the row of `FRAME_EVENTS`, or the one after them for a new window, the state bits, the address, the destination, the
/// title, the error, its message and the declared source, which can hold line breaks.
#[cfg(all(exact_native, exact_android_frames))]
fn report(value: &str) -> Option<(EventKind, &str, Value)> {
    let mut lines = value.splitn(8, '\n');
    let mut line = || lines.next();
    let row = line()?.parse::<usize>().ok()?;
    let state: u8 = line()?.parse().ok()?;
    let [url, destination, title, error, message] = [line()?, line()?, line()?, line()?, line()?];
    let source = line()?;
    if row == exact_core_plan::FRAME_EVENTS.len() {
        let record = [destination, message].map(Value::str).to_vec();
        return Some((EventKind::Newwindow, source, Value::record(record)));
    }
    let event = *exact_core_plan::FRAME_EVENTS.get(row)?;
    let kind = if event != EventKind::Navigate {
        ""
    } else if state & 16 != 0 {
        "automatic"
    } else if state & 32 != 0 {
        "redirect"
    } else if state & 64 != 0 {
        "push"
    } else if cfg!(exact_android_frame_forms)
        && source
            .get(.."data:text/html".len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:text/html"))
    {
        if state & 8 != 0 {
            "form"
        } else {
            "push"
        }
    } else {
        ""
    };
    let state = [1, 2, 4].map(|bit| state & bit != 0);
    let record = navigation(0, kind, state, [url, destination, title, error, message]);
    Some((event, source, record))
}
