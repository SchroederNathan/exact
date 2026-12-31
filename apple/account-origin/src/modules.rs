//! Only a mounted login can start a provider. Keep the door's ticket through
//! every sample so that a stream cannot follow a login change.
use crate::{AccountOrigin, Shows};
use exact_apple_session::app_modules::{decode_value, provider_reply, wire, Notice};
use exact_auth_door::{AccountDoor, AccountEngine, DoorCapability, Phase, Unheld};
use exact_engine_api::{Call, CallFailure, CallFailureKind, Engine, Reply, Verdict};
use exact_secrets::LeasedBackend;
use exact_store_api::StoreDirectory;
use std::collections::BTreeMap;

struct Request {
    cap: DoorCapability,
    shape: exact_js_value::Shape,
    sequence: u64,
    stream: bool,
    start: Option<(String, Vec<u8>)>,
}

#[derive(Default)]
pub(crate) struct Providers {
    next: u64,
    live: BTreeMap<u64, Request>,
    ready: Vec<u64>,
}

impl Providers {
    pub(crate) fn collect<B: LeasedBackend + 'static, D: StoreDirectory + 'static, W: Shows>(
        &mut self,
        door: &mut AccountDoor<B, D, W>,
        calls: &mut Vec<Call<DoorCapability>>,
    ) {
        self.live.retain(|id, request| {
            if door.generation() != request.cap.generation() {
                return false;
            }
            if !door.module_admitted(&request.cap) {
                if !self.ready.contains(id) {
                    self.ready.push(*id);
                }
                return false;
            }
            true
        });
        calls.retain(|call| {
            let admitted = door.module_admitted(&call.capability);
            let plan = door.module_plan();
            let Some(row) = plan.module_named(&call.source) else {
                return true;
            };
            if !plan.str(row.package).starts_with("local/") {
                return true;
            }
            if door.phase() != Phase::Inside || !admitted {
                return false;
            }
            let (args, shape) = match wire(plan, row, &call.args) {
                Ok(pair) => pair,
                Err(why) => {
                    door.deliver(
                        &call.capability,
                        Reply::Called(Err(CallFailure::new(CallFailureKind::BadArguments, why))),
                    );
                    return false;
                }
            };
            self.next += 1;
            self.live.insert(
                self.next,
                Request {
                    cap: call.capability.clone(),
                    shape,
                    sequence: 0,
                    stream: row.live,
                    start: Some((
                        format!("{}.{}", plan.str(row.package), plan.str(row.declared)),
                        args,
                    )),
                },
            );
            self.ready.push(self.next);
            false
        });
    }
}

pub(crate) enum Operation<'a> {
    Live,
    Sample(&'a [u8]),
    Reply(bool, &'a [u8]),
    Retire,
}

pub(crate) trait Modules {
    fn registration(&mut self) -> Result<String, Unheld>;
    fn take(&mut self) -> Vec<Notice>;
    fn issuer(&mut self, id: u64) -> Option<&str>;
    fn perform(&mut self, id: u64, op: Operation) -> bool;
}

impl<B: LeasedBackend + 'static, D: StoreDirectory + 'static, W: Shows> Modules
    for AccountOrigin<B, D, W>
{
    fn registration(&mut self) -> Result<String, Unheld> {
        self.door.as_mut().ok_or(Unheld::Moved)?.call_registration()
    }

    fn take(&mut self) -> Vec<Notice> {
        if self.door.as_ref().is_some_and(|door| door.contended()) {
            return Vec::new();
        }
        self.providers
            .ready
            .drain(..)
            .filter_map(|id| {
                let Some(request) = self.providers.live.get(&id) else {
                    return Some(Notice::Cancel(id));
                };
                let (target, args) = request.start.as_ref()?;
                Some(Notice::Start {
                    id,
                    stamp: AccountEngine::info(request.cap.engine()),
                    stream: request.stream,
                    gesture: false,
                    origin: None,
                    target: target.clone(),
                    args: args.clone(),
                })
            })
            .collect()
    }

    fn issuer(&mut self, id: u64) -> Option<&str> {
        let request = self.providers.live.get(&id)?;
        self.door.as_mut()?.module_issuer(&request.cap)
    }

    fn perform(&mut self, id: u64, op: Operation) -> bool {
        let Some(door) = self.door.as_mut() else {
            return false;
        };
        let Some(request) = self.providers.live.get_mut(&id) else {
            return false;
        };
        let verdict = match op {
            Operation::Live => {
                // A running stream checks only local admission here. Sample checks
                // the committed login under lease and queues the event if busy.
                if request.stream && request.start.is_none() {
                    return door.module_admitted(&request.cap);
                }
                if !door.contended() && door.accepts_module(&request.cap) {
                    request.start = None;
                    return true;
                }
                if door.contended()
                    && request.start.is_some()
                    && !self.providers.ready.contains(&id)
                {
                    self.providers.ready.push(id);
                }
                self.wake();
                return false;
            }
            Operation::Sample(body) => {
                let Some(value) = std::str::from_utf8(body)
                    .ok()
                    .and_then(|s| exact_js_value::from_json_text(s, &request.shape).ok())
                else {
                    return false;
                };
                let Some(sequence) = request.sequence.checked_add(1) else {
                    return false;
                };
                let verdict = door.module_sample(&request.cap, sequence, value);
                if matches!(verdict, Verdict::Accepted | Verdict::Queued) {
                    request.sequence = sequence;
                }
                verdict
            }
            Operation::Reply(..) | Operation::Retire => {
                let request = self.providers.live.remove(&id).unwrap();
                let value = match op {
                    Operation::Reply(success, body) => {
                        provider_reply(success, body).and_then(|b| {
                            decode_value(&request.shape, b)
                                .map_err(|(kind, why)| CallFailure::new(kind, why))
                        })
                    }
                    _ => Err(CallFailure::new(
                        CallFailureKind::Unavailable,
                        "The presentation ended",
                    )),
                };
                door.deliver(&request.cap, Reply::Called(value))
            }
        };
        self.wake();
        matches!(verdict, Verdict::Accepted | Verdict::Queued)
    }
}
