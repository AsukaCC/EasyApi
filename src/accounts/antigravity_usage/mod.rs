mod report;
use super::{
    Error, Result, crypto, dto::PrivateFields, models::model_list_limit, oauth_response,
    probe_account, refresh::antigravity, usage_cache::Binding,
};
use crate::{Store, auth::scoped::AdminCredential};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use reqwest::Client;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};
use zeroize::Zeroizing;

const CHANGED: Error = Error::ProxyFailure(
    StatusCode::CONFLICT,
    "ACCOUNT_CHANGED",
    "Account changed during usage refresh",
);
struct Source {
    row: probe_account::Account,
    fields: PrivateFields,
    binding: Binding,
}
impl Source {
    async fn load(store: &Store, db: &mut SqliteConnection, id: &str) -> Result<Self> {
        let row = probe_account::load(db, &store.1, id).await?;
        if row.platform != "antigravity" {
            return Err(CHANGED);
        }
        let fields = crypto::open(&store.1, id, &row.envelope)?;
        let binding = Binding::new(store, &row, &fields.credentials)?;
        Ok(Self {
            row,
            fields,
            binding,
        })
    }
    fn field(&self, name: &str) -> &str {
        self.fields
            .credentials
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
    fn sensitive(&self, text: &str) -> bool {
        probe_account::echoes_secret(
            &self.fields.credentials,
            None,
            self.row.proxy.as_ref(),
            &Default::default(),
            text,
        ) || (!self.field("proxy_key").is_empty() && text.contains(self.field("proxy_key")))
    }
    async fn fetch(&self, origins: &[&str]) -> Value {
        let now = SystemTime::now().into();
        let mut builder = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("EasyApi/", env!("CARGO_PKG_VERSION")));
        if self.row.proxy_id.is_some() {
            let Some(proxy) = self.row.proxy.as_ref() else {
                return failure(None, "", self, now);
            };
            builder = builder.proxy(proxy.route.clone());
        }
        let Ok(client) = builder.build() else {
            return failure(None, "", self, now);
        };
        let token = self.field("access_token");
        let body = json!({"project":self.field("project_id")});
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        let models = tokio::time::timeout_at(
            deadline,
            post::<report::Models>(
                &client,
                token,
                origins,
                "fetchAvailableModels",
                &body,
                model_list_limit(),
            ),
        )
        .await;
        let mut view = match models {
            Ok(Ok(models)) => models.view(now),
            Ok(Err((status, message))) => return failure(status, &message, self, now),
            Err(_) => return failure(None, "", self, now),
        };
        // Each supplemental reply is independent. A timeout must preserve the model report.
        let (tier, groups) = tokio::join!(
            tokio::time::timeout_at(deadline, antigravity::load(&client, token, origins)),
            tokio::time::timeout_at(
                deadline,
                post::<report::Groups>(
                    &client,
                    token,
                    origins,
                    "retrieveUserQuotaSummary",
                    &body,
                    1 << 20
                )
            )
        );
        if let Ok(Some(tier)) = tier {
            report::attach_tier(&mut view, &tier);
        }
        if let Ok(Ok(groups)) = groups {
            groups.attach(&mut view);
        }
        if self.sensitive(&view.to_string()) {
            return failure(None, "", self, now);
        }
        view
    }
}
type UpstreamError = (Option<u16>, Zeroizing<String>);
async fn post<T: DeserializeOwned>(
    client: &Client,
    token: &str,
    origins: &[&str],
    action: &str,
    body: &Value,
    limit: usize,
) -> std::result::Result<T, UpstreamError> {
    for (index, origin) in origins.iter().enumerate() {
        let response = client
            .post(format!("{origin}/v1internal:{action}"))
            .bearer_auth(token)
            .header("content-type", "application/json")
            .body(body.to_string())
            .send()
            .await;
        let code = response.as_ref().ok().map(|r| r.status().as_u16());
        if index + 1 < origins.len() && antigravity::fallback(code) {
            continue;
        }
        let response = response.map_err(|_| (None, Zeroizing::default()))?;
        if code != Some(200) {
            let bytes = oauth_response::read_bytes(response, limit.min(64 << 10))
                .await
                .unwrap_or_default();
            return Err((
                code,
                Zeroizing::new(String::from_utf8_lossy(&bytes).into_owned()),
            ));
        }
        return oauth_response::read_json(response, limit)
            .await
            .map_err(|_| (None, Zeroizing::default()));
    }
    Err((None, Zeroizing::default()))
}
fn forbidden(view: &mut Value, message: &str, source: &Source) {
    let lower = message.to_lowercase();
    let (kind, label) = if [
        "validation_required",
        "verify your account",
        "validation_url",
    ]
    .iter()
    .any(|s| lower.contains(s))
    {
        ("validation", "Account verification required")
    } else if lower.contains("terms of service") || lower.contains("violation") {
        ("violation", "Account terms of service violation")
    } else {
        ("forbidden", "Account access forbidden")
    };
    view["is_forbidden"] = true.into();
    view["forbidden_type"] = kind.into();
    view["forbidden_reason"] = label.into();
    view["error_code"] = "forbidden".into();
    if let Some(map) = view.as_object_mut() {
        for field in [
            "needs_reauth",
            "needs_verify",
            "is_banned",
            "validation_url",
        ] {
            map.remove(field);
        }
    }
    match kind {
        "validation" => view["needs_verify"] = true.into(),
        "violation" => view["is_banned"] = true.into(),
        _ => {}
    }
    let parsed: Value = serde_json::from_str(message).unwrap_or_default();
    let structured = parsed["error"]["details"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|detail| ["validation_url", "appeal_url"].map(|k| detail["metadata"][k].as_str()))
        .flatten();
    let normalized = message.replace(r"\u0026", "&");
    let fallback = normalized.split("https://").skip(1).map(|s| {
        format!(
            "https://{}",
            s.split(['"', '\'', '\\', ' ', '\t', '\n', '\r'])
                .next()
                .unwrap_or_default()
        )
    });
    let candidates = structured.map(str::to_owned).chain(fallback.filter(|_| {
        ["validation", "verify", "appeal"]
            .iter()
            .any(|s| lower.contains(s))
    }));
    for candidate in candidates {
        if let Ok(url) = reqwest::Url::parse(&candidate)
            && url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.host_str().is_some()
            && !source.sensitive(&candidate)
            && !url.query_pairs().any(|(k, v)| {
                source.sensitive(&v)
                    || matches!(
                        k.to_ascii_lowercase().as_str(),
                        "access_token" | "refresh_token" | "client_secret" | "proxy_key"
                    )
            })
        {
            view["validation_url"] = candidate.into();
            break;
        }
    }
}
fn failure(status: Option<u16>, message: &str, source: &Source, now: DateTime<Utc>) -> Value {
    let mut view = report::empty(now);
    if status == Some(403) {
        forbidden(&mut view, message, source);
        return view;
    }
    let code = if status == Some(401)
        || message.contains("UNAUTHENTICATED")
        || message.contains("invalid_grant")
    {
        view["needs_reauth"] = true.into();
        "unauthenticated"
    } else if status == Some(429) {
        "rate_limited"
    } else {
        "network_error"
    };
    view["error_code"] = code.into();
    view["error"] = status
        .map_or_else(
            || "usage API error: request failed".to_owned(),
            |s| format!("usage API error: HTTP {s}"),
        )
        .into();
    view
}

#[derive(Default)]
pub(crate) struct Cache(super::usage_cache::Cache<Arc<Value>, 32>);
pub(crate) struct Observation {
    binding: Binding,
    body: Arc<Value>,
}
impl Cache {
    pub(crate) async fn read(
        &self,
        store: &Store,
        actor: &AdminCredential,
        id: &str,
        force: bool,
    ) -> axum::response::Result<Observation> {
        let mut tx = store.0.begin().await.map_err(Error::from)?;
        crate::usage_history::authorize_account_usage(&mut tx, actor, id).await?;
        let source = Source::load(store, &mut tx, id).await?;
        tx.commit().await.map_err(Error::from)?;
        let body = self
            .observe(id, &source, force, &antigravity::ORIGINS)
            .await?;
        Ok(Observation {
            binding: source.binding,
            body,
        })
    }
    async fn observe(
        &self,
        id: &str,
        source: &Source,
        force: bool,
        origins: &[&str],
    ) -> Result<Arc<Value>> {
        if source.field("access_token").is_empty() {
            return Ok(Arc::new(report::empty(SystemTime::now().into())));
        }
        self.0
            .read(
                id,
                &source.binding,
                force,
                async { Arc::new(source.fetch(origins).await) },
                |v| {
                    Duration::from_secs(
                        if v.get("error_code").is_none() || v["is_forbidden"] == true {
                            180
                        } else {
                            60
                        },
                    )
                },
            )
            .await
    }
}
impl Observation {
    // The caller has rechecked read permission in this transaction.
    pub(crate) async fn view(
        self,
        store: &Store,
        db: &mut SqliteConnection,
        id: &str,
    ) -> Result<Value> {
        let current = Source::load(store, db, id).await?;
        if self.binding != current.binding {
            return Err(CHANGED);
        }
        let mut view = (*self.body).clone();
        if let Some(reset) = view["five_hour"]["resets_at"]
            .as_str()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        {
            view["five_hour"]["remaining_seconds"] = reset
                .signed_duration_since(DateTime::<Utc>::from(SystemTime::now()))
                .num_seconds()
                .max(0)
                .into();
        }
        if current.row.status == "error" && !current.field("access_token").is_empty() {
            let message = &current.fields.error_message;
            let lower = message.to_lowercase();
            if ["403", "forbidden", "violation", "validation"]
                .iter()
                .any(|s| lower.contains(s))
            {
                forbidden(&mut view, message, &current);
            }
        }
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, http::HeaderMap, routing::post};
    use std::sync::atomic::{AtomicU16, Ordering};

    #[tokio::test]
    async fn provider_quota_combines_independent_responses_and_handles_verification() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("quota.sqlite")).await.unwrap();
        let id = "test-quota";
        let fields: PrivateFields = serde_json::from_value(
            json!({"credentials":{"access_token":"fixture-access","project_id":"fixture-project"}}),
        )
        .unwrap();
        let mut tx = store.0.begin().await.unwrap();
        sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?,'quota','antigravity','oauth')").bind(id).execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause) VALUES(?,?,randomblob(32),'quota',0,1,1,10000,1)")
            .bind(id).bind(crypto::seal(&store.1,id,&fields).ok().unwrap()).execute(&mut *tx).await.unwrap();
        assert!(matches!(
            Source::load(&store, &mut tx, id).await,
            Err(Error::AccountNotFound)
        ));
        crate::accounts::historical_fixture(&mut tx).await;
        let source = Source::load(&store, &mut tx, id).await.ok().unwrap();
        tx.commit().await.unwrap();

        let status = Arc::new(AtomicU16::new(200));
        let observed = status.clone();
        let tier_status = status.clone();
        let models = post(move |headers: HeaderMap, Json(body): Json<Value>| {
            let code = observed.load(Ordering::SeqCst);
            async move {
                assert_eq!(headers["authorization"], "Bearer fixture-access");
                assert_eq!(body, json!({"project":"fixture-project"}));
                let reply = if code == 403 {
                    json!({"error":{"message":"verify your account fixture-access","details":[
                        {"metadata":{"validation_url":"https://accounts.google.com/verify"}}
                    ]}})
                } else {
                    json!({"models":{
                        "gemini-2.5-pro":{"supportsImages":false,"quotaInfo":{"remainingFraction":0.375,"resetTime":"2033-06-01T00:00:00Z"}},
                        "unmetered":{}
                    },"deprecatedModelIds":{"old":{"newModelId":"new"}}})
                };
                let status = if code == 403 {
                    StatusCode::FORBIDDEN
                } else {
                    StatusCode::OK
                };
                (status, Json(reply))
            }
        });
        let tier = post(move || {
            let code = tier_status.load(Ordering::SeqCst);
            async move {
                let doc = json!({"paidTier":{"id":"g1-pro-tier","availableCredits":[
                    {"creditType":"TEST","creditAmount":"2.00000000000000001"}
                ]},"currentTier":{"id":"free-tier"}});
                (StatusCode::from_u16(code).unwrap(), Json(doc))
            }
        });
        let summary = post(|| async {
            Json(json!({"groups":[{"displayName":"Gemini","buckets":[
                {"bucketId":"gemini-weekly","window":"weekly","remainingFraction":0.5},
                {"bucketId":"gemini-5h","window":"5h","remainingFraction":0.25}
            ]}]}))
        });
        let router = Router::new()
            .route("/v1internal:fetchAvailableModels", models)
            .route("/v1internal:loadCodeAssist", tier)
            .route("/v1internal:retrieveUserQuotaSummary", summary);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let cache = Cache::default();
        let origins = [origin.as_str()];
        let read = async |force| {
            cache
                .observe(id, &source, force, &origins)
                .await
                .ok()
                .unwrap()
        };
        let view = read(false).await;
        assert_eq!(
            view["antigravity_quota"]["gemini-2.5-pro"]["utilization"],
            62.5
        );
        assert_eq!(view["five_hour"]["utilization"], 62.5);
        assert_eq!(
            view["antigravity_quota_details"]["gemini-2.5-pro"]["supports_images"],
            false
        );
        assert!(view["antigravity_quota"].get("unmetered").is_none());
        assert_eq!(view["model_forwarding_rules"]["old"], "new");
        assert_eq!(view["subscription_tier"], "PRO");
        assert_eq!(
            view["ai_credits"][0]["amount"].to_string(),
            "2.00000000000000001"
        );
        let group = &view["antigravity_quota_groups"][0];
        assert_eq!(group["key"], "gemini");
        assert_eq!(group["windows"][0]["window"], "5h");
        assert_eq!(group["windows"][0]["utilization"], 75.0);
        status.store(503, Ordering::SeqCst);
        let partial = read(true).await;
        assert!(partial.get("subscription_tier").is_none());
        assert_eq!(partial["antigravity_quota"], view["antigravity_quota"]);
        assert_eq!(
            partial["antigravity_quota_groups"],
            view["antigravity_quota_groups"]
        );
        status.store(403, Ordering::SeqCst);
        assert_eq!(read(false).await, partial);
        let denial = read(true).await;
        assert_eq!(denial["error_code"], "forbidden");
        assert_eq!(denial["needs_verify"], true);
        assert_eq!(
            denial["validation_url"],
            "https://accounts.google.com/verify"
        );
        assert!(!denial.to_string().contains("fixture-access"));
        server.abort();
    }
}
