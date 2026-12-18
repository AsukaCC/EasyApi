//! Select a native Anthropic account, destination and proxy in one database snapshot.
use crate::auth::keys::Keys;
use axum::http::{HeaderMap, HeaderValue, header};
use serde_json::Value;
use sqlx::SqliteConnection;
use std::collections::BTreeMap;
pub(crate) mod anthropic_oauth;
mod bedrock;
pub(crate) mod capacity;
pub(crate) mod gemini;
mod model_routing;
mod vertex_messages;

enum Authorization {
    Stored(HeaderValue),
    Bedrock(Box<bedrock::Account>),
    Vertex(Box<vertex_messages::VertexMessages>),
}
pub(crate) mod passthrough;
pub(crate) mod pool;
pub(in crate::accounts) mod sessions;

pub(crate) struct OAuthMessages {
    pub credit_required: bool,
    pub credit_available: bool,
    requested_model: String,
    pub envelope: Value,
    pub headers: HeaderMap,
    credentials: super::dto::Object,
}

pub(crate) struct Route {
    pub account_id: String,
    pub proxy: Option<crate::proxies::ForwardProxy>,
    pub ollama_usage_group: String,
    pub meter_quota: bool,
    authorization: Authorization,
    pub model: String,
    pub profile_meter: Option<&'static str>,
    pub destination: super::http_destination::Destination,
    pub pool: Option<pool::PoolMode>,
    pub rules: Vec<super::temp_rules::Rule>,
    handled_codes: Option<Vec<i64>>,
    pub credential_tag: Vec<u8>,
    request_id_header: Option<axum::http::HeaderName>,
    overrides: HeaderMap,
    pub passthrough: bool,
    pub intercept_warmup: bool,
    pub web_search_override: Option<bool>,
    bearer: bool,
    pub antigravity_model: Option<String>,
    pub session_binding: Option<capacity::Binding>,
    pub direct_oauth: Option<anthropic_oauth::DirectOAuth>,
    pub oauth_messages: Option<Box<OAuthMessages>>,
}
pub(super) fn handled_codes(
    credentials: &serde_json::Map<String, serde_json::Value>,
) -> Option<Vec<i64>> {
    if credentials.get("custom_error_codes_enabled") == Some(&Value::Bool(true)) {
        Some(
            credentials
                .get("custom_error_codes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_f64)
                .map(|n| n as i64)
                .collect(),
        )
    } else {
        None
    }
}
pub(crate) fn public_response_body(body: &[u8], secret: impl Fn(&str) -> bool) -> bool {
    let Ok(text) = std::str::from_utf8(body) else {
        return false;
    };
    if secret(text) {
        return false;
    }
    // Inspect escaped strings individually, including duplicate keys discarded by a JSON map.
    static STRINGS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#""(?:[^"\\]|\\.)*""#).expect("fixed JSON string pattern")
    });
    !text.contains('\\')
        || !STRINGS.find_iter(text).any(|m| {
            m.as_str().contains('\\')
                && serde_json::from_str::<String>(m.as_str()).map_or(true, |s| secret(&s))
        })
}
impl Route {
    pub(crate) fn is_bedrock(&self) -> bool {
        matches!(self.authorization, Authorization::Bedrock(_))
    }

    pub(crate) fn sign_bedrock(
        &self,
        url: &reqwest::Url,
        body: &[u8],
    ) -> Result<HeaderMap, &'static str> {
        let Authorization::Bedrock(account) = &self.authorization else {
            return Err("Expected Bedrock account");
        };
        account.sign(url, body)
    }

    pub(crate) fn scheduling_model(&self) -> &str {
        match &self.authorization {
            Authorization::Bedrock(account) => &account.scheduling_model,
            _ => &self.model,
        }
    }

    pub(crate) fn is_vertex(&self) -> bool {
        matches!(self.authorization, Authorization::Vertex(_))
    }

    pub(crate) async fn authorize_vertex(
        &self,
        store: &crate::Store,
        headers: &mut HeaderMap,
    ) -> Result<(), &'static str> {
        if let Authorization::Vertex(vertex) = &self.authorization {
            vertex.authorize(store, self, headers).await?;
        }
        Ok(())
    }

    pub(crate) async fn messages_destination(
        &self,
        store: &crate::Store,
        stream: bool,
        headers: &mut HeaderMap,
    ) -> Result<reqwest::Url, &'static str> {
        self.authorize_vertex(store, headers).await?;
        if let Authorization::Vertex(vertex) = &self.authorization {
            Ok(vertex.url(stream))
        } else if self.is_bedrock() && stream {
            let mut url = self.destination.url.clone();
            url.path_segments_mut()
                .map_err(|_| "Invalid Bedrock URL")?
                .pop()
                .push("invoke-with-response-stream");
            Ok(url)
        } else {
            Ok(self.destination.url.clone())
        }
    }

    pub(crate) fn handles_error(&self, status: u16) -> bool {
        self.handled_codes
            .as_ref()
            .is_none_or(|codes| codes.is_empty() || codes.contains(&i64::from(status)))
    }
    pub(crate) fn custom_codes_enabled(&self) -> bool {
        self.handled_codes.is_some()
    }
    pub(crate) fn upstream_request_id(&self, headers: &HeaderMap) -> Option<String> {
        super::dto::upstream_request_id(headers, self.request_id_header.as_ref(), |s| {
            self.echoes_secret(s)
        })
    }
    // Allow the Messages SSE converter to check a credential split over adjacent text deltas.
    pub(crate) fn oauth_secret_window(&self) -> usize {
        let token = match &self.authorization {
            Authorization::Stored(token) => token,
            Authorization::Bedrock(account) => {
                return account
                    .secret_window()
                    .max(self.proxy.as_ref().map_or(0, |p| p.longest_secret()));
            }
            Authorization::Vertex(vertex) => {
                return vertex
                    .secret_window()
                    .max(self.proxy.as_ref().map_or(0, |p| p.longest_secret()));
            }
        };
        if self.direct_oauth.is_some() {
            return token
                .as_bytes()
                .len()
                .max(self.destination.longest_query_secret())
                .max(self.proxy.as_ref().map_or(0, |p| p.longest_secret()));
        }
        let Some(oauth) = &self.oauth_messages else {
            return 0;
        };
        let credential = ["access_token", "refresh_token", "api_key"]
            .iter()
            .filter_map(|key| oauth.credentials.get(*key)?.as_str())
            .map(str::len)
            .max()
            .unwrap_or(0);
        let project = oauth.envelope["project"].as_str().map_or(0, str::len);
        let header = oauth
            .headers
            .values()
            .filter(|v| v.is_sensitive())
            .map(|v| v.as_bytes().len())
            .max()
            .unwrap_or(0);
        let proxy = self.proxy.as_ref().map_or(0, |p| p.longest_secret());
        // Credential comparisons also fold Unicode case; keep whole code points at the boundary.
        credential
            .max(header)
            .max(project)
            .max(proxy)
            .saturating_mul(4)
    }

    pub(crate) fn echoes_transport_secret(&self, text: &str) -> bool {
        self.destination.echoes_secret(text)
            || self.proxy.as_ref().is_some_and(|p| p.echoes_secret(text))
    }
    pub(crate) fn echoes_secret(&self, text: &str) -> bool {
        self.echoes_transport_secret(text)
            || self.oauth_messages.as_ref().is_some_and(|oauth| {
                oauth.envelope["project"]
                    .as_str()
                    .is_some_and(|id| text.contains(id))
                    || super::probe_account::echoes_secret(
                        &oauth.credentials,
                        None,
                        None,
                        &oauth.headers,
                        text,
                    )
            })
            || matches!(&self.authorization, Authorization::Bedrock(account) if account.echoes_secret(text))
            || matches!(&self.authorization, Authorization::Vertex(vertex) if vertex.echoes_secret(text))
            || self
                .overrides
                .values()
                .chain(match &self.authorization {
                    Authorization::Stored(token) => Some(token),
                    Authorization::Vertex(_) | Authorization::Bedrock(_) => None,
                })
                .any(|v| {
                    std::str::from_utf8(v.as_bytes()).is_ok_and(|value| {
                        let secret = value.strip_prefix("Bearer ").unwrap_or(value);
                        !secret.is_empty() && text.contains(secret)
                    })
                })
    }
    pub(crate) fn can_return_error_body(&self, body: &[u8]) -> bool {
        public_response_body(body, |s| self.echoes_secret(s))
    }

    pub(crate) fn request_headers(
        &self,
        client: &HeaderMap,
        beta: Option<HeaderValue>,
    ) -> HeaderMap {
        if self.is_bedrock() {
            let mut headers = HeaderMap::new();
            if let Some(beta) = beta {
                headers.insert("anthropic-beta", beta);
            }
            return headers;
        }
        let Authorization::Stored(token) = &self.authorization else {
            return vertex_messages::headers(client, beta);
        };
        let mut headers = if self.passthrough && self.antigravity_model.is_none() {
            passthrough::request_headers(client)
        } else {
            let mut headers = HeaderMap::new();
            if let Some(version) = client.get("anthropic-version") {
                headers.insert("anthropic-version", version.clone());
            }
            if let Some(beta) = beta {
                headers.insert("anthropic-beta", beta);
            }
            headers
        };
        if self.oauth_messages.is_some() {
            return headers;
        }
        if self.direct_oauth.is_some() {
            headers.insert(
                header::USER_AGENT,
                HeaderValue::from_static(anthropic_oauth::USER_AGENT),
            );
        }
        if self.bearer {
            let mut bytes = b"Bearer ".to_vec();
            bytes.extend_from_slice(token.as_bytes());
            let mut value = HeaderValue::from_bytes(&bytes).expect("validated account token");
            value.set_sensitive(true);
            headers.insert(header::AUTHORIZATION, value);
        } else {
            headers.insert("x-api-key", token.clone());
        }
        if self.antigravity_model.is_some() {
            headers.insert("x-api-key", token.clone());
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            return headers;
        }
        for (name, default) in [
            ("content-type", "application/json"),
            ("anthropic-version", "2023-06-01"),
        ] {
            if headers.get(name).is_none_or(HeaderValue::is_empty) {
                headers.insert(name, HeaderValue::from_static(default));
            }
        }
        for (name, value) in &self.overrides {
            headers.insert(name, value.clone());
        }
        headers
    }
}

pub(super) fn uses_bearer(base: &str, scheme: Option<&str>) -> bool {
    scheme.is_some_and(|s| s.trim() == "authorization_bearer") || ollama_base(base)
}

pub(super) fn ollama_base(base: &str) -> bool {
    let base = base.trim().trim_end_matches('/');
    let Some((scheme, rest)) = base.split_once("://") else {
        return false;
    };
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    scheme.eq_ignore_ascii_case("https")
        && matches!(path, "" | "v1")
        && matches!(
            authority.to_ascii_lowercase().as_str(),
            "ollama.com" | "ollama.com:443" | "www.ollama.com" | "www.ollama.com:443"
        )
}
pub(crate) enum Unavailable {
    Channel,
    Storage,
    Capacity,
    Empty,
    Model,
}

fn approved_base(
    configured: &str,
    origin: Option<&str>,
    policy: &crate::gemini_config::UpstreamPolicy,
) -> Option<(reqwest::Url, bool)> {
    const OFFICIAL: &str = "https://api.anthropic.com";
    let raw = configured.trim();
    if configured.is_empty() || raw.trim_end_matches('/') == OFFICIAL && origin.is_some() {
        return Some((reqwest::Url::parse(OFFICIAL).ok()?, false));
    }
    let (_, authority) = raw.split_once("://")?;
    if authority.is_empty() || authority.starts_with(['/', '?', '#']) || raw.contains('\\') {
        return None;
    }
    if let Some(origin) = origin {
        let url = reqwest::Url::parse(raw).ok()?;
        return (url.origin().ascii_serialization() == origin
            && url.username().is_empty()
            && url.password().is_none())
        .then_some((url, false));
    }
    Some((policy.validated_base(raw)?, !policy.allow_private_hosts))
}

pub(crate) fn mapped<'a>(map: &'a BTreeMap<String, String>, model: &str) -> Option<&'a str> {
    map.get(model).map(String::as_str).or_else(|| {
        map.iter()
            .filter_map(|(k, v)| {
                k.strip_suffix('*')
                    .filter(|p| model.starts_with(p))
                    .map(|p| (p.len(), v.as_str()))
            })
            .max_by_key(|(n, _)| *n)
            .map(|(_, v)| v)
    })
}
pub(crate) fn retired(model: &str) -> bool {
    model.split('/').any(|part| {
        let norm = part.trim().to_ascii_lowercase().replace('_', "-");
        if !norm.starts_with("gpt") {
            return false;
        }
        let norm = norm
            .split(|c: char| c == '-' || c.is_whitespace())
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let norm = norm
            .strip_prefix("gpt")
            .unwrap_or("")
            .trim_start_matches('-');
        let Some(ver) = norm.strip_prefix('5') else {
            return false;
        };
        let ver = ver.strip_prefix(['.', '-']).unwrap_or(ver);
        ver.strip_prefix(['4', '5'])
            .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_digit()))
    })
}

pub(crate) enum SelectedRoute {
    BedrockCountUnsupported { account_id: String },
    Ready(Box<Route>),
    Refresh(anthropic_oauth::Renewal),
}

pub(crate) struct Selection<'a> {
    pub zone: chrono_tz::Tz,
    pub session_tag: Option<&'a [u8]>,
    pub profit_gate: Option<&'a super::profit_control::Gate>,
    pub channel: &'a crate::model_channels::Routing,
    pub group: Option<&'a str>,
    pub pool: &'a super::scheduling_pool::Pool,
    pub model: &'a str,
    pub request_model: &'a str,
    pub receipt: Option<&'a str>,
    pub excluded: &'a [String],
    pub exact_owner: bool,
    pub oauth_only: bool,
    pub allow_refresh: bool,
    pub paid: bool,
    pub reset_after_us: Option<i64>,
}

pub(crate) async fn select(
    db: &mut SqliteConnection,
    keys: &Keys,
    selection: Selection<'_>,
    origin: Option<&str>,
    policy: &crate::gemini_config::UpstreamPolicy,
) -> Result<SelectedRoute, Unavailable> {
    let Selection {
        zone,
        session_tag,
        profit_gate,
        channel,
        group,
        pool,
        model,
        request_model,
        excluded,
        receipt,
        exact_owner,
        oauth_only,
        allow_refresh,
        paid,
        reset_after_us,
    } = selection;
    let preferred = model_routing::ids(db, group, model).await?;
    let bound: Option<String> = if let Some(tag) = session_tag {
        sqlx::query_scalar("SELECT account_id FROM anthropic_session_bindings WHERE group_key=? AND session_tag=? AND expires_at>unixepoch()
            AND (imported_expires_ms IS NULL OR imported_expires_ms>CAST(round(unixepoch('subsec')*1000) AS INTEGER))")
            .bind(group.unwrap_or_default()).bind(tag).fetch_optional(&mut *db).await.map_err(|_| Unavailable::Storage)?
    } else {
        None
    };
    let candidates=sqlx::query_as::<_,(String,String,Option<String>,bool,Vec<u8>,Option<i64>,i64,i64)>(
        concat!("WITH inflight AS (
             SELECT account_id,count(*) AS occupied FROM native_dispatch_occupancy
             WHERE ?3 AND id IS NOT ?5 GROUP BY account_id
         )
         SELECT a.id,a.account_type,a.proxy_id,
                coalesce(d.fable_limit_until>unixepoch(),0),d.credential_tag,
                CASE WHEN typeof(d.rate_units)='integer' THEN d.rate_units END,d.concurrency,coalesce(r.requests,0),
                coalesce(i.occupied,0)*100 / coalesce(d.load_factor,max(d.concurrency,1)) AS load_percent,
                CASE WHEN ?4 IS NOT NULL AND a.id NOT IN (SELECT value FROM json_each(?2)) THEN
                    (SELECT w.end_us FROM current_account_session_windows w WHERE w.account_id=a.id AND w.end_us>?4)
                END AS next_reset
         FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
         LEFT JOIN anthropic_account_rpm r ON r.account_id=a.id AND r.minute=unixepoch()/60
         LEFT JOIN inflight i ON i.account_id=a.id
         WHERE a.platform='anthropic' AND a.deleted_at IS NULL AND d.status='active' AND d.schedulable=1
           AND coalesce(d.temp_unschedulable_until,0)<=unixepoch()
           AND (d.rate_limit_reset_at IS NULL OR d.rate_limit_reset_at<=unixepoch())
           AND (d.overload_until IS NULL OR d.overload_until<=unixepoch())
           AND (d.auto_pause=0 OR d.expires_at IS NULL OR d.expires_at>unixepoch())
           AND ", super::scheduling_pool::includes!("a.id", "?1", "?6"), "
         ORDER BY (d.concurrency>0 AND coalesce(i.occupied,0)>=d.concurrency),
           (load_percent>=100),a.id IN (SELECT value FROM json_each(?2)) DESC,
           d.priority,next_reset ASC NULLS LAST,load_percent,(a.id IS ?7) DESC,d.last_used_us ASC NULLS FIRST,
           CASE WHEN ?3 THEN random() END,a.id")
    ).bind(pool.group_ids_json.as_deref()).bind(preferred).bind(paid).bind(reset_after_us).bind(receipt).bind(pool.platform_wide).bind(bound.as_deref()).fetch_all(&mut *db).await.map_err(|_| Unavailable::Storage)?;
    let mut channel_restricted = false;
    let mut mismatch = false;
    let mut incomplete = false;
    // Keep only scheduling metadata in the ranked list. Read the encrypted
    // credential envelope and session counts only for candidates we visit.
    for (id, kind, proxy, fable_limited, credential_tag, rate, concurrency, current_rpm) in
        candidates
    {
        if excluded.contains(&id) || profit_gate.is_some_and(|gate| !gate.allows(rate)) {
            continue;
        }
        let oauth = matches!(kind.as_str(), "oauth" | "setup-token");
        let vertex = kind == "service_account";
        let bedrock = kind == "bedrock";
        if !oauth && (oauth_only || !(kind == "apikey" || vertex || bedrock)) {
            incomplete = true;
            continue;
        }
        let cipher: Vec<u8> =
            sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
                .bind(&id)
                .fetch_one(&mut *db)
                .await
                .map_err(|_| Unavailable::Storage)?;
        let mut data = super::crypto::open(keys, &id, &cipher).map_err(|_| Unavailable::Storage)?;
        if let Some(extra) = &mut data.extra {
            super::protection::omit_concurrency_metadata(extra);
        }
        let extra = |key: &str| data.extra.as_ref().and_then(|e| e.get(key));
        if oauth
            && !capacity::allows_rpm(
                data.extra.as_ref(),
                concurrency,
                current_rpm,
                bound.as_deref() == Some(id.as_str()),
            )
        {
            incomplete = true;
            continue;
        }
        let passthrough = kind == "apikey"
            && extra(super::anthropic_apikey::PASSTHROUGH).and_then(Value::as_bool) == Some(true);
        let Some(meter_quota) = (if oauth || vertex {
            Some(false)
        } else {
            super::quota::eligibility(data.extra.as_ref(), std::time::SystemTime::now().into())
        }) else {
            incomplete = true;
            continue;
        };
        if data.extra.as_ref().is_some_and(|o| {
            o.keys().any(|k| {
                !super::quota::known_field(k)
                    && !(oauth
                        && matches!(k.as_str(), "org_uuid" | "account_uuid" | "email_address"))
                    && !matches!(
                        k.as_str(),
                        "window_cost_limit"
                            | "window_cost_sticky_reserve"
                            | "base_rpm"
                            | "rpm_strategy"
                            | "rpm_sticky_buffer"
                            | "user_msg_queue_mode"
                            | "user_msg_queue_enabled"
                            | "max_sessions"
                            | "session_idle_timeout_minutes"
                    )
                    && !super::ollama::MANAGED_FIELDS.contains(&k.as_str())
                    && !matches!(
                        k.as_str(),
                        super::opencode::usage::AUTO | super::opencode::usage::SNAPSHOT
                    )
                    && !super::scheduling_threshold::ANTHROPIC_USAGE_FIELDS.contains(&k.as_str())
                    && !matches!(
                        k.as_str(),
                        "model_fingerprint"
                            | "model_rate_limits"
                            | super::anthropic_apikey::PASSTHROUGH
                            | super::anthropic_apikey::WEB_SEARCH
                            | "custom_base_url_enabled"
                            | "custom_base_url"
                            | "cache_ttl_override_enabled"
                            | "cache_ttl_override_target"
                            | super::anthropic_apikey::AUTH_SCHEME
                            | super::dto::REQUEST_ID_HEADER
                            | "upstream_billing_probe_enabled"
                            | "upstream_billing_rate_sync_enabled"
                            | "upstream_billing_probe"
                    )
            }) || o
                .get("model_rate_limits")
                .is_some_and(|v| !v.is_null() && !v.is_object())
        }) || data.credentials.keys().any(|k| {
            !(bedrock
                && matches!(
                    k.as_str(),
                    "auth_mode"
                        | "aws_region"
                        | "aws_force_global"
                        | "aws_access_key_id"
                        | "aws_secret_access_key"
                        | "aws_session_token"
                ))
                && !(vertex
                    && matches!(
                        k.as_str(),
                        "service_account_json"
                            | "service_account"
                            | "project_id"
                            | "location"
                            | "vertex_location"
                            | "vertex_model_locations"
                            | "tier_id"
                            | "client_email"
                    ))
                && !(oauth && anthropic_oauth::credential_field(k))
                && !matches!(
                    k.as_str(),
                    "api_key"
                        | super::scheduling_threshold::OVERRIDE
                        | "base_url"
                        | "model_mapping"
                        | "model_forwarding"
                        | "intercept_warmup_requests"
                        | super::header_overrides::ENABLED
                        | super::header_overrides::MAPPING
                        | "login_username"
                        | "login_password"
                        | "login_totp_secret"
                        | "temp_unschedulable_enabled"
                        | "temp_unschedulable_rules"
                        | "custom_error_codes"
                        | "pool_mode"
                        | "pool_mode_retry_count"
                        | "pool_mode_retry_status_codes"
                        | "custom_error_codes_enabled"
                )
        }) {
            incomplete = true;
            continue;
        }
        let map = |field| -> Result<BTreeMap<String, String>, Unavailable> {
            data.credentials
                .get(field)
                .filter(|v| !v.is_null())
                .map(|v| serde_json::from_value(v.clone()).map_err(|_| Unavailable::Storage))
                .transpose()
                .map(Option::unwrap_or_default)
        };
        let mapping = map("model_mapping")?;
        // An ownership-based composite decision authorizes only actual claimants,
        // not a higher-priority wildcard or default account on the same platform.
        if exact_owner && mapping.get(model).is_none_or(|v| v.trim().is_empty()) {
            mismatch = true;
            continue;
        }
        // Account-level model_forwarding is an OpenAI-only setting in the fixed source.
        let scheduled = match mapped(&mapping, model) {
            Some(v) => v,
            None if mapping.is_empty() || bedrock => model,
            None => {
                mismatch = true;
                continue;
            }
        };
        if channel.upstream_restricted("anthropic", scheduled) {
            channel_restricted = true;
            continue;
        }
        let target = if model == request_model {
            scheduled
        } else {
            mapped(&mapping, request_model).unwrap_or(request_model)
        };
        if fable_limited
            && [model, scheduled, request_model, target]
                .iter()
                .any(|s| s.to_ascii_lowercase().contains("fable"))
        {
            incomplete = true;
            continue;
        }
        if [scheduled, target]
            .iter()
            .any(|s| s.trim().is_empty() || retired(s))
        {
            mismatch = true;
            continue;
        }
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        if super::temp_rules::model_blocked(data.extra.as_ref(), scheduled, now)
            || (scheduled != target
                && super::temp_rules::model_blocked(data.extra.as_ref(), target, now))
        {
            incomplete = true;
            continue;
        }
        // The pinned count handler rejects a selected Bedrock account before
        // preparing credentials, opening a transport or recording message usage.
        if !paid && bedrock {
            return Ok(SelectedRoute::BedrockCountUnsupported { account_id: id });
        }
        let custom_relay =
            oauth && extra("custom_base_url_enabled").and_then(Value::as_bool) == Some(true);
        let configured = if custom_relay {
            let Some(raw) = extra("custom_base_url")
                .and_then(Value::as_str)
                .filter(|v| !v.trim().is_empty())
            else {
                incomplete = true;
                continue;
            };
            raw
        } else {
            match data.credentials.get("base_url").filter(|_| !oauth) {
                None | Some(Value::Null) => "",
                Some(v) => v.as_str().ok_or(Unavailable::Storage)?,
            }
        };
        let vertex_target = if vertex {
            let Some(target) = vertex_messages::VertexMessages::new(&data, target) else {
                incomplete = true;
                continue;
            };
            Some(Box::new(target))
        } else {
            None
        };
        let bedrock_target = if bedrock {
            let matched = mapped(&mapping, request_model).is_some();
            let Some(target) = super::connection_test::bedrock::mapped_destination(
                &data.credentials,
                target,
                matched,
            )
            .ok() else {
                incomplete = true;
                continue;
            };
            Some(target)
        } else {
            None
        };
        let base = if let Some((_, url)) = &bedrock_target {
            Some((url.clone(), false))
        } else {
            match &vertex_target {
                Some(vertex) => Some((
                    if paid {
                        vertex.url(true)
                    } else {
                        vertex.count_url()
                    },
                    false,
                )),
                None => approved_base(configured, origin, policy),
            }
        };
        let Some((base, check_address)) = base else {
            incomplete = true;
            continue;
        };
        let endpoint = if vertex || bedrock {
            Some(base.clone())
        } else if paid {
            super::anthropic_apikey::messages_endpoint(&base, custom_relay).ok()
        } else {
            super::anthropic_apikey::count_tokens_url(&base).ok()
        };
        let Some(mut endpoint) = endpoint else {
            incomplete = true;
            continue;
        };
        // The pinned scheduler treats a missing window observation as a soft
        // limit miss. Wallet, subscription and key admission remain independent.
        if oauth
            && let Some(limit) = capacity::WindowCost::read(data.extra.as_ref())
            && let Some(spent) = crate::usage_history::account_window_cost(db, &id, zone).await
            && !limit.allows(spent, bound.as_deref() == Some(id.as_str()))
        {
            incomplete = true;
            continue;
        }
        let session_limit = if paid && oauth && session_tag.is_some() {
            sessions::SessionLimit::read(data.extra.as_ref())
        } else {
            None
        };
        if let (Some(limit), Some(tag)) = (&session_limit, session_tag)
            && !limit
                .allows(db, &id, tag)
                .await
                .map_err(|_| Unavailable::Storage)?
        {
            incomplete = true;
            continue;
        }
        let token = data
            .credentials
            .get(if oauth { "access_token" } else { "api_key" })
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| s.parse::<axum::http::HeaderValue>().ok());
        if oauth {
            let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
            let expiry = super::refresh::grok::expiry(&data.credentials);
            if allow_refresh
                && kind == "oauth"
                && (token.is_none()
                    || expiry.is_some_and(|end| end <= now + chrono::Duration::minutes(3)))
                && anthropic_oauth::can_refresh(&data.credentials)
            {
                return Ok(SelectedRoute::Refresh(anthropic_oauth::Renewal::new(
                    id, cipher,
                )));
            }
            // The fixed provider falls back to its stored grant after a failed renewal.
            // Account expiry and cooldown are independently enforced by the selection query.
        }
        let authorization = if bedrock {
            Authorization::Bedrock(Box::new(bedrock::Account::new(
                &data.credentials,
                scheduled,
            )))
        } else {
            match (vertex_target, token) {
                (Some(vertex), _) => Authorization::Vertex(vertex),
                (None, Some(mut token)) => {
                    token.set_sensitive(true);
                    Authorization::Stored(token)
                }
                (None, None) => {
                    incomplete = true;
                    continue;
                }
            }
        };
        let request_id_header = data
            .extra
            .as_ref()
            .and_then(|extra| extra.get(super::dto::REQUEST_ID_HEADER))
            .and_then(|value| super::dto::request_id_header(value).ok().flatten())
            .and_then(|name| axum::http::HeaderName::from_bytes(name.as_bytes()).ok());
        let proxy = match proxy {
            Some(id) => Some(
                crate::proxies::ForwardProxy::load_with_relay(
                    db,
                    keys,
                    &id,
                    custom_relay.then_some(&mut endpoint),
                )
                .await
                .map_err(|_| Unavailable::Storage)?,
            ),
            None => None,
        };
        let direct_oauth = if oauth {
            Some(anthropic_oauth::DirectOAuth::load(db, &kind, custom_relay, &data).await?)
        } else {
            None
        };
        return Ok(SelectedRoute::Ready(Box::new(Route {
            direct_oauth,
            session_binding: session_tag.map(|tag| {
                capacity::Binding::new(group, tag, profit_gate.is_some(), session_limit)
            }),
            proxy,
            web_search_override: match extra(super::anthropic_apikey::WEB_SEARCH).filter(|_| !oauth)
            {
                Some(Value::Bool(true)) => Some(true),
                Some(Value::String(mode)) if mode == "enabled" => Some(true),
                Some(Value::String(mode)) if mode == "disabled" => Some(false),
                _ => None,
            },
            intercept_warmup: data
                .credentials
                .get("intercept_warmup_requests")
                .and_then(Value::as_bool)
                == Some(true),
            account_id: id,
            ollama_usage_group: super::ollama::group(keys, "anthropic", &kind, &data.credentials),
            meter_quota,
            authorization,
            profile_meter: None,
            model: bedrock_target.map_or_else(|| target.to_owned(), |(model, _)| model),
            destination: super::http_destination::Destination::new(&base, endpoint, check_address),
            pool: if oauth || vertex {
                None
            } else {
                pool::PoolMode::read(&data.credentials)
            },
            rules: super::temp_rules::read(&data.credentials),
            handled_codes: handled_codes(&data.credentials),
            credential_tag,
            request_id_header: request_id_header.or_else(|| {
                bedrock.then(|| axum::http::HeaderName::from_static("x-amzn-requestid"))
            }),
            overrides: if oauth {
                HeaderMap::new()
            } else {
                super::header_overrides::effective(&data.credentials)
            },
            passthrough,
            antigravity_model: None,
            oauth_messages: None,
            bearer: oauth
                || uses_bearer(
                    configured,
                    extra(super::anthropic_apikey::AUTH_SCHEME).and_then(Value::as_str),
                ),
        })));
    }
    Err(if channel_restricted {
        Unavailable::Channel
    } else if mismatch && !incomplete && group.is_some() {
        Unavailable::Model
    } else if !mismatch && !incomplete {
        Unavailable::Empty
    } else {
        Unavailable::Capacity
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nonempty_malformed_origin_never_falls_back_to_official() {
        let extra = Some("http://127.0.0.1:8490");
        let select =
            |raw| approved_base(raw, extra, &Default::default()).map(|(url, _)| url.to_string());
        for invalid in [
            "//",
            "/",
            "https://unapproved.invalid",
            "http://user@127.0.0.1:8490/tenant",
            "http://127.0.0.1:8491/tenant",
        ] {
            assert!(select(invalid).is_none());
        }
        assert_eq!(select("").as_deref(), Some("https://api.anthropic.com/"));
        assert_eq!(
            select("http://127.0.0.1:8490/tenant/").as_deref(),
            Some("http://127.0.0.1:8490/tenant/")
        );
        let policy = Default::default();
        assert!(approved_base("https://unapproved.invalid", None, &policy).is_none());
        assert!(
            approved_base("https://api.anthropic.com/tenant", None, &policy)
                .unwrap()
                .1
        );
    }
}
