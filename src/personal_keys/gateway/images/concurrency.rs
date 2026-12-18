use super::{Error, Result};
use crate::gemini_config::ImageConcurrency;
use std::{sync::Arc, time::Duration};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[derive(Clone, Default)]
pub(in crate::personal_keys::gateway) struct Limiter(Option<Arc<Limits>>);
struct Limits {
    active: Arc<Semaphore>,
    queue: Option<Semaphore>,
    timeout: Option<Duration>,
}
impl Limiter {
    pub(in crate::personal_keys::gateway) fn new(config: &ImageConcurrency) -> Self {
        if !config.enabled || config.max_concurrent_requests == 0 {
            return Self::default();
        }
        let semaphore = |n: usize| Semaphore::new(n.min(Semaphore::MAX_PERMITS));
        Self(Some(Arc::new(Limits {
            active: Arc::new(semaphore(config.max_concurrent_requests)),
            queue: (config.max_waiting_requests > 0)
                .then(|| semaphore(config.max_waiting_requests)),
            timeout: (config.overflow_mode == "wait")
                .then(|| Duration::from_secs(config.wait_timeout_seconds)),
        })))
    }

    pub(in crate::personal_keys::gateway) async fn acquire(
        &self,
    ) -> Result<Option<OwnedSemaphorePermit>> {
        let Some(limits) = &self.0 else {
            return Ok(None);
        };
        let busy = || {
            Error::new(
                429,
                "gateway_concurrency_limit",
                "Image generation concurrency limit exceeded, please retry later",
            )
        };
        // A zero wait timeout rejects even the first caller in the original wait mode.
        if limits.timeout == Some(Duration::ZERO) {
            return Err(busy());
        }
        if let Ok(permit) = limits.active.clone().try_acquire_owned() {
            return Ok(Some(permit));
        }
        let timeout = limits.timeout.ok_or_else(busy)?;
        let _waiting = limits
            .queue
            .as_ref()
            .map(Semaphore::try_acquire)
            .transpose()
            .map_err(|_| busy())?;
        tokio::time::timeout(timeout, limits.active.clone().acquire_owned())
            .await
            .map_err(|_| busy())?
            .map(Some)
            .map_err(|_| busy())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;
    #[tokio::test(start_paused = true)]
    async fn timeout_and_cancellation_release_queue_capacity_without_consuming_a_slot() {
        let config = ImageConcurrency {
            enabled: true,
            max_concurrent_requests: 1,
            overflow_mode: "wait".into(),
            max_waiting_requests: 1,
            ..Default::default()
        };
        let limiter = Limiter::new(&config);
        let active = limiter.acquire().await.ok().flatten().unwrap();
        let waiting = limiter.acquire();
        tokio::pin!(waiting);
        assert!(waiting.as_mut().now_or_never().is_none());
        assert!(matches!(
            limiter.acquire().await,
            Err(Error(429, "gateway_concurrency_limit", ..))
        ));
        tokio::time::advance(Duration::from_secs(31)).await;
        assert!(waiting.await.is_err());
        {
            let cancelled = limiter.acquire();
            tokio::pin!(cancelled);
            assert!(cancelled.as_mut().now_or_never().is_none());
        }
        let again = limiter.acquire();
        tokio::pin!(again);
        assert!(again.as_mut().now_or_never().is_none());
        drop(active);
        assert!(again.await.is_ok());
    }
}
