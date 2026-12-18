use super::{
    Fault, audited,
    events::{self, Filter},
    failure, invalid, writer,
};
use crate::{Store, auth::scoped::AdminCredential, proxies, settings::smtp};
use axum::{
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    response::Response,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

const PURPOSE: &[u8] = b"prompt_audit:delete_confirmation:v1";
fn preview_error() -> Fault {
    invalid("prompt_audit_delete_preview_invalid", "删除预览筛选无效")
}
fn confirm_error() -> Fault {
    invalid(
        "prompt_audit_delete_confirmation_invalid",
        "删除确认无效或已过期",
    )
}

// Keep the fixed upstream field order when serializing the filter hash.
#[derive(Deserialize, Serialize, Default)]
#[serde(default)]
struct Criteria {
    #[serde(skip_serializing_if = "Option::is_none")]
    decision: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    risk_level: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    group_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    user_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    api_key_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    keyword: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    start_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    end_at: Option<String>,
}
impl Criteria {
    fn normalize(&mut self) -> Option<Filter> {
        for field in [
            &mut self.decision,
            &mut self.risk_level,
            &mut self.endpoint,
            &mut self.request_id,
            &mut self.prompt_hash,
            &mut self.keyword,
        ] {
            *field = field
                .take()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
        }
        for field in [
            &mut self.decision,
            &mut self.risk_level,
            &mut self.prompt_hash,
        ]
        .into_iter()
        .flatten()
        {
            *field = field.to_lowercase();
        }
        for value in [&self.group_id, &self.user_id, &self.api_key_id]
            .into_iter()
            .flatten()
        {
            uuid::Uuid::parse_str(value).ok()?;
        }
        let start = DateTime::parse_from_rfc3339(self.start_at.as_deref()?)
            .ok()?
            .to_utc();
        let end = DateTime::parse_from_rfc3339(self.end_at.as_deref()?)
            .ok()?
            .to_utc();
        if start >= end {
            return None;
        }
        self.start_at = Some(go_time(start));
        self.end_at = Some(go_time(end));
        let fields = serde_json::to_value(&*self).ok()?;
        let mut query = form_urlencoded::Serializer::new(String::new());
        for (key, value) in fields.as_object()? {
            query.append_pair(key, value.as_str()?);
        }
        Filter::parse(&query.finish()).ok()
    }
    fn hash(&self, max: &str) -> String {
        #[derive(Serialize)]
        struct Payload<'a> {
            filter: &'a Criteria,
            snapshot_max_id: &'a str,
        }
        let raw = serde_json::to_string(&Payload {
            filter: self,
            snapshot_max_id: max,
        })
        .expect("string fields");
        // Go encoding/json HTML-escapes these characters before SHA-256.
        let raw = raw
            .replace('&', "\\u0026")
            .replace('<', "\\u003c")
            .replace('>', "\\u003e")
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029");
        hex::encode(Sha256::digest(raw))
    }
}
fn go_time(time: DateTime<Utc>) -> String {
    let value = time.to_rfc3339_opts(chrono::SecondsFormat::Nanos, true);
    let value = value
        .trim_end_matches('Z')
        .trim_end_matches('0')
        .trim_end_matches('.');
    format!("{value}Z")
}

#[derive(Serialize, Deserialize)]
struct Claims {
    sequence: i64,
    admin_id: String,
    snapshot_max_id: String,
    filter_hash: String,
    expires_at: DateTime<Utc>,
}
fn now() -> DateTime<Utc> {
    std::time::SystemTime::now().into()
}

pub(super) async fn preview(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Fault> {
    let mut tx = store.0.begin().await?;
    let admin = match writer(&mut tx, &actor).await {
        Ok(id) => id,
        Err(e) => return Ok(e),
    };
    let Ok(mut criteria) = serde_json::from_slice::<Criteria>(&proxies::body_bytes(body)?) else {
        return Ok(failure(preview_error(), json!({})));
    };
    let Some(filter) = criteria.normalize() else {
        return Ok(failure(preview_error(), json!({})));
    };
    let (count, max, sequence) = filter.bounds(&mut tx).await?;
    tx.commit().await?;
    let hash = criteria.hash(&max);
    let expires_at = now() + chrono::Duration::minutes(5);
    let claims = Claims {
        sequence,
        admin_id: admin,
        snapshot_max_id: max.clone(),
        filter_hash: hash.clone(),
        expires_at,
    };
    let token = smtp::seal_setting(
        &store,
        PURPOSE,
        &serde_json::to_string(&claims).map_err(|_| Fault::Storage)?,
    )
    .map_err(|_| Fault::Storage)?;
    let fields = json!({"matched_count":count,"snapshot_max_id":max,"filter_hash":hash});
    let mut response = fields.clone();
    response["filter_summary"] = json!(criteria);
    response["confirmation_token"] = json!(hex::encode(token));
    response["expires_at"] = json!(expires_at);
    Ok(audited(proxies::success(response), fields, true, None))
}

#[derive(Deserialize)]
struct Confirmation {
    filter: Criteria,
    snapshot_max_id: String,
    filter_hash: String,
    confirmation_token: String,
    confirm: bool,
}
impl Confirmation {
    fn validate(&mut self, store: &Store, admin: &str) -> Option<(Filter, i64)> {
        if !self.confirm || self.confirmation_token.len() > 8192 {
            return None;
        }
        let token = hex::decode(self.confirmation_token.trim()).ok()?;
        let payload = smtp::open_setting(store, PURPOSE, &token).ok()?;
        let claims: Claims = serde_json::from_slice(&payload).ok()?;
        let filter = self.filter.normalize()?;
        (claims.admin_id == admin
            && claims.expires_at > now()
            && claims.snapshot_max_id == self.snapshot_max_id
            && claims.filter_hash == self.filter_hash
            && self.filter.hash(&self.snapshot_max_id) == self.filter_hash)
            .then_some((filter, claims.sequence))
    }
}
pub(super) async fn confirm(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Fault> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let admin = match writer(&mut tx, &actor).await {
        Ok(id) => id,
        Err(e) => return Ok(e),
    };
    let Ok(mut request) = serde_json::from_slice::<Confirmation>(&proxies::body_bytes(body)?)
    else {
        return Ok(failure(confirm_error(), json!({})));
    };
    let Some((filter, sequence)) = request.validate(&store, &admin) else {
        return Ok(failure(confirm_error(), json!({})));
    };
    let mut deleted_events = 0;
    let mut deleted_jobs = 0;
    loop {
        let ids = filter
            .batch_ids(&mut tx, &request.snapshot_max_id, sequence)
            .await?;
        if !ids.is_empty() {
            let result = events::remove(&mut tx, &ids).await?;
            deleted_events += result.deleted_events;
            deleted_jobs += result.deleted_jobs;
        }
        tx.commit().await?;
        if ids.len() < 200 {
            break;
        }
        tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        if let Err(e) = writer(&mut tx, &actor).await {
            return Ok(e);
        }
    }
    let result = json!({"deleted_events":deleted_events,"deleted_jobs":deleted_jobs});
    let fields = json!({"snapshot_max_id":request.snapshot_max_id,"filter_hash":request.filter_hash,"confirm":true,"deleted_events":deleted_events,"deleted_jobs":deleted_jobs});
    Ok(audited(proxies::success(result), fields, true, None))
}
