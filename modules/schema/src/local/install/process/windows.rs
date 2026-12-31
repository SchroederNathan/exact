use super::*;
use std::{
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
        process::{ChildExt, CommandExt},
    },
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

impl Provider {
    pub(super) fn variables(
        &mut self,
        asked: Option<&str>,
        _: &dyn Fn() -> bool,
    ) -> Result<(Variables, &'static str), String> {
        match asked {
            Some("login") => Ok((env::vars_os().collect(), "login")),
            None | Some("minimal") => {
                let root = PathBuf::from(env::var_os("SystemRoot").ok_or("Missing SystemRoot")?);
                let path =
                    env::join_paths([root.join("System32"), root]).map_err(|e| e.to_string())?;
                let mut vars: Variables = ["SystemRoot", "USERPROFILE", "USERNAME", "TEMP", "TMP"]
                    .into_iter()
                    .filter_map(|key| Some((key.into(), env::var_os(key)?)))
                    .collect();
                vars.insert("PATH".into(), path);
                Ok((vars, "minimal"))
            }
            Some(other) => Err(format!("Use minimal or login for env instead of {other:?}")),
        }
    }
}

pub(super) fn command(
    name: &str,
    args: &[String],
    folder: Option<&str>,
    variables: Variables,
) -> Result<Command, String> {
    let folder = folder
        .map(PathBuf::from)
        .or_else(|| env::var_os("USERPROFILE").map(PathBuf::from))
        .filter(|path| path.is_absolute() && path.is_dir())
        .ok_or("Give cwd the absolute path of a folder")?;
    let file = executable(name)?;
    let program = if file.is_absolute() {
        Some(file).filter(|file| file.is_file())
    } else {
        let path = variables
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("PATH"))
            .map(|(_, value)| value);
        path.into_iter()
            .flat_map(env::split_paths)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(&file))
            .find(|file| file.is_file())
    }
    .ok_or_else(|| {
        format!("Could not find {name:?}. Give its absolute path or use env=\"login\"")
    })?;
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(folder)
        .env_clear()
        .envs(variables);
    Ok(command)
}

impl Turn {
    pub(super) fn write(&self, text: &[u8], cancelled: &dyn Fn() -> bool) -> Result<bool, String> {
        let pipe = self.pipe(cancelled)?;
        // Only this turn can write. Cancel just its pipe I/O, including a write that
        // starts between checking the call and asking Windows to cancel it.
        thread::scope(|scope| {
            let (tx, rx) = mpsc::channel();
            let writer = pipe.clone();
            scope.spawn(move || {
                let _ = tx.send((&*writer).write_all(text));
            });
            loop {
                match rx.recv_timeout(TICK) {
                    Ok(Ok(())) => return Ok(true),
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if cancelled() || !self.input.open() {
                            unsafe {
                                CancelIoEx(pipe.as_raw_handle(), std::ptr::null());
                            }
                        }
                    }
                    _ if cancelled() => return Err(CANCELLED.into()),
                    _ => {
                        self.input.end();
                        return Err(ENDED.into());
                    }
                }
            }
        })
    }
}

// JOBOBJECT_EXTENDED_LIMIT_INFORMATION. All limits except kill-on-close stay zero.
#[repr(C)]
#[derive(Default)]
struct Limits {
    time: [i64; 2],
    flags: u32,
    working_set: [usize; 2],
    active: u32,
    affinity: usize,
    priority: u32,
    scheduling: u32,
    io: [u64; 6],
    memory: [usize; 4],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attributes: *const (), name: *const u16) -> RawHandle;
    fn SetInformationJobObject(job: RawHandle, class: i32, data: *const Limits, size: u32) -> i32;
    fn AssignProcessToJobObject(job: RawHandle, process: RawHandle) -> i32;
    fn ResumeThread(thread: RawHandle) -> u32;
    fn CancelIoEx(pipe: RawHandle, operation: *const ()) -> i32;
}

fn job() -> std::io::Result<OwnedHandle> {
    const KILL_ON_JOB_CLOSE: u32 = 0x2000;
    let limits = Limits {
        flags: KILL_ON_JOB_CLOSE,
        ..Default::default()
    };
    // SAFETY: unnamed, non-inheritable job. The one owner closes the last handle.
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if raw.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let job = OwnedHandle::from_raw_handle(raw);
        if SetInformationJobObject(raw, 9, &limits, size_of::<Limits>() as u32) == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(job)
    }
}

pub(super) struct Group {
    pub(super) child: Option<Child>,
    job: Option<OwnedHandle>,
}

impl Group {
    pub(super) fn spawn(command: &mut Command, input: Stdio) -> Result<Self, String> {
        const NO_WINDOW: u32 = 0x08000000;
        const SUSPENDED: u32 = 4;
        let job = job().map_err(|e| format!("Could not create a job: {e}"))?;
        let mut child = command
            .creation_flags(NO_WINDOW | SUSPENDED)
            .stdin(input)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{} did not start: {e}", command.get_program().display()))?;
        // SAFETY: all handles stay live. No child code can run before assignment.
        let started = unsafe {
            AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) != 0
                && ResumeThread(child.main_thread_handle().as_raw_handle()) != u32::MAX
        };
        if !started {
            let error = std::io::Error::last_os_error();
            let _ = child.kill();
            return Err(format!("Could not start the command in its job: {error}"));
        }
        Ok(Self {
            child: Some(child),
            job: Some(job),
        })
    }

    pub(super) fn follow(
        &mut self,
        over: &dyn Fn() -> bool,
        woken: Option<&AtomicBool>,
        end: Option<Instant>,
        mut take: impl FnMut(usize, &[u8]) -> bool,
    ) -> Result<Option<f64>, String> {
        let child = self.child.as_mut().ok_or("the command has ended")?;
        let outputs: [Box<dyn Read + Send>; 2] = [
            Box::new(child.stdout.take().ok_or("no stdout")?),
            Box::new(child.stderr.take().ok_or("no stderr")?),
        ];
        let (tx, rx) = mpsc::sync_channel(0);
        for (index, mut output) in outputs.into_iter().enumerate() {
            let tx = tx.clone();
            thread::Builder::new()
                .spawn(move || {
                    let mut buffer = vec![0; LINE];
                    loop {
                        match output.read(&mut buffer) {
                            Ok(0) => break,
                            Ok(n) => {
                                if tx.send(Ok((index, buffer[..n].to_vec()))).is_err() {
                                    break;
                                }
                            }
                            Err(e) => {
                                let _ = tx.send(Err(e));
                                break;
                            }
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
        }
        drop(tx);
        let mut status = None;
        loop {
            if over() || woken.is_some_and(|flag| flag.load(Ordering::Acquire)) {
                return Ok(None);
            }
            if status.is_none() {
                status = child.try_wait().map_err(|e| e.to_string())?;
                // A descendant may still hold either pipe. End it before draining both.
                if status.is_some() {
                    self.job.take();
                }
            }
            match rx.recv_timeout(wait_time(end)) {
                Ok(Ok((index, bytes))) => {
                    if !take(index, &bytes) {
                        return Ok(None);
                    }
                }
                Ok(Err(e)) => return Err(e.to_string()),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => match status {
                    Some(exit) => return Ok(exit.code().map(|code| code as u32 as f64)),
                    None => thread::sleep(wait_time(end)),
                },
            }
        }
    }
}
