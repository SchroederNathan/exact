//! The app.ts module that `dataActor` keeps for a window (LLP 1192 D1). It runs on a worker of its
//! own, which also carries its timers, requests and WebSockets. A reset gives the worker a new
//! [`Scope`] and a new channel for its answers, so nothing of the old one can arrive.
use crate::answer::{Answer, Mailbox};
use crate::app_files::AppFiles;
use crate::event_streams::socket::{Route, GOODBYE};
use crate::worker::Worker;
use crate::{Calls, Host, Http};
use exact_core_engine::{Capability, CoreEngine};
use exact_engine_api::{Call, CallFailure, CallFailureKind, Engine, Reply, Verdict};
use exact_js_ibex::actor::{http::FetchReply, sockets::SocketEvent, ActorRead, ActorTicket};
use exact_js_ibex::IbexAppCarrier;
use exact_plan::{Plan, Value};
use exact_service_http::{HttpCalls, SocketGrants};
use exact_service_secrets::SecretStore;
use std::collections::BTreeMap;
use std::io;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, Weak};

mod secrets;
mod work;
pub use secrets::Kept;

/// The calls of a window whose app.ts keeps a client. The sources that `dataActor` does not name
/// run as they do without it.
pub struct Script {
    worker: Worker<false, Arc<AppFiles>>,
    actor: Actor,
}

/// How the WebSockets of the client reach the network.
pub struct Network {
    development: bool,
    /// The addresses of a host name.
    resolve: Box<Resolve>,
}

type Resolve = dyn Fn(&str) -> Result<Vec<IpAddr>, String> + Send + Sync;

impl Network {
    pub fn new(development: bool) -> Self {
        Self {
            development,
            resolve: Box::new(crate::app_http::resolve_ips),
        }
    }

    /// The way of every connection, which `grants` limit.
    fn route(self, grants: &[String]) -> Result<Route, String> {
        let grants = SocketGrants::parse(grants)?;
        Ok(Arc::new(move |url| {
            if !self.development && url.starts_with("ws:") {
                let why = "Use wss:// for a WebSocket. Only `exact dev linux` opens ws://";
                return Err(io::Error::other(why));
            }
            grants
                .addresses(url, &self.resolve)
                .map_err(io::Error::other)
        }))
    }
}

impl Script {
    /// Run `sources` in one realm. `secrets` serves the names that the module keeps.
    pub fn open(
        plan: &Plan,
        module: Vec<u8>,
        sources: Vec<String>,
        files: Arc<AppFiles>,
        secrets: Option<Arc<dyn SecretStore>>,
        network: Network,
    ) -> Result<Self, String> {
        let kept = secrets.clone();
        let actor = Actor::open(plan, &module, sources, files.clone(), kept, network)?;
        // The module names its secrets, so each realm of it needs their store.
        let keep = move |app: IbexAppCarrier| match secrets {
            Some(store) => app.with_secret_store(store),
            None => Ok(app),
        };
        Ok(Self {
            worker: Worker::open_with(plan.clone(), module, None, files, keep)?,
            actor,
        })
    }
}

impl Calls for Script {
    fn cancellable() -> bool {
        true
    }

    fn cancel(&mut self, key: u64) {
        self.worker.cancel(key);
    }

    fn picked(&self, name: &str, copy: &Arc<std::fs::File>, bytes: std::ops::Range<u64>) {
        self.worker.picked(name, copy, bytes);
    }

    fn revoke_files(&self) {
        self.worker.revoke_files();
    }

    fn call(&mut self, source: &str, arguments: &[Value], answer: Answer) {
        self.worker.call(source, arguments, answer);
    }

    fn actor(&mut self) -> Option<&mut Actor> {
        Some(&mut self.actor)
    }
}

enum Job {
    /// Start over in this scope, and answer here.
    Reset(Arc<Scope>, mpsc::Sender<Event>),
    Call(Call<Capability>),
    /// Ask an iterator for its next value, or end it.
    Pull(ActorTicket, bool),
    Socket(u64, SocketEvent),
    Fetched(FetchReply),
    /// Close the sockets, drop this and stop.
    End(mpsc::Sender<()>),
}

enum Event {
    Answer(u64, Reply),
    Read(u64, ActorTicket, ActorRead),
}

/// What runs between two resets.
#[derive(Default)]
struct Scope {
    over: AtomicBool,
    requests: Mutex<Vec<Weak<HttpCalls<()>>>>,
}

impl Scope {
    /// Cancel the requests, even while the worker is busy.
    fn end(&self) {
        let mut requests = self.requests.lock().unwrap();
        self.over.store(true, Ordering::Release);
        for request in requests.drain(..).filter_map(|r| r.upgrade()) {
            request.retain(|_| false);
        }
    }

    fn over(&self) -> bool {
        self.over.load(Ordering::Acquire)
    }

    /// The owner of one more request, or nothing after the end.
    fn request(&self) -> Option<Arc<HttpCalls<()>>> {
        let mut requests = self.requests.lock().unwrap();
        if self.over() {
            return None;
        }
        let owner = Arc::new(HttpCalls::default());
        owner.issue(0, ());
        requests.retain(|request| request.strong_count() > 0);
        requests.push(Arc::downgrade(&owner));
        Some(owner)
    }
}

/// A call that the window waits for.
struct Pending {
    cap: Capability,
    reader: Option<ActorTicket>,
    /// The number of its last value.
    sequence: u64,
}

/// The window's end of the worker. Dropping it ends the client.
pub struct Actor {
    sources: Vec<String>,
    epoch: u64,
    scope: Arc<Scope>,
    jobs: mpsc::Sender<Job>,
    events: mpsc::Receiver<Event>,
    /// The window's mail, whose wake follows each answer.
    mailbox: Arc<Mutex<Weak<Mailbox>>>,
    pending: BTreeMap<u64, Pending>,
}

impl Drop for Actor {
    fn drop(&mut self) {
        self.scope.end();
        let (closing, closed) = mpsc::channel();
        let _ = self.jobs.send(Job::End(closing));
        // The program can exit next, which would cut the sockets off.
        let _ = closed.recv_timeout(GOODBYE);
    }
}

fn failed(message: &str) -> Reply {
    let kind = CallFailureKind::Unavailable;
    Reply::Called(Err(CallFailure::new(kind, message)))
}

impl Actor {
    /// Issue the calls of the actor's sources, and give the engine what arrived. A stream can send
    /// faster than the page settles, so only a turn with `streams` takes what waits. Returns
    /// whether the engine has something new.
    pub(crate) fn turn<const D: bool, const E: bool, const R: bool, const S: u32>(
        &mut self,
        engine: &mut CoreEngine<D, E, R, S>,
        mailbox: &Arc<Mailbox>,
        calls: &mut Vec<Call<Capability>>,
        streams: bool,
    ) -> bool {
        // Another window of the app can have signed the person out.
        let mut acted = engine.sync_auth_fence();
        acted |= self.reset(engine);
        self.cancel_left(engine);
        let mut rest = Vec::new();
        for call in calls.drain(..) {
            if !self.sources.contains(&call.source) {
                rest.push(call);
                continue;
            }
            acted = true;
            let cap = call.capability.clone();
            *self.mailbox.lock().unwrap() = Arc::downgrade(mailbox);
            if self.jobs.send(Job::Call(call)).is_err() {
                engine.deliver(&cap, failed("The dataActor worker stopped"));
                continue;
            }
            let pending = Pending {
                cap: cap.clone(),
                reader: None,
                sequence: 0,
            };
            self.pending.insert(cap.ticket(), pending);
        }
        *calls = rest;
        // Each pull can bring one more at once. The wake of what comes later is still to come.
        let waiting = streams.then(|| self.events.try_iter().collect::<Vec<_>>());
        for event in waiting.into_iter().flatten() {
            acted = true;
            self.hear(engine, event);
            // The old answers behind this one belong to nobody.
            if self.reset(engine) {
                break;
            }
        }
        acted
    }

    fn reset<const D: bool, const E: bool, const R: bool, const S: u32>(
        &mut self,
        engine: &mut CoreEngine<D, E, R, S>,
    ) -> bool {
        if self.epoch == engine.navigation_epoch() {
            return false;
        }
        self.epoch = engine.navigation_epoch();
        self.scope.end();
        self.scope = Arc::default();
        let (answers, events) = mpsc::channel();
        self.events = events;
        let _ = self.jobs.send(Job::Reset(self.scope.clone(), answers));
        for Pending { cap, .. } in std::mem::take(&mut self.pending).into_values() {
            // The new client answers what is still on screen. A write may have reached the server.
            if !engine.retry_actor_read(&cap) {
                engine.deliver(&cap, failed("[js:retired]"));
            }
        }
        true
    }

    /// End the iterators whose readers have left.
    fn cancel_left<const D: bool, const E: bool, const R: bool, const S: u32>(
        &mut self,
        engine: &CoreEngine<D, E, R, S>,
    ) {
        self.pending.retain(|_, pending| {
            let waits = engine.accepts_reply(&pending.cap);
            if let Some(reader) = pending.reader.take_if(|_| !waits) {
                let _ = self.jobs.send(Job::Pull(reader, true));
            }
            waits
        });
    }

    fn hear<const D: bool, const E: bool, const R: bool, const S: u32>(
        &mut self,
        engine: &mut CoreEngine<D, E, R, S>,
        event: Event,
    ) {
        let (id, ticket, read) = match event {
            Event::Answer(id, reply) => {
                if let Some(pending) = self.pending.remove(&id) {
                    engine.deliver(&pending.cap, reply);
                }
                return;
            }
            Event::Read(id, ticket, read) => (id, ticket, read),
        };
        let Some(pending) = self.pending.get_mut(&id) else {
            // The reader left before the call told that it is an iterator. `cancel_left` ended one
            // that was known.
            if matches!(read, ActorRead::Open) {
                let _ = self.jobs.send(Job::Pull(ticket, true));
            }
            return;
        };
        let cap = &pending.cap;
        let verdict = match read {
            ActorRead::Open => {
                pending.reader = Some(ticket.clone());
                engine.open_actor_read(cap)
            }
            ActorRead::Value(bytes) => {
                pending.sequence += 1;
                match Value::from_bytes(&bytes) {
                    Ok(value) => engine.publish_module_value(cap, pending.sequence, value),
                    Err(_) => Verdict::AppRefused,
                }
            }
            ActorRead::End => {
                engine.finish_actor_read(cap);
                self.pending.remove(&id);
                return;
            }
        };
        if verdict != Verdict::Accepted && engine.accepts_reply(cap) {
            engine.deliver(cap, failed("Invalid dataActor iterator result"));
        }
        let ends = verdict != Verdict::Accepted || !engine.accepts_reply(cap);
        if ends {
            self.pending.remove(&id);
        }
        // A value that resets the page is the last one of its client.
        if self.epoch == engine.navigation_epoch() {
            let _ = self.jobs.send(Job::Pull(ticket, ends));
        }
    }
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    /// Let the actor take its own calls out of `calls`.
    pub(crate) fn run_actor(&mut self, calls: &mut Vec<Call<Capability>>, streams: bool) -> bool {
        let Some(actor) = self.calls.actor() else {
            return false;
        };
        let acted = actor.turn(&mut self.engine, &self.mailbox, calls, streams);
        self.deliveries += u64::from(acted);
        acted
    }
}

#[cfg(test)]
mod tests;
