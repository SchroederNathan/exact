//! Bounded thread-safe async channel for bridging OS threads (such as `std::net` TCP/UDP servers
//! or blocking workers) with futures running on the library's turn thread (LLP 1279 step 5b).

use std::collections::VecDeque;
use std::future::poll_fn;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Condvar;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

/// Error returned by [`Sender::try_send`] and [`Stream::try_send`](crate::Stream::try_send), with
/// the value that was not sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrySendError<T> {
    /// The channel's buffer, or the stream's credit window, has no room now.
    Full(T),
    /// Every receiver is gone, or the screen closed the stream.
    Closed(T),
}

/// Error returned by [`Receiver::try_recv`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TryRecvError {
    Empty,
    Closed,
}

struct Inner<T> {
    cap: usize,
    state: Mutex<Queue<T>>,
    #[cfg(not(target_arch = "wasm32"))]
    space: Condvar,
}

struct Queue<T> {
    items: VecDeque<T>,
    senders: usize,
    closed: bool,
    recv_waker: Option<Waker>,
    send_wakers: Vec<Waker>,
}

/// Sending half of a bounded [`channel`]. Safe to clone and move onto background OS threads.
pub struct Sender<T> {
    inner: Arc<Inner<T>>,
}

/// Receiving half of a bounded [`channel`].
pub struct Receiver<T> {
    inner: Arc<Inner<T>>,
}

/// Creates a bounded multi-producer, single-consumer channel that wakes Exact turns from any
/// thread and applies backpressure when full.
pub fn channel<T>(capacity: usize) -> (Sender<T>, Receiver<T>) {
    let cap = capacity.max(1);
    let inner = Arc::new(Inner {
        cap,
        state: Mutex::new(Queue {
            items: VecDeque::with_capacity(cap.min(64)),
            senders: 1,
            closed: false,
            recv_waker: None,
            send_wakers: Vec::new(),
        }),
        #[cfg(not(target_arch = "wasm32"))]
        space: Condvar::new(),
    });
    (
        Sender {
            inner: inner.clone(),
        },
        Receiver { inner },
    )
}

impl<T> Clone for Sender<T> {
    fn clone(&self) -> Self {
        let mut q = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        q.senders += 1;
        drop(q);
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T> Drop for Sender<T> {
    fn drop(&mut self) {
        let waker = {
            let mut q = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            q.senders -= 1;
            if q.senders == 0 {
                q.recv_waker.take()
            } else {
                None
            }
        };
        if let Some(w) = waker {
            w.wake();
        }
    }
}

impl<T> Sender<T> {
    /// Returns true once the [`Receiver`] has been dropped or closed.
    pub fn is_closed(&self) -> bool {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .closed
    }

    /// Sends `value` immediately if capacity is available without blocking.
    pub fn try_send(&self, value: T) -> Result<(), TrySendError<T>> {
        let waker = {
            let mut q = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            if q.closed {
                return Err(TrySendError::Closed(value));
            }
            if q.items.len() >= self.inner.cap {
                return Err(TrySendError::Full(value));
            }
            q.items.push_back(value);
            q.recv_waker.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
        Ok(())
    }

    /// Sends `value`, waiting asynchronously for room when the channel is full.
    pub async fn send(&self, value: T) -> Result<(), T> {
        let mut value = Some(value);
        poll_fn(|cx| {
            let mut q = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            if q.closed {
                return Poll::Ready(Err(value.take().expect("value still present")));
            }
            if q.items.len() < self.inner.cap {
                q.items
                    .push_back(value.take().expect("value still present"));
                let waker = q.recv_waker.take();
                drop(q);
                if let Some(w) = waker {
                    w.wake();
                }
                Poll::Ready(Ok(()))
            } else {
                if !q.send_wakers.iter().any(|w| w.will_wake(cx.waker())) {
                    q.send_wakers.push(cx.waker().clone());
                }
                Poll::Pending
            }
        })
        .await
    }

    /// Sends `value` from a background OS thread, blocking until room opens or the receiver closes.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn blocking_send(&self, value: T) -> Result<(), T> {
        let mut q = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if q.closed {
                return Err(value);
            }
            if q.items.len() < self.inner.cap {
                q.items.push_back(value);
                let waker = q.recv_waker.take();
                drop(q);
                if let Some(w) = waker {
                    w.wake();
                }
                return Ok(());
            }
            q = self.inner.space.wait(q).unwrap_or_else(|e| e.into_inner());
        }
    }
}

impl<T> Receiver<T> {
    /// Closes the channel so future and blocked sends fail immediately while queued items can
    /// still be drained.
    pub fn close(&mut self) {
        let wakers = {
            let mut q = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            q.closed = true;
            std::mem::take(&mut q.send_wakers)
        };
        #[cfg(not(target_arch = "wasm32"))]
        self.inner.space.notify_all();
        for w in wakers {
            w.wake();
        }
    }

    /// Receives one queued item without waiting.
    pub fn try_recv(&mut self) -> Result<T, TryRecvError> {
        let (res, wakers) = {
            let mut q = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(item) = q.items.pop_front() {
                (Ok(item), std::mem::take(&mut q.send_wakers))
            } else if q.senders == 0 || q.closed {
                (Err(TryRecvError::Closed), Vec::new())
            } else {
                (Err(TryRecvError::Empty), Vec::new())
            }
        };
        if res.is_ok() {
            #[cfg(not(target_arch = "wasm32"))]
            self.inner.space.notify_one();
            for w in wakers {
                w.wake();
            }
        }
        res
    }

    /// Polls for the next item.
    pub fn poll_recv(&mut self, cx: &mut Context<'_>) -> Poll<Option<T>> {
        let (poll, wakers) = {
            let mut q = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(item) = q.items.pop_front() {
                (Poll::Ready(Some(item)), std::mem::take(&mut q.send_wakers))
            } else if q.senders == 0 || q.closed {
                (Poll::Ready(None), Vec::new())
            } else {
                q.recv_waker = Some(cx.waker().clone());
                (Poll::Pending, Vec::new())
            }
        };
        if matches!(poll, Poll::Ready(Some(_))) {
            #[cfg(not(target_arch = "wasm32"))]
            self.inner.space.notify_one();
            for w in wakers {
                w.wake();
            }
        }
        poll
    }

    /// Waits asynchronously for the next item, returning `None` once all senders have dropped.
    pub async fn recv(&mut self) -> Option<T> {
        poll_fn(|cx| self.poll_recv(cx)).await
    }
}

impl<T> Drop for Receiver<T> {
    fn drop(&mut self) {
        let (dropped_items, wakers) = {
            let mut q = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            q.closed = true;
            (
                std::mem::take(&mut q.items),
                std::mem::take(&mut q.send_wakers),
            )
        };
        drop(dropped_items);
        #[cfg(not(target_arch = "wasm32"))]
        self.inner.space.notify_all();
        for w in wakers {
            w.wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Wake, Waker};

    struct CountWake(AtomicUsize);
    impl Wake for CountWake {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn bounded_channel_wakes_receiver_and_applies_backpressure() {
        let (tx, mut rx) = channel::<u32>(2);
        let wakes = Arc::new(CountWake(AtomicUsize::new(0)));
        let waker = Waker::from(wakes.clone());
        let mut cx = Context::from_waker(&waker);

        assert_eq!(rx.poll_recv(&mut cx), Poll::Pending);
        tx.try_send(10).unwrap();
        assert_eq!(wakes.0.load(Ordering::SeqCst), 1);
        tx.try_send(20).unwrap();
        assert_eq!(tx.try_send(30), Err(TrySendError::Full(30)));

        let tx2 = tx.clone();
        let producer = std::thread::spawn(move || {
            tx2.blocking_send(30).unwrap();
        });
        assert_eq!(rx.try_recv(), Ok(10));
        producer.join().unwrap();
        assert_eq!(rx.try_recv(), Ok(20));
        assert_eq!(rx.try_recv(), Ok(30));
        drop(tx);
        assert_eq!(rx.try_recv(), Err(TryRecvError::Closed));
    }
}
