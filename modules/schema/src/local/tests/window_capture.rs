//! Use numbered frames and a clock we can advance without a window.
#[path = "../install/window-capture/queue.rs"]
mod queue;

#[path = "../install/window-capture/source.rs"]
mod source;

use queue::{Next, Queue};
use std::time::{Duration, Instant};

#[test]
fn seeded_a_slow_consumer_gets_the_newest_frame_until_the_window_closes() {
    let now = Instant::now();
    let size = (1920, 1080);
    let mut queue = Queue::default();
    queue.start(size, now);
    queue.offer(1, size, now);
    assert!(matches!(queue.next(now), Next::Frame(1)));
    for n in 2..=31 {
        queue.offer(n, size, now);
    }
    assert!(matches!(queue.next(now), Next::Frame(31)));
    assert_eq!(queue.skipped, 29);

    let later = now + Duration::from_secs(1);
    assert!(matches!(queue.next(later), Next::Pause));
    assert!(matches!(queue.next(later), Next::Wait(left) if left == Duration::from_secs(1)));
    let later = later + Duration::from_secs(1);
    assert!(matches!(queue.next(later), Next::Pause));
    assert_eq!(queue.skipped, 29);
    queue.offer(32, size, later);
    queue.offer(33, (0, 0), later);
    assert!(matches!(queue.next(later), Next::Pause));
    assert_eq!(queue.skipped, 30, "going blank dropped frame 32");

    queue.offer(34, size, later);
    queue.stop("window-closed");
    queue.offer(35, size, later);
    queue.stop("stopped");
    assert_eq!(queue.ended(), Some("window-closed"));
    assert!(matches!(queue.next(later), Next::End));
}

#[test]
fn seeded_only_the_settled_window_size_replaces_the_pool() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let mut queue = Queue::default();
    queue.start((800, 600), start);
    for n in 1..=9 {
        queue.offer(n, (800 + n, 600), at(10 * n as u64));
        assert!(matches!(queue.next(at(10 * n as u64)), Next::Frame(i) if i == n));
    }
    queue.offer(10, (809, 600), at(150));
    assert!(matches!(queue.next(at(150)), Next::Frame(10)));
    assert!(matches!(queue.next(at(189)), Next::Wait(left) if left == Duration::from_millis(1)));
    assert!(matches!(queue.next(at(190)), Next::Resize((809, 600))));
    queue.offer(11, (900, 700), at(200));
    queue.offer(12, (809, 600), at(201));
    assert!(matches!(queue.next(at(301)), Next::Frame(12)));
    assert_eq!(queue.skipped, 1);

    queue.offer(13, (1024, 768), at(310));
    assert!(matches!(queue.next(at(410)), Next::Resize((1024, 768))));
    assert_eq!(queue.skipped, 2, "recreating the pool discarded frame 13");
    assert!(matches!(queue.next(at(411)), Next::Wait(_)));
}

#[test]
fn a_window_can_change_its_title_while_the_picker_is_open() {
    let row = |hwnd, thread, process, title: &str| source::Window {
        hwnd,
        thread,
        process,
        title: title.encode_utf16().collect(),
    };
    let choice = row(1, 2, 3, "0:01");
    let mut current = row(1, 2, 3, "0:02");
    assert!(choice.matches(&current));
    current.title.clear();
    assert!(choice.matches(&current));
    assert!(!choice.matches(&row(4, 2, 3, "0:01")));
    assert!(!choice.matches(&row(1, 4, 3, "0:01")));
    assert!(!choice.matches(&row(1, 2, 4, "0:01")));
}

#[test]
fn an_idle_source_pauses_only_while_the_window_and_device_survive() {
    assert_eq!(source::interruption(true, true), None);
    assert_eq!(source::interruption(true, false), Some("failed"));
    assert_eq!(source::interruption(false, true), Some("window-closed"));
}

#[test]
fn a_kept_frame_reserves_its_slot_across_resize_and_stop() {
    use std::sync::Arc;
    let mut slots = [None, None];
    let mut keep = |width| {
        let slot = queue::available(&mut slots)?;
        *slot = Some(Arc::new(width));
        slot.clone()
    };
    let first = keep(800).unwrap();
    let second = keep(900).unwrap();
    assert!(keep(1000).is_none());
    drop(second);
    let third = keep(1000).unwrap();
    assert!(keep(1100).is_none());
    assert_eq!(slots[0].as_deref(), Some(&800));
    drop(slots);
    assert_eq!((*first, *third), (800, 1000));
}
