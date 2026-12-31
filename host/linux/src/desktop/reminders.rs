//! An installed app exports the action. An uninstalled build receives the portal signal.
use super::*;
pub(super) use crate::providers::notifications::Tap;
use crate::providers::notifications::{self, DESKTOP, INTERFACE, PATH};
pub(super) use crate::providers::reminders::run;
use gtk4::gio;
use std::path::PathBuf;

/// How long an action waits for the focus.
const FOCUS: std::time::Duration = std::time::Duration::from_secs(1);

pub(super) fn open(engine: &mut impl exact_engine_api::Engine, url: &str) {
    if let Err(refusal) = engine.open(url) {
        eprintln!("Could not open the reminder. {}", refusal.fix);
    }
}

/// Wait until `window` has the focus, which its clipboard writes need. The desktop can also
/// refuse it.
async fn focused(window: &Window) {
    let (tell, mut told) = unbounded();
    let handler = window.connect_is_active_notify(move |_| drop(tell.unbounded_send(())));
    let active = async { while !window.is_active() && told.next().await.is_some() {} };
    select(Box::pin(active), glib::timeout_future(FOCUS)).await;
    window.disconnect(handler);
}

mod installed {
    use super::*;

    #[derive(Default)]
    pub struct State(std::cell::RefCell<Option<String>>);

    #[glib::object_subclass]
    impl ObjectSubclass for State {
        const NAME: &'static str = "ExactInstalledApp";
        type Type = Installed;
        type ParentType = gio::Application;
    }

    impl ObjectImpl for State {}

    impl ApplicationImpl for State {
        fn before_emit(&self, platform: &glib::Variant) {
            let platform = glib::VariantDict::new(Some(platform));
            let token = ["activation-token", "desktop-startup-id"]
                .iter()
                .find_map(|key| platform.lookup(key).ok().flatten());
            self.0.replace(token);
        }

        // This also runs while the object is freed, when the default would panic.
        fn dbus_unregister(&self, _: &gio::DBusConnection, _: &str) {}
    }

    glib::wrapper! {
        /// The app's name on the session bus.
        pub struct Installed(ObjectSubclass<State>) @extends gio::Application,
            @implements gio::ActionGroup, gio::ActionMap;
    }

    impl Installed {
        pub fn new(id: &str) -> Self {
            glib::Object::builder()
                .property("application-id", id)
                .build()
        }

        /// The activation token of the click or launch that is being delivered.
        pub fn token(&self) -> Option<String> {
            self.imp().0.take()
        }
    }
}

enum Request {
    Present(Option<String>),
    Open {
        ticket: String,
        id: Option<String>,
        token: Option<String>,
    },
}

pub(super) struct Receiver {
    directory: PathBuf,
    requests: futures_channel::mpsc::UnboundedReceiver<Request>,
    app: Option<installed::Installed>,
    signal: Option<gio::SignalSubscription>,
    /// The click that started the app, until its root can hear it.
    first: Option<Tap>,
    /// The activation token of the launch.
    token: Option<String>,
}

impl Receiver {
    pub fn register(
        app: &api::App,
        plan: &exact_plan::Plan,
        entry: &mut LaunchUrl,
        service: bool,
    ) -> Result<Option<Self>, String> {
        let directory = data_dir(app)?;
        let (send, requests) = unbounded();
        let mut receiver = Self {
            directory,
            requests,
            app: None,
            signal: None,
            first: None,
            token: None,
        };
        if notifications::installed(&receiver.directory) {
            let application = installed::Installed::new(&app.id);
            let action = gio::SimpleAction::new("open-reminder", Some(glib::VariantTy::STRING));
            let (open, app) = (send.clone(), application.downgrade());
            action.connect_activate(move |_, value| {
                if let Some(ticket) = value.and_then(|v| v.str()) {
                    let _ = open.unbounded_send(Request::Open {
                        ticket: ticket.into(),
                        id: None,
                        token: app.upgrade().and_then(|app| app.token()),
                    });
                }
            });
            application.add_action(&action);
            application.connect_activate(move |app| {
                let _ = send.unbounded_send(Request::Present(app.token()));
            });
            application
                .register(gio::Cancellable::NONE)
                .map_err(|e| e.to_string())?;
            if application.is_remote() {
                if entry.explicit() {
                    return Err("Close the running Linux app before launching with --url.".into());
                }
                // A login leaves the running window as it is.
                if !service && !entry.at_login() {
                    application.activate();
                }
                return Ok(None);
            }
            receiver.app = Some(application);
        } else if service {
            return Err("Install the matching Linux desktop file before D-Bus activation.".into());
        } else if let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
            let id = bus.subscribe_to_signal(
                Some(DESKTOP),
                Some(INTERFACE),
                Some("ActionInvoked"),
                Some(PATH),
                None,
                gio::DBusSignalFlags::NONE,
                move |signal| {
                    let Some((id, action, params)) =
                        signal
                            .parameters
                            .get::<(String, String, Vec<glib::Variant>)>()
                    else {
                        return;
                    };
                    if let ("open-reminder", [value]) = (action.as_str(), params.as_slice()) {
                        if let Some(ticket) = value.str() {
                            let _ = send.unbounded_send(Request::Open {
                                ticket: ticket.into(),
                                id: Some(id),
                                token: None,
                            });
                        }
                    }
                },
            );
            receiver.signal = Some(id);
        }
        if service {
            let initial = glib::MainContext::default().block_on(async {
                let limit = glib::timeout_future(std::time::Duration::from_secs(10));
                match select(Box::pin(receiver.next()), limit).await {
                    Either::Left((request, _)) => request,
                    Either::Right(_) => None,
                }
            });
            let Some((tap, token)) = initial else {
                return Ok(None);
            };
            receiver.token = token;
            match tap {
                Some(Tap::Open(url)) => {
                    let destination = LaunchUrl::reminder(&url);
                    if destination.check(plan).is_ok() {
                        entry.turn(destination);
                    } else {
                        eprintln!("The reminder page is unavailable. Opening the start page.");
                    }
                }
                tap => receiver.first = tap,
            }
        }
        // An activating ticket can be older than the ones this keeps.
        drop(receiver.sweep());
        Ok(Some(receiver))
    }

    fn sweep(&self) -> gio::JoinHandle<()> {
        let folder = notifications::tickets(&self.directory);
        let installed = self.app.is_some();
        gio::spawn_blocking(move || notifications::prune(&folder, installed))
    }

    /// Give a new window the token of the launch, before the window is presented.
    pub fn launch(&self, window: &Window) {
        if let Some(token) = &self.token {
            window.set_startup_id(token);
        }
    }

    /// The next click or plain activation, with its activation token.
    async fn next(&mut self) -> Option<(Option<Tap>, Option<String>)> {
        if let Some(tap) = self.first.take() {
            return Some((Some(tap), None));
        }
        loop {
            let (ticket, id, token) = match self.requests.next().await? {
                Request::Open { ticket, id, token } => (ticket, id, token),
                Request::Present(token) => return Some((None, token)),
            };
            let directory = self.directory.clone();
            if let Some(tap) = gio::spawn_blocking(move || {
                notifications::consume(&directory, &ticket, id.as_deref())
            })
            .await
            .ok()?
            {
                return Some((Some(tap), token));
            }
            eprintln!("The reminder was used, replaced or has expired. Nothing ran.");
        }
    }

    pub fn listen(mut self, window: &Window, input: Sender<Action>) -> glib::JoinHandle<()> {
        let window = window.downgrade();
        glib::spawn_future_local(async move {
            while let Some((tap, token)) = self.next().await {
                let Some(window) = window.upgrade() else {
                    break;
                };
                // The desktop gives the focus for the token of the person's click.
                if let Some(token) = token {
                    window.set_startup_id(&token);
                }
                window.unminimize();
                window.present();
                if let Some(Tap::Run(_)) = tap {
                    focused(&window).await;
                }
                if let Some(tap) = tap {
                    let _ = input.send(Action::Reminder(tap));
                }
            }
        })
    }
}

#[cfg(test)]
#[path = "reminders_tests.rs"]
mod tests;
