//! Shared mailbox-backed [`PackageBackend`] for hosts whose package providers run on the host
//! actor/main thread (Apple and Android, P11).

use crate::services::PackageBackend;
use exact_library_carrier::{
    abi, PackageCallRequest, PackageEvent, PackageReply, PackageSubscribeRequest, Replies,
    ServiceError, ServiceReply, Table, Token,
};
use std::collections::BTreeMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

/// Reply callback for one compiled-code package call (`Ok((value_bytes, views))` or `Err((code, msg))`).
pub type CompiledCallReply =
    Box<dyn FnOnce(Result<(Vec<u8>, Vec<Vec<u8>>), (String, String)>) + Send>;

/// Event callback for one compiled-code package subscription (`Ok` = item, `Err(None)` = end,
/// `Err(Some((code, msg)))` = error).
pub type CompiledSubEvent =
    Box<dyn Fn(Result<(Vec<u8>, Vec<Vec<u8>>), Option<(String, String)>>) + Send + Sync>;

/// One package call or stream subscription queued by compiled app code for a host provider bridge.
pub enum CompiledPackageRequest {
    Call {
        package: String,
        operation: String,
        args_bytes: Vec<u8>,
        views: Vec<Table>,
        alive: Arc<AtomicBool>,
        reply: CompiledCallReply,
    },
    Subscribe {
        package: String,
        event: String,
        args_bytes: Vec<u8>,
        views: Vec<Table>,
        alive: Arc<AtomicBool>,
        on_event: CompiledSubEvent,
    },
}

/// Per-session queue transferring compiled-code package requests to the host provider bridge.
pub type CompiledPackageMailbox = Arc<Mutex<Vec<CompiledPackageRequest>>>;

type LiveMap = Arc<Mutex<BTreeMap<(u64, u64), Arc<AtomicBool>>>>;

struct LiveEntryGuard {
    map: LiveMap,
    key: (u64, u64),
    active: AtomicBool,
}

impl LiveEntryGuard {
    fn new(map: LiveMap, key: (u64, u64)) -> Self {
        Self {
            map,
            key,
            active: AtomicBool::new(true),
        }
    }

    fn release(&self) {
        if self.active.swap(false, Ordering::AcqRel) {
            self.map
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&self.key);
        }
    }
}

impl Drop for LiveEntryGuard {
    fn drop(&mut self) {
        self.release();
    }
}

/// Tracks active calls and subscriptions for cancellation (`stop`, `unsubscribe`, `close_opening`)
/// and removes each entry immediately when a call replies, a subscription ends or errors, or its
/// callback is dropped.
pub struct MailboxPackageBackend {
    mailbox: CompiledPackageMailbox,
    wake: Arc<dyn Fn() + Send + Sync>,
    live_calls: LiveMap,
    live_subs: LiveMap,
}

impl MailboxPackageBackend {
    pub fn new(mailbox: CompiledPackageMailbox, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            mailbox,
            wake,
            live_calls: Arc::default(),
            live_subs: Arc::default(),
        }
    }

    /// Number of currently tracked `(live_calls, live_subs)` entries.
    pub fn live_counts(&self) -> (usize, usize) {
        let calls = self
            .live_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len();
        let subs = self
            .live_subs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len();
        (calls, subs)
    }
}

impl PackageBackend for MailboxPackageBackend {
    fn call(&mut self, token: Token, req: PackageCallRequest, replies: &Replies) {
        let key = (token.opening(), token.request_id());
        let alive = Arc::new(AtomicBool::new(true));
        self.live_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, alive.clone());
        let guard = LiveEntryGuard::new(self.live_calls.clone(), key);
        let replies = replies.clone();
        let reply: CompiledCallReply = Box::new(move |outcome| {
            guard.release();
            match outcome {
                Ok((value, views)) => replies.give_service(
                    token,
                    ServiceReply::Package(Ok(PackageReply {
                        value,
                        views: views.into_iter().map(Table::from_vec).collect(),
                    })),
                ),
                Err((code, message)) => replies.give_service(
                    token,
                    ServiceReply::Package(Err(ServiceError::new(code, message))),
                ),
            }
        });
        {
            let mut q = self.mailbox.lock().unwrap_or_else(|e| e.into_inner());
            q.push(CompiledPackageRequest::Call {
                package: req.package,
                operation: req.operation,
                args_bytes: req.args,
                views: req.views,
                alive,
                reply,
            });
        }
        (self.wake)();
    }

    fn stop(&mut self, token: Token) {
        let key = (token.opening(), token.request_id());
        let removed = self
            .live_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key);
        if let Some(alive) = removed {
            alive.store(false, Ordering::Release);
            (self.wake)();
        }
    }

    fn subscribe(
        &mut self,
        opening: u64,
        _call: u64,
        sub_id: u64,
        req: PackageSubscribeRequest,
        replies: &Replies,
    ) {
        let key = (opening, sub_id);
        let alive = Arc::new(AtomicBool::new(true));
        self.live_subs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, alive.clone());
        let guard = LiveEntryGuard::new(self.live_subs.clone(), key);
        let replies = replies.clone();
        let on_event: CompiledSubEvent = Box::new(move |ev| match ev {
            Ok((payload, views)) => replies.push_package_event(
                opening,
                PackageEvent {
                    sub_id,
                    kind: abi::pkg_event::ITEM,
                    payload,
                    views: views.into_iter().map(Table::from_vec).collect(),
                    error: None,
                },
            ),
            Err(None) => {
                guard.release();
                replies.push_package_event(
                    opening,
                    PackageEvent {
                        sub_id,
                        kind: abi::pkg_event::END,
                        payload: Vec::new(),
                        views: Vec::new(),
                        error: None,
                    },
                );
            }
            Err(Some((code, message))) => {
                guard.release();
                replies.push_package_event(
                    opening,
                    PackageEvent {
                        sub_id,
                        kind: abi::pkg_event::ERROR,
                        payload: Vec::new(),
                        views: Vec::new(),
                        error: Some(ServiceError::new(code, message)),
                    },
                );
            }
        });
        {
            let mut q = self.mailbox.lock().unwrap_or_else(|e| e.into_inner());
            q.push(CompiledPackageRequest::Subscribe {
                package: req.package,
                event: req.event,
                args_bytes: req.args,
                views: req.views,
                alive,
                on_event,
            });
        }
        (self.wake)();
    }

    fn unsubscribe(&mut self, opening: u64, sub_id: u64) {
        let removed = self
            .live_subs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&(opening, sub_id));
        if let Some(alive) = removed {
            alive.store(false, Ordering::Release);
            (self.wake)();
        }
    }

    fn close_opening(&mut self, opening: u64) {
        let mut any = false;
        self.live_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|&(op, _), alive| {
                if op == opening {
                    alive.store(false, Ordering::Release);
                    any = true;
                    false
                } else {
                    true
                }
            });
        self.live_subs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|&(op, _), alive| {
                if op == opening {
                    alive.store(false, Ordering::Release);
                    any = true;
                    false
                } else {
                    true
                }
            });
        if any {
            (self.wake)();
        }
    }
}
