use super::{
    Fault,
    config::{Config, Hit},
};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
    usage_history::{ListParams, list_pagination},
};
use axum::{
    extract::{Path, RawQuery, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

#[derive(Clone, Copy)]
pub(crate) struct CheckInput<'a> {
    pub user: &'a str,
    pub key: &'a str,
    pub group: Option<&'a str>,
    pub endpoint: &'a str,
    pub provider: &'a str,
    pub model: &'a str,
}
// Catch named short tokens and token prefixes before the general diagnostic scrubber
// truncates the input. In particular a prefix at the truncation boundary must stay private.
pub fn excerpt(text: &str) -> String {
    static PRIVATE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b(?:(?:api[_-]?key|(?:access|refresh|session|id)[_-]?token|session|token|pwd|cookie|authorization)\s*[:=]|(?:sk|sess|rk|pk|ak|api|key|token|secret)[_-][a-z0-9._~+/=-]{12,}|eyJ[a-z0-9_-]{8,}\.)").unwrap()
    });
    if PRIVATE.is_match(text) {
        "[redacted]".into()
    } else {
        crate::monitor_sample(text)
    }
}
pub(super) struct Event {
    user: String,
    key: String,
    pub(super) group: Option<String>,
    ban_threshold: i64,
    auto_ban: bool,
    email_on_hit: bool,
    window_hours: i64,
    exclude_cyber: bool,
    pub(super) detail: Value,
    pub(super) record_hash: Option<String>,
    endpoint: String,
    pub(super) queued: Option<std::time::Instant>,
}

impl Event {
    pub(super) fn new(input: &CheckInput<'_>, cfg: &Config, text: &str) -> Self {
        let policy = &cfg.policy;
        let mut detail = json!({
            "request_id":crate::settings::ops::system_logs::access::request_id(),
            "user_id":input.user,"api_key_id":input.key,"endpoint":input.endpoint,"provider":input.provider,
            "model":excerpt(input.model),"mode":policy.mode,"action":"allow","flagged":false,"highest_category":"",
            "highest_score":0.0,"matched_keyword":"","category_scores":{},"threshold_snapshot":cfg.profiles[&cfg.engine].thresholds,
            "input_excerpt":excerpt(text),"error":"","email_sent":false
        });
        if let Some(group) = input.group {
            detail["group_id"] = json!(group);
        }
        Self {
            user: input.user.into(),
            key: input.key.into(),
            group: input.group.map(str::to_owned),
            window_hours: policy.violation_window_hours,
            ban_threshold: policy.ban_threshold,
            auto_ban: policy.auto_ban_enabled,
            email_on_hit: policy.email_on_hit,
            exclude_cyber: policy.cyber_policy_exclude_from_ban_count,
            endpoint: input.endpoint.into(),
            record_hash: None,
            detail,
            queued: Some(std::time::Instant::now()),
        }
    }
    pub(super) fn refresh_policy(&mut self, cfg: &Config) {
        let p = &cfg.policy;
        self.ban_threshold = p.ban_threshold;
        self.auto_ban = p.auto_ban_enabled;
        self.email_on_hit = p.email_on_hit;
        self.window_hours = p.violation_window_hours;
        self.exclude_cyber = p.cyber_policy_exclude_from_ban_count;
        self.detail["mode"] = json!(p.mode);
        self.detail["threshold_snapshot"] = json!(cfg.profiles[&cfg.engine].thresholds);
    }
    pub(super) fn keyword(input: &CheckInput<'_>, cfg: &Config, hit: &Hit<'_>) -> Self {
        let mut event = Self::new(input, cfg, &hit.text);
        event.rule("keyword_block", "keyword");
        event.detail["matched_keyword"] = json!(excerpt(hit.keyword));
        event
    }
    pub(super) fn classifier_result(&mut self, v: &Value) {
        self.detail["highest_score"] = v["highest_score"].clone();
        self.detail["highest_category"] =
            json!(excerpt(v["highest_category"].as_str().unwrap_or("")));
        let mut scores = serde_json::Map::new();
        for (category, score) in v["category_scores"].as_object().into_iter().flatten() {
            scores.insert(excerpt(category), score.clone());
        }
        self.detail["category_scores"] = Value::Object(scores);
        self.detail["engine_meta"] = v["engine_meta"].clone();
        self.detail["engine_meta"]["model"] =
            json!(excerpt(v["engine_meta"]["model"].as_str().unwrap_or("")));
    }
    pub(super) fn rule(&mut self, action: &str, category: &str) {
        self.detail["action"] = json!(action);
        self.detail["highest_category"] = json!(category);
        self.detail["flagged"] = true.into();
        self.detail["highest_score"] = json!(1.0);
        self.detail["category_scores"] = json!({(category):1.0});
    }
    pub(super) fn start(&mut self) {
        if let Some(at) = self.queued.take() {
            self.detail["queue_delay_ms"] = json!(at.elapsed().as_millis() as u64);
        }
    }
}
pub(super) async fn record_hit(store: &Store, mut event: Event) -> Result<(), Fault> {
    event.start();
    let flagged = event.detail["flagged"] == true;
    let action = event.detail["action"]
        .as_str()
        .ok_or(Fault::Storage)?
        .to_owned();
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let micros = now.timestamp_micros();
    let since = micros.saturating_sub(event.window_hours.saturating_mul(3_600_000_000));
    if let Some(hash) = event.record_hash {
        sqlx::query(
            "INSERT INTO content_moderation_hashes(input_hash) VALUES(?) ON CONFLICT DO NOTHING",
        )
        .bind(hash)
        .execute(&mut *tx)
        .await?;
    }
    let count: i64 = if flagged && action != "hash_block" {
        sqlx::query_scalar("SELECT 1+COUNT(*) FROM content_moderation_logs WHERE user_id=?1 AND flagged=1 AND action<>'hash_block'
        AND (?2=0 OR action<>'cyber_policy') AND created_us>=?3 AND created_us>COALESCE((SELECT MAX(created_us) FROM content_moderation_logs WHERE user_id=?1 AND auto_banned=1),-1)")
        .bind(&event.user).bind(event.exclude_cyber).bind(since).fetch_one(&mut *tx).await?
    } else {
        0
    };
    let (user_email,key_name,group_name,status,role,live):(String,String,String,String,String,bool)=sqlx::query_as(
        "SELECT u.email,k.name,COALESCE(g.name,''),u.status,u.role,u.deleted_at IS NULL FROM users u
         JOIN personal_keys k ON k.id=? AND k.user_id=u.id LEFT JOIN groups g ON g.id=? WHERE u.id=?")
        .bind(&event.key).bind(&event.group).bind(&event.user).fetch_one(&mut *tx).await?;
    let ban = live && event.auto_ban && count >= event.ban_threshold && role != "admin";
    let just_banned = ban && status != "disabled";
    if just_banned {
        sqlx::query("UPDATE users SET status='disabled',updated_at=? WHERE id=?")
            .bind(now.to_rfc3339())
            .bind(&event.user)
            .execute(&mut *tx)
            .await?;
    }
    let id = uuid::Uuid::new_v4().to_string();
    let mut detail = event.detail;
    detail["id"] = json!(id);
    detail["user_email"] = json!(user_email);
    detail["api_key_name"] = json!(excerpt(&key_name));
    detail["group_name"] = json!(excerpt(&group_name));
    detail["violation_count"] = json!(count);
    detail["auto_banned"] = json!(ban);
    detail["created_at"] = json!(now);

    sqlx::query("INSERT INTO content_moderation_logs(id,user_id,group_id,endpoint,action,flagged,auto_banned,created_us,detail) VALUES(?,?,?,?,?,?,?,?,?)")
        .bind(&id).bind(&event.user).bind(&event.group).bind(event.endpoint).bind(action).bind(flagged).bind(ban).bind(micros).bind(detail.to_string()).execute(&mut *tx).await?;
    tx.commit().await?;
    if live && count > 0 && (event.email_on_hit || just_banned) && !user_email.trim().is_empty() {
        super::notice::deliver(
            store,
            &detail,
            event.ban_threshold,
            event.email_on_hit,
            just_banned,
        )
        .await;
    }
    Ok(())
}

fn date(raw: &str, end: bool) -> Result<Option<i64>, Fault> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    if let Ok(t) = DateTime::parse_from_rfc3339(raw) {
        return Ok(Some(t.timestamp_micros()));
    }
    let bad = || Fault::Bad(if end { "Invalid to" } else { "Invalid from" });
    if raw.len() != 10 {
        return Err(bad());
    }
    let date = NaiveDate::parse_from_str(raw, "%Y-%m-%d").map_err(|_| bad())?;
    let midnight = date
        .and_hms_opt(0, 0, 0)
        .ok_or_else(bad)?
        .and_utc()
        .timestamp_micros();
    Ok(Some(if end {
        midnight + 86_400_000_000 - 1
    } else {
        midnight
    }))
}
pub(super) async fn list(
    State(store): State<Store>,
    actor: AdminCredential,
    RawQuery(query): RawQuery,
) -> Result<Response, Fault> {
    let mut tx = store.0.begin().await?;
    if let Err(e) = actor.actor_on(&mut tx, ScopedPermission::FullAccess).await {
        return Ok(e.into_response());
    }
    let params = ListParams::parse(query.as_deref().unwrap_or_default());
    let data = history(&mut tx, &params).await?;
    tx.commit().await?;
    Ok(proxies::success(data))
}
async fn history(db: &mut SqliteConnection, params: &ListParams<'_>) -> Result<Value, Fault> {
    let (page, size) = list_pagination(params, 100);
    let group = params.raw("group_id").trim();
    let group = if group.is_empty() {
        None
    } else {
        Some(
            uuid::Uuid::parse_str(group)
                .map_err(|_| Fault::Bad("Invalid group_id"))?
                .to_string(),
        )
    };
    let from = date(params.raw("from"), false)?;
    let to = date(params.raw("to"), true)?;
    let endpoint = params.raw("endpoint").trim();
    let search = params.raw("search").trim();
    let result = match params.raw("result").trim().to_ascii_lowercase().as_str() {
        "hit" | "flagged" => " AND l.flagged=1",
        "blocked" | "block" => " AND l.action IN ('block','keyword_block','hash_block')",
        "pass" | "allow" => " AND l.flagged=0 AND json_extract(l.detail,'$.error')=''",
        "error" => " AND json_extract(l.detail,'$.error')<>''",
        _ => "",
    };
    let predicate=format!(" WHERE (?1 IS NULL OR l.group_id=?1) AND (?2='' OR l.endpoint=?2) AND (?3 IS NULL OR l.created_us>=?3)
            AND (?4 IS NULL OR l.created_us<=?4) AND (?5='%%' OR json_extract(l.detail,'$.request_id') LIKE ?5 OR json_extract(l.detail,'$.user_email') LIKE ?5
            OR json_extract(l.detail,'$.api_key_name') LIKE ?5 OR json_extract(l.detail,'$.model') LIKE ?5 OR json_extract(l.detail,'$.input_excerpt') LIKE ?5){result}");
    let pattern = format!("%{search}%");
    let total: i64 = sqlx::query_scalar(&format!(
        "SELECT count(*) FROM content_moderation_logs l{predicate}"
    ))
    .bind(&group)
    .bind(endpoint)
    .bind(from)
    .bind(to)
    .bind(&pattern)
    .fetch_one(&mut *db)
    .await?;
    let rows:Vec<(String,String)>=sqlx::query_as(&format!("SELECT l.detail,COALESCE(u.status,'') FROM content_moderation_logs l LEFT JOIN users u ON u.id=l.user_id {predicate} ORDER BY l.created_us DESC,l.id DESC LIMIT ?6 OFFSET ?7"))
        .bind(&group).bind(endpoint).bind(from).bind(to).bind(&pattern).bind(size).bind((page-1)*size).fetch_all(db).await?;
    let mut items = vec![];
    for (raw, status) in rows {
        let mut value: Value = serde_json::from_str(&raw).map_err(|_| Fault::Storage)?;
        value["user_status"] = json!(status);
        items.push(value);
    }
    Ok(
        json!({"items":items,"total":total,"page":page,"page_size":size,"pages":((total+size-1)/size).max(1)}),
    )
}

pub(super) async fn unban(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> Result<Response, Fault> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Err(response) = super::authorize_write(&mut tx, &actor).await {
        return Ok(response);
    }
    let user = uuid::Uuid::parse_str(raw.trim())
        .map_err(|_| Fault::Bad("Invalid user_id"))?
        .to_string();
    restore_user(&mut tx, &user).await?;
    tx.commit().await?;
    Ok(proxies::success(json!({"user_id":user,"status":"active"})))
}

async fn restore_user(db: &mut SqliteConnection, user: &str) -> Result<(), Fault> {
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM users WHERE id=? AND deleted_at IS NULL")
            .bind(user)
            .fetch_optional(&mut *db)
            .await?;
    match status.as_deref() {
        None => Err(Fault::ProxyFailure(
            StatusCode::NOT_FOUND,
            "USER_NOT_FOUND",
            "用户不存在",
        )),
        Some("active") => Ok(()),
        Some(_) => {
            sqlx::query("UPDATE users SET status='active',updated_at=? WHERE id=?")
                .bind(DateTime::<Utc>::from(std::time::SystemTime::now()).to_rfc3339())
                .bind(user)
                .execute(db)
                .await?;
            Ok(())
        }
    }
}
