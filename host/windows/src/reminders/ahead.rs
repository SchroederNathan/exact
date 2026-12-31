//! Reminders with a time, which Windows also shows after the app has closed.
use super::{tag, xml};
use crate::modules::{schedule::System, Context, Fields, Json};

/// How long after the time Windows shows its copy. The app that runs comes first, because only
/// its own toast can tell it of a click.
const LATE: i64 = 5_000;
/// [Windows drops](https://learn.microsoft.com/en-us/windows/apps/develop/notifications/app-notifications/app-notifications-scheduled)
/// a toast if the computer was off for this long after its time.
const DROPPED: i64 = 5 * 60_000;
/// Days of a daily reminder that Windows holds. It holds 4096 toasts of an app, and 128
/// reminders can wait.
const DAYS: usize = 30;

/// The part of the system that keeps toasts until their time. Times are epoch milliseconds.
pub trait Scheduler: Send {
    fn add(&mut self, context: &Context, tag: &str, at: i64, xml: &str) -> Result<(), String>;
    /// Remove what waits under the tag, and return its times.
    fn clear(&mut self, tag: &str) -> Result<Vec<i64>, String>;
    /// The document of the toast that the person can still see.
    fn showing(&mut self, tag: &str) -> Option<String>;
    /// When the person signed in.
    fn signed_in(&self) -> i64;
}

pub struct Ahead<S>(pub S);

fn mark(at: i64) -> String {
    format!(r#"<toast launch="{at}""#)
}

impl<S: Scheduler> System for Ahead<S> {
    fn ahead(&self) -> usize {
        DAYS
    }

    fn set(
        &mut self,
        context: &Context,
        id: &str,
        args: &Fields,
        times: &[i64],
    ) -> Result<(), String> {
        let tag = tag(id);
        self.0.clear(&tag)?;
        if times.is_empty() {
            return Ok(());
        }
        let text = |name| args.get(name).and_then(Json::as_str);
        let title = text("title").ok_or("Missing reminder title")?;
        // A reminder with buttons has no time.
        let shown = xml(title, text("body"), &[]);
        for &at in times {
            let shown = shown.replacen("<toast", &mark(at), 1);
            if let Err(e) = self.0.add(context, &tag, at + LATE, &shown) {
                let _ = self.0.clear(&tag);
                return Err(e);
            }
        }
        Ok(())
    }

    fn take(&mut self, _: &Context, id: &str, at: i64, now: i64, watched: bool) -> bool {
        let tag = tag(id);
        let waiting = self.0.clear(&tag).unwrap_or_default();
        if waiting.contains(&(at + LATE)) {
            return true;
        }
        let shown = self.0.showing(&tag);
        if shown.is_some_and(|xml| xml.contains(&mark(at))) {
            return false;
        }
        // The person has removed it, unless Windows dropped it before the computer was back.
        let back = if watched { now } else { self.0.signed_in() };
        back > at + LATE + DROPPED
    }
}
