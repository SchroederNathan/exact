//! Threads that decode and resample pictures.
use crate::{Bytes, Picture, QuickMap, QuickSet, RasterKey};
use std::sync::{Arc, Mutex, mpsc};

const THREADS: usize = 4;

/// A picture as a host keeps it.
pub trait Encoded: Send + Sync + 'static {
    fn decode(&self) -> Picture;

    /// What a box shows of it.
    fn raster(&self, key: &RasterKey) -> Bytes {
        key.take(self.decode())
    }

    /// Whether something still reads memory of the host's that this lent.
    fn is_read(&self) -> bool {
        false
    }
}

/// A picture of which the threads make what the host shows: [`Bytes`] that are copied, or memory that
/// its GPU reads.
pub trait Source<Raster>: Send + Sync + 'static {
    /// What a box shows of it.
    fn make(&self, key: &RasterKey) -> Raster;

    /// How many bytes the host copies to show one.
    fn copied(raster: &Raster) -> usize;

    /// Whether something still reads memory of the host's that this lent.
    fn is_read(&self) -> bool {
        false
    }
}

impl<E: Encoded> Source<Bytes> for E {
    fn make(&self, key: &RasterKey) -> Bytes {
        self.raster(key)
    }

    fn copied(raster: &Bytes) -> usize {
        raster.len()
    }

    fn is_read(&self) -> bool {
        Encoded::is_read(self)
    }
}

/// The pictures of a view, and the threads that resample them for its page.
pub struct Workers<E, Raster = Bytes> {
    pictures: QuickMap<u32, Arc<E>>,
    /// Those that another took the place of while something could still read them.
    replaced: Vec<(u32, Arc<E>)>,
    ask: mpsc::Sender<(RasterKey, Arc<E>)>,
    done: mpsc::Receiver<(RasterKey, Raster)>,
    asked: QuickSet<RasterKey>,
    /// The numbers of the pictures that something was made of, each with whether [`Self::age`] was called
    /// since.
    made: QuickMap<u32, bool>,
    /// Those that were asked for and are not here, each with whether the host was told.
    missing: QuickMap<u32, bool>,
}

impl<E: Source<Raster>, Raster: Send + 'static> Workers<E, Raster> {
    /// Each thread calls `begin` first.
    pub fn start(begin: fn()) -> Self {
        let (ask, asks) = mpsc::channel::<(RasterKey, Arc<E>)>();
        let (give, done) = mpsc::channel();
        let asks = Arc::new(Mutex::new(asks));
        for _ in 0..THREADS {
            let (asks, give) = (asks.clone(), give.clone());
            // A thread ends with the view, which holds the other ends of its channels.
            let thread = std::thread::Builder::new().name("uniform picture".into());
            let run = move || {
                begin();
                loop {
                    let asked = asks.lock().unwrap().recv();
                    let Ok((key, picture)) = asked else { return };
                    let made = picture.make(&key);
                    drop(picture);
                    if give.send((key, made)).is_err() {
                        return;
                    }
                }
            };
            thread.spawn(run).expect("a thread for pictures");
        }
        Self {
            pictures: QuickMap::default(),
            replaced: vec![],
            ask,
            done,
            asked: QuickSet::default(),
            made: QuickMap::default(),
            missing: QuickMap::default(),
        }
    }

    pub fn insert(&mut self, number: u32, picture: E) {
        self.missing.remove(&number);
        let replaced = self.pictures.insert(number, Arc::new(picture));
        self.replaced
            .extend(replaced.map(|picture| (number, picture)));
        self.forget_replaced();
    }

    fn forget_replaced(&mut self) {
        // A thread has a handle of its own until it has made something, which can then read what was lent.
        self.replaced
            .retain(|(_, picture)| Arc::strong_count(picture) > 1 || picture.is_read());
    }

    /// Whether something can still read memory of the host's that a picture lent.
    fn is_read(&self, number: u32) -> bool {
        self.asked.iter().any(|key| key.picture == number)
            || self
                .pictures
                .get(&number)
                .is_some_and(|picture| picture.is_read())
            || self.replaced.iter().any(|(of, _)| *of == number)
    }

    pub fn remove(&mut self, number: u32) {
        self.release(number);
        self.missing.remove(&number);
    }

    /// Lets go of a picture that the host has no room for, and says whether nothing reads it any more.
    /// [`Self::missing`] tells when it is wanted again.
    pub fn release(&mut self, number: u32) -> bool {
        self.forget_replaced();
        let read = self.is_read(number);
        self.pictures.remove(&number);
        self.made.remove(&number);
        !read
    }

    /// Whether the threads can make this, as they have its picture.
    pub fn has(&self, key: &RasterKey) -> bool {
        self.pictures.contains_key(&key.picture)
    }

    pub fn ask(&mut self, wanted: Vec<RasterKey>) {
        for key in wanted {
            let Some(picture) = self.pictures.get(&key.picture) else {
                self.missing.entry(key.picture).or_default();
                continue;
            };
            if self.asked.insert(key) {
                self.ask.send((key, picture.clone())).unwrap();
            }
        }
    }

    /// Lets go of a picture that the threads are done with, of those that `can` says yes to, and gives
    /// its number. [`Self::missing`] tells when it is wanted again. One that something was made of since
    /// [`Self::age`] stays, because a box that grows asks for another size at each refresh.
    pub fn let_go(&mut self, can: impl Fn(&u32) -> bool) -> Option<u32> {
        self.forget_replaced();
        let done = |(number, old): &(&u32, &bool)| **old && can(number) && !self.is_read(**number);
        let (&number, _) = self.made.iter().find(done)?;
        self.made.remove(&number);
        self.pictures.remove(&number);
        Some(number)
    }

    /// Has [`Self::let_go`] take every picture of which nothing more is made from now on.
    pub fn age(&mut self) {
        self.made.values_mut().for_each(|old| *old = true);
        self.forget_replaced();
    }

    pub fn holds(&self, number: u32) -> bool {
        self.pictures.contains_key(&number)
    }

    /// Whether [`Self::missing`] has something to tell.
    pub fn misses(&self) -> bool {
        self.missing.values().any(|told| !told)
    }

    /// Gives the number of a picture that was asked for and is not here, once until it is.
    pub fn missing(&mut self) -> Option<u32> {
        let (number, told) = self.missing.iter_mut().find(|(_, told)| !**told)?;
        *told = true;
        Some(*number)
    }

    /// Gives what is done since the last call. The next call gives what is left after `most` bytes.
    pub fn give(&mut self, most: usize, mut to: impl FnMut(RasterKey, Raster)) {
        let mut given = 0;
        while given < most
            && let Ok((key, pixels)) = self.done.try_recv()
        {
            given += E::copied(&pixels);
            self.asked.remove(&key);
            if self.has(&key) {
                self.made.insert(key.picture, false);
            }
            to(key, pixels);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Shape, picture::Fit};

    struct Grey;

    impl Encoded for Grey {
        fn decode(&self) -> Picture {
            Picture {
                size: [2, 2],
                pixels: vec![128; 16].into(),
            }
        }
    }

    fn key(picture: u32, side: f32) -> RasterKey {
        let shape = Shape {
            edges: [0., 0., side, side],
            ..Default::default()
        };
        RasterKey::new(picture, [2, 2], Fit::Fill, &shape, 1.)
    }

    /// Asks for `keys`, and gives those that are made.
    fn make(workers: &mut Workers<Grey>, keys: &[RasterKey]) -> QuickSet<RasterKey> {
        workers.ask(keys.to_vec());
        let mut made = QuickSet::default();
        while !workers.asked.is_empty() {
            let before = made.len();
            workers.give(1, |key, _| {
                made.insert(key);
            });
            assert!(made.len() <= before + 1);
        }
        made
    }

    /// Lends its pixels, and counts who has them.
    struct Lends(Arc<Vec<u8>>);

    struct Lent(Arc<Vec<u8>>);

    impl std::ops::Deref for Lent {
        type Target = [u8];
        fn deref(&self) -> &[u8] {
            &self.0
        }
    }

    impl Encoded for Lends {
        fn decode(&self) -> Picture {
            Picture {
                size: [2, 2],
                pixels: Bytes::lent(Lent(self.0.clone())),
            }
        }

        fn is_read(&self) -> bool {
            Arc::strong_count(&self.0) > 1
        }
    }

    #[test]
    fn the_host_has_no_picture_back_while_what_it_lent_is_read() {
        let lends = || Lends(Arc::new(vec![128; 16]));
        let mut workers = Workers::start(|| ());
        let make = |workers: &mut Workers<Lends>, number| {
            workers.ask(vec![key(number, 2.)]);
            let mut made = None;
            while made.is_none() {
                workers.give(1, |_, pixels| made = Some(pixels));
            }
            made.unwrap()
        };
        workers.insert(1, lends());
        let pixels = make(&mut workers, 1);
        workers.age();
        assert_eq!(workers.let_go(|_| true), None);
        assert!(!workers.release(1));

        workers.insert(1, lends());
        let first = make(&mut workers, 1);
        workers.insert(1, lends());
        drop(make(&mut workers, 1));
        workers.age();
        assert_eq!(workers.let_go(|_| true), None, "the first is still read");
        drop(first);
        assert_eq!(workers.let_go(|_| true), Some(1));

        workers.insert(1, lends());
        drop(make(&mut workers, 1));
        assert!(workers.release(1));
        assert_eq!(pixels[..], [128; 16]);
    }

    #[test]
    fn a_picture_is_let_go_once_all_is_made_and_is_missing_when_it_is_wanted_again() {
        let mut workers = Workers::start(|| ());
        for number in 1..4 {
            workers.insert(number, Grey);
        }
        assert_eq!(workers.let_go(|_| true), None, "nothing was made");
        assert_eq!(make(&mut workers, &[key(1, 4.), key(2, 4.)]).len(), 2);
        // The host cannot give the second one again.
        let can = |number: &u32| *number != 2;
        assert_eq!(workers.let_go(can), None, "more may be made of it");
        workers.age();
        assert_eq!(workers.let_go(can), Some(1));
        assert_eq!(workers.let_go(can), None);
        assert!(!workers.misses());

        assert_eq!(
            make(&mut workers, &[key(1, 8.), key(2, 8.)]),
            QuickSet::from_iter([key(2, 8.)])
        );
        assert!(workers.misses() && !workers.holds(1));
        assert_eq!(workers.missing(), Some(1));
        workers.ask(vec![key(1, 8.)]);
        assert_eq!(workers.missing(), None, "the host was told");

        workers.insert(1, Grey);
        assert!(workers.holds(1));
        assert_eq!(make(&mut workers, &[key(1, 8.)]).len(), 1);
        workers.release(1);
        workers.age();
        assert_eq!(workers.let_go(can), None, "the host has it no more");
        assert_eq!(make(&mut workers, &[key(1, 12.)]).len(), 0);
        assert_eq!(workers.missing(), Some(1));
        workers.remove(1);
        assert!(!workers.misses(), "the scene has it no more");
    }

    #[test]
    fn a_picture_that_a_thread_still_reads_is_not_let_go() {
        let mut workers = Workers::start(|| ());
        workers.insert(1, Grey);
        make(&mut workers, &[key(1, 4.)]);
        workers.insert(2, Grey);
        assert!(workers.release(2));
        workers.insert(2, Grey);
        workers.ask(vec![key(1, 8.), key(2, 8.)]);
        assert!(!workers.release(2), "a thread may read it");
        workers.age();
        assert_eq!(workers.let_go(|_| true), None);
        make(&mut workers, &[]);
        assert_eq!(workers.let_go(|_| true), None, "it was just made");
        workers.age();
        assert_eq!(workers.let_go(|_| true), Some(1));
    }
}
