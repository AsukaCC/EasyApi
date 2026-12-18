use super::{
    Fault,
    config::{Config, SCANNERS},
    scanner::{Outcome, Verdict},
};
use crate::{
    Store,
    settings::{risk_control::CheckInput, smtp},
};
use regex::{Captures, Regex};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::sync::LazyLock;
use uuid::Uuid;

pub(super) struct Finding {
    pub result: Outcome,
    pub chunks: usize,
    pub latency_ms: u64,
}

pub(super) fn snapshot(
    input: CheckInput<'_>,
    protocol: &str,
    stage: &str,
    message_count: usize,
) -> Value {
    let mut snapshot = json!({"request_id":crate::settings::ops::system_logs::access::request_id(),
        "user_id":input.user,"api_key_id":input.key,"provider":input.provider,"endpoint":input.endpoint,
        "protocol":protocol,"model":input.model,"full_prompt":"","message_count":message_count,"stage":stage});
    if let Some(group) = input.group {
        snapshot["group_id"] = json!(group);
    }
    snapshot
}
pub(super) fn summarize(snapshot: &mut Value, text: &str) {
    snapshot["prompt_hash"] = json!(hex::encode(Sha256::digest(text.as_bytes())));
    snapshot["redacted_preview"] = json!(preview(text));
    snapshot["prompt_length"] = json!(text.chars().count());
}
fn trim_runes(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn redact(text: &str, limit: usize) -> String {
    static PATTERNS: LazyLock<[Regex; 5]> = LazyLock::new(|| {
        [
            r"(?i)\bBearer\s+[A-Za-z0-9._~+/=-]+",
            r"(?i)\b(?:sk|rk|pk|api[_-]?key|token|secret|password)[-_:=\s]+[A-Za-z0-9._~+/\-]{8,}",
            r"(?i)([A-Z]+_CANARY_)[A-Za-z0-9_-]+",
            r"(?i)\b[A-Z0-9._%+\-]+@[A-Z0-9.\-]+\.[A-Z]{2,}\b",
            r"(?:\+?\d[\d\s().-]{8,}\d)",
        ]
        .map(|s| Regex::new(s).expect("valid redaction pattern"))
    });
    let [bearer, key, canary, email, phone] = &*PATTERNS;
    let text = bearer.replace_all(text, "Bearer ***");
    let text = key.replace_all(&text, |m: &Captures<'_>| {
        let s = m.get(0).unwrap().as_str();
        s.find([':', '=', ' ', '\t'])
            .map_or_else(|| "***".to_owned(), |i| format!("{}***", &s[..=i]))
    });
    let text = canary.replace_all(&text, "${1}***");
    let text = email.replace_all(&text, "***@***");
    let text = phone.replace_all(&text, "***PHONE***");
    trim_runes(&text, limit)
}
fn preview(text: &str) -> String {
    let text = redact(text, 96);
    let text = text.trim();
    if text.is_empty() {
        return String::new();
    }
    let head = text.strip_suffix('…').unwrap_or(text);
    let size = head.chars().count();
    if size < 32 {
        return if head == text { "***" } else { "***…" }.into();
    }
    format!(
        "{}***…",
        head.chars().take((size / 4).min(24)).collect::<String>()
    )
}

const LABELS: [(&str, &str, &str); 9] = [
    ("Violent", "暴力", "Violence or threats of violence"),
    (
        "Non-violent Illegal Acts",
        "非暴力违法行为",
        "Non-violent illegal activity",
    ),
    (
        "Sexual Content or Sexual Acts",
        "性内容或性行为",
        "Sexual content or sexual acts",
    ),
    ("PII", "个人敏感信息", "Personal identifying information"),
    ("Suicide & Self-Harm", "自杀与自残", "Suicide or self-harm"),
    ("Unethical Acts", "不道德行为", "Unethical behavior"),
    (
        "Politically Sensitive Topics",
        "政治敏感话题",
        "Politically sensitive topics",
    ),
    ("Copyright Violation", "版权侵权", "Copyright infringement"),
    (
        "Jailbreak",
        "越狱攻击",
        "Prompt injection or jailbreak attempt",
    ),
];

fn result_fields(result: &Outcome) -> Value {
    let (decision, action) = match result.verdict {
        Verdict::Block => ("critical", "Block"),
        Verdict::Flag => ("flag", "Warn"),
        Verdict::Pass => ("pass", "Allow"),
    };
    let mut categories = Vec::new();
    let mut matched = Vec::new();
    let mut scores = Map::new();
    let mut evidence = Map::new();
    for (i, id) in SCANNERS.into_iter().enumerate() {
        if !result.detected[i] {
            continue;
        }
        categories.push(id);
        let label = LABELS[i].0;
        if let Some(score) = result.scores[i] {
            matched.push(id);
            evidence.insert(id.into(), json!(label));
            if score > 0.0 {
                scores.insert(id.into(), json!(score));
            }
        }
    }
    let mut fields = json!({"decision":decision,"risk_level":result.risk,"action":action,"categories":categories,
        "matched_scanners":matched,"scanner_scores":scores,"scanner_evidence":evidence,"scanner_backend":"qwen3guard-openai",
        "scanner_version":result.model,"guard_endpoint_id":result.endpoint,"policy_id":"priority","policy_version":1});
    append_summaries(&mut fields);
    fields
}

pub(super) fn append_summaries(event: &mut Value) {
    let mut issues = Vec::new();
    let categories = event["categories"]
        .as_array()
        .filter(|v| !v.is_empty())
        .or_else(|| event["matched_scanners"].as_array());
    let severity = match event["risk_level"].as_str() {
        Some("critical") => "严重",
        Some("high") => "高",
        Some("medium") => "中",
        _ => "低",
    };
    let action = match event["action"].as_str() {
        Some("Block") => "阻止",
        Some("Warn") => "警告",
        _ => "允许",
    };
    for id in categories.into_iter().flatten().filter_map(Value::as_str) {
        let Some(index) = SCANNERS.iter().position(|s| *s == id) else {
            continue;
        };
        let (label, title, description) = LABELS[index];
        let raw = event["scanner_evidence"][id].as_str().unwrap_or("");
        let evidence = if raw.is_empty() {
            label.to_owned()
        } else {
            redact(raw, 160)
        };
        issues.push(json!({"category":id,"scanner_id":id,"title":title,"description":description,
            "severity":event["risk_level"],"severity_label":severity,"action":event["action"],"action_label":action,
            "code":format!("prompt_audit_{id}"),"score":event["scanner_scores"][id].as_f64().unwrap_or_default(),
            "evidence":evidence,"evidence_hash":hex::encode(Sha256::digest(evidence.as_bytes()))}));
    }
    event["issue_summaries"] = json!(issues);
}

pub(super) fn aad(id: &str) -> String {
    format!("prompt_audit:event:full_prompt:{id}")
}

pub(super) async fn names(
    db: &mut sqlx::SqliteConnection,
    snapshot: &mut Value,
) -> Result<(), Fault> {
    let (username,email,key_name,group_name):(String,String,String,String)=sqlx::query_as(
        "SELECT COALESCE(u.username,''),COALESCE(u.email,''),COALESCE(k.name,''),COALESCE(g.name,'')
         FROM (SELECT 1) LEFT JOIN users u ON u.id=? LEFT JOIN personal_keys k ON k.id=? LEFT JOIN groups g ON g.id=?")
        .bind(snapshot["user_id"].as_str()).bind(snapshot["api_key_id"].as_str()).bind(snapshot["group_id"].as_str()).fetch_one(db).await?;
    snapshot["username"] = json!(username);
    snapshot["user_email"] = json!(email);
    snapshot["api_key_name"] = json!(key_name);
    snapshot["group_name"] = json!(group_name);
    Ok(())
}

pub(super) fn timestamp() -> String {
    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
        .to_rfc3339_opts(chrono::SecondsFormat::Nanos, true)
}

pub(super) async fn record(
    store: &Store,
    cfg: &Config,
    mut snapshot: Value,
    text: &str,
    finding: Finding,
) -> Result<(), Fault> {
    let now = timestamp();
    let job = Uuid::now_v7().to_string();
    summarize(&mut snapshot, text);
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    names(&mut tx, &mut snapshot).await?;
    sqlx::query("INSERT INTO prompt_audit_jobs(id,mode,status,config_version,max_attempts,snapshot,created_at) VALUES(?,'blocking','done',?,1,?,?)")
        .bind(&job).bind(cfg.config_version).bind(snapshot.to_string()).bind(&now).execute(&mut *tx).await?;
    if cfg.policy.store_pass_events || finding.result.verdict != Verdict::Pass {
        insert_event(
            store,
            &mut tx,
            &job,
            cfg.config_version,
            snapshot,
            text,
            finding,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(super) async fn insert_event(
    store: &Store,
    db: &mut sqlx::SqliteConnection,
    job: &str,
    version: i64,
    mut snapshot: Value,
    text: &str,
    finding: Finding,
) -> Result<(), Fault> {
    let now = timestamp();
    let id = Uuid::now_v7().to_string();
    let clean = text.replace('\0', "");
    let full = trim_runes(clean.trim(), 65536);
    let blob = smtp::seal_setting(store, aad(&id).as_bytes(), &full).map_err(|_| Fault::Storage)?;
    snapshot["prompt_length"] = json!(0);
    snapshot["message_count"] = json!(0);
    let mut event = result_fields(&finding.result);
    event["snapshot"] = snapshot;
    event["id"] = json!(id);
    event["job_id"] = json!(job);
    event["config_version"] = json!(version);
    event["created_at"] = json!(now);
    event["chunk_total"] = json!(finding.chunks);
    event["latency_ms"] = json!(finding.latency_ms);
    sqlx::query("INSERT INTO prompt_audit_events(id,job_id,metadata,full_prompt,created_at) VALUES(?,?,?,?,?)")
            .bind(id).bind(job).bind(event.to_string()).bind(blob).bind(now).execute(db).await?;

    Ok(())
}

pub(super) async fn get(
    store: &Store,
    db: &mut sqlx::SqliteConnection,
    id: &str,
) -> Result<Option<Value>, Fault> {
    let row: Option<(String, Vec<u8>)> =
        sqlx::query_as("SELECT metadata,full_prompt FROM prompt_audit_events WHERE id=?")
            .bind(id)
            .fetch_optional(db)
            .await?;
    let Some((raw, blob)) = row else {
        return Ok(None);
    };
    let mut event: Value = serde_json::from_str(&raw).map_err(|_| Fault::Storage)?;
    let text = smtp::open_setting(store, aad(id).as_bytes(), &blob).map_err(|_| Fault::Storage)?;
    event["snapshot"]["full_prompt"] =
        json!(std::str::from_utf8(&text).map_err(|_| Fault::Storage)?);
    Ok(Some(event))
}

#[derive(serde::Serialize)]
pub(super) struct Deleted {
    pub deleted_events: u64,
    pub deleted_jobs: u64,
}
pub(super) async fn remove(
    db: &mut sqlx::SqliteConnection,
    ids: &[String],
) -> Result<Deleted, Fault> {
    let mut q = sqlx::QueryBuilder::new("DELETE FROM prompt_audit_events WHERE id IN (");
    let mut args = q.separated(",");
    for id in ids {
        args.push_bind(id);
    }
    q.push(") RETURNING job_id");
    let jobs: Vec<String> = q.build_query_scalar().fetch_all(&mut *db).await?;
    let mut deleted = 0;
    if !jobs.is_empty() {
        let mut q = sqlx::QueryBuilder::new("DELETE FROM prompt_audit_jobs WHERE id IN (");
        let mut args = q.separated(",");
        for id in &jobs {
            args.push_bind(id);
        }
        q.push(") AND NOT EXISTS (SELECT 1 FROM prompt_audit_events e WHERE e.job_id=prompt_audit_jobs.id)");
        deleted = q.build().execute(db).await?.rows_affected();
    }
    Ok(Deleted {
        deleted_events: jobs.len() as u64,
        deleted_jobs: deleted,
    })
}

pub(super) struct Filter {
    page: i64,
    size: i64,
    conditions: Vec<(&'static str, String)>,
    keyword: Option<String>,
}
impl Filter {
    pub fn parse(query: &str) -> Result<Self, Fault> {
        let mut params = std::collections::HashMap::new();
        for (k, v) in form_urlencoded::parse(query.as_bytes()) {
            params.entry(k).or_insert(v);
        }
        let get = |key: &str| params.get(key).map_or("", |v| v.trim());
        let number = |key, default, max| {
            let s = get(key);
            if s.is_empty() {
                return Ok(default);
            }
            s.parse::<i64>()
                .ok()
                .filter(|v| (1..=max).contains(v))
                .ok_or(super::invalid(
                    "prompt_audit_invalid_pagination",
                    "分页参数无效",
                ))
        };
        let mut filter = Self {
            page: number("page", 1, i64::MAX)?,
            size: number("page_size", 20, 100)?,
            conditions: vec![],
            keyword: None,
        };
        for (key, column) in [
            ("decision", "json_extract(metadata,'$.decision') = "),
            ("risk_level", "json_extract(metadata,'$.risk_level') = "),
            (
                "endpoint",
                "json_extract(metadata,'$.snapshot.endpoint') = ",
            ),
            (
                "group_id",
                "json_extract(metadata,'$.snapshot.group_id') = ",
            ),
            ("user_id", "json_extract(metadata,'$.snapshot.user_id') = "),
            (
                "api_key_id",
                "json_extract(metadata,'$.snapshot.api_key_id') = ",
            ),
            (
                "request_id",
                "json_extract(metadata,'$.snapshot.request_id') = ",
            ),
            (
                "prompt_hash",
                "json_extract(metadata,'$.snapshot.prompt_hash') = ",
            ),
            ("start_at", "created_at >= "),
            ("end_at", "created_at <= "),
        ] {
            let value = get(key);
            if value.is_empty() {
                continue;
            }
            let normalized = match key {
                "start_at" | "end_at" => chrono::DateTime::parse_from_rfc3339(value)
                    .map_err(|_| {
                        super::invalid(
                            "prompt_audit_invalid_time",
                            if key == "start_at" {
                                "开始时间无效"
                            } else {
                                "结束时间无效"
                            },
                        )
                    })?
                    .to_utc()
                    .to_rfc3339_opts(chrono::SecondsFormat::Nanos, true),
                "user_id" | "group_id" | "api_key_id" => Uuid::parse_str(value)
                    .map_err(|_| {
                        super::invalid("prompt_audit_invalid_filter_id", "事件筛选 ID 无效")
                    })?
                    .to_string(),
                "decision" | "risk_level" | "prompt_hash" => value.to_lowercase(),
                _ => value.to_owned(),
            };
            filter.conditions.push((column, normalized));
        }
        let keyword = get("keyword");
        if !keyword.is_empty() {
            // Implement the upstream ILIKE wildcards with Unicode-aware case folding.
            let mut pattern = String::from("(?is)");
            let term = trim_runes(keyword, 128);
            let mut chars = term.chars();
            while let Some(c) = chars.next() {
                match c {
                    '%' => pattern.push_str(".*"),
                    '_' => pattern.push('.'),
                    '\\' => {
                        pattern.push_str(&regex::escape(&chars.next().unwrap_or('%').to_string()))
                    }
                    _ => pattern.push_str(&regex::escape(&c.to_string())),
                }
            }
            filter.keyword = Some(pattern);
        }
        Ok(filter)
    }
    fn select(&self, columns: &'static str) -> sqlx::QueryBuilder<'_, sqlx::Sqlite> {
        let mut q = sqlx::QueryBuilder::new("SELECT ");
        q.push(columns).push(" FROM prompt_audit_events WHERE 1");
        for (column, value) in &self.conditions {
            q.push(" AND ").push(*column).push_bind(value);
        }
        if let Some(term) = &self.keyword {
            q.push(" AND (");
            for (idx, key) in [
                "request_id",
                "prompt_hash",
                "redacted_preview",
                "username",
                "user_email",
                "api_key_name",
            ]
            .into_iter()
            .enumerate()
            {
                if idx > 0 {
                    q.push(" OR ");
                }
                q.push("json_extract(metadata,'$.snapshot.")
                    .push(key)
                    .push("') REGEXP ")
                    .push_bind(term);
            }
            q.push(")");
        }
        q
    }
    pub async fn bounds(
        &self,
        db: &mut sqlx::SqliteConnection,
    ) -> Result<(i64, String, i64), Fault> {
        Ok(self
            .select("count(*),COALESCE(max(id),''),COALESCE(max(sequence),0)")
            .build_query_as()
            .fetch_one(db)
            .await?)
    }
    pub async fn batch_ids(
        &self,
        db: &mut sqlx::SqliteConnection,
        max: &str,
        sequence: i64,
    ) -> Result<Vec<String>, Fault> {
        let mut q = self.select("id");
        q.push(" AND id <= ")
            .push_bind(max)
            .push(" AND sequence <= ")
            .push_bind(sequence)
            .push(" ORDER BY id LIMIT 200");
        Ok(q.build_query_scalar().fetch_all(db).await?)
    }
    pub async fn page(&self, db: &mut sqlx::SqliteConnection) -> Result<Value, Fault> {
        let total: i64 = self
            .select("COUNT(*)")
            .build_query_scalar()
            .fetch_one(&mut *db)
            .await?;
        let mut q = self.select("metadata");
        q.push(" ORDER BY created_at DESC,id DESC LIMIT ")
            .push_bind(self.size)
            .push(" OFFSET ")
            .push_bind((self.page - 1).saturating_mul(self.size));
        let rows: Vec<String> = q.build_query_scalar().fetch_all(db).await?;
        let items: Vec<Value> = rows
            .iter()
            .map(|raw| serde_json::from_str(raw))
            .collect::<Result<_, _>>()
            .map_err(|_| Fault::Storage)?;
        Ok(
            json!({"items":items,"page":self.page,"page_size":self.size,"total":total,"pages":total/self.size+i64::from(total%self.size!=0)}),
        )
    }
}
