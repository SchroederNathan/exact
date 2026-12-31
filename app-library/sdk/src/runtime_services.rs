use super::*;

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct PendingMainClosure(Option<abi::MainClosureRaw>);

#[cfg(not(target_arch = "wasm32"))]
impl PendingMainClosure {
    pub(super) fn new(raw: abi::MainClosureRaw) -> Self {
        Self(Some(raw))
    }

    pub(super) fn take_bytes(&mut self) -> Vec<u8> {
        let raw = self.0.take().expect("PendingMainClosure taken once");
        // SAFETY: `MainClosureRaw` is `#[repr(C)]` plain function pointers + data pointer.
        unsafe {
            std::slice::from_raw_parts(
                (&raw as *const abi::MainClosureRaw).cast::<u8>(),
                std::mem::size_of::<abi::MainClosureRaw>(),
            )
            .to_vec()
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for PendingMainClosure {
    fn drop(&mut self) {
        if let Some(raw) = self.0.take() {
            // SAFETY: Ownership was never handed to the host; release context once.
            let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
                (raw.drop_ctx)(raw.user_data);
            }));
        }
    }
}

#[derive(Default)]
pub(super) struct ClockState {
    pub(super) has_clock: bool,
    pub(super) wall_secs: u64,
    pub(super) wall_nanos: u32,
    pub(super) mono_secs: u64,
    pub(super) mono_nanos: u32,
    pub(super) rng: ChaChaRng,
}

impl Runtime {
    pub fn wall_duration(&self) -> Duration {
        let clock = self.clock.borrow();
        if clock.has_clock {
            return Duration::new(clock.wall_secs, clock.wall_nanos);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
        }
        #[cfg(target_arch = "wasm32")]
        {
            Duration::ZERO
        }
    }

    pub fn mono_duration(&self) -> Duration {
        let clock = self.clock.borrow();
        Duration::new(clock.mono_secs, clock.mono_nanos)
    }

    pub fn fill_random(&self, dest: &mut [u8]) {
        self.clock.borrow_mut().rng.fill(dest);
    }

    pub fn set_timer(&self, delay: Duration) -> (u64, Slot<()>) {
        let call = self.call.get();
        let timer_id = self.next_timer.get() + 1;
        self.next_timer.set(timer_id);
        let slot = Slot::new();
        self.timers
            .borrow_mut()
            .insert(timer_id, (call, slot.clone()));
        let fields = [
            Value::Number(timer_id as f64),
            Value::Number(delay.as_secs() as f64),
            Value::Number(f64::from(delay.subsec_nanos())),
        ];
        self.work.borrow_mut().push_back(self.work(
            call,
            abi::work::TIMER_SET,
            fields,
            WorkPayload::Record,
        ));
        (timer_id, slot)
    }

    pub fn clear_timer(&self, timer_id: u64) {
        if self.timers.borrow_mut().remove(&timer_id).is_some() {
            self.work.borrow_mut().push_back(Work {
                call: abi::SESSION,
                refuse: WasmRefuse::Ignore,
                fields: vec![
                    Value::Number(f64::from(abi::work::TIMER_CLEAR)),
                    Value::Number(timer_id as f64),
                ],
                payload: WorkPayload::Record,
            });
        }
    }

    pub fn life_state(&self) -> life::State {
        match self.life_state.get() {
            abi::life_kind::BACKGROUND => life::State::Background,
            _ => life::State::Foreground,
        }
    }

    pub fn subscribe_life(&self) -> u64 {
        let id = self.next_life_sub.get() + 1;
        self.next_life_sub.set(id);
        self.life_subs
            .borrow_mut()
            .insert(id, (VecDeque::new(), None));
        id
    }

    pub fn unsubscribe_life(&self, sub_id: u64) {
        self.life_subs.borrow_mut().remove(&sub_id);
    }

    pub fn poll_life(&self, sub_id: u64, cx: &mut Context<'_>) -> Poll<Option<life::Event>> {
        let mut subs = self.life_subs.borrow_mut();
        let Some((queue, waker)) = subs.get_mut(&sub_id) else {
            return Poll::Ready(None);
        };
        if let Some(ev) = queue.pop_front() {
            Poll::Ready(Some(ev))
        } else {
            *waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }

    pub fn begin_life_task(
        &self,
        name: String,
    ) -> impl Future<Output = Result<(u64, Option<u64>), Error>> {
        let (call, number) = self.next_request();
        let slot = Slot::new();
        self.service_replies
            .borrow_mut()
            .insert(number, (call, ServiceSlot::LifeTask(slot.clone())));
        let fields = [Value::Number(number as f64), Value::Text(name)];
        self.work.borrow_mut().push_back(Work {
            refuse: WasmRefuse::Service(number),
            ..self.work(
                call,
                abi::work::LIFE_BEGIN_TASK,
                fields,
                WorkPayload::Record,
            )
        });
        slot.wait()
    }

    pub fn end_life_task(&self, task_id: u64) {
        self.work.borrow_mut().push_back(Work {
            call: abi::SESSION,
            refuse: WasmRefuse::Ignore,
            fields: vec![
                Value::Number(f64::from(abi::work::LIFE_END_TASK)),
                Value::Number(task_id as f64),
            ],
            payload: WorkPayload::Record,
        });
    }

    pub fn secret_op(
        &self,
        action: u8,
        key: String,
        data: Option<Vec<u8>>,
        options: Value,
    ) -> impl Future<Output = Result<(Option<Vec<u8>>, Value), Error>> {
        let (call, number) = self.next_request();
        let slot = Slot::new();
        self.service_replies
            .borrow_mut()
            .insert(number, (call, ServiceSlot::Secret(slot.clone())));
        let payload = match data {
            Some(bytes) => WorkPayload::ViewAt { index: 5, bytes },
            None => WorkPayload::Record,
        };
        let fields = [
            Value::Number(number as f64),
            Value::Number(f64::from(action)),
            Value::Text(key),
            Value::Option(None),
            options,
        ];
        self.work.borrow_mut().push_back(Work {
            refuse: WasmRefuse::Service(number),
            ..self.work(call, abi::work::SECRET, fields, payload)
        });
        slot.wait()
    }

    pub fn file_op(
        &self,
        action: u8,
        arg: String,
        data: Option<Vec<u8>>,
        extra: Value,
    ) -> impl Future<Output = Result<(Option<Vec<u8>>, Value), Error>> {
        let (call, number) = self.next_request();
        let slot = Slot::new();
        let service_slot = match action {
            abi::file_action::OPEN_PICKED => ServiceSlot::FileOpenPicked(slot.clone()),
            abi::file_action::WATCH_START => ServiceSlot::FileWatchStart(slot.clone()),
            _ => ServiceSlot::File(slot.clone()),
        };
        self.service_replies
            .borrow_mut()
            .insert(number, (call, service_slot));
        let payload = match data {
            Some(bytes) => WorkPayload::ViewAt { index: 5, bytes },
            None => WorkPayload::Record,
        };
        let fields = [
            Value::Number(number as f64),
            Value::Number(f64::from(action)),
            Value::Text(arg),
            Value::Option(None),
            extra,
        ];
        self.work.borrow_mut().push_back(Work {
            refuse: WasmRefuse::Service(number),
            ..self.work(call, abi::work::FILE, fields, payload)
        });
        slot.wait()
    }

    pub fn close_picked_lease(&self, lease_id: u64) {
        let (_, number) = self.next_request();
        let fields = [
            Value::Number(number as f64),
            Value::Number(f64::from(abi::file_action::CLOSE_PICKED)),
            Value::Text(String::new()),
            Value::Option(None),
            Value::Number(lease_id as f64),
        ];
        self.work.borrow_mut().push_back(Work {
            refuse: WasmRefuse::Ignore,
            ..self.work(abi::SESSION, abi::work::FILE, fields, WorkPayload::Record)
        });
    }

    pub fn register_watch(&self, watch_id: u64) {
        self.watchers
            .borrow_mut()
            .entry(watch_id)
            .or_insert_with(|| (VecDeque::new(), None));
    }

    pub fn poll_watch(&self, watch_id: u64, cx: &mut Context<'_>) -> Poll<Option<files::Change>> {
        let mut watchers = self.watchers.borrow_mut();
        let Some((queue, waker)) = watchers.get_mut(&watch_id) else {
            return Poll::Ready(None);
        };
        if let Some(ev) = queue.pop_front() {
            Poll::Ready(Some(ev))
        } else {
            *waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }

    pub fn stop_watch(&self, watch_id: u64) {
        self.watchers.borrow_mut().remove(&watch_id);
        let (_, number) = self.next_request();
        let fields = [
            Value::Number(number as f64),
            Value::Number(f64::from(abi::file_action::WATCH_STOP)),
            Value::Text(String::new()),
            Value::Option(None),
            Value::Number(watch_id as f64),
        ];
        self.work.borrow_mut().push_back(Work {
            refuse: WasmRefuse::Ignore,
            ..self.work(abi::SESSION, abi::work::FILE, fields, WorkPayload::Record)
        });
    }

    pub fn bg_op(
        &self,
        action: u8,
        task_id: String,
        extra: Value,
    ) -> impl Future<Output = Result<Value, Error>> {
        let (call, number) = self.next_request();
        let slot = Slot::new();
        self.service_replies
            .borrow_mut()
            .insert(number, (call, ServiceSlot::Bg(slot.clone())));
        let fields = [
            Value::Number(number as f64),
            Value::Number(f64::from(action)),
            Value::Text(task_id),
            extra,
        ];
        self.work.borrow_mut().push_back(Work {
            refuse: WasmRefuse::Service(number),
            ..self.work(call, abi::work::BG, fields, WorkPayload::Record)
        });
        slot.wait()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn submit_blocking(
        &self,
        job: Box<dyn FnOnce() + Send + 'static>,
    ) -> Result<(), std::io::Error> {
        let mut pool = self.blocking_pool.borrow_mut();
        pool.get_or_insert_with(crate::blocking::Pool::new)
            .submit(job)
    }

    pub fn package_call(
        &self,
        package: &str,
        operation: &str,
        args: Value,
        views: Vec<Vec<u8>>,
    ) -> impl Future<Output = Result<(Value, Vec<Vec<u8>>), Error>> {
        let (call, number) = self.next_request();
        let slot = Slot::new();
        self.service_replies
            .borrow_mut()
            .insert(number, (call, ServiceSlot::Package(slot.clone())));
        let payload = if views.is_empty() {
            WorkPayload::Record
        } else {
            WorkPayload::ViewsAt { index: 6, views }
        };
        let fields = [
            Value::Number(number as f64),
            Value::Text(package.to_owned()),
            Value::Text(operation.to_owned()),
            args,
            Value::List(Vec::new()),
        ];
        self.work.borrow_mut().push_back(Work {
            refuse: WasmRefuse::Service(number),
            ..self.work(call, abi::work::PACKAGE_CALL, fields, payload)
        });
        slot.wait()
    }

    pub fn package_subscribe(
        &self,
        package: &str,
        event: &str,
        args: Value,
        views: Vec<Vec<u8>>,
    ) -> u64 {
        let call = self.call.get();
        let sub_id = self.next_pkg_sub.get() + 1;
        self.next_pkg_sub.set(sub_id);
        self.pkg_subs
            .borrow_mut()
            .insert(sub_id, (call, VecDeque::new(), false, None));
        let payload = if views.is_empty() {
            WorkPayload::Record
        } else {
            WorkPayload::ViewsAt { index: 6, views }
        };
        let fields = [
            Value::Number(sub_id as f64),
            Value::Text(package.to_owned()),
            Value::Text(event.to_owned()),
            args,
            Value::List(Vec::new()),
        ];
        let work = self.work(call, abi::work::PACKAGE_SUBSCRIBE, fields, payload);
        self.work.borrow_mut().push_back(work);
        sub_id
    }

    pub fn poll_package_event(
        &self,
        sub_id: u64,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<(Value, Vec<Vec<u8>>), Error>>> {
        let mut subs = self.pkg_subs.borrow_mut();
        let Some((_, queue, ended, waker)) = subs.get_mut(&sub_id) else {
            return Poll::Ready(None);
        };
        if let Some(item) = queue.pop_front() {
            if *ended && queue.is_empty() {
                subs.remove(&sub_id);
            }
            Poll::Ready(Some(item))
        } else if *ended {
            subs.remove(&sub_id);
            Poll::Ready(None)
        } else {
            *waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }

    pub fn package_unsubscribe(&self, sub_id: u64) {
        if self.pkg_subs.borrow_mut().remove(&sub_id).is_some() {
            self.work.borrow_mut().push_back(Work {
                call: abi::SESSION,
                refuse: WasmRefuse::Ignore,
                fields: vec![
                    Value::Number(f64::from(abi::work::PACKAGE_UNSUBSCRIBE)),
                    Value::Number(sub_id as f64),
                ],
                payload: WorkPayload::Record,
            });
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn platform_main(
        &self,
        raw: abi::MainClosureRaw,
    ) -> impl Future<Output = Result<(), Error>> {
        let (call, number) = self.next_request();
        let slot = Slot::new();
        self.service_replies
            .borrow_mut()
            .insert(number, (call, ServiceSlot::PlatformMain(slot.clone())));
        let fields = [Value::Number(number as f64), Value::Number(0.0)];
        self.work.borrow_mut().push_back(Work {
            refuse: WasmRefuse::Service(number),
            ..self.work(
                call,
                abi::work::PLATFORM_MAIN,
                fields,
                WorkPayload::ClosureView {
                    index: 3,
                    closure: PendingMainClosure::new(raw),
                },
            )
        });
        slot.wait()
    }

    pub fn open_stream_header(&self, kind: u8, capacity: u32) -> (u64, StreamWaker) {
        let call = self.call.get();
        let fields = [
            Value::Number(f64::from(kind)),
            Value::Number(f64::from(capacity)),
        ];
        self.work.borrow_mut().push_back(self.work(
            call,
            abi::work::STREAM_OPEN,
            fields,
            WorkPayload::Record,
        ));
        (call, StreamWaker(self.shared.clone()))
    }

    pub fn register_stream(&self, call: u64, source: Arc<dyn crate::stream::StreamSource>) {
        self.streams.borrow_mut().insert(call, source);
    }

    pub fn refresher(&self) -> RefreshHandle {
        RefreshHandle(self.shared.clone())
    }
}

#[derive(Clone)]
pub(crate) struct StreamWaker(Arc<Shared>);

impl StreamWaker {
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(crate) fn noop_for_test() -> Self {
        unsafe extern "C" fn noop_wake(_: *mut c_void, _: u64) {}
        Self(Arc::new(Shared {
            host: abi::Host {
                opening: 1,
                context: std::ptr::null_mut(),
                wake: noop_wake,
            },
            state: Mutex::default(),
            released: Condvar::new(),
        }))
    }

    #[inline]
    pub(crate) fn wake(&self, call: u64) {
        let mut state = self.0.state();
        if state.ready_streams.insert(call) {
            self.0.ask(state);
        }
    }
}

#[derive(Clone)]
pub(crate) struct RefreshHandle(Arc<Shared>);

impl RefreshHandle {
    pub(crate) fn push_all(&self) {
        let mut state = self.0.state();
        let need_wake = !state.refresh_all && state.refresh_names.is_empty();
        state.refresh_all = true;
        state.refresh_names.clear();
        if need_wake {
            self.0.ask(state);
        }
    }

    pub(crate) fn push_names<'a>(&self, names: impl IntoIterator<Item = &'a str>) {
        let mut state = self.0.state();
        if state.refresh_all {
            return;
        }
        let was_empty = state.refresh_names.is_empty();
        for name in names {
            if !name.is_empty() && !state.refresh_names.iter().any(|s| s == name) {
                state.refresh_names.push(name.to_owned());
            }
        }
        if was_empty && !state.refresh_names.is_empty() {
            self.0.ask(state);
        }
    }
}

pub(super) fn read_views_list(list: Value, views: &[abi::View]) -> Option<Vec<Vec<u8>>> {
    let Value::List(places) = list else {
        return None;
    };
    let mut out = Vec::with_capacity(places.len());
    for place in places {
        let view = views.get(place.whole()? as usize)?;
        out.push(read_view(view)?);
    }
    Some(out)
}

pub(super) fn drain_streams_and_refreshes(runtime: &Runtime) {
    let (ready_streams, refresh_all, refresh_names) = {
        let mut state = runtime.shared.state();
        let streams = std::mem::take(&mut state.ready_streams);
        let all = std::mem::replace(&mut state.refresh_all, false);
        let names = std::mem::take(&mut state.refresh_names);
        (streams, all, names)
    };
    if !ready_streams.is_empty() {
        let mut work = runtime.work.borrow_mut();
        let mut ended_calls = Vec::new();
        let streams = runtime.streams.borrow();
        for call in ready_streams {
            let Some(source) = streams.get(&call) else {
                continue;
            };
            let ended = source.drain(&mut |wire| {
                let item = match wire {
                    crate::stream::StreamSampleWire::Value(val) => {
                        runtime.work(call, abi::work::STREAM_EMIT, [val], WorkPayload::Record)
                    }
                    crate::stream::StreamSampleWire::OwnedView { buf, is_bytes } => runtime.work(
                        call,
                        abi::work::STREAM_EMIT_VIEW,
                        [Value::Number(0.0), Value::Bool(is_bytes)],
                        WorkPayload::StreamOwned { buf, is_bytes },
                    ),
                    crate::stream::StreamSampleWire::ExactHandle { hold, is_bytes } => {
                        let handle = hold.handle();
                        runtime.work(
                            call,
                            abi::work::STREAM_EMIT_HANDLE,
                            [Value::Number(handle as f64), Value::Bool(is_bytes)],
                            WorkPayload::StreamHandle(hold),
                        )
                    }
                };
                work.push_back(item);
            });
            if ended {
                work.push_back(runtime.work(call, abi::work::STREAM_END, [], WorkPayload::Record));
                ended_calls.push(call);
            }
        }
        drop(streams);
        if !ended_calls.is_empty() {
            let mut streams = runtime.streams.borrow_mut();
            for call in ended_calls {
                streams.remove(&call);
            }
        }
    }
    if refresh_all || !refresh_names.is_empty() {
        let names = if refresh_all {
            Vec::new()
        } else {
            refresh_names.into_iter().map(Value::Text).collect()
        };
        runtime.work.borrow_mut().push_back(Work {
            call: abi::SESSION,
            refuse: WasmRefuse::Ignore,
            fields: vec![
                Value::Number(f64::from(abi::work::REFRESH)),
                Value::List(names),
            ],
            payload: WorkPayload::Record,
        });
    }
}

pub(super) fn hear_service_event(
    runtime: &Runtime,
    kind: u8,
    mut next: impl FnMut() -> Option<Value>,
    views: &[abi::View],
) -> Option<()> {
    match kind {
        abi::event::CLOCK => {
            let wall_secs = next()?.whole()?;
            let wall_nanos = u32::try_from(next()?.whole()?).ok()?;
            let mono_secs = next()?.whole()?;
            let mono_nanos = u32::try_from(next()?.whole()?).ok()?;
            let Value::List(words) = next()? else {
                return None;
            };
            if words.len() != 8 {
                return None;
            }
            let mut entropy = [0u32; 8];
            for (i, w) in words.iter().enumerate() {
                entropy[i] = u32::try_from(w.whole()?).ok()?;
            }
            let mut clock = runtime.clock.borrow_mut();
            clock.has_clock = true;
            clock.wall_secs = wall_secs;
            clock.wall_nanos = wall_nanos;
            clock.mono_secs = mono_secs;
            clock.mono_nanos = mono_nanos;
            clock.rng.reseed(entropy);
        }
        abi::event::TIMER_FIRED => {
            let timer_id = next()?.whole()?;
            if let Some((_, slot)) = runtime.timers.borrow_mut().remove(&timer_id) {
                slot.give(());
            }
        }
        abi::event::LIFE => {
            let kind_code = u8::try_from(next()?.whole()?).ok()?;
            let task_id = next()?.whole()?;
            if matches!(
                kind_code,
                abi::life_kind::FOREGROUND | abi::life_kind::BACKGROUND
            ) {
                runtime.life_state.set(kind_code);
            }
            if let Some(ev) = life::Event::from_wire(kind_code, task_id) {
                let mut wakers = Vec::new();
                for (queue, waker) in runtime.life_subs.borrow_mut().values_mut() {
                    queue.push_back(ev);
                    if let Some(w) = waker.take() {
                        wakers.push(w);
                    }
                }
                for w in wakers {
                    w.wake();
                }
            }
        }
        abi::event::LIFE_TASK_RESULT => {
            let request = next()?.whole()?;
            let ok = next()? == Value::Bool(true);
            let task_id = next()?.whole()?;
            let remaining_ms = match next()? {
                Value::Option(Some(inner)) => Some(inner.whole()?),
                Value::Option(None) => None,
                _ => return None,
            };
            let code = next()?.text()?.to_owned();
            let message = next()?.text()?.to_owned();
            if let Some((_, slot)) = runtime.service_replies.borrow_mut().remove(&request) {
                match slot {
                    ServiceSlot::LifeTask(slot) => {
                        if ok {
                            if slot.is_waiting() {
                                slot.give(Ok((task_id, remaining_ms)));
                            } else if task_id != 0 {
                                runtime.end_life_task(task_id);
                            }
                        } else {
                            slot.give(Err(Error::code(&code, message)));
                        }
                    }
                    other => other.fail(Error::code("E_PROTOCOL", "mismatched service reply")),
                }
            }
        }
        abi::event::SECRET_RESULT => {
            let request = next()?.whole()?;
            let ok = next()? == Value::Bool(true);
            let data = match next()? {
                Value::Option(Some(inner)) => {
                    let view = views.get(inner.whole()? as usize)?;
                    Some(read_view(view)?)
                }
                Value::Option(None) => None,
                _ => return None,
            };
            let meta = next()?;
            let code = next()?.text()?.to_owned();
            let message = next()?.text()?.to_owned();
            if let Some((_, slot)) = runtime.service_replies.borrow_mut().remove(&request) {
                let res = if ok {
                    Ok((data, meta))
                } else {
                    Err(Error::code(&code, message))
                };
                match slot {
                    ServiceSlot::Secret(s) => s.give(res),
                    other => other.fail(Error::code("E_PROTOCOL", "mismatched service reply")),
                }
            }
        }
        abi::event::FILE_RESULT => {
            let request = next()?.whole()?;
            let ok = next()? == Value::Bool(true);
            let data = match next()? {
                Value::Option(Some(inner)) => {
                    let view = views.get(inner.whole()? as usize)?;
                    Some(read_view(view)?)
                }
                Value::Option(None) => None,
                _ => return None,
            };
            let meta = next()?;
            let code = next()?.text()?.to_owned();
            let message = next()?.text()?.to_owned();
            if let Some((_, slot)) = runtime.service_replies.borrow_mut().remove(&request) {
                match slot {
                    ServiceSlot::File(s) => {
                        let res = if ok {
                            Ok((data, meta))
                        } else {
                            Err(Error::code(&code, message))
                        };
                        s.give(res);
                    }
                    ServiceSlot::FileOpenPicked(s) => {
                        if ok && !s.is_waiting() {
                            if let Value::List(fields) = &meta {
                                if let Some(Value::Number(n)) = fields.first() {
                                    if *n > 0.0 {
                                        runtime.close_picked_lease(*n as u64);
                                    }
                                }
                                #[cfg(all(unix, not(target_arch = "wasm32")))]
                                if let Some(Value::Option(Some(inner))) = fields.get(2) {
                                    if let Value::Number(fd_num) = inner.as_ref() {
                                        let fd = *fd_num as i32;
                                        if fd >= 0 {
                                            use std::os::fd::{FromRawFd, OwnedFd};
                                            // SAFETY: detached fd owned exclusively by dropped reply.
                                            unsafe { drop(OwnedFd::from_raw_fd(fd)) };
                                        }
                                    }
                                }
                            }
                        } else {
                            let res = if ok {
                                Ok((data, meta))
                            } else {
                                Err(Error::code(&code, message))
                            };
                            s.give(res);
                        }
                    }
                    ServiceSlot::FileWatchStart(s) => {
                        if ok {
                            let watch_id = match &meta {
                                Value::Number(n) if *n > 0.0 => *n as u64,
                                _ => 0,
                            };
                            if !s.is_waiting() {
                                if watch_id != 0 {
                                    runtime.stop_watch(watch_id);
                                }
                            } else {
                                if watch_id != 0 {
                                    runtime.register_watch(watch_id);
                                }
                                s.give(Ok((data, meta)));
                            }
                        } else {
                            s.give(Err(Error::code(&code, message)));
                        }
                    }
                    other => other.fail(Error::code("E_PROTOCOL", "mismatched service reply")),
                }
            }
        }
        abi::event::FILE_CHANGED => {
            let watch_id = next()?.whole()?;
            let change_code = u8::try_from(next()?.whole()?).ok()?;
            let path = next()?.text()?.to_owned();
            if let Some(kind) = files::ChangeKind::from_wire(change_code) {
                let waker = {
                    let mut watchers = runtime.watchers.borrow_mut();
                    if let Some((queue, waker)) = watchers.get_mut(&watch_id) {
                        queue.push_back(files::Change {
                            kind,
                            path: PathBuf::from(path),
                        });
                        waker.take()
                    } else {
                        None
                    }
                };
                if let Some(w) = waker {
                    w.wake();
                }
            }
        }
        abi::event::BG_RESULT => {
            let request = next()?.whole()?;
            let ok = next()? == Value::Bool(true);
            let val = next()?;
            let code = next()?.text()?.to_owned();
            let message = next()?.text()?.to_owned();
            if let Some((_, slot)) = runtime.service_replies.borrow_mut().remove(&request) {
                match slot {
                    ServiceSlot::Bg(slot) => {
                        if ok {
                            slot.give(Ok(val));
                        } else {
                            slot.give(Err(Error::code(&code, message)));
                        }
                    }
                    other => other.fail(Error::code("E_PROTOCOL", "mismatched service reply")),
                }
            }
        }
        abi::event::PACKAGE_RESULT => {
            let request = next()?.whole()?;
            let ok = next()? == Value::Bool(true);
            let value = next()?;
            let view_bytes = read_views_list(next()?, views)?;
            let code = next()?.text()?.to_owned();
            let message = next()?.text()?.to_owned();
            if let Some((_, slot)) = runtime.service_replies.borrow_mut().remove(&request) {
                let res = if ok {
                    Ok((value, view_bytes))
                } else {
                    Err(Error::code(&code, message))
                };
                match slot {
                    ServiceSlot::Package(s) => s.give(res),
                    other => other.fail(Error::code("E_PROTOCOL", "mismatched service reply")),
                }
            }
        }
        abi::event::PACKAGE_EVENT => {
            let sub_id = next()?.whole()?;
            let ev_kind = u8::try_from(next()?.whole()?).ok()?;
            let payload = next()?;
            let view_bytes = read_views_list(next()?, views)?;
            let code = next()?.text()?.to_owned();
            let message = next()?.text()?.to_owned();
            let waker = {
                let mut subs = runtime.pkg_subs.borrow_mut();
                if let Some((_, queue, ended, waker)) = subs.get_mut(&sub_id) {
                    match ev_kind {
                        abi::pkg_event::ITEM => {
                            queue.push_back(Ok((payload, view_bytes)));
                        }
                        abi::pkg_event::END => {
                            *ended = true;
                        }
                        abi::pkg_event::ERROR => {
                            queue.push_back(Err(Error::code(&code, message)));
                            *ended = true;
                        }
                        _ => return None,
                    }
                    waker.take()
                } else {
                    None
                }
            };
            if let Some(w) = waker {
                w.wake();
            }
        }
        abi::event::PLATFORM_MAIN_RESULT => {
            let request = next()?.whole()?;
            let ok = next()? == Value::Bool(true);
            let code = next()?.text()?.to_owned();
            let message = next()?.text()?.to_owned();
            if let Some((_, slot)) = runtime.service_replies.borrow_mut().remove(&request) {
                let res = if ok {
                    Ok(())
                } else {
                    Err(Error::code(&code, message))
                };
                match slot {
                    ServiceSlot::PlatformMain(s) => s.give(res),
                    other => other.fail(Error::code("E_PROTOCOL", "mismatched service reply")),
                }
            }
        }
        abi::event::STREAM_DEMAND => {
            let call = next()?.whole()?;
            let credits = u32::try_from(next()?.whole()?).ok()?;
            let source = runtime.streams.borrow().get(&call).cloned();
            if let Some(source) = source {
                source.grant_demand(credits);
            }
        }
        _ => runtime.hear_net(kind, next, views)?.then_some(())?,
    }
    Some(())
}
