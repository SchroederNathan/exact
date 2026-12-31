//! Concurrent composition of futures on a library's single turn thread (LLP 1279).

use std::{
    future::{poll_fn, Future, IntoFuture},
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll, Wake, Waker},
};

#[doc(hidden)]
pub async fn join2<A: Future, B: Future>(a: A, b: B) -> (A::Output, B::Output) {
    let mut a = core::pin::pin!(a);
    let mut b = core::pin::pin!(b);
    let mut out_a = None;
    let mut out_b = None;
    poll_fn(|cx| {
        if out_a.is_none() {
            if let Poll::Ready(v) = a.as_mut().poll(cx) {
                out_a = Some(v);
            }
        }
        if out_b.is_none() {
            if let Poll::Ready(v) = b.as_mut().poll(cx) {
                out_b = Some(v);
            }
        }
        if out_a.is_some() && out_b.is_some() {
            Poll::Ready((out_a.take().unwrap(), out_b.take().unwrap()))
        } else {
            Poll::Pending
        }
    })
    .await
}

#[doc(hidden)]
pub async fn join3<A: Future, B: Future, C: Future>(
    a: A,
    b: B,
    c: C,
) -> (A::Output, B::Output, C::Output) {
    let ((a, b), c) = join2(join2(a, b), c).await;
    (a, b, c)
}

#[doc(hidden)]
pub async fn join4<A: Future, B: Future, C: Future, D: Future>(
    a: A,
    b: B,
    c: C,
    d: D,
) -> (A::Output, B::Output, C::Output, D::Output) {
    let ((a, b), (c, d)) = join2(join2(a, b), join2(c, d)).await;
    (a, b, c, d)
}

#[doc(hidden)]
pub async fn join5<A: Future, B: Future, C: Future, D: Future, E: Future>(
    a: A,
    b: B,
    c: C,
    d: D,
    e: E,
) -> (A::Output, B::Output, C::Output, D::Output, E::Output) {
    let ((a, b, c), (d, e)) = join2(join3(a, b, c), join2(d, e)).await;
    (a, b, c, d, e)
}

#[doc(hidden)]
pub async fn join6<A: Future, B: Future, C: Future, D: Future, E: Future, F: Future>(
    a: A,
    b: B,
    c: C,
    d: D,
    e: E,
    f: F,
) -> (
    A::Output,
    B::Output,
    C::Output,
    D::Output,
    E::Output,
    F::Output,
) {
    let ((a, b, c), (d, e, f)) = join2(join3(a, b, c), join3(d, e, f)).await;
    (a, b, c, d, e, f)
}

/// Polls two or more futures side by side in the same call or spawned task and returns a tuple of
/// their outputs once all complete.
#[macro_export]
macro_rules! join {
    ($a:expr $(,)?) => {
        (($a).await,)
    };
    ($a:expr, $b:expr $(,)?) => {
        $crate::join::join2($a, $b).await
    };
    ($a:expr, $b:expr, $c:expr $(,)?) => {
        $crate::join::join3($a, $b, $c).await
    };
    ($a:expr, $b:expr, $c:expr, $d:expr $(,)?) => {
        $crate::join::join4($a, $b, $c, $d).await
    };
    ($a:expr, $b:expr, $c:expr, $d:expr, $e:expr $(,)?) => {
        $crate::join::join5($a, $b, $c, $d, $e).await
    };
    ($a:expr, $b:expr, $c:expr, $d:expr, $e:expr, $f:expr $(,)?) => {
        $crate::join::join6($a, $b, $c, $d, $e, $f).await
    };
}

struct ReadyQueue {
    ready: Vec<usize>,
    queued: Vec<bool>,
    parent: Option<Waker>,
}

struct ChildWake {
    queue: Arc<Mutex<ReadyQueue>>,
    index: usize,
}

impl Wake for ChildWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if !q.queued[self.index] {
            q.queued[self.index] = true;
            q.ready.push(self.index);
        }
        let parent = q.parent.clone();
        drop(q);
        if let Some(parent) = parent {
            parent.wake();
        }
    }
}

/// Runs every future in `iter` concurrently and returns their outputs in input order.
///
/// Uses per-future readiness tracking so completing `N` futures takes `O(N)` polls even when
/// replies arrive one per turn.
pub async fn join_all<I>(iter: I) -> Vec<<I::Item as IntoFuture>::Output>
where
    I: IntoIterator,
    I::Item: IntoFuture,
{
    let mut futures: Vec<Option<Pin<Box<<I::Item as IntoFuture>::IntoFuture>>>> = iter
        .into_iter()
        .map(|future| Some(Box::pin(future.into_future())))
        .collect();
    let count = futures.len();
    if count == 0 {
        return Vec::new();
    }
    let mut outputs: Vec<Option<<I::Item as IntoFuture>::Output>> =
        (0..count).map(|_| None).collect();
    let mut remaining = count;
    let queue = Arc::new(Mutex::new(ReadyQueue {
        ready: (0..count).collect(),
        queued: vec![true; count],
        parent: None,
    }));
    let wakers: Vec<Waker> = (0..count)
        .map(|index| {
            Waker::from(Arc::new(ChildWake {
                queue: queue.clone(),
                index,
            }))
        })
        .collect();

    poll_fn(|cx| {
        let batch = {
            let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
            q.parent = Some(cx.waker().clone());
            let batch = std::mem::take(&mut q.ready);
            for &idx in &batch {
                q.queued[idx] = false;
            }
            batch
        };
        for idx in batch {
            let Some(future) = futures[idx].as_mut() else {
                continue;
            };
            let mut child_cx = Context::from_waker(&wakers[idx]);
            if let Poll::Ready(value) = future.as_mut().poll(&mut child_cx) {
                futures[idx] = None;
                outputs[idx] = Some(value);
                remaining -= 1;
            }
        }
        if remaining == 0 {
            Poll::Ready(
                outputs
                    .iter_mut()
                    .map(|slot| slot.take().unwrap())
                    .collect(),
            )
        } else {
            Poll::Pending
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    struct Manual(Rc<Cell<Option<u32>>>);

    impl Future for Manual {
        type Output = u32;
        fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<u32> {
            match self.0.take() {
                Some(v) => Poll::Ready(v),
                None => Poll::Pending,
            }
        }
    }

    #[test]
    fn join_and_join_all_poll_all_arms_and_preserve_order() {
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);

        let a = Rc::new(Cell::new(None));
        let b = Rc::new(Cell::new(None));
        let mut joined = Box::pin(async {
            let (x, y) = crate::join!(Manual(a.clone()), Manual(b.clone()));
            (x, y)
        });
        assert!(matches!(joined.as_mut().poll(&mut cx), Poll::Pending));
        b.set(Some(20));
        assert!(matches!(joined.as_mut().poll(&mut cx), Poll::Pending));
        a.set(Some(10));
        assert_eq!(joined.as_mut().poll(&mut cx), Poll::Ready((10, 20)));

        let mut empty = Box::pin(join_all(std::iter::empty::<std::future::Ready<u32>>()));
        assert_eq!(empty.as_mut().poll(&mut cx), Poll::Ready(Vec::new()));

        let mut many = Box::pin(join_all((0u32..200).map(std::future::ready)));
        assert_eq!(many.as_mut().poll(&mut cx), Poll::Ready((0..200).collect()));
    }
}
