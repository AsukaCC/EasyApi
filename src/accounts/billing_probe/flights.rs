use super::{Result, Value};
use std::{collections::HashMap, future::Future, sync::Mutex};
use tokio::sync::{Semaphore, watch};

type Receiver = watch::Receiver<Option<Result<Value>>>;

pub(crate) struct ProbeFlights {
    active: Mutex<HashMap<String, Receiver>>,
    pub(in crate::accounts) slots: Semaphore,
}

impl Default for ProbeFlights {
    fn default() -> Self {
        Self {
            active: Mutex::default(),
            slots: Semaphore::new(4),
        }
    }
}

impl ProbeFlights {
    pub(in crate::accounts) fn subscribe(
        self: &std::sync::Arc<Self>,
        id: &str,
        work: impl Future<Output = Result<Value>> + Send + 'static,
    ) -> Receiver {
        let mut active = self.active.lock().expect("probe flights");
        if let Some(existing) = active.get(id) {
            return existing.clone();
        }
        let (sender, receiver) = watch::channel(None);
        active.insert(id.to_owned(), receiver.clone());
        let flights = self.clone();
        let id = id.to_owned();
        tokio::spawn(async move {
            // Remove even if a worker panics so subsequent probes can retry.
            use futures_util::FutureExt;
            let result = std::panic::AssertUnwindSafe(work)
                .catch_unwind()
                .await
                .unwrap_or(Err(super::Error::Storage));
            let mut active = flights.active.lock().expect("probe flights");
            active.remove(&id);
            sender.send_replace(Some(result));
        });
        receiver
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tokio::sync::oneshot;

    #[tokio::test]
    async fn overlapping_requests_share_work_and_later_requests_refresh() {
        let flights = Arc::new(ProbeFlights::default());
        let (send, wait) = oneshot::channel();
        let first = flights.subscribe("fixture", async move {
            wait.await.unwrap();
            Ok(1.into())
        });
        let mut second = flights.subscribe("fixture", async { panic!("duplicate worker") });
        drop(first);
        send.send(()).unwrap();
        let result = second.wait_for(Option::is_some).await.unwrap();
        assert_eq!(
            result.as_ref().unwrap().as_ref().ok(),
            Some(&Value::from(1))
        );
        drop(result);
        let mut third = flights.subscribe("fixture", async { Ok(2.into()) });
        let result = third.wait_for(Option::is_some).await.unwrap();
        assert_eq!(
            result.as_ref().unwrap().as_ref().ok(),
            Some(&Value::from(2))
        );
    }
}
