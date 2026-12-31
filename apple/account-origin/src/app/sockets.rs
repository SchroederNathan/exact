//! Only the handshake visits the door. Each event returns directly to the
//! login worker. A retired worker owns neither the handle nor the callback.
use super::*;
use exact_apple_session::actor_sockets::{Destination, Route, Socket, Transport};
use exact_auth_door::{AccountDoor, Unopened, Windows};
use exact_js_ibex::actor::sockets::{SocketEvent, SocketRequest};
use exact_js_ibex::IbexActorRuntime;
use exact_secrets::LeasedBackend;
use exact_store_api::StoreDirectory;
use std::collections::BTreeMap;
use std::sync::Mutex;

#[derive(Default)]
struct Slot(Mutex<Option<Socket>>);

impl Drop for Slot {
    fn drop(&mut self) {
        // Retirement can race the handoff. The last owner closes the connection.
        if let Some(socket) = self.0.get_mut().unwrap() {
            socket.ask(&SocketRequest::Close {
                code: 1000,
                reason: String::new(),
            });
        }
    }
}

#[derive(Default)]
pub(super) struct Connections {
    slots: BTreeMap<u64, Arc<Slot>>,
    login: Weak<()>,
    route: Option<Route>,
}

pub(crate) struct Opening {
    destination: Destination,
    protocols: Vec<String>,
    slot: Weak<Slot>,
    inbox: Weak<Inbox>,
    cap: DoorCapability,
    hear: Arc<dyn Fn(SocketEvent) + Send + Sync>,
}

impl Opening {
    pub(crate) fn connect<B: LeasedBackend + 'static, D: StoreDirectory + 'static, W: Windows>(
        self: Box<Self>,
        door: &mut AccountDoor<B, D, W>,
        transport: Option<Transport>,
    ) {
        if self.slot.strong_count() == 0 {
            return;
        }
        let mut connect = || {
            let to = transport.ok_or(Unopened::Retired)?;
            let address = url::Url::parse(self.destination.url()).map_err(|_| Unopened::Retired)?;
            if !matches!(address.scheme(), "ws" | "wss")
                || address.fragment().is_some()
                || !address.username().is_empty()
                || address.password().is_some()
            {
                return Err(Unopened::Retired);
            }
            let target = crate::host::grant_url(address.as_str())?;
            door.open_actor_socket(&self.cap, target.as_str(), |auth| {
                // Before handoff only a close can own the slot. Never wait on the worker.
                let Some(slot) = self.slot.upgrade() else {
                    return;
                };
                let Ok(mut live) = slot.0.try_lock() else {
                    return;
                };
                if Arc::strong_count(&slot) > 1 {
                    let hear = self.hear.clone();
                    *live = to.connect(&self.destination, &self.protocols, auth, move |event| {
                        hear(event)
                    });
                }
            })
        };
        match connect() {
            Ok(()) => {}
            Err(Unopened::Busy) => {
                if let Some(queue) = self.inbox.upgrade() {
                    queue.defer(Completion::Open(self));
                }
            }
            Err(_) => (self.hear)(SocketEvent::Failed(
                "The account could not open the WebSocket".into(),
            )),
        }
    }
}

impl Connections {
    pub(super) fn new(login: Weak<()>, script: &[u8]) -> Result<Self, String> {
        Ok(Self {
            login,
            route: Some(Route::new(script)?),
            slots: BTreeMap::new(),
        })
    }

    pub(super) fn clear(&mut self) {
        self.slots.clear();
    }

    pub(super) fn hear(&mut self, vm: &mut IbexActorRuntime, id: u64, event: SocketEvent) {
        let read = matches!(event, SocketEvent::Message(_));
        if matches!(event, SocketEvent::Closed { .. } | SocketEvent::Failed(_)) {
            if let Some(slot) = self.slots.remove(&id) {
                slot.0.lock().unwrap().take();
            }
        }
        vm.hear_socket(id, event);
        if read && self.login.strong_count() != 0 {
            if let Some(slot) = self.slots.get(&id) {
                if let Some(socket) = slot.0.lock().unwrap().as_ref() {
                    socket.read();
                }
            }
        }
    }

    pub(super) fn drain(
        &mut self,
        vm: &mut IbexActorRuntime,
        (inbox, cap): &(Weak<Inbox>, DoorCapability),
        worker: &Weak<mpsc::Sender<Work>>,
    ) {
        for (id, request) in vm.take_sockets() {
            if let SocketRequest::Open { url, protocols } = request {
                let slot = Arc::downgrade(self.slots.entry(id).or_default());
                let instance = vm.instance();
                let worker = worker.clone();
                let hear = Arc::new(move |event| {
                    if let Some(sender) = worker.upgrade() {
                        let _ = sender.send(Work::Socket(instance.clone(), id, event));
                    }
                });
                let inbox = inbox.clone();
                let cap = cap.clone();
                let route = self.route.as_ref().unwrap();
                let failed = hear.clone();
                if let Err(error) = route.resolve(url, move |result| {
                    let destination = match result {
                        Ok(destination) => destination,
                        Err(why) => return hear(SocketEvent::Failed(why)),
                    };
                    if let Some(queue) = inbox.upgrade() {
                        queue.owe();
                        queue.push(Completion::Open(Box::new(Opening {
                            destination,
                            protocols,
                            slot,
                            inbox,
                            cap,
                            hear,
                        })));
                    }
                }) {
                    failed(SocketEvent::Failed(error.to_string()));
                }
            } else if let Some(slot) = self.slots.get(&id) {
                let mut live = slot.0.lock().unwrap();
                if let Some(socket) = live.as_mut() {
                    if self.login.strong_count() == 0 {
                        return;
                    }
                    socket.ask(&request);
                } else {
                    drop(live);
                    self.slots.remove(&id);
                    if let Some(sender) = worker.upgrade() {
                        let failed =
                            SocketEvent::Failed("The WebSocket closed before it opened".into());
                        let _ = sender.send(Work::Socket(vm.instance(), id, failed));
                    }
                }
            }
        }
    }
}
