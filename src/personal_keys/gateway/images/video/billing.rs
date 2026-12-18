use super::*;
use crate::personal_keys::gateway::{settlement, tariff::account_stats::units_e10};
use std::sync::Arc;

#[derive(sqlx::FromRow)]
pub(super) struct Job {
    pub account_id: String,
    pub upstream_model: String,
    pub(super) billing_model: String,
    pub(super) model: String,
    pub(super) seconds: Option<i64>,
    pub(super) resolution: String,
    pub(super) created_us: i64,
    pub(super) user_id: String,
    pub(super) key_id: String,
    pub(super) group_id: String,
    pub(super) payload_tag: Vec<u8>,
}
impl Job {
    pub(super) async fn find(
        g: &Gateway,
        auth: &mut usage::Authorized,
        task: &str,
    ) -> Result<Self> {
        let tag = crypto::digest(&g.store.1, b"grok-video/task/v1", task.as_bytes());
        let native=sqlx::query_as("SELECT * FROM grok_video_jobs WHERE task_tag=? AND user_id=? AND key_id=? AND group_id=? AND expires_at>unixepoch()")
            .bind(tag).bind(&auth.row.user_id).bind(&auth.row.id).bind(&auth.row.group_id)
            .fetch_optional(&mut *auth.tx).await?;
        match native {
            Some(job) => Ok(job),
            None => super::legacy::find(g, auth, task).await,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(in crate::personal_keys::gateway) struct Meter {
    price: Price,
    seconds: i64,
    resolution: String,
    endpoint: String,
    account_cost: Option<BigDecimal>,
    request_id: String,
    billing_model: String,
}
impl Meter {
    pub(in crate::personal_keys::gateway) fn costs(
        &self,
        rate: i64,
    ) -> Result<(BigDecimal, Amount, Option<BigDecimal>)> {
        if !(1..=15).contains(&self.seconds) || rate < 0 || self.price.unit < BigDecimal::from(0) {
            return Err(Error::storage());
        }
        let base = self.price.total(self.seconds);
        let actual = amount(&base * BigDecimal::new(rate.into(), 8))?;
        Ok((base, actual, self.account_cost.clone()))
    }
}

// Everything needed for pricing is copied before the provider request. The read
// transaction can end even if the client keeps a download open for a long time.
pub(super) struct Pricing {
    job: Job,
    client_ip: Option<std::net::IpAddr>,
    config: Value,
    tiers: usage::GroupTiers,
    channel: Option<model_channels::BillingChannel>,
    catalog: Arc<model_channels::Catalog>,
    account_cost: Option<BigDecimal>,
    rate: i64,
    account_rate: i64,
    discount: Option<String>,
    subscription: Option<String>,
    meter_total: bool,
    meter_windows: bool,
    meter_account: bool,
    simple: bool,
}
impl Pricing {
    pub(super) async fn snapshot(
        g: &Gateway,
        auth: &mut usage::Authorized,
        job: Job,
        account: &Account,
    ) -> Result<Self> {
        let group = Some(job.group_id.as_str());
        let channel = model_channels::billing_channel(&mut auth.tx, group).await?;
        // All token counts are zero. Only a positive custom per-request
        // price can produce a separate upstream statistics charge.
        let account_cost = channel
            .as_ref()
            .and_then(|c| c.account_price(&job.account_id, group, &job.upstream_model))
            .filter(|r| matches!(r.billing_mode.as_str(), "image" | "per_request"))
            .and_then(|r| r.units.per_request_price.as_ref())
            .map(decimal)
            .transpose()?
            .filter(|n| *n > BigDecimal::from(0));
        let (rate, discount) = groups::message_rate(
            &mut auth.tx,
            &job.user_id,
            group,
            auth.now.with_timezone(&auth.zone),
        )
        .await
        .map_err(|_| Error::storage())?;
        let account_rate =
            sqlx::query_scalar("SELECT rate_units FROM upstream_account_data WHERE account_id=?")
                .bind(&job.account_id)
                .fetch_one(&mut *auth.tx)
                .await?;
        let meter_windows = usage::limit(auth.policy.rate_limit_5h.as_ref())? > 0
            || usage::limit(auth.policy.rate_limit_1d.as_ref())? > 0
            || usage::limit(auth.policy.rate_limit_7d.as_ref())? > 0;
        let simple = g.store.8.simple_mode;
        Ok(Self {
            job,
            client_ip: auth.client_ip,
            config: serde_json::from_str(auth.row.group_config.as_deref().unwrap_or("{}"))?,
            tiers: auth.row.grok_media_tiers()?,
            channel,
            catalog: messages::Claim::catalog(&g.store, None),
            account_cost,
            rate,
            account_rate,
            discount: discount
                .filter(|_| !simple)
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?,
            subscription: auth.subscription_id.clone(),
            meter_total: !simple && usage::limit(auth.policy.quota.as_ref())? > 0,
            meter_windows: meter_windows
                && (!simple || g.store.8.simple_mode_key_rate_limit_enabled),
            meter_account: !simple && account.meter_quota,
            simple,
        })
    }

    pub(super) async fn complete(
        self,
        g: &Gateway,
        task: &str,
        doc: &Value,
        endpoint: &str,
    ) -> Result<()> {
        if !super::content::billable(doc) {
            return Ok(());
        }
        let stable = super::legacy::stable_id(task);
        let tag = super::legacy::charge_tag(&g.store, &stable);
        let job = &self.job;
        let mut tx = g.store.0.begin_with("BEGIN IMMEDIATE").await?;
        // A copied PostgreSQL usage row is already a completed observation,
        // including when the old Redis claim has expired. Never book it again.
        let archived:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_usage_history
            WHERE key_id=?1 AND user_id=?2 AND (doc->>'$.request_id') GLOB 'grok-video:*' AND (doc->>'$.request_id')=?3) OR EXISTS(SELECT 1 FROM removed_usage_charges WHERE key_id=?1 AND user_id=?2 AND request_id=?3)")
            .bind(&job.key_id).bind(&job.user_id).bind(&stable).fetch_one(&mut *tx).await?;
        if archived
            || crate::personal_keys::gateway::billing_keys::recorded(&mut tx, &job.key_id, &tag)
                .await?
            || super::legacy::claimed(&mut tx, &g.store, job, task, &tag).await?
        {
            tx.commit().await?;
            return Ok(());
        }
        let previous:Option<String>=sqlx::query_scalar("SELECT id FROM message_calls WHERE key_id=? AND request_tag=? AND price_version='videos-v1'")
            .bind(&job.key_id).bind(&tag).fetch_optional(&mut *tx).await?;
        let id = if let Some(id) = previous {
            id
        } else {
            let model = doc["model"]
                .as_str()
                .map(str::trim)
                .filter(|m| crate::accounts::openai_ws::model_name(m))
                .unwrap_or(&job.billing_model);
            let Some(seconds) =
                crate::image_request::video::number_seconds(&doc["video"]["duration"])
                    .filter(|v| *v > 0)
                    .or(job.seconds)
            else {
                // An old sticky binding may outlive its pending quote. Delivery
                // still succeeds; a later poll with official duration can bill.
                tx.commit().await?;
                return Ok(());
            };
            let seconds = crate::image_request::video::duration(seconds);
            let rule = groups::matched_price(
                self.tiers.model_pricing.as_deref().unwrap_or_default(),
                model,
            );
            let price = unit_price(
                model,
                &job.resolution,
                &self.config,
                rule,
                self.channel.as_ref().and_then(|c| c.price("grok", model)),
                &self.catalog,
            )?;
            let meter = Meter {
                seconds,
                resolution: job.resolution.clone(),
                request_id: stable,
                billing_model: model.into(),
                endpoint: endpoint.to_owned(),
                price,
                account_cost: self.account_cost,
            };
            let (base, actual, _) = meter.costs(self.rate)?;
            units_e10(&base).ok_or_else(Error::storage)?;
            let measured = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
                .timestamp_micros();
            let base = base_text(&base, self.subscription.is_some())?;
            let id = uuid::Uuid::now_v7().to_string();
            sqlx::query("INSERT INTO message_calls(ip_address,id,user_id,key_id,group_id,account_id,request_tag,payload_tag,explicit_id,
                tariff,price_version,state,responses_http_stream,chat_platform,input_tokens,output_tokens,
                model,requested_model,timezone,rate_e8,account_rate_e4,meter_total,meter_windows,meter_account,
                estimate,base_cost,actual_cost,created_us,measured_us,duration_ms,subscription_id,dynamic_rule,
                channel_id,account_stats_source,video_meter,media_simple)
                VALUES(?, ?,?,?,?,?,?,?,1,'responses-mini-v1','videos-v1','metered',0,'grok',0,0,
                ?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")
                .bind(self.client_ip.map(|ip| ip.to_string()))
                .bind(&id).bind(&job.user_id).bind(&job.key_id).bind(&job.group_id).bind(&job.account_id).bind(tag).bind(&job.payload_tag)
                .bind(&job.upstream_model).bind(&job.model).bind(g.zone.name()).bind(self.rate).bind(self.account_rate)
                .bind(self.meter_total).bind(self.meter_windows).bind(self.meter_account).bind(actual.text()).bind(base).bind(actual.text())
                .bind(job.created_us).bind(measured).bind(measured.saturating_sub(job.created_us).max(0)/1000)
                .bind(self.subscription).bind(self.discount).bind(self.channel.as_ref().map(|c|&c.id))
                .bind(self.channel.as_ref().map(|c|if c.use_customer_cost{"customer"}else{"catalog"}))
                .bind(serde_json::to_string(&meter)?).bind(self.simple).execute(&mut *tx).await?;
            id
        };
        tx.commit().await?;
        settlement::settle(&g.store, &id)
            .await
            .map_err(|_| Error::storage())
    }
}
