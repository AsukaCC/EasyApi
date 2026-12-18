//! Certified read configuration; no provider credential enters the spool or candidate.
use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use easyapi::payment_config::limits::{Channel, Instance};
use easyapi::payment_config::{INPUTS, Inputs, display, public_enabled, source_tiers};
use futures_util::TryStreamExt;
use ring::aead::{Aad, LessSafeKey, Nonce};
use serde::Serialize;
use serde_json::Value;
use sqlx::{Connection, PgConnection};
use std::path::Path;
use zeroize::{Zeroize, Zeroizing};

#[derive(Serialize)]
pub(super) struct Audit {
    setting_rows: usize,
    source_admin_only: bool,
    stripe_instances: i64,
    admin_enabled: bool,
    public_enabled: bool,
    refund_providers: usize,
    direct_refund_providers: usize,
}
pub(super) struct Snapshot {
    inputs: Inputs,
    source_admin_only: bool,
    public_key: String,
    providers: i64,
    refunds: Vec<(String, bool)>,
    channels: String,
    sources: (String, String),
    directory: Vec<Value>,
}

#[derive(Default, zeroize::ZeroizeOnDrop)]
struct DisplayFields {
    pk: String,
    currency: String,
    custom: String,
}

fn display_fields(stored: &str, old: Option<&LessSafeKey>) -> Result<DisplayFields> {
    if stored.is_empty() {
        return Ok(DisplayFields::default());
    }
    let decode = |bytes: &[u8]| -> Result<DisplayFields> {
        // The Go decoder requires map[string]string. A malformed sibling must not
        // certify a publishable key that the old service would never have exposed.
        let data: Option<std::collections::BTreeMap<String, Option<String>>> =
            serde_json::from_slice(bytes)
                .ok()
                .context("invalid Stripe configuration")?;
        let mut data = data.unwrap_or_default();
        let mut take = |key: &str| data.remove(key).flatten().unwrap_or_default();
        let fields = DisplayFields {
            pk: take("publishableKey"),
            currency: take("currency"),
            custom: take("customMethods"),
        };
        data.values_mut().flatten().for_each(Zeroize::zeroize);
        Ok(fields)
    };
    decode_config(stored, old, decode)
}

fn decode_config<T>(
    stored: &str,
    old: Option<&LessSafeKey>,
    decode: impl FnOnce(&[u8]) -> Result<T>,
) -> Result<T> {
    if stored.trim_start().starts_with('{') || stored.trim() == "null" {
        return decode(stored.as_bytes());
    }
    let key = old.context("legacy payment key required for encrypted Stripe configuration")?;
    let mut parts = stored.split(':');
    let mut part = || {
        parts
            .next()
            .and_then(|s| STANDARD.decode(s).ok())
            .context("invalid encrypted Stripe configuration")
    };
    let nonce = part()?;
    let tag = part()?;
    let mut sealed = Zeroizing::new(part()?);
    ensure!(
        parts.next().is_none() && tag.len() == 16,
        "invalid encrypted Stripe configuration"
    );
    sealed.extend(tag);
    let nonce = Nonce::try_assume_unique_for_key(&nonce)
        .ok()
        .context("invalid encrypted Stripe nonce")?;
    let bytes = key
        .open_in_place(nonce, Aad::empty(), &mut sealed)
        .ok()
        .context("cannot authenticate encrypted Stripe configuration")?;
    decode(bytes)
}

fn masked_config(provider: &str, raw: &str, key: Option<&LessSafeKey>) -> Value {
    decode_config(raw, key, |bytes| {
        let fields: Option<std::collections::BTreeMap<String, Option<String>>> =
            serde_json::from_slice(bytes)?;
        let Some(fields) = fields else {
            return Ok(Value::Null);
        };
        let mut masked = serde_json::Map::new();
        for (name, v) in fields {
            let mut value = v.unwrap_or_default();
            if easyapi::payment_config::sensitive_provider_field(provider, &name) {
                value.zeroize();
            } else {
                masked.insert(name, value.into());
            }
        }
        Ok(Value::Object(masked))
    })
    .unwrap_or(Value::Null)
}

#[derive(sqlx::FromRow)]
struct ProviderRow {
    id: String,
    provider_key: String,
    name: String,
    supported_types: String,
    limits: Option<String>,
    enabled: bool,
    refund_enabled: bool,
    allow_user_refund: bool,
    sort_order: i64,
    payment_mode: String,
    config: Option<String>,
}

async fn collect_directory(pg: &mut PgConnection, key: Option<&LessSafeKey>) -> Result<Vec<Value>> {
    let mut rows=sqlx::query_as::<_,ProviderRow>("SELECT id::text,provider_key,name,supported_types,CASE WHEN octet_length(limits)<=$1 THEN limits END AS limits,enabled,refund_enabled,allow_user_refund,sort_order::bigint,payment_mode,CASE WHEN octet_length(config)<=$1 THEN config END AS config FROM public.payment_provider_instances ORDER BY sort_order,id")
        .bind(MAX_ROW as i32).fetch(pg);
    let mut entries = Vec::new();
    let mut size = 0;
    while let Some(row) = rows.try_next().await? {
        let raw = Zeroizing::new(
            row.config
                .context("provider configuration exceeds migration bound")?,
        );
        let types = (!row.supported_types.is_empty()).then(|| {
            row.supported_types
                .split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
        });
        let item = serde_json::json!({"id":row.id,"provider_key":row.provider_key,"name":row.name,"supported_types":types,
            "config":masked_config(&row.provider_key,&raw,key),"limits":row.limits.context("provider limits exceed migration bound")?,
            "enabled":row.enabled,"refund_enabled":row.refund_enabled,"allow_user_refund":row.allow_user_refund,"sort_order":row.sort_order,"payment_mode":row.payment_mode});
        size += serde_json::to_vec(&item)?.len() + 1;
        ensure!(
            size <= MAX_ROW,
            "admin provider directory exceeds migration bound"
        );
        entries.push(item);
    }
    Ok(entries)
}

impl Stage {
    pub(super) async fn collect_payment_config(
        &mut self,
        pg: &mut PgConnection,
        key: Option<&LessSafeKey>,
    ) -> Result<()> {
        // settings column types are already verified by collect_grants in this snapshot.
        let mut inputs = Inputs::new();
        // A staging database may enforce a stricter local policy; it cannot waive the old site's guard.
        let source_admin_only:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM public.settings WHERE key='backend_mode_enabled' AND value='true')").fetch_one(&mut *pg).await?;
        let rows:Vec<(String,Option<String>)>=sqlx::query_as("SELECT key,CASE WHEN octet_length(value)<=$2 THEN value END FROM public.settings WHERE key=ANY($1)")
            .bind(INPUTS).bind(MAX_ROW as i32).fetch_all(&mut *pg).await?;
        for (name, val) in rows {
            ensure!(
                inputs
                    .insert(
                        name,
                        val.context("payment setting exceeds migration bound")?
                    )
                    .is_none(),
                "duplicate payment setting"
            );
        }
        ensure!(
            serde_json::to_vec(&inputs)?.len() <= MAX_ROW,
            "combined payment settings exceed migration bound"
        );
        let shape:bool=sqlx::query_scalar("SELECT count(*)=3 FROM information_schema.columns WHERE table_schema='public' AND table_name='payment_provider_instances' AND is_nullable='NO' AND ((column_name='provider_key' AND data_type='character varying' AND character_maximum_length=30) OR (column_name='config' AND data_type='text') OR (column_name='enabled' AND data_type='boolean'))").fetch_one(&mut *pg).await?;
        ensure!(shape, "unsupported payment provider display schema");
        let shape:bool=sqlx::query_scalar("SELECT count(*)=3 FROM information_schema.columns WHERE table_schema='public' AND table_name='payment_provider_instances' AND is_nullable='NO' AND ((column_name='id' AND data_type='uuid') OR (column_name IN ('refund_enabled','allow_user_refund') AND data_type='boolean'))").fetch_one(&mut *pg).await?;
        ensure!(shape, "unsupported refund provider schema");
        // Upstream includes disabled instances: this is historical refund eligibility, not checkout availability.
        let refunds=sqlx::query_as::<_,(String,bool)>("SELECT id::text,allow_user_refund FROM public.payment_provider_instances WHERE refund_enabled ORDER BY id LIMIT 100001").fetch_all(&mut *pg).await?;
        ensure!(
            refunds.len() <= 100000,
            "refund directory exceeds migration bound"
        );
        let mut providers = 0;
        let mut public_key = None;
        let sources:(String,String)=sqlx::query_as("SELECT coalesce(max(value) FILTER(WHERE key='payment_visible_method_alipay_source'),''),coalesce(max(value) FILTER(WHERE key='payment_visible_method_wxpay_source'),'') FROM public.settings WHERE key IN ('payment_visible_method_alipay_source','payment_visible_method_wxpay_source')").fetch_one(&mut *pg).await?;
        let mut channels = Vec::new();
        let mut size = 0;
        let directory = collect_directory(pg, key).await?;
        let mut rows=sqlx::query_as::<_,(String,i64,String,String,String,Option<String>,Option<String>)>("SELECT id::text,sort_order::bigint,payment_mode,provider_key,supported_types,CASE WHEN octet_length(limits)<=$1 THEN limits END,
            CASE WHEN provider_key NOT IN ('stripe','airwallex','easypay') THEN '' WHEN octet_length(config)<=$1 THEN config END
            FROM public.payment_provider_instances WHERE enabled ORDER BY id").bind(MAX_ROW as i32).fetch(pg);
        while let Some((id, sort_order, payment_mode, provider, types, limits, raw)) =
            rows.try_next().await?
        {
            let raw =
                Zeroizing::new(raw.context("provider configuration exceeds migration bound")?);
            let fields = display_fields(&raw, key).map_err(|err| {
                if provider == "stripe" {
                    err
                } else {
                    anyhow::anyhow!("cannot read provider display configuration")
                }
            })?;
            let mut channel = Channel::new(
                provider.clone(),
                &types,
                &limits.context("channel limits exceed migration bound")?,
                &fields.currency,
                &fields.custom,
            );
            channel.instance = Some(Instance {
                id: uuid::Uuid::parse_str(&id)?,
                sort_order,
                payment_mode,
            });
            size += serde_json::to_vec(&channel)?.len() + 1;
            ensure!(
                size <= MAX_ROW,
                "checkout channel directory exceeds migration bound"
            );
            channels.push(channel);
            if provider != "stripe" {
                continue;
            }
            let pk = fields.pk.clone();
            // The upstream LIMIT 1 has no ORDER BY. Never guess across differing keys.
            ensure!(
                public_key.as_ref().is_none_or(|p| p == &pk),
                "ambiguous enabled Stripe publishable keys"
            );
            public_key = Some(pk);
            providers += 1;
        }
        let public_key = public_key.unwrap_or_default();
        let levels = source_tiers(&inputs)?;
        if let Some(raw) = inputs.get_mut("recharge_bonus_percent_tiers") {
            // Retain the display semantics, not unrelated fields from a nested PG document.
            *raw = levels.to_string();
        }
        display(&inputs, &public_key, levels, None)?;
        self.payment_config = Some(Snapshot {
            inputs,
            source_admin_only,
            providers,
            public_key,
            refunds,
            channels: serde_json::to_string(&channels)?,
            sources,
            directory,
        });
        Ok(())
    }
    pub(super) async fn install_payment_config(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<Audit> {
        let Snapshot {
            inputs,
            source_admin_only,
            providers,
            public_key,
            refunds,
            channels,
            sources,
            directory,
        } = self
            .payment_config
            .take()
            .context("missing payment configuration snapshot")?;
        let visible = public_enabled(&inputs);
        let setting_rows = inputs.len();
        let levels = source_tiers(&inputs)?;
        let expected = display(&inputs, &public_key, levels.clone(), None)?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let wallet:String=sqlx::query_scalar("SELECT tiers FROM wallet_recharge_policy w JOIN legacy_grant_manifest g USING(singleton) WHERE g.source_id=?").bind(&self.source).fetch_one(&mut *tx).await?;
        let wallet: Value = serde_json::from_str(&wallet)?;
        ensure!(
            levels == wallet || (levels.is_null() && wallet == serde_json::json!([])),
            "payment configuration and wallet tiers disagree"
        );
        sqlx::query("INSERT INTO legacy_payment_config(singleton,source_id,settings,stripe_publishable_key,stripe_instances,public_enabled) VALUES(1,?,?,?,?,?)").bind(&self.source).bind(serde_json::to_string(&inputs)?).bind(&public_key).bind(providers).bind(visible).execute(&mut *tx).await?;
        let (raw,pk,count,vis):(String,String,i64,bool)=sqlx::query_as("SELECT settings,stripe_publishable_key,stripe_instances,public_enabled FROM certified_payment_config WHERE source_id=?").bind(&self.source).fetch_one(&mut *tx).await.context("payment configuration provenance mismatch")?;
        let saved: Inputs = serde_json::from_str(&raw)?;
        ensure!(
            saved == inputs
                && count == providers
                && visible == vis
                && display(&saved, &pk, source_tiers(&saved)?, None)? == expected,
            "payment configuration readback mismatch"
        );
        sqlx::query("INSERT INTO legacy_payment_access_policy(singleton,source_id,admin_only) VALUES(1,?,?)")
            .bind(&self.source).bind(source_admin_only).execute(&mut *tx).await?;
        let saved_mode: bool = sqlx::query_scalar("SELECT p.admin_only FROM legacy_payment_access_policy p JOIN certified_payment_config c USING(singleton,source_id)")
            .fetch_one(&mut *tx).await?;
        ensure!(
            saved_mode == source_admin_only,
            "payment access policy readback mismatch"
        );
        let direct_refund_providers = refunds.iter().filter(|(_, direct)| *direct).count();
        sqlx::query("INSERT INTO refund_provider_manifest(singleton,source_id,providers,direct) VALUES(1,?,?,?)").bind(&self.source).bind(refunds.len() as i64).bind(direct_refund_providers as i64).execute(&mut *tx).await?;
        for (id, allow) in &refunds {
            sqlx::query("INSERT INTO refund_provider_directory(id,allow_user_refund) VALUES(?,?)")
                .bind(id)
                .bind(allow)
                .execute(&mut *tx)
                .await?;
        }
        let saved: Vec<(String, bool)> = sqlx::query_as(
            "SELECT id,allow_user_refund FROM refund_provider_directory ORDER BY id",
        )
        .fetch_all(&mut *tx)
        .await?;
        ensure!(
            saved == refunds,
            "refund provider directory readback mismatch"
        );
        let saved:(String,String,String)=sqlx::query_as("INSERT INTO checkout_channel_snapshot VALUES(1,?,?,?,?) RETURNING channels,alipay_source,wxpay_source")
            .bind(&self.source).bind(&channels).bind(&sources.0).bind(&sources.1).fetch_one(&mut *tx).await?;
        ensure!(
            saved == (channels, sources.0, sources.1),
            "checkout channel readback mismatch"
        );
        store
            .install_masked_provider_directory(&mut tx, &self.source, &directory)
            .await?;
        tx.commit().await?;
        db.close().await?;
        Ok(Audit {
            setting_rows,
            source_admin_only,
            stripe_instances: providers,
            admin_enabled: expected["enabled"] == true,
            public_enabled: visible,
            refund_providers: refunds.len(),
            direct_refund_providers,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::aead::{AES_256_GCM, UnboundKey};
    fn stripe_key(stored: &str, key: Option<&LessSafeKey>) -> Result<String> {
        Ok(display_fields(stored, key)?.pk.clone())
    }
    #[test]
    fn reads_only_public_member_from_plain_or_authenticated_legacy_config() {
        let raw = r#"{"publishableKey":"pk_test_synthetic","secretKey":"fixture-private"}"#;
        let make = |v| LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &[v; 32]).unwrap());
        let key = make(1);
        let iv = [0; 12];
        let mut data = raw.as_bytes().to_vec();
        let tag = key
            .seal_in_place_separate_tag(Nonce::assume_unique_for_key(iv), Aad::empty(), &mut data)
            .unwrap();
        let wire = format!(
            "{}:{}:{}",
            STANDARD.encode(iv),
            STANDARD.encode(tag),
            STANDARD.encode(data)
        );
        assert_eq!(stripe_key(raw, None).unwrap(), "pk_test_synthetic");
        assert!(
            stripe_key(
                r#"{"publishableKey":"pk_test_synthetic","private":{}}"#,
                None
            )
            .is_err()
        );
        assert_eq!(stripe_key(&wire, Some(&key)).unwrap(), "pk_test_synthetic");
        assert!(stripe_key(&wire, Some(&make(2))).is_err() && stripe_key(&wire, None).is_err());
    }
}
