//! The toasts of an app that has no installer.
use super::{Click, Context, Notifier, Scheduler, NOT_FOUND};
use crate::modules::schedule::Clock;
use std::{collections::VecDeque, fs, path::Path, ptr::null_mut, sync::Mutex};
use windows::{
    core::{Error, Interface, HSTRING},
    Data::Xml::Dom::XmlDocument,
    Foundation::{DateTime, IPropertyValue, TypedEventHandler},
    UI::Notifications::{
        ScheduledToastNotification, ToastActivatedEventArgs, ToastNotification,
        ToastNotificationManager, ToastNotifier,
    },
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, FILETIME, SYSTEMTIME},
    System::{Registry::*, RemoteDesktop::*, SystemInformation::GetSystemTimeAsFileTime, Time::*},
};

const GROUP: &str = "exact";
/// How many toasts can still hear their click. Older ones stay on screen without one.
const KEPT: usize = 128;

pub struct Toasts {
    /// The app's AppUserModelID.
    id: &'static str,
    name: &'static str,
    icon: Option<&'static [u8]>,
    registered: bool,
    /// A toast reports its click only while the program holds it.
    shown: VecDeque<(String, ToastNotification)>,
}

fn failed(error: Error) -> String {
    format!("Unavailable: Windows could not show the reminder. {error}")
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn check(code: u32) -> Result<(), String> {
    if code == ERROR_SUCCESS {
        return Ok(());
    }
    let error = std::io::Error::from_raw_os_error(code as i32);
    Err(format!("Unavailable: Register the app for toasts: {error}"))
}

/// Name the sender of the toasts for this user, in place of what an earlier version wrote.
fn register(key: &str, name: &str, icon: Option<&Path>) -> Result<(), String> {
    let key = wide(key);
    let icon = icon.map(Path::to_string_lossy);
    for (field, value) in [("DisplayName", Some(name)), ("IconUri", icon.as_deref())] {
        let field = wide(field);
        // SAFETY: The strings are terminated and live through each call.
        let code = unsafe {
            match value.map(wide) {
                Some(value) => RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    field.as_ptr(),
                    REG_SZ,
                    value.as_ptr().cast(),
                    size_of_val(&value[..]) as u32,
                ),
                None => RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), field.as_ptr()),
            }
        };
        if value.is_some() || code != ERROR_FILE_NOT_FOUND {
            check(code)?;
        }
    }
    Ok(())
}

/// Whether this user's Windows knows the sender. Without it, no toast of the app can exist.
fn known(key: &str) -> bool {
    // SAFETY: The strings are terminated and live through the call, which returns no value.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide("DisplayName").as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    code == ERROR_SUCCESS
}

/// Whether Windows shows the toasts of the sender `id`. Reading registers nothing.
pub fn allowed(id: &str) -> Option<bool> {
    // The answer in `exact test` does not depend on the person's settings.
    if cfg!(feature = "authored-tests") {
        return Some(true);
    }
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&id.into());
    let setting = notifier.and_then(|notifier| notifier.Setting());
    super::shows(setting.map(|s| s.0).map_err(|e| e.code().0))
}

impl Toasts {
    pub fn new(id: &'static str, name: &'static str, icon: Option<&'static [u8]>) -> Self {
        Self {
            id,
            name,
            icon,
            registered: false,
            shown: VecDeque::new(),
        }
    }

    fn key(&self) -> String {
        format!(r"Software\Classes\AppUserModelId\{}", self.id)
    }

    fn notifier(&self) -> windows::core::Result<ToastNotifier> {
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(self.id))
    }

    /// `exact build windows` makes no installer, so the first reminder of a run registers the app.
    fn register(&mut self, context: &Context) -> Result<(), String> {
        if self.registered {
            return Ok(());
        }
        // The package has the root of app:/data, where the app names its own files.
        let folder = context.data_dir()?.join("modules").join("notifications");
        let icon = self.icon.map(|bytes| (folder.join("toast.png"), bytes));
        if let Some((file, bytes)) = &icon {
            if fs::read(file).ok().as_deref() != Some(*bytes) {
                fs::create_dir_all(&folder)
                    .and_then(|()| fs::write(file, bytes))
                    .map_err(|e| format!("Unavailable: {}: {e}", file.display()))?;
            }
        }
        register(
            &self.key(),
            self.name,
            icon.as_ref().map(|(file, _)| &**file),
        )?;
        self.registered = true;
        Ok(())
    }
}

/// Windows counts 100 ns from 1601.
const EPOCH: i64 = 11_644_473_600_000;

fn epoch_ms(ticks: i64) -> i64 {
    ticks.div_euclid(10_000) - EPOCH
}

/// A `Date` can be later than Windows can count, and then this is its last instant.
fn ticks(ms: i64) -> i64 {
    (ms + EPOCH).saturating_mul(10_000)
}

fn count(time: FILETIME) -> i64 {
    (i64::from(time.dwHighDateTime) << 32) | i64::from(time.dwLowDateTime)
}

/// The clock and the time zone of this computer.
pub struct LocalTime;

impl Clock for LocalTime {
    fn now(&self) -> i64 {
        let mut now = FILETIME::default();
        // SAFETY: The call writes one FILETIME.
        unsafe { GetSystemTimeAsFileTime(&mut now) };
        epoch_ms(count(now))
    }

    fn offset(&self, at: i64) -> i64 {
        // The functions keep milliseconds, so the difference is exact.
        let utc = ticks(at);
        let file = FILETIME {
            dwLowDateTime: utc as u32,
            dwHighDateTime: (utc >> 32) as u32,
        };
        let mut local = FILETIME::default();
        let [mut system, mut shown] = [SYSTEMTIME::default(); 2];
        // SAFETY: Each call reads and writes one structure. Null names the current time zone.
        let converted = unsafe {
            FileTimeToSystemTime(&file, &mut system) != 0
                && SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &system, &mut shown) != 0
                && SystemTimeToFileTime(&shown, &mut local) != 0
        };
        if converted {
            (count(local) - utc) / 10_000
        } else {
            0
        }
    }
}

fn document(xml: &str) -> windows::core::Result<XmlDocument> {
    let document = XmlDocument::new()?;
    document.LoadXml(&HSTRING::from(xml))?;
    Ok(document)
}

fn later(tag: &str, at: i64, xml: &str) -> windows::core::Result<ScheduledToastNotification> {
    let time = DateTime {
        UniversalTime: ticks(at),
    };
    let toast =
        ScheduledToastNotification::CreateScheduledToastNotification(&document(xml)?, time)?;
    toast.SetTag(&HSTRING::from(tag))?;
    toast.SetGroup(&HSTRING::from(GROUP))?;
    Ok(toast)
}

/// Remove the app's scheduled toasts with this tag, and return their times.
fn unschedule(notifier: &ToastNotifier, tag: &str) -> windows::core::Result<Vec<i64>> {
    let mut times = Vec::new();
    for toast in notifier.GetScheduledToastNotifications()? {
        if toast.Tag()? == tag && toast.Group()? == GROUP {
            times.push(epoch_ms(toast.DeliveryTime()?.UniversalTime));
            notifier.RemoveFromSchedule(&toast)?;
        }
    }
    Ok(times)
}

impl Scheduler for Toasts {
    fn add(&mut self, context: &Context, tag: &str, at: i64, xml: &str) -> Result<(), String> {
        let toast = later(tag, at, xml).map_err(failed)?;
        if cfg!(feature = "authored-tests") {
            return Ok(());
        }
        self.register(context)?;
        self.notifier()
            .and_then(|notifier| notifier.AddToSchedule(&toast))
            .map_err(failed)
    }

    fn clear(&mut self, tag: &str) -> Result<Vec<i64>, String> {
        if cfg!(feature = "authored-tests") || !known(&self.key()) {
            return Ok(Vec::new());
        }
        self.notifier()
            .and_then(|notifier| unschedule(&notifier, tag))
            .map_err(failed)
    }

    fn showing(&mut self, tag: &str) -> Option<String> {
        if cfg!(feature = "authored-tests") {
            return None;
        }
        let history = ToastNotificationManager::History().ok()?;
        let shown = history.GetHistoryWithId(&HSTRING::from(self.id)).ok()?;
        let ours = |toast: &ToastNotification| {
            toast.Tag().is_ok_and(|own| own == tag) && toast.Group().is_ok_and(|own| own == GROUP)
        };
        let toast = shown.into_iter().find(ours)?;
        Some(toast.Content().ok()?.GetXml().ok()?.to_string())
    }

    fn signed_in(&self) -> i64 {
        let mut info: *mut WTSINFOW = null_mut();
        let mut bytes = 0;
        // SAFETY: The call allocates one WTSINFOW, which is read before it is freed.
        unsafe {
            let read = WTSQuerySessionInformationW(
                WTS_CURRENT_SERVER_HANDLE,
                WTS_CURRENT_SESSION,
                WTSSessionInfo,
                (&raw mut info).cast(),
                &mut bytes,
            );
            if read == 0 || info.is_null() {
                return 0;
            }
            let time = epoch_ms((*info).LogonTime);
            WTSFreeMemory(info.cast());
            time
        }
    }
}

fn toast(tag: &str, xml: &str, click: Click) -> windows::core::Result<ToastNotification> {
    let document = document(xml)?;
    let toast = ToastNotification::CreateToastNotification(&document)?;
    toast.SetTag(&HSTRING::from(tag))?;
    toast.SetGroup(&HSTRING::from(GROUP))?;
    let click = Mutex::new(Some(click));
    toast.Activated(&TypedEventHandler::<
        ToastNotification,
        windows::core::IInspectable,
    >::new(move |_, args| {
        let mut argument = HSTRING::new();
        let mut reply = HSTRING::new();
        if let Some(args) = args.as_ref() {
            let args = args.cast::<ToastActivatedEventArgs>()?;
            argument = args.Arguments()?;
            if argument.to_string().starts_with("reply-") {
                let input = args.UserInput()?;
                if input.HasKey(&argument)? {
                    reply = input
                        .Lookup(&argument)?
                        .cast::<IPropertyValue>()?
                        .GetString()?;
                }
            }
        }
        if let Some(click) = click.lock().unwrap().take() {
            click(&argument.to_string(), &reply.to_string());
        }
        Ok(())
    }))?;
    Ok(toast)
}

impl Notifier for Toasts {
    fn show(
        &mut self,
        context: &Context,
        tag: &str,
        xml: &str,
        click: Click,
    ) -> Result<(), String> {
        let toast = toast(tag, xml, click).map_err(failed)?;
        // `exact test` keeps its windows off the person's desktop, and its reminders too.
        if cfg!(feature = "authored-tests") {
            return Ok(());
        }
        self.register(context)?;
        self.notifier()
            .and_then(|notifier| notifier.Show(&toast))
            .map_err(failed)?;
        self.shown.retain(|(shown, _)| shown != tag);
        self.shown.truncate(KEPT - 1);
        self.shown.push_front((tag.to_owned(), toast));
        Ok(())
    }

    /// The toast can be from an earlier run of the app.
    fn remove(&mut self, tag: &str) -> Result<(), String> {
        self.shown.retain(|(shown, _)| shown != tag);
        if cfg!(feature = "authored-tests") || !known(&self.key()) {
            return Ok(());
        }
        let [tag, group, id] = [tag, GROUP, self.id].map(HSTRING::from);
        let removed = ToastNotificationManager::History()
            .and_then(|history| history.RemoveGroupedTagWithId(&tag, &group, &id));
        match removed {
            Err(error) if error.code().0 != NOT_FOUND => Err(format!(
                "Unavailable: Windows could not remove the reminder. {error}"
            )),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(key: &str, field: &str) -> Option<String> {
        let mut value = [0u16; 261];
        let mut bytes = size_of_val(&value) as u32;
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(key).as_ptr(),
                wide(field).as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                value.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        (code == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&value[..bytes as usize / 2 - 1]))
    }

    struct Cleanup(String);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(&self.0).as_ptr()) };
        }
    }

    #[test]
    fn registration_follows_the_program_and_leaves_no_stale_icon() {
        let key = format!(r"Software\ExactToastTest-{}", std::process::id());
        assert!(!known(&key));
        let key = Cleanup(key);
        let icon = Path::new(r"C:\My tools\画像.png");
        // A new profile has no key for any sender.
        assert!(!known(&format!(r"{}\sender", key.0)));
        register(&key.0, "Notes", Some(icon)).unwrap();
        assert!(known(&key.0));
        assert_eq!(read(&key.0, "DisplayName").as_deref(), Some("Notes"));
        assert_eq!(read(&key.0, "IconUri").as_deref(), icon.to_str());
        for _ in 0..2 {
            register(&key.0, "Notes 2", None).unwrap();
        }
        assert_eq!(read(&key.0, "DisplayName").as_deref(), Some("Notes 2"));
        assert_eq!(read(&key.0, "IconUri"), None);
    }

    #[test]
    fn a_sender_without_a_toast_may_show_one_and_stays_unregistered() {
        let id = format!("org.exact.ToastTest.Ask.{}", std::process::id());
        assert_eq!(allowed(&id), Some(true));
        assert!(!known(&format!(r"Software\Classes\AppUserModelId\{id}")));
    }

    /// The system parses the document. Nothing is shown.
    #[test]
    fn windows_reads_the_document_and_the_tag() {
        let xml = crate::reminders::xml("Tea & <b>milk</b>\u{1}", Some("at 5\nor 6"), &[]);
        let toast = toast("review", &xml, Box::new(|_, _| ())).unwrap();
        assert_eq!(toast.Tag().unwrap(), "review");
        let text = toast.Content().unwrap().InnerText().unwrap().to_string();
        assert_eq!(text, "Tea & <b>milk</b> at 5\nor 6");
    }

    #[test]
    fn the_local_time_is_a_whole_number_of_minutes_from_utc() {
        assert_eq!(epoch_ms(ticks(1_767_225_600_123)), 1_767_225_600_123);
        assert_eq!(ticks(8_640_000_000_000_000), i64::MAX);
        assert!(LocalTime.now() > 1_767_225_600_000);
        // Zones are from 12 hours behind UTC to 14 ahead.
        let offset = LocalTime.offset(1_767_225_600_123);
        assert_eq!(offset % 60_000, 0);
        assert!((-12 * 3_600_000..=14 * 3_600_000).contains(&offset));
    }

    /// Windows keeps the toast for an hour from now and gives it back. Nothing is shown.
    #[test]
    fn windows_keeps_a_toast_until_it_is_taken_back() {
        let id = format!("org.exact.ToastTest.Later.{}", std::process::id());
        let key = Cleanup(format!(r"Software\Classes\AppUserModelId\{id}"));
        register(&key.0, "Toast test", None).unwrap();
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&id.into()).unwrap();
        let at = LocalTime.now() + 3_600_000;
        for tag in ["review", "other"] {
            let toast = later(tag, at, &crate::reminders::xml("Tea", None, &[])).unwrap();
            notifier.AddToSchedule(&toast).unwrap();
        }
        assert_eq!(unschedule(&notifier, "review").unwrap(), [at]);
        assert!(unschedule(&notifier, "review").unwrap().is_empty());
        assert_eq!(unschedule(&notifier, "other").unwrap(), [at]);
    }

    /// On a Windows desktop, type 42 in the toast and press Send.
    #[test]
    #[ignore = "shows a toast and waits for a person to reply"]
    fn reply_from_a_windows_toast() -> windows::core::Result<()> {
        let id = format!("org.exact.ToastTest.{}", std::process::id());
        let key = format!(r"Software\Classes\AppUserModelId\{id}");
        assert!(!known(&key));
        let key = Cleanup(key);
        register(&key.0, "Toast test", None).unwrap();
        let button = serde_json::json!({
            "title":"Reply", "placeholder":"Type 42", "textInputButtonTitle":"Send"
        });
        let xml = super::super::xml("Type 42 and press Send", None, &[button]);
        let (send, recv) = std::sync::mpsc::channel();
        let click: Click = Box::new(move |argument, reply| {
            let _ = send.send((argument.to_owned(), reply.to_owned()));
        });
        let toast = toast("test", &xml, click)?;
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&id.into())?;
        notifier.Show(&toast)?;
        let answer = recv.recv_timeout(std::time::Duration::from_secs(60));
        notifier.Hide(&toast)?;
        assert_eq!(answer.unwrap(), ("reply-0".to_owned(), "42".to_owned()));
        Ok(())
    }
}
