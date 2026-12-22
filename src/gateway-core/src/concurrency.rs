//! Adapted from Codex Proxy RS gateway-core/concurrency.rs. EasyApi uses
//! Tokio notifications and a single FIFO priority. Running slots belong to the store.
use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::Instant;

const MAX_TOTAL_WAITING: usize = 1_024;
const CAPACITY_RECHECK_INTERVAL: Duration = Duration::from_millis(100);

struct Waiter {
    waker: Arc<Notify>,
}

struct QueueState<K> {
    queues: HashMap<K, VecDeque<Waiter>>,
    total: usize,
}

/// 只保存等待者与唤醒器，既不持有请求正文，也不复制运行中并发计数
pub struct ConcurrencyWaitQueue<K> {
    state: Arc<Mutex<QueueState<K>>>,
}

impl<K> Default for ConcurrencyWaitQueue<K> {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(QueueState {
                queues: HashMap::new(),
                total: 0,
            })),
        }
    }
}

impl<K: Clone + Eq + Hash> ConcurrencyWaitQueue<K> {
    pub fn enqueue(&self, key: K, max_waiting: u32, deadline: Instant) -> Option<WaitTicket<K>> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if max_waiting == 0 || state.total >= MAX_TOTAL_WAITING {
            return None;
        }
        let queue = state.queues.entry(key.clone()).or_default();
        if queue.len() >= max_waiting as usize {
            return None;
        }
        let waker = Arc::new(Notify::new());
        queue.push_back(Waiter {
            waker: Arc::clone(&waker),
        });
        state.total += 1;
        Some(WaitTicket {
            state: Arc::clone(&self.state),
            key,
            waker,
            deadline,
        })
    }

    pub fn wake_head(&self, key: &K) {
        let state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(head) = state.queues.get(key).and_then(VecDeque::front) {
            head.waker.notify_one();
        }
    }
}

pub struct WaitTicket<K: Eq + Hash> {
    state: Arc<Mutex<QueueState<K>>>,
    key: K,
    waker: Arc<Notify>,
    deadline: Instant,
}

impl<K: Eq + Hash> WaitTicket<K> {
    pub fn is_head(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .queues
            .get(&self.key)
            .and_then(VecDeque::front)
            .is_some_and(|head| Arc::ptr_eq(&head.waker, &self.waker))
    }

    pub async fn retry(&self) {
        let until = if self.is_head() {
            self.deadline
                .min(Instant::now() + CAPACITY_RECHECK_INTERVAL)
        } else {
            self.deadline
        };
        let _ = tokio::time::timeout_at(until, self.waker.notified()).await;
    }
}

impl<K: Eq + Hash> Drop for WaitTicket<K> {
    fn drop(&mut self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(queue) = state.queues.get_mut(&self.key) else {
            return;
        };
        let Some(index) = queue
            .iter()
            .position(|item| Arc::ptr_eq(&item.waker, &self.waker))
        else {
            return;
        };
        queue.remove(index);
        let next = queue.front().map(|waiter| Arc::clone(&waiter.waker));
        if queue.is_empty() {
            state.queues.remove(&self.key);
        }
        state.total -= 1;
        drop(state);
        if index == 0
            && let Some(next) = next
        {
            next.notify_one();
        }
    }
}
