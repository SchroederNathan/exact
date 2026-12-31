use super::super::{
    tests::{private_session, Wakers, LIMIT},
    *,
};
use super::{commands, follow, quoted, run, starts, Entry, Login, Options, ARGUMENT};
use exact_module_schema::local;
use gtk4::{
    gio::{self, prelude::*, DBusConnection},
    glib::{
        self,
        variant::{ObjectPath, ToVariant},
        Variant,
    },
};
use std::{
    fs,
    future::Future,
    os::unix::fs::PermissionsExt,
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

/// A home folder with a program that writes its arguments beside itself.
pub(crate) struct Home(tempfile::TempDir);

impl Home {
    pub fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        fs::create_dir(home.path("My $apps")).unwrap();
        home.install(&home.program());
        home
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn program(&self) -> PathBuf {
        self.path("My $apps/the \"app\"")
    }

    pub fn file(&self) -> PathBuf {
        self.path("config/autostart/dev.exact.login.desktop")
    }

    fn install(&self, program: &Path) {
        let args = self.path("args");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{0}.new'\nmv '{0}.new' '{0}'\n",
            args.display()
        );
        fs::write(program, script).unwrap();
        fs::set_permissions(program, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn entry(&self, program: PathBuf) -> Entry {
        Entry {
            file: self.file(),
            program,
            name: "Login".into(),
            at_login: false,
            sandboxed: false,
        }
    }

    /// Replace the file as a settings program does, with `line` at its end.
    pub fn change(&self, line: &str) {
        let text = fs::read_to_string(self.file()).unwrap();
        glib::file_set_contents(self.file(), format!("{text}{line}\n").as_bytes()).unwrap();
    }

    /// Start the entry with GIO, as a desktop does, and tell whether the login started the program.
    pub fn launch(&self) -> bool {
        let entry = gio::DesktopAppInfo::from_filename(self.file()).unwrap();
        entry.launch(&[], gio::AppLaunchContext::NONE).unwrap();
        let end = Instant::now() + LIMIT;
        while !self.path("args").exists() {
            assert!(Instant::now() < end, "the entry started nothing");
            thread::sleep(Duration::from_millis(10));
        }
        let args = fs::read_to_string(self.path("args")).unwrap();
        assert_eq!(args, format!("{ARGUMENT}\n"));
        starts(&args.lines().map(Into::into).collect::<Vec<_>>())
    }

    /// The package of the app in `root`, installed in this home.
    pub fn services(&self, root: &Path, plan: &Plan, at_login: bool) -> Services {
        let entry = self.entry(self.program());
        services(root, plan, Entry { at_login, ..entry })
    }
}

fn services(root: &Path, plan: &Plan, entry: Entry) -> Services {
    let (release, schemas) = local::linux_providers(root, plan, b"login", |_| None).unwrap();
    let grants = SessionGrants {
        capabilities: release.linux_capabilities(&[&schemas[0]]).unwrap(),
        ..Default::default()
    };
    let schema = serde_json::to_vec(&schemas[0]).unwrap();
    let package = Package::linked(&schema, || Box::new(Login::new(entry))).unwrap();
    // The window is never active, as when a person presses the menu of a status item.
    Services::start(plan, vec![package], grants, None, Target::Linux).unwrap()
}

struct Window {
    host: crate::Host<Services, ()>,
    wake: Receiver<()>,
}

impl Window {
    fn open(entry: Entry) -> Self {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules/packages/login-item/tests");
        let compiled =
            contract::compile_path_ported_for_target(&root.join("app.contract"), "linux");
        let contract::PortCompiled::Ordinary(plan, _) = compiled.unwrap() else {
            panic!()
        };
        let calls = services(&root, &plan, entry);
        let host = crate::Host::boot(plan, "/", calls, (), (480, 360)).unwrap();
        let (tell, wake) = mpsc::channel();
        host.wake_with(Box::new(move || {
            let _ = tell.send(());
        }));
        Self { host, wake }
    }

    fn shows(&mut self, status: &str) {
        let end = Instant::now() + LIMIT;
        loop {
            self.host.settle().unwrap();
            self.host.frame().unwrap();
            let shown = self.host.text("status").unwrap_or_default();
            if shown == status {
                return;
            }
            assert!(Instant::now() < end, "{shown:?} is not {status:?}");
            let _ = self.wake.recv_timeout(Duration::from_millis(50));
        }
    }

    fn toggle(&mut self) {
        let node = self.host.find("toggle").unwrap();
        self.host.press(node).unwrap();
    }
}

#[test]
fn the_setting_writes_an_entry_and_follows_the_desktops_settings() {
    let home = Home::new();
    let mut window = Window::open(home.entry(home.program()));
    window.shows("notRegistered");
    assert!(!home.file().exists());
    window.toggle();
    window.shows("enabled");
    let mut other = Window::open(home.entry(home.program()));
    other.shows("enabled");

    let text = fs::read_to_string(home.file()).unwrap();
    home.change("Hidden=true");
    window.shows("notRegistered");
    other.shows("notRegistered");
    fs::write(home.file(), &text).unwrap();
    window.shows("enabled");
    home.change("X-GNOME-Autostart-enabled=false");
    window.shows("notRegistered");
    window.toggle();
    window.shows("enabled");
    assert_eq!(fs::read_to_string(home.file()).unwrap(), text);

    window.toggle();
    window.shows("notRegistered");
    other.shows("notRegistered");
    assert!(!home.file().exists());
}

/// GIO reads the entry as a desktop does.
#[test]
fn the_entry_starts_the_app_with_its_flag_until_the_app_is_removed() {
    let home = Home::new();
    let entry = home.entry(home.program());
    entry.set(true, || false).unwrap();
    let read = || gio::DesktopAppInfo::from_filename(home.file());
    let launch = read().unwrap();
    assert_eq!(launch.name(), "Login");
    // A desktop skips an entry whose TryExec is gone.
    let program = home.program();
    assert_eq!(launch.string("TryExec").as_deref(), program.to_str());
    let at_login = home.launch();
    assert!(at_login);
    assert!(!starts(&[]) && !starts(&["--url".into(), ARGUMENT.into()]));
    // A login passes nothing else, and `--verify` keeps its meaning.
    assert!(!starts(&[ARGUMENT.into(), "--verify".into()]));
    let answer = Entry { at_login, ..entry };
    assert_eq!(answer.answer().unwrap()["launchedAtLogin"], true);

    fs::remove_file(home.program()).unwrap();
    assert!(read().is_none());
    assert_eq!(answer.enabled(), Ok(false));
}

#[test]
fn an_entry_of_another_copy_stays_until_that_copy_is_gone() {
    let home = Home::new();
    home.entry(home.program()).set(true, || false).unwrap();
    let moved = home.path("moved 100%");
    home.install(&moved);
    let copy = home.entry(moved.clone());
    for refused in [
        copy.answer().map(drop),
        copy.set(false, || false),
        copy.set(true, || false),
    ] {
        assert!(refused.unwrap_err().contains("Another copy"));
    }
    // A name without a folder is a program on the path.
    fs::write(home.file(), "[Desktop Entry]\nExec=sh -c true\n").unwrap();
    assert!(copy.enabled().unwrap_err().contains("Another copy"));

    home.entry(home.program()).write(true).unwrap();
    fs::remove_file(home.program()).unwrap();
    assert_eq!(copy.enabled(), Ok(false));
    copy.set(true, || false).unwrap();
    assert_eq!(copy.enabled(), Ok(true));
    // A person can also add the app in the desktop's settings, without the flag.
    let own = format!(
        "[Desktop Entry]\nExec={} %U\n",
        quoted(moved.to_str().unwrap())
    );
    fs::write(home.file(), own).unwrap();
    assert_eq!(copy.enabled(), Ok(true));
    fs::write(home.file(), "damaged").unwrap();
    assert_eq!(copy.enabled(), Ok(false));
}

#[test]
fn each_desktop_has_its_list_of_startup_apps() {
    let first = |desktops| commands(desktops).next().map(|command| command[0]);
    assert_eq!(first("ubuntu:GNOME"), Some("gnome-session-properties"));
    assert_eq!(first("KDE"), Some("systemsettings"));
    assert_eq!(first("X-Cinnamon"), Some("cinnamon-settings"));
    assert_eq!(first("MATE"), Some("mate-session-properties"));
    assert_eq!(first("XFCE"), Some("xfce4-session-settings"));
    assert_eq!(first("Unity"), Some("gnome-session-properties"));
    assert_eq!(first("sway"), None);
}

#[test]
fn a_settings_program_that_fails_at_once_has_not_opened() {
    assert!(!run(&["exact-no-such-program"]));
    assert!(!run(&["false"]));
    assert!(run(&["true"]));
    assert!(run(&["sleep", "2"]));

    let home = Home::new();
    let mut entry = home.entry(home.program());
    let refused = |entry: &Entry, desktop| entry.open_settings(desktop).unwrap_err();
    assert!(refused(&entry, "sway").contains("startup apps"));
    // A sandbox has none of the desktop's programs.
    entry.sandboxed = true;
    assert!(refused(&entry, "GNOME").contains("startup apps"));
}

#[test]
fn only_the_thread_of_a_stream_wakes_it() {
    let home = Home::new();
    let mut login = Login::new(home.entry(home.program()));
    let policy = StreamContract::LatestValue { window_ms: 16 };
    let (output, line, _mailbox) = stream::tests::output(policy);
    let page = Sender::new(Arc::new(output));
    let (reader, mut heard) = login.reader(&page);
    let (main, entry) = (reader.main.clone(), login.entry.clone());
    let run = main.with_thread_default(|| {
        let wakers = Arc::<Wakers>::default();
        let waker = wakers.clone().into();
        let mut polls = std::task::Context::from_waker(&waker);
        let mut stream = std::pin::pin!(follow(page, &entry, reader.send, &mut heard));
        assert!(stream.as_mut().poll(&mut polls).is_pending());
        let mut wakes = |tell: Box<dyn FnOnce() + Send>| {
            wakers.0.lock().unwrap().clear();
            thread::spawn(tell).join().unwrap();
            let end = Instant::now() + LIMIT;
            while wakers.0.lock().unwrap().is_empty() {
                assert!(Instant::now() < end, "nothing woke the stream");
                main.iteration(false);
            }
            let woken = wakers.0.lock().unwrap().clone();
            assert!(woken.iter().all(|id| *id == thread::current().id()));
            stream.as_mut().poll(&mut polls).is_ready()
        };
        assert!(!wakes(Box::new(move || login.changed())));
        assert!(wakes(Box::new(move || line.close())));
    });
    run.unwrap();
}

const REQUEST: &str = "org.freedesktop.portal.Request";
const PORTAL: &str = r#"<node><interface name="org.freedesktop.portal.Background">
<method name="RequestBackground"><arg type="s"/><arg type="a{sv}"/><arg type="o" direction="out"/></method>
</interface><interface name="org.freedesktop.portal.Request"><method name="Close"/></interface></node>"#;

enum Person {
    Allows,
    Refuses,
    /// Has not answered. The sender hears that the app took its request back.
    Waits(mpsc::Sender<()>),
}

/// A portal that answers as `person` does.
fn portal(person: Arc<Mutex<Person>>) -> Receiver<(bool, Vec<String>)> {
    let (tell, asked) = mpsc::channel();
    let (ready, started) = mpsc::channel();
    thread::spawn(move || {
        let main = glib::MainContext::new();
        let run = main.with_thread_default(|| {
            let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
            let node = gio::DBusNodeInfo::for_xml(PORTAL).unwrap();
            let info = node.lookup_interface(super::BACKGROUND).unwrap();
            let request = node.lookup_interface(REQUEST).unwrap();
            let answer = move |bus: DBusConnection,
                               sender: Option<&str>,
                               _: &str,
                               _: Option<&str>,
                               _: &str,
                               args: Variant,
                               reply: gio::DBusMethodInvocation| {
                let options = glib::VariantDict::new(Some(&args.child_value(1)));
                let get = |key| options.lookup_value(key, None).unwrap();
                let enable = get("autostart").get::<bool>().unwrap();
                tell.send((enable, get("commandline").get().unwrap()))
                    .unwrap();
                let caller = sender.unwrap()[1..].replace('.', "_");
                let token = get("handle_token");
                let path = format!(
                    "{}/request/{caller}/{}",
                    crate::portal::PATH,
                    token.str().unwrap()
                );
                let set = match &*person.lock().unwrap() {
                    Person::Allows => Some(enable),
                    Person::Refuses => Some(false),
                    Person::Waits(closed) => {
                        let closed = closed.clone();
                        let _object = bus
                            .register_object(&path, &request)
                            .method_call(move |_, _, _, _, _, _, reply| {
                                closed.send(()).unwrap();
                                reply.return_value(None);
                            })
                            .build()
                            .unwrap();
                        None
                    }
                };
                if let Some(set) = set {
                    let results = Options::from([("autostart".into(), set.to_variant())]);
                    let results = (0u32, results).to_variant();
                    // The answer can come before the handle.
                    bus.emit_signal(None, &path, REQUEST, "Response", Some(&results))
                        .unwrap();
                }
                let path = ObjectPath::try_from(path).unwrap();
                reply.return_value(Some(&(path,).to_variant()));
            };
            let _object = bus
                .register_object(crate::portal::PATH, &info)
                .method_call(answer)
                .build()
                .unwrap();
            let owned = move |_: DBusConnection, _: &str| ready.send(()).unwrap();
            gio::bus_own_name_on_connection(
                &bus,
                "org.freedesktop.portal.Desktop",
                gio::BusNameOwnerFlags::NONE,
                owned,
                |_, _| {},
            );
            glib::MainLoop::new(Some(&main), false).run();
        });
        run.unwrap();
    });
    started.recv_timeout(LIMIT).unwrap();
    asked
}

#[test]
fn a_sandboxed_app_asks_the_portal() {
    if !private_session() {
        return;
    }
    let home = Home::new();
    let entry = Entry {
        sandboxed: true,
        ..home.entry(home.program())
    };
    assert!(entry
        .set(true, || false)
        .unwrap_err()
        .contains("PermissionDenied"));
    assert!(!home.file().exists());

    let person = Arc::new(Mutex::new(Person::Allows));
    let asked = portal(person.clone());
    let command = vec![home.program().to_str().unwrap().to_owned(), ARGUMENT.into()];
    entry.set(true, || false).unwrap();
    assert_eq!(asked.recv_timeout(LIMIT).unwrap(), (true, command.clone()));
    assert_eq!(entry.enabled(), Ok(true));
    entry.set(false, || false).unwrap();
    assert_eq!(asked.recv_timeout(LIMIT).unwrap(), (false, command));
    assert_eq!(entry.enabled(), Ok(false));

    *person.lock().unwrap() = Person::Refuses;
    assert!(entry
        .set(true, || false)
        .unwrap_err()
        .contains("PermissionDenied"));
    assert_eq!(entry.enabled(), Ok(false));
}

#[test]
fn a_closed_window_takes_its_request_to_the_portal_back() {
    if !private_session() {
        return;
    }
    let home = Home::new();
    let (closed, heard) = mpsc::channel();
    let asked = portal(Arc::new(Mutex::new(Person::Waits(closed))));
    let mut window = Window::open(Entry {
        sandboxed: true,
        ..home.entry(home.program())
    });
    window.shows("notRegistered");
    window.toggle();
    assert!(asked.recv_timeout(LIMIT).unwrap().0);
    drop(window);
    heard.recv_timeout(LIMIT).unwrap();
    assert!(!home.file().exists());
}
