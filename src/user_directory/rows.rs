use super::{Error, Result};
use crate::wallet::Balances;
use serde_json::{Map, Number, Value, json};
use sqlx::{Row as _, SqliteConnection};
use std::collections::HashMap;

#[derive(sqlx::FromRow)]
pub(super) struct Row {
    id: String,
    email: String,
    username: String,
    role: String,
    status: String,
    concurrency: i64,
    rpm_limit: i64,
    created_at: String,
    updated_at: String,
    deleted_at: Option<String>,
    notes: String,
    last_active_at: Option<String>,
    #[sqlx(flatten)]
    notices: NoticePreferences,
    last_used_us: Option<i64>,
    #[sqlx(flatten)]
    wallet: Balances,
}

#[derive(sqlx::FromRow)]
pub(crate) struct NoticePreferences {
    notify_enabled: bool,
    threshold_type: String,
    threshold_value: Option<String>,
    notice_emails: String,
}

impl NoticePreferences {
    pub(crate) async fn for_owner(db: &mut SqliteConnection, id: &str) -> Result<Option<Self>> {
        Ok(sqlx::query_as("SELECT notify_enabled,threshold_type,threshold_value,notice_emails FROM user_directory_profiles WHERE user_id=?")
            .bind(id).fetch_optional(db).await?)
    }

    pub(crate) fn add_to(&self, data: &mut Value) -> Result<()> {
        data["balance_notify_enabled"] = json!(self.notify_enabled);
        data["balance_notify_threshold_type"] = json!(self.threshold_type);
        data["balance_notify_threshold"] =
            json!(self.threshold_value.as_deref().map(number).transpose()?);
        let entries = self.emails()?;
        data["balance_notify_extra_emails"] = if entries.is_empty() {
            Value::Null
        } else {
            Value::Array(entries)
        };
        Ok(())
    }

    pub(crate) fn emails(&self) -> Result<Vec<Value>> {
        emails(&self.notice_emails)
    }
}

pub(super) fn stamp(us: i64) -> Result<String> {
    chrono::DateTime::from_timestamp_micros(us)
        .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true))
        .ok_or(Error::Data)
}
fn number(raw: &str) -> Result<Number> {
    raw.parse().map_err(|_| Error::Data)
}
fn emails(raw: &str) -> Result<Vec<Value>> {
    let raw = serde_json::from_str::<Vec<Value>>(raw).map_err(|_| Error::Data)?;
    let mut entries = vec![];
    for v in raw {
        if let Some(s) = v.as_str() {
            if !s.trim().is_empty() {
                entries.push(json!({"email":s.trim(),"verified":false,"disabled":false}));
            }
        } else {
            entries.push(json!({"email":v["email"].as_str().ok_or(Error::Data)?,"verified":v["verified"].as_bool().unwrap_or(false),"disabled":v["disabled"].as_bool().unwrap_or(false)}));
        }
    }
    Ok(entries)
}
pub(super) enum Projection<'a> {
    CurrentList {
        loads: &'a HashMap<String, u32>,
        subscriptions: bool,
    },
    ArchivedList,
    Detail,
    BaseDetail,
}

// A nested user is the shallow user DTO, never the full directory/admin record.
pub(crate) async fn subscription_users(
    db: &mut SqliteConnection,
    ids: &str,
) -> Result<HashMap<String, Value>> {
    let q = format!(
        "{},NULL AS last_used_us FROM users u LEFT JOIN user_directory_profiles d ON d.user_id=u.id LEFT JOIN wallet_balances w ON w.user_id=u.id WHERE u.id IN (SELECT value FROM json_each(?)) AND u.deleted_at IS NULL",
        super::repo::COLUMNS
    );
    let rows: Vec<Row> = sqlx::query_as(&q).bind(ids).fetch_all(db).await?;
    rows.into_iter()
        .map(|u| {
            let mut data = u.shallow(None)?;
            if let Some(t) = u.last_active_at {
                data["last_active_at"] = json!(t);
            }
            Ok((u.id, data))
        })
        .collect()
}

impl Row {
    fn shallow(&self, groups: Option<Vec<String>>) -> Result<Value> {
        let mut data = self.wallet.summary().ok_or(Error::Data)?;
        self.notices.add_to(&mut data)?;
        let fields = json!({"id":self.id,"email":self.email,"username":self.username,"role":self.role,"status":self.status,"concurrency":self.concurrency,"rpm_limit":self.rpm_limit,"created_at":self.created_at,"updated_at":self.updated_at,"allowed_groups":groups});
        data.as_object_mut()
            .ok_or(Error::Data)?
            .extend(fields.as_object().ok_or(Error::Data)?.clone());
        Ok(data)
    }
}

pub(super) async fn assemble(
    db: &mut SqliteConnection,
    rows: Vec<Row>,
    projection: Projection<'_>,
) -> Result<Vec<Value>> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let ids = json!(rows.iter().map(|u| u.id.as_str()).collect::<Vec<_>>()).to_string();
    let mut groups: HashMap<String, Vec<String>> = HashMap::new();
    for (id,g) in sqlx::query_as::<_,(String,String)>("SELECT user_id,group_id FROM user_allowed_groups WHERE user_id IN (SELECT value FROM json_each(?)) ORDER BY user_id,group_id").bind(&ids).fetch_all(&mut *db).await? {groups.entry(id).or_default().push(g);}
    let mut rates: HashMap<String, Map<String, Value>> = HashMap::new();
    if !matches!(projection, Projection::BaseDetail) {
        let entries = sqlx::query_as::<_, (String, String, i64)>(
            "SELECT user_id,group_id,rate_units FROM user_group_overrides
             WHERE user_id IN (SELECT value FROM json_each(?)) AND rate_units IS NOT NULL",
        )
        .bind(&ids)
        .fetch_all(&mut *db)
        .await?;
        for (owner, group, units) in entries {
            rates.entry(owner).or_default().insert(
                group,
                Value::Number(crate::groups::account_rate_number(units)),
            );
        }
    }
    let mut subs = if matches!(
        projection,
        Projection::CurrentList {
            subscriptions: true,
            ..
        }
    ) {
        subscriptions(db, &ids).await?
    } else {
        HashMap::new()
    };
    let mut out = Vec::with_capacity(rows.len());
    for u in rows {
        let mut v = u.shallow(groups.remove(&u.id))?;
        v["last_used_at"] = json!(u.last_used_us.map(stamp).transpose()?);
        v["notes"] = json!(u.notes);
        if let Some(t) = u.last_active_at {
            v["last_active_at"] = json!(t);
        }
        if let Some(t) = u.deleted_at {
            v["deleted_at"] = json!(t);
        }
        if let Projection::CurrentList { loads, .. } = projection {
            v["current_concurrency"] = json!(loads.get(&u.id).copied().unwrap_or_default());
        }
        if let Some(r) = rates.remove(&u.id) {
            v["group_rates"] = Value::Object(r);
        }
        if let Some(s) = subs.remove(&u.id) {
            v["subscriptions"] = json!(s);
        }
        out.push(v);
    }
    Ok(out)
}
async fn subscriptions(
    db: &mut SqliteConnection,
    ids: &str,
) -> Result<HashMap<String, Vec<Value>>> {
    let mut out: HashMap<String, Vec<Value>> = HashMap::new();
    let mut group_cache = HashMap::new();
    for r in sqlx::query("SELECT * FROM user_subscriptions WHERE user_id IN (SELECT value FROM json_each(?)) AND status='active' AND deleted_at IS NULL ORDER BY id").bind(ids).fetch_all(&mut *db).await? {
        let owner:String=r.try_get("user_id")?;let gid:String=r.try_get("group_id")?;
        let mut v=json!({"id":r.try_get::<String,_>("id")?,"user_id":owner,"group_id":gid,"status":"active","reset_cards":{"available_count":0,"expired_count":0,"consumed_count":0,"next_expiry_at":null,"expiry_breakdown":[]}});
        for k in ["starts_at","expires_at","created_at","updated_at"]{v[k]=json!(stamp(r.try_get(format!("{k}_us").as_str())?)?);}
        for period in ["daily","weekly","monthly"]{
            let window=format!("{period}_window_start");v[&window]=json!(r.try_get::<Option<i64>,_>(format!("{window}_us").as_str())?.map(stamp).transpose()?);
            let n=number(r.try_get(format!("{period}_usage").as_str())?)?;
            for unit in ["usd","points"]{v[format!("{period}_usage_{unit}")]=json!(n);}
        }
        if !group_cache.contains_key(&gid){let group=crate::groups::key_group(db,&gid,"").await.map_err(|_|Error::Data)?;group_cache.insert(gid.clone(),group);}
        if let Some(Some(g))=group_cache.get(&gid){v["group"]=g.clone();}
        out.entry(owner).or_default().push(v);
    }
    Ok(out)
}
