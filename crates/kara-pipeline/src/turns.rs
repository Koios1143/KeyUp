//! A semaphore whose waiters have priorities. Songs that people at a party wait for go first, and
//! otherwise songs are finished in the order they were asked for.

use futures_util::future::BoxFuture;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};
use tokio::sync::oneshot;

#[derive(Default)]
struct State {
    free: usize,
    next: u64,
    /** (inverted priority, order, arrival) */
    waiting: BTreeMap<(u8, u64, u64), oneshot::Sender<Turn>>,
}
#[derive(Clone)]
pub struct Turns(Arc<Mutex<State>>);
pub struct Turn(Turns);

impl Turns {
    pub fn new(n: usize) -> Self {
        Self(Arc::new(Mutex::new(State { free: n.max(1), ..Default::default() })))
    }
    /// Higher `priority` first, then lower `order`. The place in the queue is taken by this call,
    /// not when the result is first polled. Safe to drop while waiting.
    pub fn take(&self, priority: u8, order: u64) -> BoxFuture<'static, Turn> {
        let rx = {
            let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if s.free > 0 {
                s.free -= 1;
                let t = Turn(self.clone());
                return Box::pin(async move { t });
            }
            let (tx, rx) = oneshot::channel();
            let k = (u8::MAX - priority, order, s.next);
            s.next += 1;
            s.waiting.insert(k, tx);
            rx
        };
        // The sender lives in the queue until it is used, so this only fails if the state is gone.
        Box::pin(async move {
            match rx.await {
                Ok(t) => t,
                Err(_) => std::future::pending().await,
            }
        })
    }
}
impl Turns {
    /// Whether somebody who goes before this place is waiting.
    pub fn outranked(&self, priority: u8, order: u64) -> bool {
        let s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        s.waiting.iter().any(|(k, tx)| (k.0, k.1) < (u8::MAX - priority, order) && !tx.is_closed())
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        let mut s = self.0.0.lock().unwrap_or_else(|e| e.into_inner());
        while let Some((_, tx)) = s.waiting.pop_first() {
            if tx.is_closed() {
                continue;
            }
            drop(s);
            // If the receiver vanishes right now, the returned `Turn` is dropped here and passes
            // itself on.
            let _ = tx.send(Turn(self.0.clone()));
            return;
        }
        s.free += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[tokio::test]
    async fn priority_then_order_and_cancelled_waiters() {
        let t = Turns::new(1);
        let first = t.take(0, 0).await;
        let log = Arc::new(Mutex::new(vec![]));
        let mut hs = vec![];
        for (name, p, order) in [("low1", 0u8, 1), ("low3", 0, 3), ("low2", 0, 2), ("high", 5, 4)] {
            let (t2, l) = (t.clone(), log.clone());
            hs.push(tokio::spawn(async move {
                let _x = t2.take(p, order).await;
                l.lock().unwrap().push(name)
            }));
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        hs.remove(0).abort();
        tokio::time::sleep(Duration::from_millis(5)).await;
        drop(first);
        for h in hs {
            h.await.unwrap()
        }
        assert_eq!(*log.lock().unwrap(), ["high", "low2", "low3"]);
        tokio::time::timeout(Duration::from_millis(50), t.take(0, 0))
            .await
            .expect("the turn is free again");
    }
}
