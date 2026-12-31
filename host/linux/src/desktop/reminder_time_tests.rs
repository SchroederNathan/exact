//! Reminders with a time and with buttons, in a window with a clock of the test's own.
use super::*;

const TIMED: &str = r#"use scheduleLocal, cancelLocal, ReminderAction, notificationclick, NotificationEvent from "PACKAGE"
TYPES
component App:
  state heard = ""
  action receive(e: NotificationEvent):
    heard = `${heard}<${e.id},${e.action},${e.reply}>`
    copyText(e.title)
  action set:
    scheduleLocal(id="gone", title="Gone", at=1774684800000)
    scheduleLocal(id="later", title="Later", at=1774900000000)
    scheduleLocal(id="tea", title="Tea", at=1774684800000)
    scheduleLocal(id="walk", title="Walk", body="Go", daily="09:00")
  action drop:
    cancelLocal(id="gone")
  action ask:
    scheduleLocal(id="gate", title="Visitor", body="Door", actions=[ReminderAction(action="open", title="Open", placeholder=none, textInputButtonTitle=none), ReminderAction(action="wait/1", title="Wait", placeholder=none, textInputButtonTitle=none)])
  view:
    column notificationclick=receive:
      text `Heard ${heard}`
      button "Set" press=set
      button "Drop" press=drop
      button "Ask" press=ask
LIST
"#;

/// 07:00 UTC on 28 March 2026. Clocks in this test are an hour ahead, and two from 29 March.
const NOW: i64 = 1_774_681_200_000;
const HOUR: i64 = 3_600_000;

#[derive(Clone)]
struct Clock(std::sync::Arc<std::sync::atomic::AtomicI64>);

impl Clock {
    fn set(&self, now: i64) {
        self.0.store(now, std::sync::atomic::Ordering::Release);
    }
}

impl crate::providers::schedule::Clock for Clock {
    fn now(&self) -> i64 {
        self.0.load(std::sync::atomic::Ordering::Acquire)
    }

    fn offset(&self, at: i64) -> i64 {
        HOUR * if at < NOW + 18 * HOUR { 1 } else { 2 }
    }

    fn rest(&self) -> Duration {
        Duration::from_millis(10)
    }
}

/// The file that the waiting reminders are in.
fn waiting() -> String {
    let folder = crate::desktop::folders::app_dir(ID, false).unwrap();
    fs::read_to_string(folder.join("modules/notifications/reminders.json")).unwrap_or_default()
}

fn remind_on_time(source: &str) {
    if private_log().is_some() {
        return;
    }
    let root = app(source);
    install();
    gtk4::init().unwrap();
    let desk = desk();
    let clock = Clock(std::sync::Arc::new(NOW.into()));
    let (time, (left, exited)) = (clock.clone(), channel());
    let person = std::thread::spawn(move || {
        let shown = || {
            let (method, args) = desk.calls.recv_timeout(LIMIT).unwrap();
            assert_eq!(method, "AddNotification");
            let (_, fields): Post = args.get().unwrap();
            fields
        };
        let title = || shown()["title"].str().unwrap().to_owned();
        let act = || {
            press("Set");
            until("schedule", || waiting().contains("walk"));
            press("Drop");
            until("cancel", || !waiting().contains("gone"));
            desk.rest();
            time.set(NOW + HOUR);
            assert_eq!([title(), title()], ["Tea", "Walk"]);
            desk.rest();
            // The next day has summer time.
            time.set(NOW + 24 * HOUR - 1);
            desk.rest();
            time.set(NOW + 24 * HOUR);
            assert_eq!(title(), "Walk");
            // A button gives its value once, and uses up the reminder.
            press("Ask");
            let fields = shown();
            let buttons: Vec<BTreeMap<String, Variant>> = fields["buttons"].get().unwrap();
            let of = |name: &str| -> Vec<String> {
                let texts = buttons.iter().map(|b| b[name].str().unwrap().to_owned());
                texts.collect()
            };
            assert_eq!(of("label"), ["Open", "Wait"]);
            assert_eq!(of("action"), ["app.open-reminder"; 2]);
            let targets = of("target");
            desk.click(&targets[1]);
            until("button", || shows("Heard <gate,wait/1,>".into()));
            desk.click(&targets[0]);
            desk.click(fields["default-action-target"].str().unwrap());
            desk.rest();
            assert!(shows("Heard <gate,wait/1,>".into()));
            desk.close();
            until("exit", || !desk.runs());
            // Several mornings pass, and the time of the last reminder.
            time.set(NOW + 100 * HOUR);
            left.send(()).unwrap();
            assert_eq!([title(), title()], ["Later", "Walk"]);
            desk.rest();
            desk.close();
        };
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(act)).is_err() {
            std::process::exit(101);
        }
    });
    let timed = |package: Package| package.with_times((), clock.clone());
    run_with(&root, None, timed).unwrap();
    exited.recv_timeout(LIMIT).unwrap();
    run_with(&root, None, timed).unwrap();
    person.join().unwrap();
}

#[test]
#[ignore = "requires a GTK display"]
fn reminders_come_at_their_time_and_their_buttons_reach_the_app() {
    remind_on_time(&TIMED.replace("TYPES\n", "").replace("LIST\n", ""));
}

#[cfg(feature = "origin")]
#[test]
#[ignore = "requires a GTK display"]
fn reminders_of_a_collection_come_at_their_time() {
    remind_on_time(&TIMED.replace("TYPES", TYPES).replace("LIST", LIST));
}
