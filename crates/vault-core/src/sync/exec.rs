// SPDX-License-Identifier: AGPL-3.0-or-later
//! Running the sync client's async round on a native thread (docs/proposals/app-sync.md §4.3):
//! [`block_on`] polls a future on the calling thread and parks it while the future waits. Over a
//! blocking transport ([`super::Blocking`]) every future is ready at once, so a round runs as a
//! plain call; no executor, no extra thread.

use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::Thread;

/// Wakes the thread that [`block_on`] parked.
struct Unpark(Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

/// Runs `future` to its end on this thread, parking it while the future waits for a wake.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut cx) {
            return output;
        }
        // A spurious unpark only polls again.
        std::thread::park();
    }
}

#[cfg(test)]
mod tests {
    use super::block_on;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll};

    /// Pending `n` times, woken each time from another thread, then ready with the polls it took.
    struct WokenLater {
        left: usize,
        polls: Arc<AtomicUsize>,
    }

    impl Future for WokenLater {
        type Output = usize;
        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<usize> {
            let polls = self.polls.fetch_add(1, Ordering::SeqCst) + 1;
            if self.left == 0 {
                return Poll::Ready(polls);
            }
            self.left -= 1;
            let waker = cx.waker().clone();
            std::thread::spawn(move || waker.wake());
            Poll::Pending
        }
    }

    #[test]
    fn a_ready_future_is_polled_once() {
        assert_eq!(block_on(async { 7 }), 7);
        let polls = Arc::new(AtomicUsize::new(0));
        assert_eq!(
            block_on(WokenLater {
                left: 0,
                polls: Arc::clone(&polls)
            }),
            1
        );
    }

    #[test]
    fn a_waiting_future_parks_the_thread_until_it_is_woken() {
        let polls = Arc::new(AtomicUsize::new(0));
        // Woken from another thread three times: polled again after each wake, and done.
        assert_eq!(
            block_on(WokenLater {
                left: 3,
                polls: Arc::clone(&polls)
            }),
            4
        );
    }
}
