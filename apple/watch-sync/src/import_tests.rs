//! `import`'s decisions, searched over every order of snapshots, selections and
//! failures that a small world allows, and named cases for single orderings.
//!
//! The world is three phones, two revisions each, two selectable names, and a
//! failure after any step. The search visits every store those reach, and one
//! of each group that differs only in which phone is which.
use super::import::*;
use std::collections::{HashMap, HashSet, VecDeque};

const NAMES: [&str; 2] = ["x", "y"];
const SENDERS: [&str; 3] = ["a", "b", "c"];

/// A snapshot a phone sealed. `carries` is a bit per name in `NAMES`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Snapshot {
    sender: usize,
    revision: u64,
    carries: u8,
}

/// The watch's store, and what the search knows about it that the store does not.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct World {
    meta: Meta,
    /// Each stored name, and the snapshot whose value it holds.
    values: [Option<Snapshot>; NAMES.len()],
    /// The snapshot the record stands for.
    source: Option<Snapshot>,
    /// The highest revision of each phone that began an import, or 0 once the
    /// phone is retired and the record refuses it at any revision.
    begun: [u64; SENDERS.len()],
    generation: u64,
}

fn selection(mask: u8) -> Vec<String> {
    NAMES
        .iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .map(|(_, n)| (*n).to_owned())
        .collect()
}

fn incoming(snapshot: Snapshot, policy: u8) -> Incoming {
    Incoming {
        sender: SENDERS[snapshot.sender].into(),
        revision: snapshot.revision,
        names: selection(snapshot.carries & policy),
    }
}

fn name(n: &str) -> usize {
    NAMES.iter().position(|k| *k == n).expect("a known name")
}

/// Stop after any step to simulate an interruption.
fn perform(world: &mut World, step: &Step, snapshot: Option<Snapshot>) {
    match step {
        Step::Abandon(abandoned) => world.meta.abandoned = abandoned.clone(),
        Step::Journal(journal) => {
            if let Some(new) = snapshot {
                let begun = &mut world.begun[new.sender];
                assert!(
                    *begun <= new.revision,
                    "{new:?} began after revision {begun}: {:?}",
                    world.meta
                );
                *begun = new.revision;
            }
            world.meta.journal = Some(journal.clone());
        }
        Step::Invalidate => {}
        Step::Write(n) => {
            world.values[name(n)] = Some(snapshot.expect("a write has a snapshot"));
        }
        Step::Delete(n) => {
            world.values[name(n)] = None;
        }
        Step::Record(record) => {
            if let (Some(old), Some(new)) = (&world.meta.received, snapshot) {
                assert!(
                    !old.retired.contains(&record.sender),
                    "a retired phone's snapshot was imported: {world:?}"
                );
                if old.sender == record.sender {
                    assert!(
                        old.revision <= new.revision,
                        "an older revision replaced a newer one: {world:?} {new:?}"
                    );
                }
            }
            assert!(record.retired.len() <= RETIRED);
            for (sender, begun) in SENDERS.iter().zip(&mut world.begun) {
                if record.retired.iter().any(|r| r == sender) {
                    *begun = 0;
                }
            }
            world.meta.received = Some(record.clone());
            world.source = snapshot.or(world.source);
        }
        Step::Generation => world.generation += 1,
        Step::Clear => world.meta.journal = None,
    }
}

/// A store with no journal holds exactly one import: each name the record
/// lists has that snapshot's value, and no other name is stored.
fn assert_whole(world: &World) {
    if world.meta.journal.is_some() {
        return;
    }
    let listed = world
        .meta
        .received
        .as_ref()
        .map(|r| r.names.as_slice())
        .unwrap_or_default();
    for n in NAMES {
        let held = world.values[name(n)];
        if listed.iter().any(|l| l == n) {
            assert_eq!(held, world.source, "{n} is not its record's: {world:?}");
        } else {
            assert_eq!(held, None, "{n} outlived its record: {world:?}");
        }
    }
}

/// The steps keep the order readers in other processes rely on.
fn assert_ordered(steps: &[Step]) {
    let steps = match steps {
        [Step::Abandon(_), rest @ ..] => rest,
        _ => steps,
    };
    let [Step::Journal(_), Step::Invalidate, changes @ .., Step::Generation, Step::Invalidate, Step::Clear] =
        steps
    else {
        panic!("unordered import: {steps:?}");
    };
    let values = match changes {
        [values @ .., Step::Record(_)] => values,
        _ => changes,
    };
    assert!(
        values
            .iter()
            .all(|s| matches!(s, Step::Write(_) | Step::Delete(_))),
        "{steps:?}"
    );
}

#[derive(Clone, Copy, Debug)]
enum Move {
    /// The watch app applies `snapshot` under its binary's selection.
    Apply { snapshot: Snapshot, policy: u8 },
    /// A binary with this selection retires what it no longer selects.
    Retire { policy: u8 },
}

fn moves() -> Vec<Move> {
    let mut moves = Vec::new();
    // A snapshot that carries only `x` is the same move under either selection.
    for (policy, carries) in [(0b01, 0b11), (0b11, 0b01), (0b11, 0b11)] {
        for sender in 0..SENDERS.len() {
            for revision in 1..=2 {
                let snapshot = Snapshot {
                    sender,
                    revision,
                    carries,
                };
                moves.push(Move::Apply { snapshot, policy });
            }
        }
    }
    moves.extend([0b00, 0b01, 0b11].map(|policy| Move::Retire { policy }));
    moves
}

fn decision(world: &World, m: Move) -> (Decision, Option<Snapshot>) {
    match m {
        Move::Apply { snapshot, policy } => {
            let incoming = incoming(snapshot, policy);
            let decision = decide(&world.meta, &incoming);
            // An unfinished import is never answered as up to date.
            if world.meta.journal.is_some() {
                assert_ne!(decision, Decision::Current, "{world:?} {m:?}");
            }
            (decision, Some(snapshot))
        }
        Move::Retire { policy } => (retire(&world.meta, &selection(policy)), None),
    }
}

/// Only the metadata decides which moves import, so stores with the same
/// metadata can share the plan. Each still runs every step on its own values.
fn imports(world: &World, moves: &[Move]) -> Vec<(Move, Vec<Step>, Option<Snapshot>)> {
    let mut plans = Vec::new();
    for &m in moves {
        let (decision, snapshot) = decision(world, m);
        if let Decision::Import(steps) = decision {
            assert_ordered(&steps);
            plans.push((m, steps, snapshot));
        }
    }
    plans
}

/// The same store with its phones renamed in the order the metadata mentions
/// them. Decisions only compare phones for equality, so stores that differ in
/// those names decide alike. The order of abandoned imports matters only past
/// `RETIRED`, which this world cannot reach, and one that the record already
/// refuses changes no decision.
fn canonical(world: &World) -> World {
    fn index(sender: &str) -> usize {
        SENDERS.iter().position(|s| *s == sender).unwrap()
    }
    let mut world = world.clone();
    let World { meta, .. } = &mut world;
    if let Some(r) = &meta.received {
        meta.abandoned.retain(|s| {
            !r.retired.contains(&s.sender) && (s.sender != r.sender || s.revision > r.revision)
        });
    }
    let accepted = meta
        .received
        .iter()
        .flat_map(|r| [&r.sender].into_iter().chain(&r.retired));
    let pending = meta.journal.iter().filter_map(|j| j.sender.as_ref());
    let mut order: Vec<usize> = Vec::new();
    for sender in accepted.chain(pending) {
        if !order.contains(&index(sender)) {
            order.push(index(sender));
        }
    }
    meta.abandoned.sort_by_key(|s| {
        (
            s.revision,
            order
                .iter()
                .position(|o| *o == index(&s.sender))
                .unwrap_or(SENDERS.len()),
        )
    });
    for sender in meta
        .abandoned
        .iter()
        .map(|s| index(&s.sender))
        .chain(0..SENDERS.len())
    {
        if !order.contains(&sender) {
            order.push(sender);
        }
    }
    if order.is_sorted() {
        return world;
    }
    let renamed = |sender: usize| order.iter().position(|o| *o == sender).unwrap();
    let received = meta
        .received
        .iter_mut()
        .flat_map(|r| [&mut r.sender].into_iter().chain(&mut r.retired));
    let pending = meta.journal.iter_mut().filter_map(|j| j.sender.as_mut());
    let abandoned = meta.abandoned.iter_mut().map(|s| &mut s.sender);
    for sender in received.chain(pending).chain(abandoned) {
        *sender = SENDERS[renamed(index(sender))].into();
    }
    for held in world.values.iter_mut().chain([&mut world.source]).flatten() {
        held.sender = renamed(held.sender);
    }
    world.begun = std::array::from_fn(|i| world.begun[order[i]]);
    world
}

#[test]
fn every_reachable_store_is_one_import_or_refuses_readers() {
    let mut seen = HashSet::from([World::default()]);
    let mut queue = VecDeque::from([World::default()]);
    let moves = moves();
    let mut plans = HashMap::new();
    while let Some(world) = queue.pop_front() {
        assert_whole(&world);
        let imports = plans.entry(world.meta.clone()).or_insert_with(|| {
            recovers(&world);
            imports(&world, &moves)
        });
        for (m, steps, snapshot) in imports.iter() {
            let mut next = world.clone();
            for step in steps {
                // The timeline tests the generation. These steps leave the
                // same store for every subsequent decision.
                if matches!(step, Step::Generation | Step::Invalidate) {
                    continue;
                }
                perform(&mut next, step, *snapshot);
                let reached = canonical(&next);
                if !seen.contains(&reached) {
                    seen.insert(reached.clone());
                    queue.push_back(reached);
                }
            }
            assert!(next.meta.journal.is_none());
            if let Move::Apply { snapshot, policy } = *m {
                for (i, held) in next.values.iter().enumerate() {
                    if snapshot.carries & policy & (1 << i) != 0 {
                        assert_eq!(*held, Some(snapshot));
                    }
                }
            }
        }
    }
    assert_eq!(seen.len(), 26_202);
}

/// An unfinished import is finished, in one application, by the snapshot that
/// began it and by the newest snapshot that the accepted phone began.
fn recovers(world: &World) {
    let Some(journal) = &world.meta.journal else {
        return;
    };
    let accepted = world.meta.received.as_ref().map(|r| &r.sender);
    for finisher in journal.sender.iter().chain(accepted) {
        let sender = SENDERS.iter().position(|s| s == finisher).unwrap();
        let revision = world.begun[sender];
        for policy in [0b01, 0b11] {
            let snapshot = Snapshot {
                sender,
                revision,
                carries: 0b11,
            };
            let (decision, _) = decision(world, Move::Apply { snapshot, policy });
            assert!(
                matches!(decision, Decision::Import(_)),
                "{snapshot:?} cannot finish {world:?}"
            );
        }
    }
}

/// The timeline of one or more moves: the store before each step and after the last.
fn timeline(world: &World, plan: &[(Move, Option<usize>)]) -> Vec<World> {
    let mut states = vec![world.clone()];
    let mut next = world.clone();
    for (m, stop) in plan {
        let (decision, snapshot) = decision(&next, *m);
        let Decision::Import(steps) = decision else {
            continue;
        };
        for step in steps.iter().take(stop.unwrap_or(steps.len())) {
            perform(&mut next, step, snapshot);
            states.push(next.clone());
        }
    }
    states
}

fn mark(world: &World) -> Mark {
    Mark {
        journal: world.meta.journal.is_some(),
        generation: world.generation,
    }
}

/// A reader in another process marks, reads `x`, reads `y`, and marks again,
/// with any step of an import between any two of those. A read it accepts is
/// one finished import's.
#[test]
fn a_read_an_import_overlaps_is_never_accepted() {
    let a = Snapshot {
        sender: 0,
        revision: 1,
        carries: 0b11,
    };
    let b = Snapshot {
        sender: 1,
        revision: 1,
        carries: 0b11,
    };
    let apply = |snapshot| Move::Apply {
        snapshot,
        policy: 0b11,
    };
    let start = timeline(&World::default(), &[(apply(a), None)])
        .pop()
        .unwrap();
    let mut accepted = 0;
    for first_stop in (0..8).map(Some).chain([None]) {
        // One import, then another: the reader may span both, or a failed
        // import and the retry that finishes it.
        let states = timeline(
            &start,
            &[
                (apply(b), first_stop),
                (apply(b), None),
                (apply(Snapshot { revision: 2, ..b }), None),
            ],
        );
        let last = states.len() - 1;
        for begin in 0..=last {
            for x in begin..=last {
                for y in x..=last {
                    for end in y..=last {
                        if !coherent(Some(&mark(&states[begin])), Some(&mark(&states[end]))) {
                            continue;
                        }
                        accepted += 1;
                        let read = (states[x].values[0], states[y].values[1]);
                        assert_eq!(read.0, read.1, "a mixed read: {begin} {x} {y} {end}");
                        assert_eq!(read.0, states[begin].values[0]);
                        assert_whole(&states[begin]);
                    }
                }
            }
        }
    }
    assert!(accepted > 0, "no read was ever accepted");
    // A mark that cannot be read accepts nothing.
    let whole = mark(&start);
    assert!(!coherent(None, Some(&whole)) && !coherent(Some(&whole), None));
}

fn record(sender: &str, revision: u64, names: &[&str]) -> Record {
    Record {
        sender: sender.into(),
        revision,
        names: names.iter().map(|n| (*n).to_owned()).collect(),
        retired: Vec::new(),
    }
}

fn snapshot(sender: &str, revision: u64, names: &[&str]) -> Incoming {
    Incoming {
        sender: sender.into(),
        revision,
        names: names.iter().map(|n| (*n).to_owned()).collect(),
    }
}

fn deletes(decision: &Decision) -> Vec<&str> {
    let Decision::Import(steps) = decision else {
        panic!("{decision:?} is not an import");
    };
    steps
        .iter()
        .filter_map(|s| match s {
            Step::Delete(n) => Some(n.as_str()),
            _ => None,
        })
        .collect()
}

/// A binary that selects less imports the retained context's remaining names,
/// and deletes the replica it no longer selects only as part of that accepted
/// import.
#[test]
fn a_narrower_selection_deletes_replicas_only_inside_an_accepted_import() {
    let meta = Meta {
        received: Some(record("phone", 1, &["x", "y"])),
        journal: None,
        ..Meta::default()
    };
    // The retained context still carries both; this binary selects `x`.
    let decision = decide(&meta, &snapshot("phone", 1, &["x"]));
    assert_eq!(deletes(&decision), ["y"]);
    let Decision::Import(steps) = &decision else {
        unreachable!()
    };
    assert!(matches!(steps[0], Step::Journal(_)));
    assert!(steps.contains(&Step::Record(record("phone", 1, &["x"]))));
}

/// A context already accepted holds a name the old binary did not select. The
/// binary that selects it imports that revision again; the same selection does
/// not.
#[test]
fn a_wider_selection_imports_the_accepted_revision_again() {
    let meta = Meta {
        received: Some(record("phone", 10, &["x"])),
        journal: None,
        ..Meta::default()
    };
    assert_eq!(
        decide(&meta, &snapshot("phone", 10, &["x"])),
        Decision::Current
    );
    let decision = decide(&meta, &snapshot("phone", 10, &["x", "y"]));
    let Decision::Import(steps) = decision else {
        panic!("the added name was skipped");
    };
    assert!(steps.contains(&Step::Write("y".into())));
    assert!(steps.contains(&Step::Record(record("phone", 10, &["x", "y"]))));
    // An older revision is refused whatever it carries.
    assert_eq!(
        decide(&meta, &snapshot("phone", 9, &["x", "y"])),
        Decision::Current
    );
}

/// The journal of phone B's failed import is finished by the accepted phone
/// A's retained context, and nothing answers "up to date" until then.
#[test]
fn the_accepted_phone_finishes_a_replacement_phones_failed_import() {
    let meta = Meta {
        received: Some(record("a", 1, &["x", "y"])),
        journal: Some(Journal {
            sender: Some("b".into()),
            revision: 2,
            names: vec!["x".into(), "y".into()],
        }),
        ..Meta::default()
    };
    let decision = decide(&meta, &snapshot("a", 1, &["x", "y"]));
    let Decision::Import(steps) = &decision else {
        panic!("phone A's context was acknowledged without finishing the import");
    };
    assert!(steps.contains(&Step::Record(record("a", 1, &["x", "y"]))));
    assert_eq!(steps.last(), Some(&Step::Clear));
    // B's older context cannot finish B's newer journal, and is not dropped as done.
    assert_eq!(
        decide(&meta, &snapshot("b", 1, &["x", "y"])),
        Decision::Blocked
    );
    // B's own retained context finishes it and retires A.
    let Decision::Import(steps) = decide(&meta, &snapshot("b", 2, &["x", "y"])) else {
        panic!("phone B's retained context must finish its import");
    };
    assert!(steps
        .iter()
        .any(|s| matches!(s, Step::Record(r) if r.sender == "b" && r.retired == ["a".to_owned()])));
    // A retired phone is refused, but not acknowledged, while a journal stands.
    let mut retired = meta.clone();
    retired.received.as_mut().unwrap().retired = vec!["old".into()];
    assert_eq!(
        decide(&retired, &snapshot("old", 9, &["x"])),
        Decision::Blocked
    );
    retired.journal = None;
    assert_eq!(
        decide(&retired, &snapshot("old", 9, &["x"])),
        Decision::Current
    );
}

/// A new phone is always imported, and the oldest retired identity is
/// forgotten to make room.
#[test]
fn a_phone_past_the_retired_bound_is_imported() {
    let mut meta = Meta::default();
    for n in 0..RETIRED + 8 {
        let decision = decide(&meta, &snapshot(&format!("phone-{n}"), 1, &["x"]));
        let Decision::Import(steps) = decision else {
            panic!("phone {n} was refused");
        };
        for step in steps {
            match step {
                Step::Record(record) => meta.received = Some(record),
                Step::Abandon(_)
                | Step::Journal(_)
                | Step::Invalidate
                | Step::Write(_)
                | Step::Delete(_)
                | Step::Generation
                | Step::Clear => {}
            }
        }
    }
    let record = meta.received.as_ref().unwrap();
    assert_eq!(record.retired.len(), RETIRED);
    assert_eq!(record.retired[0], "phone-7");
    assert_eq!(record.sender, format!("phone-{}", RETIRED + 7));
    // One still remembered stays refused.
    assert_eq!(
        decide(&meta, &snapshot("phone-38", 2, &["x"])),
        Decision::Current
    );
}

/// Caches expire before the first value changes and again before the journal
/// clears, for an import and for a retirement.
#[test]
fn caches_expire_before_values_change_and_before_the_journal_clears() {
    let meta = Meta {
        received: Some(record("phone", 1, &["x", "y"])),
        journal: None,
        ..Meta::default()
    };
    let Decision::Import(import) = decide(&meta, &snapshot("phone", 2, &["x"])) else {
        panic!("a newer revision is imported");
    };
    let Decision::Import(retirement) = retire(&meta, &[]) else {
        panic!("a binary that selects nothing retires its replicas");
    };
    assert_eq!(deletes(&Decision::Import(retirement.clone())), ["x", "y"]);
    for steps in [import, retirement] {
        assert_ordered(&steps);
        assert_eq!(steps[1], Step::Invalidate, "{steps:?}");
        assert_eq!(
            &steps[steps.len() - 3..],
            [Step::Generation, Step::Invalidate, Step::Clear]
        );
    }
    assert_eq!(retire(&Meta::default(), &[]), Decision::Current);
}

/// The phone's revisions, over every order of snapshot, reserve, hand-over,
/// refusal and process death, three sends deep. A revision is spent only on a
/// snapshot that was handed to the transport, or whose process died before it
/// could say; and no revision ever numbers two hand-overs.
#[test]
fn a_revision_is_never_spent_on_a_refused_send_or_handed_over_twice() {
    #[derive(Clone, Debug, PartialEq, Eq, Hash)]
    struct Phone {
        sent: Option<Sent>,
        /// The snapshot this process holds: its candidate, and whether it is reserved.
        held: Option<(Sent, bool)>,
        handed: Vec<u64>,
        /// Revisions spent by a process that died between reserve and hand-over.
        lost: Vec<u64>,
        sends: u8,
    }
    let start = Phone {
        sent: None,
        held: None,
        handed: Vec::new(),
        lost: Vec::new(),
        sends: 0,
    };
    let mut seen = HashSet::new();
    let mut queue = VecDeque::from([start]);
    while let Some(phone) = queue.pop_front() {
        if !seen.insert(phone.clone()) {
            continue;
        }
        let spent = phone.sent.as_ref().map_or(0, |s| s.revision);
        let mut accounted: Vec<u64> = phone.handed.iter().chain(&phone.lost).copied().collect();
        if let Some((held, true)) = &phone.held {
            accounted.push(held.revision);
        }
        accounted.sort();
        assert_eq!(
            accounted,
            (1..=spent).collect::<Vec<_>>(),
            "a revision was spent without leaving, or left twice: {phone:?}"
        );
        match &phone.held {
            None if phone.sends < 3 => {
                let next = candidate(phone.sent.as_ref(), "phone").unwrap();
                queue.push_back(Phone {
                    held: Some((next, false)),
                    sends: phone.sends + 1,
                    ..phone.clone()
                });
            }
            None => {}
            Some((held, false)) => {
                // Oversized, or no watch: the snapshot is dropped unspent.
                queue.push_back(Phone {
                    held: None,
                    ..phone.clone()
                });
                let spent = reserve(phone.sent.as_ref(), held).expect("the candidate reserves");
                queue.push_back(Phone {
                    sent: Some(spent),
                    held: Some((held.clone(), true)),
                    ..phone.clone()
                });
            }
            Some((held, true)) => {
                let mut handed = phone.handed.clone();
                handed.push(held.revision);
                queue.push_back(Phone {
                    held: None,
                    handed,
                    ..phone.clone()
                });
                // The transport refused it: the revision comes back.
                queue.push_back(Phone {
                    sent: release(phone.sent.as_ref().unwrap(), held),
                    held: None,
                    ..phone.clone()
                });
                // The process died before the transport answered.
                let mut lost = phone.lost.clone();
                lost.push(held.revision);
                queue.push_back(Phone {
                    held: None,
                    lost,
                    ..phone.clone()
                });
            }
        }
    }
    assert!(seen.len() > 50, "{} states", seen.len());
    // A stale candidate, and a revision that is not the last, change nothing.
    let sent = Sent {
        sender: "phone".into(),
        revision: 4,
    };
    assert_eq!(reserve(Some(&sent), &sent), None);
    let older = Sent {
        revision: 3,
        ..sent.clone()
    };
    let other = Sent {
        sender: "other".into(),
        ..sent.clone()
    };
    assert_eq!(release(&sent, &older), None);
    assert_eq!(release(&sent, &other), None);
    assert_eq!(release(&sent, &sent), Some(older));
}

#[test]
fn a_local_removal_can_finish_offline_after_any_step() {
    let start = World::default();
    let both = Move::Apply {
        snapshot: Snapshot {
            sender: 0,
            revision: 1,
            carries: 0b11,
        },
        policy: 0b11,
    };
    let store = timeline(&start, &[(both, None)]).pop().unwrap();
    let remove = Move::Retire { policy: 0b01 };
    for cut in timeline(&store, &[(remove, None)]) {
        if cut.meta.journal.is_some() {
            // Restoring the grant cannot restore a value already deleted.
            assert_eq!(retire(&cut.meta, &selection(0b11)), Decision::Blocked);
        }
        let end = timeline(&cut, &[(remove, None)]).pop().unwrap();
        assert!(end.meta.journal.is_none(), "still pending after {cut:?}");
        assert_eq!(end.values[0], store.values[0]);
        assert!(end.values[1].is_none());
        assert_whole(&end);
    }
}

#[test]
fn sign_out_can_skip_revisions_and_survives_a_late_delivery() {
    let apply = |revision, carries| Move::Apply {
        snapshot: Snapshot {
            sender: 0,
            revision,
            carries,
        },
        policy: 0b11,
    };
    let states = timeline(&World::default(), &[(apply(1, 0b11), None)]);
    let sign_out = apply(4, 0);
    for cut in timeline(states.last().unwrap(), &[(sign_out, None)]) {
        let end = timeline(&cut, &[(sign_out, None), (apply(3, 0b11), None)])
            .pop()
            .unwrap();
        assert!(end.meta.journal.is_none());
        assert_eq!(end.meta.received, Some(record("a", 4, &[])));
        assert_eq!(end.values, [None, None]);
    }
}

/// Revision 4 begins and stops before it is recorded. Once its journal is gone,
/// revision 3 stays refused and revision 4 can still be imported.
#[test]
fn an_abandoned_import_still_refuses_older_snapshots() {
    let apply = |sender, revision, carries| Move::Apply {
        snapshot: Snapshot {
            sender,
            revision,
            carries,
        },
        policy: 0b11,
    };
    let retire_all = Move::Retire { policy: 0 };
    let first = apply(0, 1, 0b11);
    let cases = [
        // A sign-out, then an empty selection, with and without a record.
        (Some(first), apply(0, 4, 0), retire_all, apply(0, 3, 0b11)),
        (None, apply(0, 4, 0), retire_all, apply(0, 3, 0b11)),
        // A replacement phone, then the accepted phone's retained snapshot.
        (Some(first), apply(1, 4, 0b11), first, apply(1, 3, 0b11)),
    ];
    for (before, newer, end, late) in cases {
        let before: Vec<_> = before.into_iter().map(|m| (m, None)).collect();
        let start = timeline(&World::default(), &before).pop().unwrap();
        // `Step::Journal` and `Step::Invalidate` ran.
        let begun = timeline(&start, &[(newer, Some(2))]).pop().unwrap();
        for cut in timeline(&begun, &[(end, None)]) {
            let whole = timeline(&cut, &[(end, None)]).pop().unwrap();
            assert_eq!(
                decision(&cut, late).0,
                match cut.meta.journal {
                    Some(_) => Decision::Blocked,
                    None => Decision::Current,
                }
            );
            assert!(whole.meta.journal.is_none());
            assert_eq!(decision(&whole, late).0, Decision::Current);
            assert!(matches!(decision(&whole, newer).0, Decision::Import(_)));
        }
    }
}

#[test]
fn abandoned_imports_are_bounded_and_keep_the_latest() {
    let mut meta = Meta::default();
    for n in 0..RETIRED + 8 {
        meta.journal = Some(Journal {
            sender: Some(format!("phone-{n}")),
            revision: 4,
            names: vec!["x".into()],
        });
        let Decision::Import(steps) = retire(&meta, &[]) else {
            panic!("phone {n}'s import was not retired");
        };
        let Step::Abandon(abandoned) = &steps[0] else {
            panic!("phone {n}'s revision was lost: {steps:?}");
        };
        meta.abandoned = abandoned.clone();
        meta.journal = None;
    }
    assert_eq!(meta.abandoned.len(), RETIRED);
    assert_eq!(meta.abandoned[0].sender, "phone-8");
    let saved = abandoned_json(&meta.abandoned);
    assert_eq!(read_abandoned(&saved).unwrap(), meta.abandoned);
    for (field, value) in [
        ("revision", serde_json::json!(0)),
        ("sender", serde_json::json!("phone-9")),
        ("sender", serde_json::Value::Null),
    ] {
        let mut damaged = saved.clone();
        damaged[0][field] = value;
        assert!(read_abandoned(&damaged).is_err(), "{damaged}");
    }
    let mut long = meta.abandoned.clone();
    long.push(Sent {
        sender: "phone-0".into(),
        revision: 1,
    });
    assert!(read_abandoned(&abandoned_json(&long)).is_err());
    assert!(read_abandoned(&serde_json::Value::Null).is_err());
}

#[test]
fn a_name_twice_is_damage_and_is_never_written() {
    let saved = record("phone", 1, &["x", "y"]);
    let mut json = saved.json();
    json["names"] = serde_json::json!(["x", "x"]);
    assert!(Record::read(&json).is_err());
    json["sender"] = serde_json::json!("phone");
    assert!(Journal::read(&json).is_err());
    let Decision::Import(steps) = decide(&Meta::default(), &snapshot("phone", 1, &["y", "x", "y"]))
    else {
        panic!("a first snapshot is imported");
    };
    assert!(steps.contains(&Step::Record(saved)));
}

#[test]
fn damaged_metadata_cannot_reset_a_revision_or_lose_a_removal() {
    let saved = record("phone", u64::MAX, &["x", "y"]);
    let mut json = saved.json();
    assert_eq!(Record::read(&json).unwrap(), saved);
    for field in ["sender", "revision", "names", "retired"] {
        json[field] = serde_json::Value::Null;
        assert!(Record::read(&json).is_err(), "{field}");
        json = saved.json();
    }
    json["names"][1] = serde_json::json!(false);
    assert!(Record::read(&json).is_err());
    json["names"][1] = serde_json::json!("exact.presence.x");
    assert!(Record::read(&json).is_err());
    json = saved.json();
    json["revision"] = serde_json::json!(0);
    assert!(Record::read(&json).is_err());
    json = saved.json();
    for retired in [
        vec!["phone"],
        vec!["old", "old"],
        vec![""],
        vec!["old"; RETIRED + 1],
    ] {
        json["retired"] = serde_json::json!(retired);
        assert!(Record::read(&json).is_err());
    }
    let pending = Journal {
        sender: Some("phone".into()),
        revision: 4,
        names: saved.names,
    };
    let mut json = pending.json();
    assert_eq!(Journal::read(&json).unwrap(), pending);
    json["sender"] = serde_json::Value::Null;
    assert!(Journal::read(&json).is_err());
    let retirement = Journal {
        sender: None,
        revision: 0,
        ..pending
    };
    assert_eq!(Journal::read(&retirement.json()).unwrap(), retirement);
}

#[test]
fn a_phone_needs_an_identity_and_cannot_wrap_its_counter() {
    assert_eq!(candidate(None, ""), None);
    assert_eq!(candidate(None, &"x".repeat(65)), None);
    let mut sent = Sent {
        sender: "a".into(),
        revision: u64::MAX,
    };
    assert_eq!(Sent::read(&sent.json()).unwrap(), sent);
    assert_eq!(candidate(Some(&sent), "b"), None);
    sent.revision = 0;
    assert_eq!(Sent::read(&sent.json()).unwrap(), sent);
    assert_eq!(
        candidate(Some(&sent), "b").unwrap(),
        Sent {
            sender: "a".into(),
            revision: 1
        }
    );
    sent.sender.clear();
    assert!(Sent::read(&sent.json()).is_err());
}
