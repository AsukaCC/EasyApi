//! Finish the full administrator's OpenAI OAuth creation response after the external PATCH.
use super::{Input, create_access};
use crate::{
    Store,
    accounts::{Error, Result, crypto, dto::PrivateFields, privacy},
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies::{self, Receipt},
};
use axum::{
    http::{HeaderValue, StatusCode},
    response::Response,
};
use serde_json::Value;
use sqlx::{Connection, Sqlite, SqliteConnection, Transaction};
use zeroize::Zeroizing;

struct Target {
    fields: PrivateFields,
    client: Option<reqwest::ClientBuilder>,
    tag: Vec<u8>,
}

impl Target {
    async fn load(store: &Store, db: &mut SqliteConnection, id: &str) -> Result<Option<Self>> {
        let row: Option<(Vec<u8>, Option<String>)> = sqlx::query_as(
            "SELECT d.envelope,a.proxy_id FROM managed_upstream_accounts a JOIN upstream_account_data d
             ON d.account_id=a.id WHERE a.id=? AND a.deleted_at IS NULL AND a.parent_account_id IS NULL
             AND a.platform='openai' AND a.account_type='oauth'",
        ).bind(id).fetch_optional(&mut *db).await?;
        let Some((sealed, proxy)) = row else {
            return Ok(None);
        };
        let fields = crypto::open(&store.1, id, &sealed)?;
        let (endpoint, client) = proxies::privacy_client_on(db, &store.1, proxy.as_deref()).await?;
        let data = Zeroizing::new(
            serde_json::to_vec(&(
                id,
                proxy,
                endpoint,
                fields.credentials.get("access_token"),
                fields.extra.as_ref().and_then(|m| m.get("privacy_mode")),
            ))
            .map_err(|_| Error::Storage)?,
        );
        let tag = crypto::tag(&store.1, b"openai-create-privacy", &data);
        Ok(Some(Self {
            fields,
            client,
            tag,
        }))
    }

    async fn apply(self) -> &'static str {
        let token = self
            .fields
            .credentials
            .get("access_token")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        match self.client.and_then(|builder| builder.build().ok()) {
            Some(client) => privacy::openai(&client, token).await,
            None => "training_set_failed",
        }
    }
}

fn replay(value: Value) -> Response {
    let mut response = proxies::success(value);
    response
        .headers_mut()
        .insert("x-idempotency-replayed", HeaderValue::from_static("true"));
    response
}

pub(super) async fn create(
    store: Store,
    actor: AdminCredential,
    mut tx: Transaction<'static, Sqlite>,
    owner: String,
    key: String,
    fingerprint: String,
    input: Input,
) -> axum::response::Result<Response> {
    let (receipt, prior) = if key.is_empty() {
        if !store.8.idempotency.observe_only {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "IDEMPOTENCY_KEY_REQUIRED",
                "idempotency key is required",
            )
            .into());
        }
        (None, None)
    } else {
        let (receipt, prior) = Receipt::prepare(
            &store,
            &mut tx,
            &owner,
            &key,
            proxies::Creation::Account {
                scoped: matches!(actor, AdminCredential::Key(_)),
            },
            &fingerprint,
        )
        .await?;
        (Some(receipt), prior)
    };
    let claim = uuid::Uuid::now_v7().to_string();
    let now: i64 = sqlx::query_scalar("SELECT unixepoch()")
        .fetch_one(&mut *tx)
        .await
        .map_err(Error::from)?;
    let until = now.saturating_add(store.8.idempotency.processing_timeout_seconds);
    let (mut reply, expected) = if let (Some(receipt), Some(prior)) = (&receipt, prior) {
        let job: Option<(String, Vec<u8>, i64)> = sqlx::query_as(
            "SELECT account_id,target_tag,lease_until FROM account_create_privacy WHERE key_tag=?",
        )
        .bind(receipt.key_tag())
        .fetch_optional(&mut *tx)
        .await
        .map_err(Error::from)?;
        let Some((account, expected, deadline)) = job else {
            tx.commit().await.map_err(Error::from)?;
            return Ok(replay(prior));
        };
        if prior["id"].as_str() != Some(&account) {
            return Err(Error::Storage.into());
        }
        if deadline > now {
            return Err(Error::ImportInProgress(Some(deadline - now)).into());
        }
        (prior, Some(expected))
    } else {
        let mut attempt = tx.begin().await.map_err(Error::from)?;
        match input.insert(&mut attempt, &store, false).await {
            Ok(reply) => {
                attempt.commit().await.map_err(Error::from)?;
                if let Some(receipt) = &receipt {
                    receipt.finish(&store, &mut tx, Some(&reply)).await?;
                }
                (reply, None)
            }
            Err(err) => {
                attempt.rollback().await.map_err(Error::from)?;
                if let Some(receipt) = &receipt {
                    receipt.finish(&store, &mut tx, None).await?;
                    tx.commit().await.map_err(Error::from)?;
                }
                return Err(err.into());
            }
        }
    };
    let id = reply["id"].as_str().ok_or(Error::Storage)?.to_owned();
    let target = Target::load(&store, &mut tx, &id).await?;
    let Some(target) = target.filter(|t| expected.as_ref().is_none_or(|tag| tag == &t.tag)) else {
        // A recovered request must not apply this creation's action to a replacement account identity.
        if let (Some(receipt), Some(_)) = (&receipt, &expected) {
            receipt.finish(&store, &mut tx, Some(&reply)).await?;
            sqlx::query("DELETE FROM account_create_privacy WHERE key_tag=?")
                .bind(receipt.key_tag())
                .execute(&mut *tx)
                .await
                .map_err(Error::from)?;
            tx.commit().await.map_err(Error::from)?;
            return Ok(proxies::success(reply));
        }
        return Err(Error::Storage.into());
    };
    let expected = target.tag.clone();
    if let Some(receipt) = &receipt {
        sqlx::query("INSERT INTO account_create_privacy(key_tag,account_id,target_tag,claim,lease_until)
            VALUES(?,?,?,?,?) ON CONFLICT(key_tag) DO UPDATE SET claim=excluded.claim,lease_until=excluded.lease_until")
            .bind(receipt.key_tag()).bind(&id).bind(&expected).bind(&claim).bind(until)
            .execute(&mut *tx).await.map_err(Error::from)?;
        sqlx::query(
            "UPDATE proxy_create_receipts SET expires_at=max(expires_at,?) WHERE key_tag=?",
        )
        .bind(until.saturating_add(store.8.idempotency.default_ttl_seconds))
        .bind(receipt.key_tag())
        .execute(&mut *tx)
        .await
        .map_err(Error::from)?;
    }
    tx.commit().await.map_err(Error::from)?;
    let mode = target.apply().await;
    let (mut tx, current_owner, _) =
        create_access(&store, &actor, ScopedPermission::FullAccess).await?;
    if current_owner != owner {
        return Err(Error::Denied.into());
    }
    if let Some(receipt) = &receipt {
        let fence = sqlx::query(
            "DELETE FROM account_create_privacy WHERE key_tag=? AND account_id=? AND claim=?",
        )
        .bind(receipt.key_tag())
        .bind(&id)
        .bind(claim)
        .execute(&mut *tx)
        .await
        .map_err(Error::from)?;
        if fence.rows_affected() != 1 {
            return Err(Error::ImportInProgress(Some(1)).into());
        }
    }
    if let Some(mut current) = Target::load(&store, &mut tx, &id).await?
        && current.tag == expected
    {
        privacy::save_mode(&mut tx, &store, &id, &mut current.fields, mode).await?;
        reply["extra"]["privacy_mode"] = mode.into();
    }
    if let Some(receipt) = receipt {
        receipt
            .finish_after_provider(&store, &mut tx, &reply)
            .await?;
    }
    tx.commit().await.map_err(Error::from)?;
    Ok(proxies::success(reply))
}
