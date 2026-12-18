use super::{Rule, Scope, Store, monitoring, now_us};
use serde_json::{Map, Value};
pub(super) enum Change {
    Fired(String, String),
    Resolved,
    None,
}
pub(super) async fn apply(
    store: &Store,
    r: &Rule,
    scope: &Scope,
    now: i64,
    value: f64,
    firing: bool,
    lease: Option<(&str, &str)>,
) -> Result<Change, sqlx::Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if !monitoring(&mut tx).await? {
        return Ok(Change::None);
    }
    if let Some((key,owner))=lease && !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM ops_evaluator_leases WHERE name=? AND owner=? AND expires_us>?)")
        .bind(key).bind(owner).bind(now_us()).fetch_one(&mut *tx).await?{return Ok(Change::None)}
    let current: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM ops_alert_rules WHERE id=? AND enabled AND updated_us=?)",
    )
    .bind(&r.id)
    .bind(r.updated_us)
    .fetch_one(&mut *tx)
    .await?;
    if !current {
        return Ok(Change::None);
    }
    let active:Option<String>=sqlx::query_scalar("SELECT id FROM ops_alert_events WHERE rule_id=? AND status='firing' ORDER BY fired_us DESC,id DESC LIMIT 1")
        .bind(&r.id).fetch_optional(&mut *tx).await?;
    if let Some(id) = active {
        if firing {
            return Ok(Change::None);
        }
        sqlx::query("UPDATE ops_alert_events SET status='resolved',resolved_us=? WHERE id=?")
            .bind(now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok(Change::Resolved);
    }
    if !firing {
        return Ok(Change::None);
    }
    if !scope.platform.is_empty() && sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM ops_alert_silences WHERE rule_id=? AND platform=? AND group_id IS ? AND region IS ? AND until_us>?)")
        .bind(&r.id).bind(&scope.platform).bind(&scope.group).bind(&scope.region).bind(now).fetch_one(&mut *tx).await?{return Ok(Change::None)}
    if r.cooldown_minutes > 0 {
        let last: Option<i64> =
            sqlx::query_scalar("SELECT max(fired_us) FROM ops_alert_events WHERE rule_id=?")
                .bind(&r.id)
                .fetch_one(&mut *tx)
                .await?;
        if last
            .is_some_and(|t| now.saturating_sub(t) < r.cooldown_minutes.saturating_mul(60_000_000))
        {
            return Ok(Change::None);
        }
    }
    let mut dims = Map::new();
    let mut label = String::from("overall");
    if !scope.platform.is_empty() {
        label = format!("platform={}", scope.platform);
        dims.insert("platform".into(), Value::from(scope.platform.clone()));
    }
    if let Some(group) = &scope.group {
        label.push_str(&format!(" group_id={group}"));
        dims.insert("group_id".into(), Value::from(group.clone()));
    }
    let description = format!(
        "{} {} {:.2} (current {:.2}) over last {}m ({})",
        r.metric_type.trim(),
        r.operator.trim(),
        r.threshold,
        value,
        r.window_minutes.max(1),
        label
    );
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO ops_alert_events(id,rule_id,severity,status,title,description,metric_value,threshold_value,dimensions,fired_us,email_sent,created_us)
        VALUES(?1,?2,?3,'firing',?4,?5,?6,?7,?8,?9,0,?9)")
        .bind(&id).bind(&r.id).bind(r.severity.trim()).bind(format!("{}: {}",r.severity.trim(),r.name.trim()))
        .bind(&description).bind(value).bind(r.threshold).bind((!dims.is_empty()).then(||Value::Object(dims).to_string())).bind(now)
        .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Change::Fired(id, description))
}
