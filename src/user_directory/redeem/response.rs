use super::{Error, Result, Row, Store, Value, amount, json, now, success};
use axum::{
    extract::{RawQuery, State},
    http::{HeaderMap, header},
    response::Response,
};
use chrono::{DateTime, Utc};
use sqlx::SqliteConnection;

fn timestamp(us: i64) -> Result<String> {
    let time = DateTime::<Utc>::from_timestamp_micros(us).ok_or(Error::Data)?;
    let mut stamp = time.format("%Y-%m-%dT%H:%M:%S").to_string();
    if time.timestamp_subsec_micros() != 0 {
        let fraction = format!(".{:06}", time.timestamp_subsec_micros());
        stamp.push_str(fraction.trim_end_matches('0'));
    }
    stamp.push('Z');
    Ok(stamp)
}

impl Row {
    pub(super) fn base_value(&self, at: i64) -> Result<Value> {
        let status = if self.status == "unused" && self.expires_us.is_some_and(|d| d <= at) {
            "expired"
        } else {
            &self.status
        };
        let mut out = json!({"id":self.id,"code":self.code,"type":self.kind,"value":amount(&self.value)?.number(),
            "status":status,"used_by":self.used_by,"used_at":self.used_us.map(timestamp).transpose()?,
            "created_at":timestamp(self.created_us)?,
            "group_id":self.group_id,"validity_days":self.validity_days,"bonus_validity_days":self.bonus_validity_days});
        if let Some(t) = self.expires_us {
            out["expires_at"] = timestamp(t)?.into();
        }
        Ok(out)
    }

    pub(super) fn admin_value(&self, at: i64) -> Result<Value> {
        let mut dto = self.base_value(at)?;
        dto["notes"] = self.notes.as_deref().unwrap_or("").into();
        Ok(dto)
    }
}
pub(super) async fn items(
    db: &mut SqliteConnection,
    rows: Vec<Row>,
    at: i64,
) -> Result<Vec<Value>> {
    let users = json!(
        rows.iter()
            .filter_map(|r| r.used_by.as_ref())
            .collect::<Vec<_>>()
    );
    let groups = json!(
        rows.iter()
            .filter_map(|r| r.group_id.as_ref())
            .collect::<Vec<_>>()
    );
    let users = crate::user_directory::subscription_users(db, &users.to_string()).await?;
    let groups = crate::groups::subscription_groups(db, &groups.to_string())
        .await
        .map_err(|_| Error::Data)?;
    rows.into_iter()
        .map(|r| {
            let mut value = r.admin_value(at)?;
            if let Some(u) = r.used_by.as_ref().and_then(|k| users.get(k)) {
                value["user"] = u.clone();
            }
            if let Some(g) = r.group_id.as_ref().and_then(|k| groups.get(k)) {
                value["group"] = g.clone();
            }
            Ok(value)
        })
        .collect()
}

pub(super) async fn history(
    State(store): State<Store>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let owner = store.panel_owner_on(&mut tx, &headers).await?;
    let params = super::ListParams::parse(raw.as_deref().unwrap_or_default());
    let pagination = (params.get("page").is_some() || params.get("page_size").is_some())
        .then(|| super::list_pagination(&params, 100));
    let super::History {
        rows,
        page,
        size,
        total,
    } = super::history_rows(&mut tx, &owner, pagination).await?;
    let ids = rows
        .iter()
        .filter_map(|r| r.group_id.as_ref())
        .collect::<Vec<_>>();
    let lang = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let groups = crate::groups::member_groups(&mut tx, &json!(ids).to_string(), lang)
        .await
        .map_err(|_| Error::Data)?;
    let at = now();
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let mut dto = row.base_value(at)?;
        if matches!(row.kind.as_str(), "admin_balance" | "admin_concurrency")
            && let Some(note) = row.notes.filter(|n| !n.is_empty())
        {
            dto["notes"] = note.into();
        }
        if let Some(group) = row.group_id.and_then(|id| groups.get(&id)) {
            dto["group"] = group.clone();
        }
        items.push(dto);
    }
    tx.commit().await?;
    Ok(success(match total {
        Some(total) => json!({
            "items": items, "total": total, "page": page, "page_size": size,
            "pages": 1 + (total - 1).max(0) / size,
        }),
        None => json!(items),
    }))
}
