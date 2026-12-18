//! Standard Bearer transport for native Anthropic accounts.
use super::HeaderValue;
use serde_json::Value;
use sqlx::SqliteConnection;

pub(crate) const BETA: &str = "oauth-2025-04-20";
pub(crate) const USER_AGENT: &str = concat!("EasyApi/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum CacheTtl {
    Short,
    Long,
}

enum Grant {
    Refreshable,
    AccessOnly,
    SetupToken,
}
pub(crate) struct DirectOAuth {
    grant: Grant,
    pub custom_relay: bool,
    pub base_rpm: i64,
    pub queue_mode: Option<crate::gemini_config::user_message_queue::Mode>,
    pub inject_hour: bool,
    pub usage_ttl: Option<CacheTtl>,
}
impl DirectOAuth {
    pub(super) async fn load(
        db: &mut SqliteConnection,
        kind: &str,
        custom_relay: bool,
        fields: &crate::accounts::dto::PrivateFields,
    ) -> Result<Self, super::Unavailable> {
        let inject_hour = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM anthropic_gateway_settings WHERE name=? AND value='true')",
        )
        .bind(crate::Store::ANTHROPIC_CACHE_TTL_SETTING)
        .fetch_one(db)
        .await
        .map_err(|_| super::Unavailable::Storage)?;
        let extra = fields.extra.as_ref();
        let usage_ttl = if extra.and_then(|o| o.get("cache_ttl_override_enabled"))
            == Some(&Value::Bool(true))
        {
            Some(
                if extra
                    .and_then(|o| o.get("cache_ttl_override_target"))
                    .and_then(Value::as_str)
                    == Some("1h")
                {
                    CacheTtl::Long
                } else {
                    CacheTtl::Short
                },
            )
        } else if inject_hour {
            Some(CacheTtl::Short)
        } else {
            None
        };
        let grant = if kind == "setup-token" {
            Grant::SetupToken
        } else if can_refresh(&fields.credentials) {
            Grant::Refreshable
        } else {
            Grant::AccessOnly
        };
        Ok(Self {
            grant,
            base_rpm: super::super::capacity::limit(extra.and_then(|m| m.get("base_rpm"))),
            queue_mode: super::super::capacity::queue_mode(extra),
            custom_relay,
            inject_hour,
            usage_ttl,
        })
    }
    pub(in crate::accounts) fn unauthorized(
        &self,
        now: i64,
        cooldown_minutes: i64,
    ) -> crate::accounts::temp_rules::Change {
        use crate::accounts::temp_rules::Change;
        const INVALID: &str = "Authentication failed (401): invalid or expired credentials";
        match self.grant {
            Grant::Refreshable => Change::Account {
                until: now.saturating_add(cooldown_minutes.saturating_mul(60)),
                reason: INVALID.into(),
            },
            Grant::AccessOnly => Change::AuthError(
                "Authentication failed (401): refresh_token missing, cannot recover".into(),
            ),
            Grant::SetupToken => Change::AuthError(INVALID.into()),
        }
    }
    pub(crate) fn beta_header(client: Option<&HeaderValue>) -> HeaderValue {
        let Some(value) = client.filter(|h| !h.is_empty()) else {
            return HeaderValue::from_static(BETA);
        };
        if value
            .as_bytes()
            .split(|&b| b == b',')
            .any(|s| s.trim_ascii() == BETA.as_bytes())
        {
            return value.clone();
        }
        let mut bytes = value.as_bytes().to_vec();
        bytes.extend_from_slice(b",");
        bytes.extend_from_slice(BETA.as_bytes());
        HeaderValue::from_bytes(&bytes).expect("validated beta header")
    }
}

pub(super) fn can_refresh(fields: &crate::accounts::dto::Object) -> bool {
    fields
        .get("refresh_token")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty())
}
pub(super) fn credential_field(key: &str) -> bool {
    matches!(
        key,
        "access_token"
            | "refresh_token"
            | "expires_at"
            | "expires_in"
            | "token_type"
            | "scope"
            | "scopes"
            | "org_uuid"
            | "account_uuid"
            | "email_address"
            | "email"
            | "subscription_type"
            | "organization_uuid"
    )
}

pub(crate) struct Renewal {
    account: String,
    envelope: Vec<u8>,
}
impl Renewal {
    pub(super) fn new(account: String, envelope: Vec<u8>) -> Self {
        Self { account, envelope }
    }
    pub(crate) async fn refresh(
        self,
        store: &crate::Store,
        tx: sqlx::Transaction<'_, sqlx::Sqlite>,
    ) -> crate::accounts::Result<()> {
        crate::accounts::refresh::rotate_due_token(store, tx, &self.account, &self.envelope, false)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::{crypto, dispatch, dto::PrivateFields, scheduling_pool::Pool};
    use serde_json::json;

    #[tokio::test]
    async fn native_selection_uses_grant_and_account_cache_policy_for_both_endpoints() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::open(&dir.path().join("accounts"))
            .await
            .unwrap();
        let mut db = store.0.acquire().await.unwrap();
        sqlx::query("INSERT INTO anthropic_gateway_settings(name,value) VALUES(?,'true') ON CONFLICT(name) DO UPDATE SET value='true'")
            .bind(crate::Store::ANTHROPIC_CACHE_TTL_SETTING).execute(&mut *db).await.unwrap();
        for (i, (kind, expired)) in [
            ("apikey", false),
            ("oauth", false),
            ("setup-token", false),
            ("oauth", true),
            ("setup-token", true),
        ]
        .into_iter()
        .enumerate()
        {
            let id = uuid::Uuid::now_v7().to_string();
            let mut fields:PrivateFields=serde_json::from_value(json!({
                "credentials":{"base_url":"https://unrelated.invalid", "access_token":"synthetic-native-grant"},
                "extra":{"org_uuid":"test-org","model_fingerprint":{"status":"completed"}}
            })).unwrap();
            if kind == "apikey" {
                fields.credentials =
                    serde_json::from_value(json!({"api_key":"synthetic-only"})).unwrap();
                fields.extra = None;
            }
            if kind == "oauth" {
                fields
                    .credentials
                    .insert("refresh_token".into(), "synthetic-native-renewal".into());
            }
            if expired {
                fields.credentials.insert("expires_at".into(), "1".into());
            }
            if kind == "setup-token" {
                let extra = fields.extra.as_mut().unwrap();
                extra.insert("cache_ttl_override_enabled".into(), true.into());
                extra.insert("cache_ttl_override_target".into(), "1h".into());
            }
            sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?1,?1,'anthropic',?2)").bind(&id).bind(kind).execute(&mut *db).await.unwrap();
            let envelope = crypto::seal(&store.1, &id, &fields).ok().unwrap();
            sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause) VALUES(?1,?2,randomblob(32),?1,0,1,?3,10000,1)").bind(&id).bind(envelope).bind(i as i64).execute(&mut *db).await.unwrap();
            for paid in [false, true] {
                let select = async |db: &mut sqlx::SqliteConnection| {
                    dispatch::select(
                        db,
                        &store.1,
                        dispatch::Selection {
                            zone: chrono_tz::UTC,
                            session_tag: None,
                            profit_gate: None,
                            channel: &Default::default(),
                            group: None,
                            pool: &Pool::group(None),
                            model: "claude-haiku-4-5",
                            request_model: "claude-haiku-4-5",
                            receipt: None,
                            excluded: &[],
                            exact_owner: false,
                            oauth_only: true,
                            allow_refresh: true,
                            paid,
                            reset_after_us: None,
                        },
                        None,
                        &store.8.url_allowlist,
                    )
                    .await
                };
                assert!(select(&mut db).await.is_err());
                crate::accounts::historical_fixture(&mut db).await;
                let selected = select(&mut db).await;
                sqlx::query("DROP VIEW temp.managed_upstream_accounts")
                    .execute(&mut *db)
                    .await
                    .unwrap();
                if expired && kind == "oauth" {
                    assert!(matches!(selected, Ok(dispatch::SelectedRoute::Refresh(_))));
                    continue;
                }
                if kind == "apikey" {
                    assert!(selected.is_err());
                    continue;
                }
                let dispatch::SelectedRoute::Ready(route) = selected.ok().unwrap() else {
                    panic!("valid grant selected for renewal")
                };
                assert_eq!(route.account_id, id);
                let oauth = route.direct_oauth.as_ref().unwrap();
                assert!(oauth.inject_hour);
                use crate::accounts::temp_rules::Change;
                match kind {
                    "oauth" => assert!(matches!(
                        oauth.unauthorized(100, 10),
                        Change::Account { until: 700, .. }
                    )),
                    _ => assert!(matches!(oauth.unauthorized(100, 10), Change::AuthError(_))),
                }
                assert!(
                    oauth.usage_ttl
                        == Some(if kind == "setup-token" {
                            CacheTtl::Long
                        } else {
                            CacheTtl::Short
                        })
                );
                assert_eq!(route.destination.url.host_str(), Some("api.anthropic.com"));
                assert_eq!(
                    route.destination.url.path(),
                    if paid {
                        "/v1/messages"
                    } else {
                        "/v1/messages/count_tokens"
                    }
                );
                let beta =
                    DirectOAuth::beta_header(Some(&HeaderValue::from_static("external-test")));
                let headers = route.request_headers(&Default::default(), Some(beta));
                assert_eq!(headers["authorization"], "Bearer synthetic-native-grant");
                assert!(headers["authorization"].is_sensitive());
                assert!(!headers.contains_key("x-api-key"));
                assert_eq!(headers["user-agent"], USER_AGENT);
                assert_eq!(headers["anthropic-beta"], "external-test,oauth-2025-04-20");
            }
            if kind != "apikey" {
                sqlx::query("UPDATE upstream_account_data SET schedulable=0 WHERE account_id=?")
                    .bind(id)
                    .execute(&mut *db)
                    .await
                    .unwrap();
            }
        }
    }
}
