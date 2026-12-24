//! Limited admin keys see only accounts selected by a single matching policy rule.
use super::{Error, Filters, Result, Store, crypto};
use crate::settings::ScopedKeyPolicy;
use axum::http::StatusCode;
use serde_json::{Map, Value, json};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};

const ROW: &str = "SELECT a.id,a.name,a.platform,a.account_type AS kind,d.envelope,d.status,d.schedulable AND d.fingerprint_cooldown_until_us IS NULL AS schedulable,
    d.priority,d.concurrency,d.created_at,d.expires_at,d.rate_limit_reset_at,d.overload_until,d.temp_unschedulable_until,
    (SELECT json_group_array(group_id ORDER BY priority,group_id) FROM upstream_account_groups WHERE account_id=a.id) AS memberships";
pub(in crate::accounts) const MISSING: Error =
    Error::ProxyFailure(StatusCode::NOT_FOUND, "", "账户不存在");

#[derive(sqlx::FromRow)]
struct Account {
    id: String,
    name: String,
    platform: String,
    kind: String,
    envelope: Vec<u8>,
    status: String,
    schedulable: bool,
    priority: i64,
    concurrency: i64,
    created_at: String,
    expires_at: Option<i64>,
    rate_limit_reset_at: Option<i64>,
    overload_until: Option<i64>,
    temp_unschedulable_until: Option<i64>,
    memberships: String,
}

impl Account {
    fn view(self, store: &Store, policy: &ScopedKeyPolicy) -> Result<Value> {
        let groups: Vec<String> =
            serde_json::from_str(&self.memberships).map_err(|_| Error::Storage)?;
        let permits = |action| policy.allows_account(action, &self.platform, &self.kind, &groups);
        if !permits("accounts.read") {
            return Err(MISSING);
        }
        let visible: Vec<_> = groups
            .iter()
            .filter(|id| {
                policy.allows_account_group(
                    "accounts.read",
                    &self.platform,
                    &self.kind,
                    &groups,
                    id,
                )
            })
            .collect();
        let fields = crypto::open(&store.1, &self.id, &self.envelope)?;
        let mapping: Map<_, _> = fields
            .credentials
            .get("model_mapping")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter(|(_, v)| v.is_string())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let mut row = json!({"id":self.id,"name":self.name,"notes":fields.notes,"platform":self.platform,"type":self.kind,
            "status":self.status,"schedulable":self.schedulable,"concurrency":self.concurrency,"priority":self.priority,
            "group_ids":visible,"credentials":{"model_mapping":mapping}});
        for (field, time) in [
            ("expires_at", self.expires_at),
            ("rate_limit_reset_at", self.rate_limit_reset_at),
            ("overload_until", self.overload_until),
            ("temp_unschedulable_until", self.temp_unschedulable_until),
        ] {
            row[field] = json!(
                time.map(|t| chrono::DateTime::from_timestamp(t, 0).ok_or(Error::Storage))
                    .transpose()?
            );
        }
        let mut extra = Map::new();
        let get = |k: &str| fields.extra.as_ref().and_then(|e| e.get(k));
        let identity = permits("accounts.identity.read");
        if identity {
            row["created_at"] = self.created_at.into();
            for k in ["email", "plan_type", "subscription_expires_at"] {
                if let Some(v) = fields.credentials.get(k).filter(|v| v.is_string()) {
                    row["credentials"][k] = v.clone();
                }
            }
            if let Some(v) = get("email").filter(|v| v.is_string()) {
                extra.insert("email".into(), v.clone());
            }
        }
        let usage = permits("accounts.usage.read");
        if usage {
            for k in [
                "codex_usage_updated_at",
                "codex_7d_used_percent",
                "codex_7d_reset_at",
            ] {
                if let Some(v) = get(k).filter(|v| v.is_number() || v.is_string()) {
                    extra.insert(k.into(), v.clone());
                }
            }
        }
        if usage || identity {
            row["extra"] = Value::Object(extra);
        }
        Ok(row)
    }
}

pub(in crate::accounts) async fn detail(
    db: &mut SqliteConnection,
    store: &Store,
    raw: &str,
    policy: &ScopedKeyPolicy,
) -> Result<Value> {
    let id = crate::accounts::account_id(raw).map_err(|_| MISSING)?;
    let mut query = QueryBuilder::<Sqlite>::new(ROW);
    query.push(super::SOURCE).push(" AND a.id=").push_bind(id);
    let account: Account = query
        .build_query_as()
        .fetch_optional(db)
        .await?
        .ok_or(MISSING)?;
    account.view(store, policy)
}

// Apply the requested group to the same rule as platform and account type. A
// different visible membership on a shared account cannot authorize this filter.
pub(in crate::accounts) fn restrict(
    query: &mut QueryBuilder<'_, Sqlite>,
    policy: &str,
    group: &str,
) {
    query.push(" AND EXISTS(SELECT 1 FROM json_each(").push_bind(policy.to_owned()).push(", '$.rules') r
        WHERE 'accounts.read' IN (SELECT value FROM json_each(r.value,'$.permissions'))
        AND a.account_type IN (SELECT value FROM json_each(r.value,'$.account_types'))
        AND (coalesce(json_array_length(r.value,'$.platforms'),0)=0 OR a.platform IN (SELECT value FROM json_each(r.value,'$.platforms')))
        AND ((r.value->>'include_ungrouped' AND NOT EXISTS(SELECT 1 FROM upstream_account_groups m WHERE m.account_id=a.id))
          OR EXISTS(SELECT 1 FROM upstream_account_groups m WHERE m.account_id=a.id AND
              (r.value->>'all_groups' OR m.group_id IN (SELECT value FROM json_each(r.value,'$.group_ids')))))");
    if !group.is_empty() && group != "ungrouped" {
        query
            .push(" AND (r.value->>'all_groups' OR ")
            .push_bind(group.to_owned())
            .push(" IN (SELECT value FROM json_each(r.value,'$.group_ids')))");
    }
    query.push(")");
}

pub(in crate::accounts) async fn page(
    db: &mut SqliteConnection,
    store: &Store,
    q: Filters,
    policy: &ScopedKeyPolicy,
) -> Result<Value> {
    let page = q.page.parse::<i64>().unwrap_or(1).max(1);
    let size = q
        .page_size
        .parse::<i64>()
        .ok()
        .filter(|v| (1..=100).contains(v))
        .unwrap_or(20);
    let group = match q.group.as_str() {
        "" => String::new(),
        "-1" => "ungrouped".into(),
        raw => crate::accounts::account_id(raw).map_err(|_| Error::Bad("分组筛选无效"))?,
    };
    let filters = Filters {
        group,
        platform: q.platform,
        kind: q.kind,
        status: q.status,
        search: q.search,
        ..Filters::default()
    };
    let now = sqlx::query_scalar("SELECT unixepoch()")
        .fetch_one(&mut *db)
        .await?;
    let raw_policy = serde_json::to_string(policy).map_err(|_| Error::Storage)?;
    let mut count = filters.select("SELECT count(*)", now)?;
    restrict(&mut count, &raw_policy, &filters.group);
    let total: i64 = count.build_query_scalar().fetch_one(&mut *db).await?;
    let mut query = filters.select(ROW, now)?;
    restrict(&mut query, &raw_policy, &filters.group);
    query
        .push(" ORDER BY a.id LIMIT ")
        .push_bind(size)
        .push(" OFFSET ")
        .push_bind((page - 1).saturating_mul(size));
    let rows: Vec<Account> = query.build_query_as().fetch_all(db).await?;
    let items = rows
        .into_iter()
        .map(|a| a.view(store, policy))
        .collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"items":items,"total":total,"page":page,"page_size":size,"pages":((total.saturating_sub(1)/size)+1).max(1)}),
    )
}
