use super::*;

fn members(size: usize) -> Live {
    Live {
        stale: size,
        order: Rc::new((0..size).collect()),
        positions: Rc::new((0..size).map(Positions::One).collect()),
        by_id: (0..size)
            .map(|_| {
                Some(Rc::new(Member {
                    asked: Asked::default(),
                    value: Value::Number(0.),
                    failure: None,
                    #[cfg(any(exact_data_actor, not(exact_core_product)))]
                    stream: None,
                    #[cfg(any(exact_data_actor, not(exact_core_product)))]
                    lossless: false,
                }))
            })
            .collect(),
        ..Live::default()
    }
}

#[test]
fn only_pending_calls_in_large_families_retain_blocks() {
    let mut writes = Writes::<1>::default();
    let mut out = String::new();
    let answer = |writes: &mut Writes<1>, live: &mut Live, id, value, pending| {
        let mut reply = Land::new(live);
        reply.add(live, id, value, 0);
        reply.pending = pending;
        writes.install(1, live, Box::new(reply));
    };
    let success = || Ok(Value::Number(1.));
    for (size, pending) in [(1, 0), (16, 15), (17, 0)] {
        let mut live = members(size);
        answer(&mut writes, &mut live, 0, success(), pending);
        assert!(writes.call_write(1, &live, &mut out));
        assert!(writes.0[0].is_empty());
        assert_eq!(out, format!("[1{}]", ",0".repeat(size - 1)));
    }

    let mut live = members(17);
    answer(&mut writes, &mut live, 0, success(), 16);
    assert!(writes.call_write(1, &live, &mut out));
    assert_eq!(writes.0[0][&1].len(), 2);
    let edit = Edit {
        live: members(17),
        issue: vec![],
        cancel: vec![],
    };
    writes.install(1, &mut live, Box::new(edit));
    assert!(writes.0[0].is_empty(), "edit");

    answer(&mut writes, &mut live, 0, success(), 16);
    assert!(writes.call_write(1, &live, &mut out));
    assert_eq!(writes.0[0][&1].len(), 2);
    answer(&mut writes, &mut live, 1, Err(Failure::unspecified()), 15);
    assert!(writes.0[0].is_empty(), "failure");
    assert!(!writes.call_write(1, &live, &mut out));

    for id in 1..17 {
        answer(&mut writes, &mut live, id, success(), 16 - id);
        assert!(writes.call_write(1, &live, &mut out));
        assert_eq!(writes.0[0].is_empty(), id == 16, "reply {id}");
    }
    assert_eq!(out, "[1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1]");
}

#[test]
fn one_member_delivery_touches_only_its_record() {
    for size in [8, 10_000] {
        for fail in [false, true] {
            for eager in [false, true] {
                let mut live = members(size);
                let mut reply = Land::new(&live);
                let value = if fail {
                    Err(Failure::unspecified())
                } else {
                    Ok(Value::Number(42.))
                };
                reply.add(&live, size / 2, value, 0);
                if eager {
                    let _ = reply.aggregate(&live);
                }
                Writes::<0>::default().install(0, &mut live, Box::new(reply));
                let touched = live.visited.borrow().len();
                assert_eq!(
                    (touched, live.writes.get()),
                    (if eager { size } else { 1 }, 1)
                );
                assert_eq!(live.failed(), fail);
                println!(
                    "{size} members, failure={fail}, eager={eager}, {touched} records touched, {} updated",
                    live.writes.get()
                );
            }
        }
    }
}

/// The next number an open iterator expects is state, even when its values repeat.
#[cfg(any(exact_data_actor, not(exact_core_product)))]
#[test]
fn an_open_iterator_and_its_count_are_part_of_the_encoded_state() {
    use exact_core::door::{CapabilityClass, CapabilityRecord, OwnerKind, ScopeId};
    let cap = Capability {
        ticket: 0,
        record: CapabilityRecord {
            session_id: 1,
            ticket_slot: 0,
            ticket_gen: 0,
            owner_kind: OwnerKind::Ui,
            scope_id: ScopeId::UiGeneration(0),
            class: CapabilityClass::Resource,
            expected_seq: None,
        },
    };
    let encoded = |live: &Live| {
        let mut out = Vec::new();
        live.canonical_encode(false, &mut BTreeMap::new(), &mut out);
        out
    };
    let mut live = members(2);
    live.member_mut(1).asked.active = Some(cap);
    live.pending = 1;
    let mut states = vec![encoded(&live)];
    let mut every = live.clone();
    assert!(every.open_stream(1, cap, true) && every.is_lossless(1, cap));
    states.push(encoded(&every));
    every.end_stream(1, cap);
    assert!(!every.is_lossless(1, cap));
    assert!(live.open_stream(1, cap, false) && !live.is_lossless(1, cap));
    states.push(encoded(&live));
    for _ in 0..2 {
        let mut land = Land::new(&live);
        land.add(&live, 1, Ok(Value::Number(0.)), 0);
        live.install_reply(land);
        states.push(encoded(&live));
    }
    assert_eq!(live.stream(1, cap), Some(2));
    live.end_stream(1, cap);
    states.push(encoded(&live));
    for (index, state) in states.iter().enumerate() {
        assert!(!states[..index].contains(state), "state {index}");
    }
}
