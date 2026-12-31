//! The timers of a `dataActor`, backed by the engine-free [`exact_service_timers::TimerQueue`]
//! (LLP 1279.000 D4). The host asks when the next one is due and gives each its own turn.
use super::{sockets::Sockets, ActorInstance, IbexActorRuntime, Input};
use crate::turn_host::ActorCalls;
use exact_service_timers::{TimerQueue, TimerQueueConfig};
use ibex_value::Value;
use ibex_vm::{HostRoot, Vm};
use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
    time::Instant,
};

/// The timers that can wait in one `dataActor`.
const LIMIT: usize = 256;

/// HTML gives a repeated timer, and one that a timer sets, at least this delay.
/// https://html.spec.whatwg.org/multipage/timers-and-user-prompts.html#timers
const REPEATED_NS: u128 = 4_000_000;

fn ms_to_ns(ms: f64) -> u128 {
    if !ms.is_finite() || ms <= 0.0 {
        0
    } else {
        (ms * 1_000_000.0).round() as u128
    }
}

pub(super) struct Timers {
    since: Instant,
    /// The time of a host that moves the clock itself.
    driven_ms: Option<f64>,
    queue: TimerQueue,
    /// Whether the turn that runs is a timer's.
    running: bool,
}

impl Default for Timers {
    fn default() -> Self {
        Self {
            since: Instant::now(),
            driven_ms: None,
            queue: TimerQueue::new(TimerQueueConfig {
                limit: Some(LIMIT),
                min_repeated_ns: REPEATED_NS,
            }),
            running: false,
        }
    }
}

impl Timers {
    fn now_ns(&self) -> u128 {
        match self.driven_ms {
            Some(ms) => ms_to_ns(ms),
            None => self.since.elapsed().as_nanos(),
        }
    }

    fn set(&mut self, delay_ms: f64, repeats: bool) -> Result<u64, String> {
        let now = self.now_ns();
        self.queue
            .add_auto(now, ms_to_ns(delay_ms), repeats, self.running)
            .map_err(|_| {
                format!("dataActor has {LIMIT} timers waiting. Clear one before setting another")
            })
    }

    fn add_unchecked(&mut self, delay_ms: f64, repeats: bool) -> u64 {
        let now = self.now_ns();
        self.queue
            .add_auto_unchecked(now, ms_to_ns(delay_ms), repeats, self.running)
    }

    fn next_ms(&self) -> Option<f64> {
        let due_ns = self.queue.next_due_ns()?;
        let now_ns = self.now_ns();
        Some((due_ns.saturating_sub(now_ns) as f64) / 1_000_000.0)
    }

    fn take_due(&mut self) -> Option<u64> {
        let now = self.now_ns();
        self.queue.take_one_due(now)
    }

    pub(super) fn waiting(&self) -> bool {
        !self.queue.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.queue.clear_all();
    }
}

/// What the names that `exact-actor.mjs` defines ask of their actor.
pub(super) struct Calls {
    timers: Rc<RefCell<Timers>>,
    sockets: Rc<RefCell<Sockets>>,
    /// The guest function that runs a timer by its number, or takes an event of a socket.
    pub(super) run: Rc<OnceCell<HostRoot>>,
}

impl Calls {
    pub(super) fn new(timers: Rc<RefCell<Timers>>, sockets: Rc<RefCell<Sockets>>) -> Self {
        Self {
            timers,
            sockets,
            run: Rc::default(),
        }
    }
}

impl ActorCalls for Calls {
    fn call(&mut self, vm: &mut Vm, name: &str, args: &[Value]) -> Result<Value, Value> {
        let number = |at: usize| args.get(at).and_then(|v| v.as_f64()).unwrap_or(0.);
        if matches!(name, "@actor.set" | "@actor.open") {
            let run = args.get(2).copied().unwrap_or(Value::UNDEFINED);
            self.run.get_or_init(|| vm.pin_host_root(run, 0));
        }
        let mut timers = self.timers.borrow_mut();
        match name {
            "@actor.set" => {
                let id = timers
                    .set(number(0), args.get(1) == Some(&Value::TRUE))
                    .map_err(|why| vm.make_range_error(&why))?;
                Ok(Value::from_f64(id as f64))
            }
            // The turn of a socket without a grant, which fails also when no timer is left.
            "@actor.fail" => Ok(Value::from_f64(timers.add_unchecked(0., false) as f64)),
            "@actor.clear" => {
                timers.queue.clear(number(0) as u64);
                Ok(Value::NULL)
            }
            _ => self.sockets.borrow_mut().call(vm, name, args),
        }
    }
}

impl IbexActorRuntime {
    /// Take the time from the host, which then says when it moves.
    pub fn drive_timers(&mut self, now_ms: f64) {
        self.timers.borrow_mut().driven_ms = Some(now_ms);
    }

    /// The milliseconds until the next timer is due.
    pub fn next_timer_ms(&self) -> Option<f64> {
        self.timers.borrow().next_ms()
    }

    /// Run the first timer that is due, as one turn. Returns the instance it ran in.
    pub fn run_timer(&mut self) -> Option<ActorInstance> {
        let id = self.timers.borrow_mut().take_due()?;
        let instance = self.instance();
        self.timers.borrow_mut().running = true;
        self.run_local(Input::Timer(id));
        self.timers.borrow_mut().running = false;
        Some(instance)
    }
}
