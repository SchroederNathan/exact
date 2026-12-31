//! A setting of Windows that several threads read.
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};

/// Keeps the reading that started last. Windows notifies after each change, so the reading of
/// the last notification starts after every change, and an older one that finishes later is
/// dropped.
#[derive(Default)]
pub(super) struct Newest<T> {
    started: AtomicU64,
    /// The number of the reading that gave the value, and the value.
    kept: Mutex<(u64, T)>,
}

impl<T: Copy + PartialEq> Newest<T> {
    pub fn get(&self) -> T {
        self.kept.lock().unwrap().1
    }

    /// Reads the setting and says whether the kept value changed. `read` calls the system, so it
    /// runs without the lock. The value stays when it gives none.
    pub fn update(&self, read: impl FnOnce() -> Option<T>) -> bool {
        let number = self.started.fetch_add(1, Ordering::AcqRel) + 1;
        let Some(next) = read() else {
            return false;
        };
        let mut kept = self.kept.lock().unwrap();
        if kept.0 > number {
            return false;
        }
        let changed = kept.1 != next;
        *kept = (number, next);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{atomic::AtomicBool, Barrier},
        thread,
    };

    /// The first reading sees `old` and is still under way while the setting becomes `new` and
    /// another thread is notified.
    fn overtaken(start: bool, old: bool, new: bool) -> bool {
        let dark = Newest::default();
        dark.update(|| Some(start));
        let setting = AtomicBool::new(old);
        let read = || Some(setting.load(Ordering::Acquire));
        let [seen, notified] = [(); 2].map(|_| Barrier::new(2));
        thread::scope(|scope| {
            scope.spawn(|| {
                dark.update(|| {
                    let value = read();
                    seen.wait();
                    notified.wait();
                    value
                })
            });
            seen.wait();
            setting.store(new, Ordering::Release);
            dark.update(read);
            notified.wait();
        });
        dark.get()
    }

    #[test]
    fn a_change_during_the_first_reading_wins() {
        for start in [false, true] {
            for new in [false, true] {
                assert_eq!(overtaken(start, !new, new), new, "from {start} to {new}");
            }
        }
    }

    #[test]
    fn a_later_reading_wins_when_nothing_overlaps() {
        let dark = Newest::default();
        assert!(dark.update(|| Some(true)));
        assert!(!dark.update(|| Some(true)));
        assert!(!dark.update(|| None));
        assert!(dark.get());
        assert!(dark.update(|| Some(false)));
        assert!(!dark.get());
    }
}
