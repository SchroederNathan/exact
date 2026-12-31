//! An open that waits for the network. Only the media worker polls it. A completion can wake
//! that worker but cannot install a player.
use std::{
    future::Future,
    pin::Pin,
    sync::{mpsc, Arc, Weak},
    task::{Context, Poll, Wake, Waker},
};

struct Signal(Weak<mpsc::SyncSender<()>>);

impl Wake for Signal {
    fn wake(self: Arc<Self>) {
        if let Some(tx) = self.0.upgrade() {
            let _ = tx.try_send(());
        }
    }
}

pub struct Opening<T> {
    owner: Weak<()>,
    future: Pin<Box<dyn Future<Output = T>>>,
}

impl<T> Opening<T> {
    /// Drop the open of a clip that changed or left, or of an `idle` one. That cancels it.
    pub fn retire(pending: &mut Option<Self>, idle: bool) {
        if idle
            || pending
                .as_ref()
                .is_some_and(|p| p.owner.strong_count() == 0)
        {
            *pending = None;
        }
    }

    pub fn poll<F: Future<Output = T> + 'static>(
        pending: &mut Option<Self>,
        owner: impl FnOnce() -> Weak<()>,
        signal: &Weak<mpsc::SyncSender<()>>,
        open: impl FnOnce() -> F,
    ) -> Option<T> {
        let work = pending.get_or_insert_with(|| Self {
            owner: owner(),
            future: Box::pin(open()),
        });
        let waker = Waker::from(Arc::new(Signal(signal.clone())));
        match work.future.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Pending => None,
            Poll::Ready(result) => {
                *pending = None;
                Some(result)
            }
        }
    }
}

/// Read to the end of a stream, or `cap` bytes of it. One read can return less than it asked for.
pub async fn gather<E, F: Future<Output = Result<Vec<u8>, E>>>(
    cap: usize,
    mut read: impl FnMut(usize) -> F,
) -> Result<Vec<u8>, E> {
    let mut all = Vec::new();
    while all.len() < cap {
        let part = read(cap - all.len()).await?;
        if part.is_empty() {
            break;
        }
        all.extend(part);
    }
    Ok(all)
}
