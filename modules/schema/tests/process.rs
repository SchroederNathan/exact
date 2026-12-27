//! The module of `exact module install process`, beside a double of the interface that its build
//! generates. `exact-linux` builds and loads the real one.
#![cfg(target_os = "linux")]
use implementation::Provider;
use std::{
    collections::VecDeque,
    env, fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::Command,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

#[path = "../src/local/install/process/lib.rs"]
mod implementation;
#[allow(dead_code)]
#[path = "../../rust-runtime/stream.rs"]
mod stream;

/// A line as `Line` carries it: its number, its output and its text.
type Json = (f64, String, String);

mod api {
    pub use super::stream::Sender;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[derive(Default)]
    pub struct Context(pub AtomicBool);

    impl Context {
        pub fn cancelled(&self) -> bool {
            self.0.load(Ordering::Acquire)
        }
    }

    pub struct RunArgs {
        pub command: String,
        pub args: Vec<String>,
        pub cwd: Option<String>,
        pub env: Option<String>,
    }

    pub type StartArgs = RunArgs;

    #[derive(Debug)]
    pub struct ProcessResult {
        pub code: f64,
        pub stdout: String,
        pub stderr: String,
        pub env: String,
    }

    pub struct ProcessLine {
        pub number: f64,
        pub stream: String,
        pub text: String,
    }

    impl From<ProcessLine> for super::Json {
        fn from(line: ProcessLine) -> Self {
            (line.number, line.stream, line.text)
        }
    }

    pub trait Operations {
        fn run(&mut self, context: &Context, args: RunArgs) -> Result<ProcessResult, String>;
        fn start(
            &mut self,
            context: &Context,
            args: StartArgs,
            sender: Sender<ProcessLine>,
        ) -> Result<(), String>;
    }
}

use api::{Context, Operations, RunArgs};

const LIMIT: Duration = Duration::from_secs(30);

fn asks(command: &str, args: &[&str], env: Option<&str>) -> RunArgs {
    RunArgs {
        command: command.into(),
        args: args.iter().map(|arg| arg.to_string()).collect(),
        cwd: Some("/tmp".into()),
        env: env.map(str::to_owned),
    }
}

fn run(provider: &mut Provider, args: RunArgs) -> Result<api::ProcessResult, String> {
    provider.run(&Context::default(), args)
}

/// Polls, because neither a process nor a file that a script writes tells this one.
fn until(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + LIMIT;
    while !done() {
        assert!(Instant::now() < end, "waited too long for {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// Whether the process runs. One that has ended and waits for its parent does not.
fn runs(id: &str) -> bool {
    let row = fs::read_to_string(format!("/proc/{id}/stat")).unwrap_or_default();
    row.rsplit_once(") ")
        .is_some_and(|(_, state)| !state.starts_with('Z'))
}

/// The page's end of a stream. Its policy is that of module.contract.
struct Page(Arc<stream::Line>);

struct Output(Arc<stream::Line>);

impl stream::Output for Output {
    fn send(&self, value: Json) -> bool {
        self.0.send(value).is_some()
    }

    fn closed(&self) -> bool {
        self.0.closed()
    }

    fn on_close(&self, hook: stream::Hook) {
        self.0.on_close(hook)
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.0.end();
    }
}

impl Page {
    fn open(provider: &mut Provider, args: RunArgs) -> Self {
        let line = Arc::new(stream::Line::new(64, true));
        let sender = stream::Sender::new(Arc::new(Output(line.clone())));
        provider.start(&Context::default(), args, sender).unwrap();
        Self(line)
    }

    fn next(&self) -> (String, String) {
        let (_, output, text) = self.0.next().expect("another line");
        (output, text)
    }

    fn rest(self) -> VecDeque<Json> {
        std::iter::from_fn(|| self.0.next()).collect()
    }
}

#[test]
fn a_command_answers_with_its_outputs_and_code_and_no_shell_reads_its_arguments() {
    let mut provider = Provider::default();
    let script = "echo \"$1\"; pwd; echo wrong >&2; exit 3";
    let args = asks("sh", &["-c", script, "sh", "$HOME; exit 9"], None);
    let answer = run(&mut provider, args).unwrap();
    assert_eq!(answer.stdout, "$HOME; exit 9\n/tmp\n");
    assert_eq!((answer.code, answer.stderr.as_str()), (3., "wrong\n"));

    let answer = run(&mut provider, asks("/usr/bin/env", &[], None)).unwrap();
    assert_eq!((answer.code, answer.env.as_str()), (0., "minimal"));
    let kept = [
        "HOME=",
        "USER=",
        "LANG=",
        "TMPDIR=",
        "PATH=/usr/local/sbin:",
    ];
    for row in answer.stdout.lines() {
        assert!(kept.iter().any(|name| row.starts_with(name)), "{row}");
    }
    let killed = run(&mut provider, asks("sh", &["-c", "kill -9 $$"], None));
    assert_eq!(killed.unwrap().code, 137.);

    // A program that it leaves behind holds its output open.
    let left = run(
        &mut provider,
        asks("sh", &["-c", "sleep 60 & echo $!"], None),
    );
    let left = left.unwrap().stdout;
    assert!(runs(left.trim()));
    Command::new("kill").arg(left.trim()).status().unwrap();

    let most = ["-c", "1048576", "/dev/zero"];
    let answer = run(&mut provider, asks("head", &most, None)).unwrap();
    assert_eq!(answer.stdout.len(), 1 << 20);
    let more = ["-c", "1048577", "/dev/zero"];
    let refusal = run(&mut provider, asks("head", &more, None)).unwrap_err();
    assert!(refusal.starts_with("TooLarge"), "{refusal}");
    for (name, reason) in [
        ("no-such-tool", "was not found"),
        ("bin/sh", "a name or an absolute path"),
        ("echo one", "was not found"),
    ] {
        let refusal = run(&mut provider, asks(name, &[], None)).unwrap_err();
        assert!(refusal.contains(reason), "{refusal}");
    }
}

#[test]
fn a_line_arrives_while_the_command_goes_on_and_the_code_comes_last() {
    let dir = tempfile::tempdir().unwrap();
    let go = dir.path().join("go");
    let script = "echo one; echo; echo; i=0; until [ -e \"$1\" ]; do i=$((i+1)); [ $i -lt 400 ] || exit 9; sleep 0.05; done; echo two >&2; printf three; exit 4";
    let args = asks("sh", &["-c", script, "sh", go.to_str().unwrap()], None);
    let page = Page::open(&mut Provider::default(), args);
    assert_eq!(page.next(), ("stdout".into(), "one".into()));
    fs::write(go, "").unwrap();
    let mut rest = Vec::from(page.rest());
    // Both outputs can be ready at once.
    rest[2..4].sort_by(|a, b| a.1.cmp(&b.1));
    let rest: Vec<_> = rest.iter().map(|(_, o, text)| (&**o, &**text)).collect();
    assert_eq!(
        rest,
        [
            ("stdout", ""),
            ("stdout", ""),
            ("stderr", "two"),
            ("stdout", "three"),
            ("exit", "4"),
        ]
    );
}

#[test]
fn a_long_line_comes_in_parts_that_keep_their_characters() {
    let script =
        "printf a; i=0; while [ $i -lt 40000 ]; do printf 'éé'; i=$((i+1)); done; echo; echo end";
    let page = Page::open(&mut Provider::default(), asks("sh", &["-c", script], None));
    let lines = page.rest();
    let long: String = lines.iter().rev().skip(2).rev().map(|l| &*l.2).collect();
    assert_eq!(long, format!("a{}", "é".repeat(80_000)));
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[3].2, "end");
}

#[test]
fn a_line_of_the_greatest_length_is_one_line() {
    let script = "line() { head -c $1 /dev/zero | tr '\\0' a; }; line 65536; echo; line 65536; printf '\\r\\n'; line 65537; echo; echo; printf end";
    let page = Page::open(&mut Provider::default(), asks("sh", &["-c", script], None));
    let lengths: Vec<_> = page.rest().iter().map(|line| line.2.len()).collect();
    assert_eq!(lengths, [65_536, 65_536, 65_536, 1, 0, 3, 1]);
}

/// Set in a second process of this test, whose threads all get a signal.
const SIGNALLED: &str = "EXACT_PROCESS_SIGNALLED";

unsafe extern "C" {
    fn signal(number: i32, handler: extern "C" fn(i32)) -> usize;
    fn siginterrupt(number: i32, flag: i32) -> i32;
    fn tgkill(process: i32, thread: i32, number: i32) -> i32;
}

#[test]
fn a_signal_to_the_app_does_not_end_the_reading() {
    if env::var_os(SIGNALLED).is_none() {
        let mut test = Command::new(env::current_exe().unwrap());
        test.args(["--exact", "a_signal_to_the_app_does_not_end_the_reading"]);
        let ran = test.env(SIGNALLED, "").output().unwrap();
        return assert!(ran.status.success(), "{ran:?}");
    }
    static HANDLED: AtomicUsize = AtomicUsize::new(0);
    extern "C" fn count(_: i32) {
        HANDLED.fetch_add(1, Ordering::SeqCst);
    }
    const SIGUSR1: i32 = 10;
    // SAFETY: the handler changes an atomic alone. The second call makes system calls end early.
    unsafe {
        signal(SIGUSR1, count);
        assert_eq!(siginterrupt(SIGUSR1, 1), 0);
    }
    let dir = tempfile::tempdir().unwrap();
    let go = dir.path().join("go");
    let script = "echo one; until [ -e \"$1\" ]; do sleep 0.05; done; echo two; exit 3";
    let args = ["-c", script, "sh", go.to_str().unwrap()];
    let page = Page::open(&mut Provider::default(), asks("sh", &args, None));
    assert_eq!(page.next().1, "one");

    let me = fs::read_link("/proc/thread-self").unwrap();
    let me = me.file_name().unwrap().to_str().unwrap();
    let mut others: Vec<String> = fs::read_dir("/proc/self/task")
        .unwrap()
        .map(|task| task.unwrap().file_name().into_string().unwrap())
        .collect();
    others.retain(|id| id != me);
    let sleeps = |id: &String| {
        let row = fs::read_to_string(format!("/proc/self/task/{id}/stat"));
        row.map_or(true, |row| {
            row.rsplit_once(") ").unwrap().1.starts_with('S')
        })
    };
    until("each thread to wait", || others.iter().all(sleeps));
    for id in &others {
        let process = std::process::id() as i32;
        // SAFETY: the call takes numbers alone.
        assert_eq!(unsafe { tgkill(process, id.parse().unwrap(), SIGUSR1) }, 0);
    }
    until("each handler", || {
        HANDLED.load(Ordering::SeqCst) == others.len()
    });
    // By then, a reader that took the signal for the end of the command has stopped.
    until("each thread to wait again or end", || {
        others.iter().all(sleeps)
    });
    fs::write(go, "").unwrap();
    let rest = page.rest();
    let rest: Vec<_> = rest.iter().map(|(_, o, text)| (&**o, &**text)).collect();
    assert_eq!(rest, [("stdout", "two"), ("exit", "3")]);
}

#[test]
fn a_closed_stream_and_a_cancelled_call_end_the_command_and_what_it_started() {
    // The second script ignores the request to end.
    for ignores in ["", "trap '' TERM;"] {
        let script = format!("{ignores} sleep 600 & echo $!; echo $$; wait; sleep 600");
        let mut provider = Provider::default();
        let page = Page::open(&mut provider, asks("sh", &["-c", &script], None));
        let ids = [page.next().1, page.next().1];
        assert!(ids.iter().all(|id| runs(id)));
        page.0.close();
        until("the end of both", || !ids.iter().any(|id| runs(id)));
    }

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("ids");
    let script = "sleep 600 & echo $! $$ > \"$1.new\"; mv \"$1.new\" \"$1\"; wait";
    let args = asks("sh", &["-c", script, "sh", file.to_str().unwrap()], None);
    let context = Context(AtomicBool::new(false));
    let ids = thread::scope(|scope| {
        let call = scope.spawn(|| Provider::default().run(&context, args));
        until("the command", || file.exists());
        let ids = fs::read_to_string(&file).unwrap();
        assert!(ids.split_whitespace().all(runs));
        context.0.store(true, Ordering::Release);
        assert!(call.join().unwrap().unwrap_err().contains("cancelled"));
        ids
    });
    until("the end of both", || !ids.split_whitespace().any(runs));
}

/// Names the file where a second process of this test says what it started.
const STARTED: &str = "EXACT_PROCESS_STARTED";

#[test]
fn the_commands_of_an_app_that_was_killed_end_too() {
    if let Some(file) = env::var_os(STARTED) {
        let mut provider = Provider::default();
        let script = "sleep 600 & echo $! $$; wait";
        let page = Page::open(&mut provider, asks("sh", &["-c", script], None));
        fs::write(file, page.next().1).unwrap();
        std::process::abort();
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("ids");
    let mut app = Command::new(env::current_exe().unwrap());
    app.args(["--exact", "the_commands_of_an_app_that_was_killed_end_too"]);
    assert!(!app.env(STARTED, &file).output().unwrap().status.success());
    let ids = fs::read_to_string(file).unwrap();
    assert_eq!(ids.split_whitespace().count(), 2);
    until("the end of both", || !ids.split_whitespace().any(runs));
}

#[test]
fn a_command_waits_when_the_page_does_not_take_its_lines() {
    const TOTAL: usize = 100;
    let dir = tempfile::tempdir().unwrap();
    let written = dir.path().join("written");
    // Each round writes a megabyte in lines of 1000 bytes.
    let script = "line=$(printf '%0999d' 0); i=0; while [ $i -lt $2 ]; do i=$((i+1)); yes $line | head -n 1000; echo $i > \"$1\"; done";
    let count = TOTAL.to_string();
    let args = ["-c", script, "sh", written.to_str().unwrap(), &count];
    let page = Page::open(&mut Provider::default(), asks("sh", &args, None));
    let mut taken = 0;
    while let Some((_, output, text)) = page.0.next() {
        if output == "exit" {
            assert_eq!(text, "0");
            break;
        }
        taken += text.len() + 1;
        if taken % 100_000 == 0 {
            let written = fs::read_to_string(&written).unwrap_or_default();
            let written = written.trim().parse().unwrap_or(0) * 1_000_000;
            assert!(written <= taken + 1_000_000, "{written} of {taken}");
        }
    }
    assert_eq!(taken, TOTAL * 1_000_000);
}

fn shell(dir: &Path, name: &str, script: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Only this test reads or changes `SHELL`.
#[test]
fn the_login_shell_gives_its_environment_once_or_the_minimal_one_stands_in() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let tools = root.join("tools");
    fs::create_dir(&tools).unwrap();
    shell(&tools, "my-tool", "echo \"$GREETING\"");
    let setup = format!(
        "echo asked >> {root}/asked; echo 'Welcome! A=B'; echo noise >&2\nexport PATH={root}/tools:$PATH GREETING='two\nlines'\n[ \"$1 $2 $3\" = '-l -i -c' ] || exit 1\neval \"$4\"; echo Bye",
        root = root.display()
    );
    let chatty = shell(root, "chatty", &setup);
    env::set_var("SHELL", chatty);
    let mut provider = Provider::default();
    for _ in 0..2 {
        let answer = run(&mut provider, asks("my-tool", &[], Some("login"))).unwrap();
        assert_eq!((&*answer.stdout, &*answer.env), ("two\nlines\n", "login"));
    }
    let answer = run(&mut provider, asks("env", &[], Some("login"))).unwrap();
    assert!(!answer.stdout.contains("Welcome"), "{}", answer.stdout);
    assert_eq!(fs::read_to_string(root.join("asked")).unwrap(), "asked\n");
    let refusal = run(&mut provider, asks("my-tool", &[], None)).unwrap_err();
    assert!(refusal.contains("was not found"), "{refusal}");
    let refusal = run(&mut provider, asks("sh", &[], Some("host"))).unwrap_err();
    assert!(refusal.contains("\"minimal\" or \"login\""), "{refusal}");

    // `exact-linux` asks a shell that does not answer in time.
    env::set_var("SHELL", shell(root, "useless", "echo Welcome"));
    let mut provider = Provider::default();
    let page = Page::open(&mut provider, asks("echo", &["on"], Some("login")));
    let lines = page.rest();
    let lines: Vec<_> = lines.iter().map(|(n, o, t)| (*n, &**o, &**t)).collect();
    let expected = [
        (1., "env", "minimal"),
        (2., "stdout", "on"),
        (3., "exit", "0"),
    ];
    assert_eq!(lines, expected);
}
