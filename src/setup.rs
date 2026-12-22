#[cfg(feature = "setup-diagnostics")]
pub(super) mod diagnostics;

use crate::Store;
use email_address::{EmailAddress, Options};
use std::{
    future::{Future, IntoFuture},
    path::Path,
    sync::Arc,
    time::Duration,
};
use tokio::{
    net::TcpListener,
    sync::{Mutex, Notify},
};

#[derive(Clone)]
pub(crate) struct Setup {
    store: Store,
    skip: bool,
    slot: Arc<Mutex<()>>,
    finished: Arc<Notify>,
}

pub(crate) enum SetupError {
    Installed,
    Invalid(&'static str),
    Internal,
}

impl Setup {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            skip: std::env::var("SKIP_SETUP").is_ok_and(|value| {
                matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "true" | "1" | "yes"
                )
            }),
            slot: Arc::new(Mutex::new(())),
            finished: Default::default(),
        }
    }
    pub async fn needs_setup(&self) -> Result<bool, SetupError> {
        Ok(!self.skip
            && !self
                .store
                .installed()
                .await
                .map_err(|_| SetupError::Internal)?)
    }

    pub async fn require_uninstalled(&self) -> Result<(), SetupError> {
        if self.needs_setup().await? {
            Ok(())
        } else {
            Err(SetupError::Installed)
        }
    }

    pub async fn install(&self, email: String, password: String) -> Result<(), SetupError> {
        // A queued installation must observe a preceding commit.
        let _slot = self.slot.lock().await;
        self.require_uninstalled().await?;
        let email = email.trim();
        if email.len() > 254
            || EmailAddress::parse_with_options(
                email,
                Options {
                    allow_display_text: false,
                    ..Options::default().with_required_tld()
                },
            )
            .is_err()
        {
            return Err(SetupError::Invalid("Invalid admin email format"));
        }
        let password = zeroize::Zeroizing::new(password);
        if password.len() < 8 {
            return Err(SetupError::Invalid(
                "password must be at least 8 characters",
            ));
        }
        if password.len() > 72 {
            return Err(SetupError::Invalid("password must be at most 72 bytes"));
        }
        let hash = tokio::task::spawn_blocking(move || {
            bcrypt::hash(password.as_bytes(), bcrypt::DEFAULT_COST)
        })
        .await
        .map_err(|_| SetupError::Internal)?
        .map_err(|_| SetupError::Internal)?;
        if self
            .store
            .create_installation(email, &hash)
            .await
            .map_err(|_| SetupError::Internal)?
        {
            self.finished.notify_one();
            Ok(())
        } else {
            Err(SetupError::Installed)
        }
    }

    async fn wait_for_installation(&self) -> Result<(), sqlx::Error> {
        while !self.store.installed().await? {
            // Another process sharing the volume can also commit installation.
            tokio::select! {
                _ = self.finished.notified() => {},
                _ = tokio::time::sleep(Duration::from_secs(1)) => {},
            }
        }
        Ok(())
    }
}

/// Serve the first-run wizard on the bound socket before starting business APIs
/// and their workers. Keep the listening socket across the transition so clients
/// following the install response can connect while normal startup completes.
pub async fn serve_initial_setup(
    store: &Store,
    listener: TcpListener,
    web_root: Option<&Path>,
    shutdown: impl Future<Output = ()>,
) -> anyhow::Result<Option<TcpListener>> {
    let setup = Setup::new(store.clone());
    if !setup
        .needs_setup()
        .await
        .map_err(|_| anyhow::anyhow!("cannot read installation status"))?
    {
        return Ok(Some(listener));
    }
    if std::env::var("AUTO_SETUP").is_ok_and(|v| matches!(v.as_str(), "true" | "1" | "yes")) {
        let email = std::env::var("ADMIN_EMAIL").unwrap_or_default();
        let password = std::env::var("ADMIN_PASSWORD").unwrap_or_default();
        anyhow::ensure!(
            !email.trim().is_empty() && !password.trim().is_empty(),
            "AUTO_SETUP requires ADMIN_EMAIL and ADMIN_PASSWORD"
        );
        // Use the wizard's validation and atomic first-install transaction.
        match setup.install(email, password).await {
            Ok(()) | Err(SetupError::Installed) => return Ok(Some(listener)),
            Err(SetupError::Invalid(reason)) => anyhow::bail!("AUTO_SETUP: {reason}"),
            Err(SetupError::Internal) => anyhow::bail!("automatic installation failed"),
        }
    }
    let app = crate::setup_routes(setup.clone());
    let app = match web_root {
        Some(root) => crate::web::with_web(app, root.to_owned()),
        None => app,
    };
    let socket = listener.into_std()?;
    let wizard = TcpListener::from_std(socket.try_clone()?)?;
    let (drain, stopping) = tokio::sync::oneshot::channel::<()>();
    let server = axum::serve(wizard, app)
        .with_graceful_shutdown(async {
            let _ = stopping.await;
        })
        .into_future();
    tokio::pin!(server);
    let installed = tokio::select! {
        result = &mut server => { result?; return Ok(None); },
        _ = shutdown => false,
        result = setup.wait_for_installation() => { result?; true },
    };
    let _ = drain.send(());
    if let Ok(result) = tokio::time::timeout(Duration::from_secs(5), &mut server).await {
        result?;
    }
    if installed {
        Ok(Some(TcpListener::from_std(socket)?))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;

    #[tokio::test]
    async fn queued_installer_observes_commit_even_after_five_seconds() {
        let dir = tempfile::tempdir().unwrap();
        let setup = Setup::new(Store::open(&dir.path().join("setup.sqlite")).await.unwrap());
        let first = setup.slot.lock().await;
        let queued = setup.install("second@example.test".into(), "test".into());
        tokio::pin!(queued);
        // Poll once to place the second caller in the actual lock queue.
        assert!(queued.as_mut().now_or_never().is_none());
        tokio::time::pause();
        tokio::time::advance(std::time::Duration::from_secs(6)).await;
        assert!(queued.as_mut().now_or_never().is_none());
        tokio::time::resume();
        assert!(
            setup
                .store
                .create_installation("first@example.test", "synthetic")
                .await
                .unwrap()
        );
        drop(first);
        assert!(matches!(queued.await, Err(SetupError::Installed)));
    }
}
