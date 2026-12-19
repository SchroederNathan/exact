use super::*;

extern "C" {
    fn exact_clock_shown_back(raw: *mut c_void) -> bool;
    fn exact_images_clock_shown_run_shown(raw: *mut c_void, ran: *mut bool) -> bool;
    fn exact_images_clock_shown_has_posted_run(raw: *mut c_void, runs: usize) -> bool;
    fn exact_images_clock_shown_run_shown_with_delivery(
        raw: *mut c_void,
        ran: *mut bool,
        delivered: *mut bool,
    ) -> bool;
}

const ROUTED_IMAGE: &str = r#"routes nav
  tab home "/"
    next "/next"

component App
  state label = 0
  action follow(url: string)
    nav = push(nav, url)
  action relabel
    label = label + 1
  view
    main navigationKey=`${top(nav).id}` navigate=follow
      for visit in stack(nav) key=visit.id
        column navigationKey=`${visit.id}` navigationBar="none"
          image "symbol:star" width=16 height=16
          if visit.name == "home"
            button "Refresh" press=relabel testId="refresh"
            text `${label}`
            link href="/next" testId="open"
              text "Open detail"
          else
            image (label == 0 ? "symbol:star" : "symbol:heart") testId="detailImage" load=relabel width=16 height=16
            text `${label}` testId="label"
            button "Relabel" press=relabel testId="relabel"
"#;

struct Host {
    raw: *mut c_void,
    shown: snapshot::Held,
}

impl Host {
    fn new(source: &str) -> Self {
        let plan = contract::compile(source).unwrap().encode();
        Self::from_plan(&plan)
    }

    fn from_plan(plan: &[u8]) -> Self {
        let v = DEFAULT_VIEWPORT;
        let raw = unsafe {
            exact_images_create(
                plan.as_ptr(),
                plan.len(),
                7,
                v.width,
                v.height,
                v.font,
                Some(measure),
                exact_apple_session::links::Registry::core().into_raw(),
            )
        };
        assert!(!raw.is_null());
        Self {
            raw,
            shown: snapshot::Held::default(),
        }
    }

    fn session(&mut self) -> &mut ImageSession {
        unsafe { &mut *self.raw.cast() }
    }

    fn take(&mut self) -> (ShownIdentity, Acknowledgement) {
        let revision = unsafe { exact_images_take(self.raw) };
        assert!(
            !revision.is_null(),
            "expected a new image revision: {}",
            String::from_utf8_lossy(self.session().base.error_output())
        );
        let revision = unsafe { Box::from_raw(revision.cast::<Revision>()) };
        assert!(unsafe {
            snapshot::exact_snapshot_apply(
                (&mut self.shown as *mut snapshot::Held).cast(),
                (&*revision as *const Revision).cast(),
            )
        });
        let identity = unsafe { exact_images_shown_identity(self.raw) };
        assert!(!identity.is_null());
        let h = self.shown.scene.header;
        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
        (unsafe { *Box::from_raw(identity) }, ack)
    }

    fn publish(&mut self, visits: usize) -> ShownIdentity {
        let (shown, ack) = self.take();
        assert!(unsafe { exact_images_acknowledge(self.raw, &ack) });
        assert_eq!(self.shown.scene.entries().len(), visits);
        shown
    }

    fn queue_native(&mut self, shown: ShownIdentity, target: Target, kind: NativeEvent) -> bool {
        let mut queued = false;
        let ok = unsafe {
            exact_images_native(
                self.raw,
                &target,
                &shown,
                kind as u32,
                0,
                ptr::null(),
                0,
                &mut queued,
            )
        };
        assert!(ok);
        queued
    }

    fn post_unknown(&mut self, shown: ShownIdentity, target: Target) {
        let mut queued = false;
        assert!(!unsafe {
            exact_images_native(
                self.raw,
                &target,
                &shown,
                u32::MAX,
                0,
                ptr::null(),
                0,
                &mut queued,
            )
        });
    }

    fn post_load(&mut self, shown: ShownIdentity, target: Target) -> Event {
        assert!(self.queue_native(shown, target, NativeEvent::Load));
        Event::Native {
            target,
            kind: NativeEvent::Load,
            request: 0,
            value: String::new(),
        }
    }

    fn target(&mut self, test_id: &str) -> Target {
        let engine = self.session().base.engine().unwrap();
        let Answered::Node(Some(node)) = engine
            .sync(Question::Find {
                test_id: test_id.into(),
            })
            .unwrap()
        else {
            panic!("missing {test_id}");
        };
        let shown = &self.shown.scene;
        let item = shown.item(node).unwrap();
        Target::new(shown.header.revision, node, item.node.generation)
    }

    fn run_posted(&mut self) -> bool {
        let mut ran = false;
        assert!(unsafe { exact_images_clock_shown_run_shown(self.raw, &mut ran) });
        ran
    }

    fn run(&mut self, shown: bool, record: Event, expected_url: &str) {
        let before = self
            .session()
            .base
            .engine()
            .unwrap()
            .engine
            .next_turn_index();
        if shown {
            assert!(self.run_posted());
        } else {
            assert!(unsafe { exact_images_run(self.raw) });
        }
        let engine = self.session().base.engine().unwrap();
        assert_eq!(
            engine.engine.next_turn_index(),
            before + 1,
            "expected one turn for {record:?}"
        );
        let turn = engine.engine.latest_turn().unwrap();
        assert_eq!(turn.cause, Cause::Event(record));
        let url = engine.url();
        assert_eq!(
            (turn.verdict, url.as_str()),
            (Verdict::Accepted, expected_url)
        );
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        unsafe { exact_images_free(self.raw) }
    }
}

unsafe extern "C" fn measure(_: *const u8, _: usize, size: f32, _: f32, out: *mut Metrics) {
    *out = Metrics::new(size, size, size);
}

fn open_detail(relabel: bool) -> (Host, ShownIdentity) {
    let mut host = Host::new(ROUTED_IMAGE);
    let shown = host.publish(1);
    let target = host.target("open");
    let (_, href) = host.shown.scene.row::<scene::Href>(target.node).unwrap();
    let destination = href.to_owned();
    assert_eq!(destination, "/next");
    let mut queued = false;
    if relabel {
        let refresh = host.target("refresh");
        assert!(unsafe { exact_images_press(host.raw, &refresh, &shown, &mut queued) } && queued);
        host.run(true, Event::Press { node: refresh.node }, "/");
        host.publish(1);
        let current = host.target("open");
        assert!(current.revision > target.revision);
        assert_eq!(current.generation, target.generation);
    }
    assert!(
        unsafe {
            exact_images_native(
                host.raw,
                &target,
                &shown,
                NativeEvent::Navigate as u32,
                0,
                destination.as_ptr(),
                destination.len(),
                &mut queued,
            )
        } && queued
    );
    host.run(
        true,
        Event::Native {
            target,
            kind: NativeEvent::Navigate,
            request: 0,
            value: destination,
        },
        "/next",
    );
    let shown = host.publish(2);
    (host, shown)
}

fn link_and_pop(relabel: bool) {
    let (mut host, shown) = open_detail(relabel);
    if relabel {
        let target = host.target("relabel");
        let mut queued = false;
        assert!(unsafe { exact_images_press(host.raw, &target, &shown, &mut queued) } && queued);
        host.run(true, Event::Press { node: target.node }, "/next");
        host.publish(2);
        assert_eq!(host.shown.scene.header.revision, target.revision + 1);
        let label = host.target("label");
        assert_eq!(
            host.shown.scene.row::<scene::Text>(label.node).unwrap().1,
            "2"
        );
    }
    assert!(unsafe { exact_clock_shown_back(host.raw) });
    host.run(false, Event::Back, "/");
    host.publish(1);
}

#[test]
fn a_push_covers_queued_presses_and_edits_on_the_previous_image_route() {
    let source = ROUTED_IMAGE
        .replace("  action relabel", "  action edit(value: string)\n    label = label + 10\n  action relabel")
        .replace("            button \"Refresh\"", "            input input=edit testId=\"field\" aria-label=\"Field\"\n            button \"Refresh\"");
    for present in [false, true] {
        let mut host = Host::new(&source);
        let shown = host.publish(1);
        let open = host.target("open");
        let refresh = host.target("refresh");
        let field = host.target("field");
        let mut queued = false;
        let href = "/next";
        assert!(
            unsafe {
                exact_images_native(
                    host.raw,
                    &open,
                    &shown,
                    NativeEvent::Navigate as u32,
                    0,
                    href.as_ptr(),
                    href.len(),
                    &mut queued,
                )
            } && queued
        );
        assert!(unsafe { exact_images_press(host.raw, &refresh, &shown, &mut queued) } && queued);
        assert!(Input::Text.post(host.raw, field, shown));
        host.run(
            true,
            Event::Native {
                target: open,
                kind: NativeEvent::Navigate,
                request: 0,
                value: href.into(),
            },
            href,
        );
        if present {
            host.publish(2);
        }
        for event in ["press", "edit"] {
            let (mut ran, mut delivered) = (false, false);
            assert!(unsafe {
                exact_images_clock_shown_run_shown_with_delivery(host.raw, &mut ran, &mut delivered)
            });
            assert!(!delivered, "{event} after push, presented={present}");
        }
        let loaded = host.session().base.engine().unwrap();
        assert_eq!(loaded.engine.state(&["label".into()]).unwrap(), ["0"]);
    }
}

#[test]
fn a_routed_image_link_and_completed_platform_pop_reach_the_engine() {
    link_and_pop(false);
}

#[test]
fn a_routed_image_link_and_completed_platform_pop_survive_a_label_revision() {
    link_and_pop(true);
}

#[test]
fn a_resize_cannot_pop_the_route_before_its_earlier_action() {
    let (mut host, shown) = open_detail(false);
    let target = host.target("relabel");
    assert!(host.queue_native(shown, target, NativeEvent::Activate));
    assert!(unsafe { exact_clock_shown_back(host.raw) });
    host.session().base.resize(380., 810., 17.).unwrap();
    host.run(
        true,
        Event::Native {
            target,
            kind: NativeEvent::Activate,
            request: 0,
            value: String::new(),
        },
        "/next",
    );
    host.run(false, Event::Back, "/");
    assert!(!host.run_posted());
    let engine = &host.session().base.engine().unwrap().engine;
    assert_eq!(engine.state(&["label".into()]).unwrap(), ["1"]);
}

#[test]
fn a_cancelled_callback_keeps_its_turn_ahead_of_back_during_resize() {
    for refused in [true, false] {
        let (mut host, shown) = open_detail(false);
        let target = host.target("relabel");
        assert!(host.queue_native(shown, target, NativeEvent::Activate));
        if !refused {
            let image = host.target("detailImage");
            host.post_load(shown, image);
        }
        assert!(host.run_posted());
        if refused {
            let (flight, ack) = host.take();
            let current = host.target("relabel");
            assert!(host.queue_native(flight, current, NativeEvent::Activate));
            assert!(unsafe { exact_images_refuse(host.raw, &ack) });
        }
        host.publish(2);
        assert!(unsafe { exact_clock_shown_back(host.raw) });
        host.session().base.resize(380., 810., 17.).unwrap();
        assert_eq!(host.session().base.engine().unwrap().url(), "/next");
        assert!(!host.run_posted());
        host.run(true, Event::Back, "/");
        assert!(!host.run_posted());
    }
}

const LOADS: &str = r#"component App:
  state count = 0
  state loads = 0
  action tick:
    count = count + 1
  action loaded:
    loads = loads + 1
  view:
    column:
      image "symbol:star" load=loaded width=16 height=16 testId="star"
      button "Tick" press=tick testId="tick"
      text `${count} ${loads}`
"#;

#[test]
fn native_view_load_needs_no_image_source() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tool/tests/gestures/map-overlay/app.contract");
    let source = LOADS.replace(
        "image \"symbol:star\" load=loaded",
        "image \"symbol:star\"\n      landmark-map load=loaded",
    );
    let plan = contract::compile_path_source(&path, &source)
        .unwrap()
        .encode();
    let mut host = Host::from_plan(&plan);
    let shown = host.publish(0);
    let map = host.target("star");
    assert!(!host.queue_native(shown, map, NativeEvent::ImageError));
    let load = host.post_load(shown, map);
    host.run(true, load, "/");
    let engine = &host.session().base.engine().unwrap().engine;
    assert_eq!(engine.state(&["loads".into()]).unwrap(), ["1"]);
}

#[test]
fn only_navigation_and_presentation_callbacks_use_the_previous_revision() {
    let mut host = Host::new(LOADS);
    let shown = host.publish(0);
    let tick = host.target("tick");
    let star = host.target("star");
    let mut queued = false;
    assert!(unsafe { exact_images_press(host.raw, &tick, &shown, &mut queued) } && queued);
    host.run(true, Event::Press { node: tick.node }, "/");
    let (_, ack) = host.take();
    assert!(!host.session().images.producer.secure_field(tick));
    assert!(unsafe { exact_images_acknowledge(host.raw, &ack) });
    assert!(!host.queue_native(shown, star, NativeEvent::Load));
    assert!(!host.queue_native(shown, tick, NativeEvent::Key));
    for kind in [
        NativeEvent::Activate,
        NativeEvent::Close,
        NativeEvent::RequestClose,
    ] {
        assert!(host.queue_native(shown, tick, kind));
        host.run(
            true,
            Event::Native {
                target: tick,
                kind,
                request: 0,
                value: String::new(),
            },
            "/",
        );
    }
    #[cfg(not(feature = "shown-archive"))]
    assert_eq!(
        unsafe { deliver_alert(host.raw, tick, shown) }.unwrap(),
        Verdict::Accepted
    );
    host.publish(0);
    assert!(!host.queue_native(shown, tick, NativeEvent::Activate));
    assert!(!host.run_posted());
}

#[test]
fn a_deferred_close_does_not_reach_a_different_generation() {
    let mut host = Host::new(LOADS);
    let shown = host.publish(0);
    let mut stale = host.target("tick");
    stale.generation += 1;
    assert!(host.queue_native(shown, stale, NativeEvent::Close));
    assert!(!host.run_posted());
    let engine = &host.session().base.engine().unwrap().engine;
    assert_eq!(engine.state(&["count".into()]).unwrap(), ["0"]);
}

#[test]
fn queued_image_load_keeps_the_revision_it_saw_across_unrelated_updates() {
    let mut host = Host::new(LOADS);
    let shown = host.publish(0);
    let star = host.target("star");
    let tick = host.target("tick");
    let mut queued = false;
    for _ in 0..3 {
        assert!(unsafe { exact_images_press(host.raw, &tick, &shown, &mut queued) } && queued);
    }
    let load = host.post_load(shown, star);
    for _ in 0..3 {
        host.run(true, Event::Press { node: tick.node }, "/");
        host.publish(0);
    }
    let current = host.target("star");
    assert!(current.revision > star.revision);
    assert_eq!(current.generation, star.generation);
    host.run(true, load, "/");
    let engine = &host.session().base.engine().unwrap().engine;
    assert_eq!(
        engine.state(&["count".into(), "loads".into()]).unwrap(),
        ["3", "1"]
    );
}

#[test]
fn refusing_a_presentation_discards_its_plain_edits_and_presses_in_place() {
    let mut host = field_host();
    let shown = host.publish(0);
    let reveal = host.target("reveal");
    let mut queued = false;
    assert!(unsafe { exact_images_press(host.raw, &reveal, &shown, &mut queued) } && queued);
    assert!(host.run_posted());
    let (flight, ack) = host.take();
    let field = host.target("field");
    let tick = host.target("tick");
    assert!(!host.session().images.producer.secure_field(field));
    assert!(Input::Text.post(host.raw, field, flight));
    assert!(unsafe { exact_images_press(host.raw, &tick, &flight, &mut queued) } && queued);
    assert!(host.session().field_edit_queued(field));
    assert!(unsafe { exact_images_refuse(host.raw, &ack) });
    assert!(!host.session().field_edit_queued(field));
    assert!(!host.run_posted());
    let current = host.publish(0);
    let next = host.target("tick");
    assert!(unsafe { exact_images_press(host.raw, &next, &current, &mut queued) } && queued);
    assert!(!host.run_posted());
    host.run(true, Event::Press { node: next.node }, "/");
    assert!(!host.run_posted());
}

#[test]
fn recovery_does_not_revive_plain_inputs_from_a_refused_presentation() {
    let mut host = field_host();
    let initial = host.publish(0);
    let reveal = host.target("reveal");
    let mut queued = false;
    assert!(unsafe { exact_images_press(host.raw, &reveal, &initial, &mut queued) } && queued);
    assert!(host.run_posted());
    let accepted = host.publish(0);
    let old = host.target("field");
    let tick = host.target("tick");
    assert!(unsafe { exact_images_press(host.raw, &tick, &accepted, &mut queued) } && queued);
    assert!(host.run_posted());
    let (flight, ack) = host.take();
    let field = host.target("field");
    let button = host.target("tick");
    assert!(unsafe { exact_images_refuse(host.raw, &ack) });
    for recovered in [false, true] {
        if recovered {
            host.publish(0);
        }
        assert!(unsafe { exact_images_press(host.raw, &button, &flight, &mut queued) });
        assert!(!queued, "refused press after recovery = {recovered}");
        assert!(!Input::Text.post(host.raw, field, flight));
        assert!(!host.run_posted());
    }
    // The older acknowledged draft still belongs to this same mounted field.
    assert!(Input::Text.post(host.raw, old, accepted));
    host.run(true, Input::Text.event(old), "/");
    assert!(!host.run_posted());
}

#[test]
fn refusing_a_presentation_drops_only_its_own_image_load() {
    let mut host = Host::new(LOADS);
    let shown = host.publish(0);
    let tick = host.target("tick");
    let mut queued = false;
    assert!(unsafe { exact_images_press(host.raw, &tick, &shown, &mut queued) } && queued);
    let accepted = host.target("star");
    let load = host.post_load(shown, accepted);
    host.run(true, Event::Press { node: tick.node }, "/");
    let (in_flight, ack) = host.take();
    let star = host.target("star");
    host.post_load(in_flight, star);
    assert!(unsafe { exact_images_refuse(host.raw, &ack) });
    let recovered = host.publish(0);
    let next = host.target("tick");
    assert!(unsafe { exact_images_press(host.raw, &next, &recovered, &mut queued) } && queued);
    host.run(true, load, "/");
    assert!(
        !host.run_posted(),
        "the refused load still owns its scheduled run"
    );
    host.run(true, Event::Press { node: next.node }, "/");
    assert!(!host.run_posted());
    let engine = &host.session().base.engine().unwrap().engine;
    assert_eq!(
        engine.state(&["loads".into(), "count".into()]).unwrap(),
        ["1", "2"]
    );
}

#[test]
fn queued_load_belongs_to_the_image_source_that_finished() {
    let source = LOADS.replace(
        "\"symbol:star\"",
        "(count == 1 ? \"symbol:heart\" : \"symbol:star\")",
    );
    for turns in [1, 2] {
        let mut host = Host::new(&source);
        let shown = host.publish(0);
        let star = host.target("star");
        let tick = host.target("tick");
        let mut queued = false;
        for _ in 0..turns {
            assert!(unsafe { exact_images_press(host.raw, &tick, &shown, &mut queued) } && queued);
        }
        host.post_load(shown, star);
        let mut next = shown;
        for _ in 0..turns {
            host.run(true, Event::Press { node: tick.node }, "/");
            next = host.publish(0);
        }
        let current = host.target("star");
        assert_eq!(
            (star.node, star.generation),
            (current.node, current.generation)
        );
        let load = host.post_load(next, current);
        assert!(
            !host.run_posted(),
            "old result survived {turns} source changes"
        );
        host.run(true, load, "/");
        assert!(!host.run_posted());
        let engine = &host.session().base.engine().unwrap().engine;
        assert_eq!(engine.state(&["loads".into()]).unwrap(), ["1"]);
    }
}

#[test]
fn a_replaced_source_rejects_results_before_the_next_publication() {
    let source = LOADS.replace(
        "\"symbol:star\"",
        "(count == 0 ? \"symbol:star\" : \"symbol:heart\")",
    );
    for kind in [NativeEvent::Load, NativeEvent::ImageError] {
        let mut host = Host::new(&source);
        let shown = host.publish(0);
        let star = host.target("star");
        let tick = host.target("tick");
        let mut queued = false;
        assert!(unsafe { exact_images_press(host.raw, &tick, &shown, &mut queued) } && queued);
        assert!(host.queue_native(shown, star, kind));
        host.run(true, Event::Press { node: tick.node }, "/");
        host.post_unknown(shown, star);
        assert!(!host.run_posted(), "ran a result for the replaced source");
        assert_eq!(
            host.session().base.error_output(),
            b"unknown native event; regenerate the scene table"
        );
        let engine = &host.session().base.engine().unwrap().engine;
        assert_eq!(engine.state(&["loads".into()]).unwrap(), ["0"]);
    }
}

#[test]
fn a_shown_input_keeps_its_place_ahead_of_a_timer() {
    for kind in [
        Timed::Press,
        Timed::Return,
        Timed::Native(NativeEvent::Activate),
        Timed::Native(NativeEvent::Load),
    ] {
        timed_input(kind, 4.);
    }
}

#[test]
fn a_timer_can_retire_an_image_before_its_handler_runs() {
    for kind in [NativeEvent::Load, NativeEvent::ImageError] {
        for at in [5., 6.] {
            timed_input(Timed::Native(kind), at);
        }
    }
}

#[test]
fn a_retained_return_observes_work_due_at_arrival() {
    for at in [5., 6.] {
        timed_input(Timed::Return, at);
    }
}

#[test]
fn a_return_cannot_submit_a_field_disabled_or_made_inert_by_a_due_timer() {
    for kind in [Timed::Disabled, Timed::Inert] {
        timed_input(kind, 4.);
        timed_input(kind, 6.);
    }
}

#[test]
fn a_retired_press_drops_quietly_after_due_work() {
    timed_input(Timed::Press, 6.);
    timed_input(Timed::RemovedBeforeTimer, 6.);
    timed_input(Timed::RetiredActivation, 6.);
}

#[test]
fn a_refused_timer_keeps_the_separate_result_of_the_press() {
    for retired in [true, false] {
        timed_input(Timed::RefusedTimer { retired }, 6.);
    }
}

#[derive(Clone, Copy, Debug)]
enum Timed {
    RefusedTimer { retired: bool },
    Press,
    RemovedBeforeTimer,
    RetiredActivation,
    Return,
    Disabled,
    Inert,
    Native(NativeEvent),
}

fn timed_input(kind: Timed, at: f64) {
    use std::{cell::Cell, rc::Rc};

    let source = r#"component App
  state label = 0
  state count = 0
  state copied = -1
  action refresh
    label = label + 1
  action tick
    count = 1
  action copy
    copied = count
  task alarm mount
    after(5, tick)
  view
    column
      image (count == 0 ? "symbol:star" : "symbol:heart") testId="star" load=copy width=16 height=16
      if count == 0
        button "Copy" press=copy testId="copy"
      if label == 0
        button "Previous" press=copy testId="previous"
      input submit=copy testId="field" aria-label="Copy"
      input disabled=(count == 1) submit=copy testId="disabled" aria-label="Disabled"
      column inert=(count == 1)
        input submit=copy testId="inert" aria-label="Inert"
      button "Refresh" press=refresh testId="refresh"
      text `${copied} ${label}`
"#;
    let refused = matches!(kind, Timed::RefusedTimer { .. });
    let source = if refused {
        source.replace("count = 1", "count = 1 / (count - count)")
    } else {
        source.into()
    };
    let plan = contract::compile(&source).unwrap().encode();
    let session = ImageSession::build::<true>(7, || {
        let mut engine =
            exact_apple_session::core_engine(&plan, 7, Box::new(Fixed), DEFAULT_VIEWPORT)?;
        engine.install_field_policy();
        engine.install_field_submit();
        Ok(engine)
    })
    .unwrap();
    let mut host = Host {
        raw: session.into_raw(),
        shown: snapshot::Held::default(),
    };
    let shown = host.publish(0);
    let target = host.target(match kind {
        Timed::Native(NativeEvent::Load | NativeEvent::ImageError) => "star",
        Timed::RemovedBeforeTimer
        | Timed::RetiredActivation
        | Timed::RefusedTimer { retired: true } => "previous",
        Timed::Return => "field",
        Timed::Disabled => "disabled",
        Timed::Inert => "inert",
        _ => "copy",
    });
    let refresh = host.target("refresh");
    let session = host.session();
    session.base.keep_turns();
    let engine = &mut session.base.engine().unwrap().engine;
    let time = Rc::new(Cell::new(0.));
    let read = time.clone();
    assert_eq!(
        engine.live_clock(Box::new(move || read.get())),
        Verdict::Accepted
    );
    assert_eq!(engine.armed_deadline().unwrap().time.at_ms, 5.);
    let mut queued = false;
    assert!(unsafe { exact_images_press(host.raw, &refresh, &shown, &mut queued) } && queued);
    time.set(at);
    match kind {
        Timed::Native(kind) => assert!(host.queue_native(shown, target, kind)),
        Timed::RetiredActivation => {
            assert!(host.queue_native(shown, target, NativeEvent::Activate))
        }
        Timed::Press | Timed::RemovedBeforeTimer | Timed::RefusedTimer { .. } => {
            assert!(unsafe { exact_images_press(host.raw, &target, &shown, &mut queued) } && queued)
        }
        Timed::Return | Timed::Disabled | Timed::Inert => assert!(
            unsafe { exact_images_clock_shown_submit(host.raw, &target, &shown, &mut queued) }
                && queued
        ),
    }
    assert!(host.run_posted());
    let before = host
        .session()
        .base
        .engine()
        .unwrap()
        .engine
        .next_turn_index();
    host.publish(0);
    assert!(host.shown.scene.header.revision > target.revision);
    time.set(10.);
    let (mut publish, mut delivered) = (false, false);
    let ok = unsafe {
        exact_images_clock_shown_run_shown_with_delivery(host.raw, &mut publish, &mut delivered)
    };
    assert_eq!(ok, !refused);
    assert!(publish);
    assert_eq!(
        delivered,
        at < 5. || matches!(kind, Timed::Return | Timed::RefusedTimer { retired: false }),
        "{kind:?} at {at} ms"
    );
    let engine = host.session().base.engine().unwrap();
    let turns = engine.turns(before);
    let state = engine
        .engine
        .state(&["count".into(), "copied".into()])
        .unwrap();
    if let Timed::RefusedTimer { retired } = kind {
        assert_eq!(turns[0].verdict, Verdict::CommitRefused);
        assert_eq!(turns.len(), if retired { 1 } else { 2 });
        if !retired {
            assert_eq!(turns[1].verdict, Verdict::Accepted);
        }
        assert_eq!(state, ["0", if retired { "-1" } else { "0" }]);
    } else if at < 5. {
        assert_eq!(state, ["0", "0"], "{kind:?} at {at} ms");
        assert_eq!(turns.len(), 1);
        let arrival = turns[0].arrival.unwrap();
        assert_eq!((arrival.ms(), arrival.observed_ms()), (at, Some(10.)));
    } else if matches!(kind, Timed::Return) {
        assert_eq!(state, ["1", "1"]);
        assert_eq!(turns.len(), 2);
        assert!(matches!(turns[0].cause, Cause::ClockFired(_)));
        assert!(matches!(turns[1].cause, Cause::Event(Event::Submit { .. })));
        let arrival = turns[1].arrival.unwrap();
        assert_eq!((arrival.ms(), arrival.observed_ms()), (at, Some(10.)));
    } else {
        assert_eq!(state, ["1", "-1"], "{kind:?} at {at} ms");
        assert_eq!(turns.len(), 1);
        assert!(matches!(turns[0].cause, Cause::ClockFired(_)));
    }
    assert!(!host.run_posted());
}

#[test]
fn a_retired_image_does_not_need_a_queue_slot() {
    let source = LOADS.replace(
        "\"symbol:star\"",
        "(count == 0 ? \"symbol:star\" : \"symbol:heart\")",
    );
    for (full, published) in [(true, false), (false, false), (true, true), (false, true)] {
        let mut host = Host::new(&source);
        let shown = host.publish(0);
        let star = host.target("star");
        let tick = host.target("tick");
        let mut queued = false;
        assert!(unsafe { exact_images_press(host.raw, &tick, &shown, &mut queued) } && queued);
        assert!(host.run_posted());
        let publication = published.then(|| host.take());
        let flight = publication.map_or(shown, |(flight, _)| flight);
        let fresh = host.target("tick");
        let slots = if full { 16 } else { 0 };
        for _ in 0..slots {
            assert!(
                unsafe { exact_images_press(host.raw, &fresh, &flight, &mut queued) } && queued
            );
        }
        for kind in [NativeEvent::Load, NativeEvent::ImageError] {
            assert!(!host.queue_native(shown, star, kind));
        }
        if let Some((_, ack)) = publication {
            assert!(unsafe { exact_images_acknowledge(host.raw, &ack) });
        }
        for _ in 0..slots {
            assert!(host.run_posted());
        }
        assert!(!host.run_posted());
    }
}

#[test]
fn recovery_rejects_image_results_without_the_issuing_source() {
    let source = LOADS.replace(
        "\"symbol:star\"",
        "(count == 0 ? \"symbol:star\" : \"symbol:heart\")",
    );
    let mut host = Host::new(&source);
    let shown = host.publish(0);
    let star = host.target("star");
    let tick = host.target("tick");
    let mut queued = false;
    assert!(unsafe { exact_images_press(host.raw, &tick, &shown, &mut queued) } && queued);
    host.run(true, Event::Press { node: tick.node }, "/");
    let (_, refused) = host.take();
    assert!(unsafe { exact_images_refuse(host.raw, &refused) });
    let (next, recovery) = host.take();
    let heart = host.target("star");
    assert_eq!((star.node, star.generation), (heart.node, heart.generation));
    assert!(!host.queue_native(shown, star, NativeEvent::Load));
    assert!(unsafe { exact_images_acknowledge(host.raw, &recovery) });
    let load = host.post_load(next, heart);
    host.run(true, load, "/");
    assert!(!host.run_posted());
    let engine = &host.session().base.engine().unwrap().engine;
    assert_eq!(engine.state(&["loads".into()]).unwrap(), ["1"]);
}

#[test]
fn a_stale_image_generation_needs_no_queue_slot() {
    let mut host = Host::new(LOADS);
    let shown = host.publish(0);
    let mut stale = host.target("star");
    stale.generation += 1;
    host.post_unknown(shown, stale);
    assert!(!host.queue_native(shown, stale, NativeEvent::Load));
    assert!(host.session().pending.is_empty());
    assert_eq!(
        host.session().base.error_output(),
        b"unknown native event; regenerate the scene table"
    );
    let engine = &host.session().base.engine().unwrap().engine;
    assert_eq!(engine.state(&["loads".into()]).unwrap(), ["0"]);
}

fn field_host() -> Host {
    editable_field("draft = value")
}

fn editable_field(edit: &str) -> Host {
    let plan = contract::compile(
        &r#"component App:
  state count = 0
  state draft = ""
  state submitted = 0
  state copied = ""
  state revealed = false
  action reveal:
    revealed = true
  action tick:
    count = count + 1
  action edit(value: string):
    draft = value
  action send:
    submitted = submitted + 1
    copied = draft
  view:
    column:
      image "symbol:star"
      input type=(revealed ? "text" : "password") value=draft input=edit submit=send testId="field" aria-label="Field"
      button "Reveal" press=reveal testId="reveal"
      button "Tick" press=tick testId="tick"
      text `${count}`
"#.replace("draft = value", edit),
    )
    .unwrap()
    .encode();
    let session = ImageSession::build::<true>(7, || {
        let mut engine =
            exact_apple_session::core_engine(&plan, 7, Box::new(Fixed), DEFAULT_VIEWPORT)?;
        engine.install_field_policy();
        engine.install_field_submit();
        Ok(engine)
    })
    .unwrap();
    Host {
        raw: session.into_raw(),
        shown: snapshot::Held::default(),
    }
}

#[test]
fn a_retired_secure_target_cannot_post_an_ordinary_edit_after_reveal() {
    let mut host = field_host();
    let shown = host.publish(0);
    let old = host.target("field");
    let reveal = host.target("reveal");
    let mut queued = false;
    assert!(unsafe { exact_images_press(host.raw, &reveal, &shown, &mut queued) } && queued);
    assert!(host.run_posted());
    let mut shown = host.publish(0);
    for _ in 0..2 {
        assert!(!Input::Text.post(host.raw, old, shown));
        let tick = host.target("tick");
        assert!(unsafe { exact_images_press(host.raw, &tick, &shown, &mut queued) } && queued);
        assert!(host.run_posted());
        shown = host.publish(0);
    }
    let current = host.target("field");
    assert_eq!(
        (current.node, current.generation),
        (old.node, old.generation)
    );
    assert!(Input::Text.post(host.raw, current, shown));
    host.run(true, Input::Text.event(current), "/");
}

#[test]
fn captured_field_privacy_survives_reveal_and_a_later_acknowledgement() {
    for captured in [false, true] {
        let mut host = field_host();
        let shown = host.publish(0);
        let reveal = host.target("reveal");
        let mut queued = false;
        assert!(unsafe { exact_images_press(host.raw, &reveal, &shown, &mut queued) } && queued);
        host.run(true, Event::Press { node: reveal.node }, "/");
        let shown = host.publish(0);
        let field = host.target("field");
        let tick = host.target("tick");
        assert!(unsafe { exact_images_press(host.raw, &tick, &shown, &mut queued) } && queued);
        let text = b"new";
        assert!(
            unsafe {
                crate::entries::exact_images_clock_shown_text_with_capture(
                    host.raw,
                    &field,
                    &shown,
                    text.as_ptr(),
                    text.len(),
                    captured,
                    &mut queued,
                )
            } && queued
        );
        host.run(true, Event::Press { node: tick.node }, "/");
        host.publish(0);
        assert!(host.target("field").revision > field.revision);
        let cause = if captured {
            Event::Shown {
                revision: field.revision,
                generation: field.generation,
                input: Box::new(Event::Text {
                    node: field.node,
                    text: String::new(),
                }),
            }
        } else {
            Input::Text.event(field)
        };
        host.run(true, cause, "/");
        assert!(!host.run_posted());
        let engine = &host.session().base.engine().unwrap().engine;
        assert_eq!(engine.state(&["draft".into()]).unwrap(), ["\"new\""]);
        let writes = &engine.latest_turn().unwrap().writes;
        assert_eq!(writes.len(), 1);
        assert_eq!(
            writes[0].value,
            if captured { "\"•••\"" } else { "\"new\"" }
        );
        let current = host.target("field");
        assert!(
            unsafe { exact_images_clock_shown_submit(host.raw, &current, &shown, &mut queued) }
                && queued
        );
        assert!(host.run_posted());
        let engine = &host.session().base.engine().unwrap().engine;
        assert_eq!(engine.state(&["copied".into()]).unwrap(), ["\"new\""]);
        let writes = &engine.latest_turn().unwrap().writes;
        assert_eq!(writes.iter().any(|w| w.value.contains("new")), !captured);
    }
}

#[test]
fn queued_field_edits_and_return_survive_an_unrelated_image_publication() {
    let mut host = field_host();
    let shown = host.publish(0);
    let tick = host.target("tick");
    let field = host.target("field");
    let mut queued = false;
    assert!(unsafe { exact_images_press(host.raw, &tick, &shown, &mut queued) } && queued);
    assert!(Input::Text.post(host.raw, field, shown));
    assert!(
        unsafe { exact_images_clock_shown_submit(host.raw, &field, &shown, &mut queued) } && queued
    );
    host.run(true, Event::Press { node: tick.node }, "/");
    host.publish(0);
    assert!(host.target("field").revision > field.revision);
    assert!(host.run_posted());
    let engine = &host.session().base.engine().unwrap().engine;
    assert_eq!(engine.latest_turn().unwrap().writes[0].value, "\"•••\"");
    assert!(host.run_posted());
    assert!(!host.run_posted());
    let engine = &host.session().base.engine().unwrap().engine;
    assert_eq!(
        engine.state(&["draft".into(), "submitted".into()]).unwrap(),
        ["\"new\"", "1"]
    );
}

#[test]
fn rejecting_the_proposed_public_value_keeps_the_revealed_draft_private() {
    let mut host = editable_field(
        "draft = (value == \"public\" ? draft : value)\n    revealed = true\n    count = count + 1",
    );
    let mut queued = false;
    for (text, secure) in [(b"sample", true), (b"public", false)] {
        let shown = host.publish(0);
        let field = host.target("field");
        assert_eq!(host.session().images.producer.secure_field(field), secure);
        assert!(
            unsafe {
                crate::entries::exact_images_clock_shown_text_with_capture(
                    host.raw,
                    &field,
                    &shown,
                    text.as_ptr(),
                    text.len(),
                    secure,
                    &mut queued,
                )
            } && queued
        );
        assert!(host.run_posted());
    }
    let shown = host.publish(0);
    let field = host.target("field");
    assert!(
        unsafe { exact_images_clock_shown_submit(host.raw, &field, &shown, &mut queued) } && queued
    );
    assert!(host.run_posted());
    let engine = &host.session().base.engine().unwrap().engine;
    assert_eq!(
        engine.state(&["count".into(), "copied".into()]).unwrap(),
        ["2", "\"sample\""]
    );
    assert!(engine
        .latest_turn()
        .unwrap()
        .writes
        .iter()
        .all(|w| !w.value.contains("sample")));
}

#[test]
fn a_drained_image_callback_cannot_consume_the_next_press() {
    let mut host = Host::new(ROUTED_IMAGE);
    let shown = host.publish(1);
    let target = host.target("refresh");
    let post = |raw| {
        let mut queued = false;
        assert!(unsafe { exact_images_press(raw, &target, &shown, &mut queued) } && queued);
    };
    post(host.raw);
    assert!(unsafe { exact_images_clock_shown_has_posted_run(host.raw, 1) });
    host.session().drain::<0>(&mut false).unwrap();
    post(host.raw);
    assert!(!unsafe { exact_images_clock_shown_has_posted_run(host.raw, 2) });
    assert!(unsafe { exact_images_clock_shown_has_posted_run(host.raw, 1) });
    assert!(host.run_posted());
    assert!(!unsafe { exact_images_clock_shown_has_posted_run(host.raw, 1) });
    let engine = &host.session().base.engine().unwrap().engine;
    assert_eq!(engine.state(&["label".into()]).unwrap(), ["2"]);
}
