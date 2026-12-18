mod billing;
mod content;
#[cfg(test)]
mod contracts;
mod legacy;
mod lookup;
use super::super::tariff::group::{amount, decimal};
use super::*;
use crate::{
    groups, image_request::video::Video, model_channels, personal_keys::crypto, wallet::Amount,
};
pub(in crate::personal_keys::gateway) use billing::Meter;
pub(in crate::personal_keys::gateway) use lookup::{download, status};

pub(super) fn unsupported() -> Error {
    Error::new(
        404,
        "not_found_error",
        "Videos API is not supported for this platform",
    )
}

pub(super) struct Draft {
    id: String,
}
impl Draft {
    pub(super) async fn reserve(
        g: &Gateway,
        auth: &mut usage::Authorized,
        call: &Call,
        account: &Account,
        mapped: &str,
        video: &Video,
    ) -> Result<Self> {
        let simple = g.store.8.simple_mode;
        let estimate = if simple {
            Amount::default()
        } else {
            estimate(g, auth, mapped, video).await?
        };
        let group = auth.row.group_id.as_deref().ok_or_else(unsupported)?;
        let db = &mut *auth.tx;
        let slots: i64 =
            sqlx::query_scalar("SELECT concurrency FROM upstream_account_data WHERE account_id=?")
                .bind(&account.id)
                .fetch_one(&mut *db)
                .await?;
        sqlx::query("DELETE FROM grok_video_jobs WHERE expires_at<=unixepoch()")
            .execute(&mut *db)
            .await?;
        let id = uuid::Uuid::now_v7().to_string();
        let tag = crypto::digest(
            &g.store.1,
            b"grok-video/create/v1",
            call.identity.as_deref().unwrap_or(&id).as_bytes(),
        );
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM grok_video_jobs WHERE key_id=? AND
             (request_tag=? OR (? AND explicit_id=0 AND payload_tag=? AND task_tag IS NULL)))",
        )
        .bind(&auth.row.id)
        .bind(&tag)
        .bind(call.identity.is_none())
        .bind(&call.digest)
        .fetch_one(&mut *db)
        .await?;
        if exists {
            return Err(Error::new(
                409,
                "conflict_error",
                "Video request already admitted",
            ));
        }
        messages::check_capacity(
            db,
            &auth.row.user_id,
            &account.id,
            slots,
            (!simple && auth.subscription_id.is_none()).then_some(estimate),
        )
        .await?;
        sqlx::query("INSERT INTO grok_video_jobs(id,user_id,key_id,group_id,account_id,subscription_id,request_tag,payload_tag,explicit_id,
            model,billing_model,upstream_model,resolution,seconds,estimate,created_us,expires_at)
            VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,unixepoch()+86400)")
            .bind(&id).bind(&auth.row.user_id).bind(&auth.row.id).bind(group).bind(&account.id).bind(&auth.subscription_id)
            .bind(tag).bind(&call.digest).bind(call.identity.is_some()).bind(&call.request.model).bind(mapped).bind(&account.model)
            .bind(video.resolution).bind(video.seconds).bind(estimate.text()).bind(auth.now.timestamp_micros()).execute(&mut *db).await?;
        sqlx::query("UPDATE upstream_account_data SET last_used_us=? WHERE account_id=?")
            .bind(auth.now.timestamp_micros())
            .bind(&account.id)
            .execute(db)
            .await?;
        Ok(Self { id })
    }
    pub(super) async fn discard_on(&self, db: &mut sqlx::SqliteConnection) -> Result<()> {
        let n = sqlx::query("DELETE FROM grok_video_jobs WHERE id=? AND task_tag IS NULL")
            .bind(&self.id)
            .execute(db)
            .await?
            .rows_affected();
        if n != 1 {
            return Err(Error::storage());
        }
        Ok(())
    }
    // Keep capacity only while the provider create is in flight. After a crash
    // the short lease lapses, independently of the duplicate detection window.
    pub(super) async fn forward<F>(&self, g: &Gateway, operation: F) -> Result<Reply>
    where
        F: std::future::Future<Output = Result<Reply>>,
    {
        tokio::pin!(operation);
        loop {
            tokio::select! {
                outcome=&mut operation=>{
                    if outcome.is_err(){self.release(g).await?;}
                    return outcome;
                }
                _=tokio::time::sleep(Duration::from_secs(30))=>{
                    sqlx::query("UPDATE grok_video_jobs SET hold_until=unixepoch()+120 WHERE id=? AND task_tag IS NULL")
                        .bind(&self.id).execute(&g.store.0).await?;
                }
            }
        }
    }
    async fn release(&self, g: &Gateway) -> Result<()> {
        sqlx::query("UPDATE grok_video_jobs SET hold_until=0 WHERE id=? AND task_tag IS NULL")
            .bind(&self.id)
            .execute(&g.store.0)
            .await?;
        Ok(())
    }
    pub(super) async fn accept(
        &self,
        g: &Gateway,
        account: &Account,
        key: &str,
        raw: &[u8],
    ) -> Result<()> {
        // Some relays return an acknowledgement without a lookup handle. Pass
        // through their response and release capacity without creating a binding.
        let doc: Value = serde_json::from_slice(raw).unwrap_or_default();
        let Some(task_id) = request_id(&doc) else {
            return self.release(g).await;
        };
        if account.echoes_credential(task_id) || task_id.contains(key) {
            return Err(upstream_error());
        }
        let tag = crypto::digest(&g.store.1, b"grok-video/task/v1", task_id.as_bytes());
        let ttl = i64::try_from(g.store.8.session_ttl().as_secs().max(86400))
            .map_err(|_| Error::storage())?;
        let n=sqlx::query("UPDATE grok_video_jobs SET task_tag=?,expires_at=unixepoch()+? WHERE id=? AND task_tag IS NULL")
            .bind(tag).bind(ttl).bind(&self.id).execute(&g.store.0).await?.rows_affected();
        if n != 1 {
            return Err(Error::storage());
        }
        Ok(())
    }
}
fn request_id(doc: &Value) -> Option<&str> {
    [
        &doc["request_id"],
        &doc["id"],
        &doc["data"]["request_id"],
        &doc["data"]["id"],
        &doc["video"]["request_id"],
        &doc["video"]["id"],
        &doc["task_id"],
        &doc["data"]["task_id"],
        &doc["video"]["task_id"],
    ]
    .into_iter()
    .filter_map(|v| v.as_str().or_else(|| v.as_number().map(|n| n.as_str())))
    .map(str::trim)
    .find(|s| !s.is_empty())
    .filter(|s| !matches!(*s, "." | "..") && !s.chars().any(char::is_control))
}
async fn estimate(
    g: &Gateway,
    auth: &mut usage::Authorized,
    model: &str,
    video: &Video,
) -> Result<Amount> {
    let group = auth.row.group_id.as_deref();
    let cfg: Value = serde_json::from_str(auth.row.group_config.as_deref().unwrap_or("{}"))?;
    let tiers = auth.row.grok_media_tiers()?;
    let group_rule =
        groups::matched_price(tiers.model_pricing.as_deref().unwrap_or_default(), model);
    let channel = model_channels::billing_channel(&mut auth.tx, group).await?;
    let channel_rule = channel.as_ref().and_then(|c| c.price("grok", model));
    let catalog = messages::Claim::catalog(&g.store, None);
    let base = unit_price(
        model,
        video.resolution,
        &cfg,
        group_rule,
        channel_rule,
        &catalog,
    )?
    .total(video.seconds);
    let (rate, _) = groups::message_rate(
        &mut auth.tx,
        &auth.row.user_id,
        group,
        auth.now.with_timezone(&auth.zone),
    )
    .await
    .map_err(|_| Error::storage())?;
    amount(base * BigDecimal::new(rate.into(), 8))
}
#[derive(serde::Serialize, serde::Deserialize)]
struct Price {
    unit: BigDecimal,
    per_second: bool,
}
impl Price {
    fn seconds(unit: BigDecimal) -> Self {
        Self {
            unit,
            per_second: true,
        }
    }
    fn total(&self, seconds: i64) -> BigDecimal {
        &self.unit * if self.per_second { seconds } else { 1 }
    }
}
fn unit_price(
    model: &str,
    res: &str,
    cfg: &Value,
    group: Option<&groups::ModelPricing>,
    channel: Option<&groups::ModelPricing>,
    catalog: &model_channels::Catalog,
) -> Result<Price> {
    let configured = cfg["video_model_prices"][groups::video_family(model)][res]
        .as_number()
        .or_else(|| cfg.get(format!("video_price_{res}"))?.as_number());
    let rule = group.or(channel);
    let tier_price = |r: &groups::ModelPricing| -> Result<BigDecimal> {
        let unit = r
            .labeled_request_price(res)
            .map(decimal)
            .transpose()?
            .filter(|v| *v > BigDecimal::from(0));
        Ok(match unit {
            Some(unit) => unit,
            None => r
                .units
                .per_request_price
                .as_ref()
                .map(decimal)
                .transpose()?
                .unwrap_or_default(),
        })
    };
    if let Some(r) = group.filter(|r| r.billing_mode == "video") {
        return Ok(Price::seconds(tier_price(r)?));
    }
    if let Some(n) = configured {
        return Ok(Price::seconds(decimal(n)?));
    }
    if group.is_none()
        && let Some(r) =
            rule.filter(|r| matches!(r.billing_mode.as_str(), "per_request" | "image" | "video"))
    {
        return Ok(Price {
            unit: tier_price(r)?,
            per_second: r.billing_mode == "video",
        });
    }
    let model = model.trim().to_ascii_lowercase();
    let cents = if model.starts_with("grok-imagine-video-1.5") {
        Some(match res {
            "1080p" => 25,
            "720p" => 14,
            _ => 8,
        })
    } else if model.starts_with("grok-imagine-video") {
        Some(if res == "480p" { 5 } else { 7 })
    } else {
        None
    };
    let price = match cents {
        Some(c) => BigDecimal::new(c.into(), 2),
        None => {
            catalog
                .image_unit_price(&model)
                .as_ref()
                .map(decimal)
                .transpose()?
                .filter(|v| *v > BigDecimal::from(0))
                .unwrap_or_else(|| BigDecimal::new(134.into(), 3))
                * BigDecimal::new(15.into(), 1)
        }
    };
    Ok(Price::seconds(price))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn estimate_uses_seconds_unless_channel_price_is_per_request() {
        let catalog = model_channels::Catalog::pinned();
        let channel: groups::ModelPricing = serde_json::from_value(
            json!({"models":["*"],"billing_mode":"per_request","per_request_price":0.32}),
        )
        .unwrap();
        let calc = |cfg: &Value, channel| {
            unit_price(
                "grok-imagine-video-1.5",
                "720p",
                cfg,
                None,
                channel,
                catalog,
            )
            .ok()
            .unwrap()
            .total(5)
            .normalized()
        };
        assert_eq!(calc(&json!({}), None).to_string(), "0.7");
        assert_eq!(calc(&json!({}), Some(&channel)).to_string(), "0.32");
        assert_eq!(
            calc(
                &json!({"video_price_720p":0.2,"video_model_prices":{"grok-imagine-video-1.5":{"720p":0}}}),
                Some(&channel)
            ),
            BigDecimal::from(0)
        );
    }
}
