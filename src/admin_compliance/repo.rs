use super::{DOC_EN, DOC_ZH, VERSION};
use crate::{Store, auth};
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{Row, SqliteConnection};

#[derive(Serialize)]
pub(super) struct Receipt {
    admin_user_id: String,
    document_en: &'static str,
    document_zh: &'static str,
    version: &'static str,
    accepted_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ip_address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    user_agent: Option<String>,
}

pub(super) async fn receipt(
    db: &mut SqliteConnection,
    id: &str,
) -> Result<Option<Receipt>, sqlx::Error> {
    let row=sqlx::query("SELECT accepted_at_us,ip_address,user_agent FROM admin_compliance_receipts WHERE admin_user_id=? AND version=? AND document_zh=? AND document_en=?").bind(id).bind(VERSION).bind(DOC_ZH).bind(DOC_EN).fetch_optional(db).await?;
    let Some(row) = row else { return Ok(None) };
    let Some(accepted_at) = DateTime::from_timestamp_micros(row.try_get("accepted_at_us")?) else {
        return Ok(None);
    };
    Ok(Some(Receipt {
        admin_user_id: id.to_owned(),
        document_en: DOC_EN,
        document_zh: DOC_ZH,
        version: VERSION,
        accepted_at,
        ip_address: row.try_get("ip_address")?,
        user_agent: row.try_get("user_agent")?,
    }))
}

pub(super) async fn accept(
    store: &Store,
    claims: &auth::AdminProof,
    ip: Option<&str>,
    agent: Option<&str>,
) -> Result<Receipt, auth::Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let who = Store::admin_on(&mut tx, claims).await?;
    let now: DateTime<Utc> = std::time::SystemTime::now().into();
    sqlx::query("INSERT INTO admin_compliance_receipts(admin_user_id,version,document_zh,document_en,accepted_at_us,ip_address,user_agent) VALUES(?,?,?,?,?,?,?) ON CONFLICT(admin_user_id) DO UPDATE SET version=excluded.version,document_zh=excluded.document_zh,document_en=excluded.document_en,accepted_at_us=excluded.accepted_at_us,ip_address=excluded.ip_address,user_agent=excluded.user_agent").bind(&who.id).bind(VERSION).bind(DOC_ZH).bind(DOC_EN).bind(now.timestamp_micros()).bind(ip).bind(agent).execute(&mut *tx).await?;
    let ack = receipt(&mut tx, &who.id)
        .await?
        .ok_or(auth::Error::Unavailable)?;
    tx.commit().await?;
    Ok(ack)
}
