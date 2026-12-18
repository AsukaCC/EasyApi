//! Read-only group access projection. The caller owns a single transaction in a new rehearsal DB.
use super::{
    related_stage::Kind,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde_json::Value;
use sqlx::{PgConnection, SqliteConnection};
use zeroize::Zeroizing;

fn text<'a>(r: &'a Value, k: &str) -> Result<&'a str> {
    r[k].as_str().context("missing access record text")
}
fn integer(r: &Value, k: &str) -> Result<i64> {
    r[k].as_i64().context("missing access record integer")
}
fn flag(r: &Value, k: &str) -> Result<bool> {
    r[k].as_bool().context("missing access record flag")
}
fn decimal<'a>(r: &'a Value, k: &str) -> Result<&'a str> {
    Ok(r[k].as_number().context("missing access decimal")?.as_str())
}
fn micros(r: &Value, k: &str) -> Result<i64> {
    Ok(chrono::DateTime::parse_from_rfc3339(text(r, k)?)
        .context("invalid access timestamp")?
        .timestamp_micros())
}
fn optional_time(r: &Value, k: &str) -> Result<Option<i64>> {
    (!r[k].is_null()).then(|| micros(r, k)).transpose()
}

pub(super) async fn remove_install_defaults(db: &mut SqliteConnection) -> Result<()> {
    let private:bool=sqlx::query_scalar("SELECT count(*)=1 AND min(name='main' AND file='') FROM pragma_database_list WHERE name<>'temp'")
        .fetch_one(&mut *db).await.context("cannot verify private access projection")?;
    ensure!(
        private,
        "access projection requires a new in-memory database"
    );
    // Users have already fired the native level assignment trigger. Do not invent an assignment for a legacy user.
    sqlx::raw_sql("DELETE FROM user_level_assignments; DELETE FROM user_level_tiers; DELETE FROM user_level_rules; DELETE FROM groups;")
        .execute(db).await.context("cannot remove rehearsal-only install defaults")?;
    Ok(())
}

pub(super) async fn copy_group_relation(
    db: &mut SqliteConnection,
    kind: Kind,
    raw: &[u8],
) -> Result<()> {
    let r: Value = serde_json::from_slice(raw).context("invalid source group relation")?;
    match kind {
        Kind::Group => {
            let (rate, config) = easyapi::legacy_group_display(&r)?;
            let operator = easyapi::legacy_group_admin_config(&r)?;
            let forwarding: std::collections::BTreeMap<String, String> =
                serde_json::from_value(r["model_forwarding"].clone())
                    .context("invalid group model forwarding")?;
            let i18n = r["i18n"]
                .as_object()
                .context("invalid group translations")?;
            sqlx::query("INSERT INTO groups(id,name,description,platform,status,is_exclusive,subscription_type,sort_order,rate_units,i18n,config,created_at,updated_at,deleted_at,model_forwarding,admin_config,default_validity_days,duplicate_operation_id) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")
                .bind(text(&r,"id")?).bind(text(&r,"name")?).bind(r["description"].as_str().unwrap_or(""))
                .bind(text(&r,"platform")?).bind(text(&r,"status")?).bind(flag(&r,"is_exclusive")?).bind(text(&r,"subscription_type")?)
                .bind(integer(&r,"sort_order")?).bind(rate).bind(serde_json::to_string(i18n)?).bind(config)
                .bind(text(&r,"created_at")?).bind(text(&r,"updated_at")?).bind(optional_time(&r,"deleted_at")?)
                .bind(serde_json::to_string(&forwarding)?).bind(operator)
                .bind(integer(&r,"default_validity_days")?).bind(serde_json::from_value::<Option<String>>(r["duplicate_operation_id"].clone())?)
                .execute(db).await.context("cannot project group")?;
        }
        Kind::Grant => {
            sqlx::query(
                "INSERT INTO user_allowed_groups(user_id,group_id,created_at_us) VALUES(?,?,?)",
            )
            .bind(text(&r, "user_id")?)
            .bind(text(&r, "group_id")?)
            .bind(micros(&r, "created_at")?)
            .execute(db)
            .await
            .context("cannot project group grant")?;
        }
        Kind::Subscription => {
            sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,status,starts_at_us,expires_at_us,daily_usage,weekly_usage,monthly_usage,daily_window_start_us,weekly_window_start_us,monthly_window_start_us,assigned_by,assigned_at_us,notes,deleted_at,created_at_us,updated_at_us) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")
                .bind(text(&r,"id")?).bind(text(&r,"user_id")?).bind(text(&r,"group_id")?).bind(text(&r,"status")?)
                .bind(micros(&r,"starts_at")?).bind(micros(&r,"expires_at")?).bind(decimal(&r,"daily_usage_usd")?)
                .bind(decimal(&r,"weekly_usage_usd")?).bind(decimal(&r,"monthly_usage_usd")?).bind(optional_time(&r,"daily_window_start")?)
                .bind(optional_time(&r,"weekly_window_start")?).bind(optional_time(&r,"monthly_window_start")?).bind(r["assigned_by"].as_str())
                .bind(optional_time(&r,"assigned_at")?).bind(r["notes"].as_str()).bind(optional_time(&r,"deleted_at")?)
                .bind(micros(&r,"created_at")?).bind(micros(&r,"updated_at")?).execute(db).await.context("cannot project subscription")?;
        }
        _ => anyhow::bail!("unsupported group access relation"),
    }
    Ok(())
}

// Values for the user's displayed rate, not a backup of usage logs. The PG transaction's clock and snapshot are shared with identity/grant reads.
pub(super) const INPUT_COUNT: usize = INPUTS.len();
const INPUTS: &[(&str, &str)] = &[
    (
        "rules",
        "SELECT r.id,r.name,r.window_days,r.enabled,r.created_at,r.updated_at, r.id::text=(SELECT value::jsonb->>0 FROM public.settings WHERE key='default_user_level_rule_ids' AND jsonb_array_length(value::jsonb)=1) AS is_default FROM public.user_level_rules r",
    ),
    (
        "tiers",
        "SELECT id,rule_id,name,sort_order,min_spend,created_at,updated_at, (default_multiplier*10000)::bigint AS rate_units FROM public.user_level_rule_tiers",
    ),
    ("tier_refs", "SELECT g.id::text AS owner_id,'dynamic_group' AS consumer,t.id AS tier_id FROM public.groups g
       CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN jsonb_typeof(g.dynamic_rate_rules)='array' THEN g.dynamic_rate_rules ELSE '[]'::jsonb END) d
       JOIN public.user_level_rule_tiers t ON jsonb_typeof(d->'level_tier_ids')='array' AND (d->'level_tier_ids') ? t.id::text
       UNION SELECT a.id::text,'announcement',t.id FROM public.announcements a
       CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN jsonb_typeof(a.targeting->'any_of')='array' THEN a.targeting->'any_of' ELSE '[]'::jsonb END) o
       CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN jsonb_typeof(o->'all_of')='array' THEN o->'all_of' ELSE '[]'::jsonb END) c
       JOIN public.user_level_rule_tiers t ON jsonb_typeof(c->'level_tier_ids')='array' AND (c->'level_tier_ids') ? t.id::text"),
    (
        "assignments",
        "SELECT user_id,rule_id FROM public.user_level_rule_assignments",
    ),
    // The difference between two IANA offsets is less than 48 hours. Retain
    // enough inputs for 30 calendar days, including a clock rollback after staging.
    (
        "costs",
        "SELECT id::text AS id,user_id,created_at,actual_cost FROM public.usage_logs WHERE actual_cost>0 AND created_at>=transaction_timestamp()-interval '768 hours'",
    ),
    (
        "quotas",
        "SELECT user_id,group_id,rule_id,quota_key,used_amount FROM public.user_dynamic_rate_usage",
    ),
    (
        "overrides",
        "SELECT user_id,group_id,(rate_multiplier*10000)::bigint AS rate_units,rpm_override FROM public.user_group_rate_multipliers",
    ),
];

impl Stage {
    pub(super) async fn collect_rate_inputs(&mut self, pg: &mut PgConnection) -> Result<()> {
        let shape:bool=sqlx::query_scalar("SELECT count(*)=4 FROM information_schema.columns WHERE table_schema='public' AND table_name='user_group_rate_multipliers' AND ((column_name IN ('user_id','group_id') AND data_type='uuid') OR (column_name='rate_multiplier' AND data_type='numeric' AND numeric_precision=10 AND numeric_scale=4) OR (column_name='rpm_override' AND data_type='integer'))").fetch_one(&mut *pg).await.context("cannot inspect user group override types")?;
        ensure!(shape, "unsupported user group override schema");
        self.allow_ungrouped=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM public.settings WHERE key='allow_ungrouped_key_scheduling' AND value='true')").fetch_one(&mut *pg).await.context("cannot read source ungrouped key policy")?;
        self.allow_errors=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM public.settings WHERE key='allow_user_view_error_requests' AND value='true')").fetch_one(&mut *pg).await.context("cannot read error visibility policy")?;
        let raw:std::collections::BTreeMap<String,String>=sqlx::query_as::<_,(String,String)>(
            "SELECT key,value FROM public.settings WHERE key IN ('support_tickets_enabled','support_tickets_user_visible','support_ticket_account_enabled','support_ticket_refund_enabled')"
        ).fetch_all(&mut *pg).await.context("cannot read support ticket settings")?.into_iter().collect();
        let enabled = raw
            .get("support_tickets_enabled")
            .is_some_and(|s| s == "true");
        let visible = enabled
            && raw
                .get("support_tickets_user_visible")
                .is_none_or(|s| s.trim().is_empty() || s == "true");
        let category = |k: &str| {
            !raw.get(k).is_some_and(|s| {
                matches!(
                    s.trim().to_ascii_lowercase().as_str(),
                    "false" | "0" | "off" | "disabled"
                )
            })
        };
        self.ticket_settings = (
            enabled,
            visible,
            category("support_ticket_account_enabled"),
            category("support_ticket_refund_enabled"),
        );
        for (i, (label, select)) in INPUTS.iter().enumerate() {
            let sql = format!(
                "SELECT CASE WHEN octet_length(to_jsonb(r)::text)<={MAX_ROW} THEN to_jsonb(r)::text END FROM ({select}) r"
            );
            let mut rows = sqlx::query_scalar::<_, Option<String>>(&sql).fetch(&mut *pg);
            let mut n = 0;
            while let Some(value) = rows
                .try_next()
                .await
                .context("cannot read source rate inputs")?
            {
                let raw = Zeroizing::new(value.context("source rate record exceeds size bound")?);
                self.write_frame(&format!("rate:{label}:{n}"), raw.as_bytes())?;
                n += 1;
            }
            self.rate_counts[i] = n;
        }
        Ok(())
    }
    pub(super) async fn copy_rate_inputs(&mut self, db: &mut SqliteConnection) -> Result<()> {
        let (enabled, visible, account, refund) = self.ticket_settings;
        let saved:(bool,bool,bool,bool)=sqlx::query_as(
            "UPDATE panel_settings SET support_tickets_enabled=?,support_tickets_user_visible=?,support_ticket_account_enabled=?,support_ticket_refund_enabled=? WHERE singleton=1
             RETURNING support_tickets_enabled,support_tickets_user_visible,support_ticket_account_enabled,support_ticket_refund_enabled")
            .bind(enabled).bind(visible).bind(account).bind(refund).fetch_one(&mut *db).await.context("cannot project support ticket policy")?;
        ensure!(
            saved == self.ticket_settings,
            "support ticket policy mismatch"
        );
        sqlx::query("UPDATE panel_settings SET allow_ungrouped_key_scheduling=?,allow_user_view_error_requests=? WHERE singleton=1")
            .bind(self.allow_ungrouped)
            .bind(self.allow_errors)
            .execute(&mut *db)
            .await
            .context("cannot project source ungrouped key policy")?;
        for (i, (label, _)) in INPUTS.iter().enumerate() {
            for n in 0..self.rate_counts[i] {
                let raw = self.read_frame(&format!("rate:{label}:{n}"))?;
                let r: Value = serde_json::from_slice(&raw).context("invalid rate input")?;
                let q = match *label {
                    "rules"=>sqlx::query("INSERT INTO user_level_rules(id,name,window_days,enabled,is_default,created_at,updated_at) VALUES(?,?,?,?,?,?,?)")
                        .bind(text(&r,"id")?).bind(text(&r,"name")?).bind(integer(&r,"window_days")?).bind(flag(&r,"enabled")?).bind(flag(&r,"is_default")?).bind(text(&r,"created_at")?).bind(text(&r,"updated_at")?),
                    "tiers"=>sqlx::query("INSERT INTO user_level_tiers(id,rule_id,name,sort_order,min_spend,multiplier_units,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?)")
                        .bind(text(&r,"id")?).bind(text(&r,"rule_id")?).bind(text(&r,"name")?).bind(integer(&r,"sort_order")?).bind(decimal(&r,"min_spend")?).bind(r["rate_units"].as_i64()).bind(text(&r,"created_at")?).bind(text(&r,"updated_at")?),
                    "tier_refs"=>sqlx::query("INSERT INTO legacy_level_tier_refs(tier_id,consumer,owner_id) VALUES(?,?,?)").bind(text(&r,"tier_id")?).bind(text(&r,"consumer")?).bind(text(&r,"owner_id")?),
                    "assignments"=>sqlx::query("INSERT INTO user_level_assignments(user_id,rule_id) VALUES(?,?)").bind(text(&r,"user_id")?).bind(text(&r,"rule_id")?),
                    "costs" => {
                        let id = text(&r,"id")?;
                        let owner = text(&r,"user_id")?;
                        let at = micros(&r,"created_at")?;
                        let amount = decimal(&r,"actual_cost")?;
                        let saved: (String,String,i64,String) = sqlx::query_as(
                            "INSERT INTO usage_cost_events(id,user_id,at_us,actual_cost) VALUES(?,?,?,?) RETURNING id,user_id,at_us,actual_cost")
                            .bind(id).bind(owner).bind(at).bind(amount).fetch_one(&mut *db).await
                            .context("cannot project rolling spend event")?;
                        ensure!((saved.0.as_str(),saved.1.as_str(),saved.2,saved.3.as_str()) == (id,owner,at,amount), "rolling spend event mismatch");
                        continue;
                    }
                    "quotas"=>sqlx::query("INSERT INTO user_dynamic_rate_usage(user_id,group_id,rule_id,window_start,used_amount) VALUES(?,?,?,?,?)")
                        .bind(text(&r,"user_id")?).bind(text(&r,"group_id")?).bind(text(&r,"rule_id")?).bind(text(&r,"quota_key")?).bind(decimal(&r,"used_amount")?),
                    "overrides"=>sqlx::query("INSERT INTO user_group_overrides(user_id,group_id,rate_units,rpm_override) VALUES(?,?,?,?)")
                        .bind(text(&r,"user_id")?).bind(text(&r,"group_id")?).bind(r["rate_units"].as_i64()).bind(r["rpm_override"].as_i64()),
                    _=>unreachable!(),
                };
                q.execute(&mut *db)
                    .await
                    .context("cannot project rate record")?;
            }
            if *label == "costs" {
                let count: i64 = sqlx::query_scalar("SELECT count(*) FROM usage_cost_events")
                    .fetch_one(&mut *db)
                    .await?;
                ensure!(
                    u64::try_from(count)? == self.rate_counts[i],
                    "rolling spend count mismatch"
                );
            }
            if *label == "tier_refs" {
                let count: i64 = sqlx::query_scalar("SELECT count(*) FROM legacy_level_tier_refs")
                    .fetch_one(&mut *db)
                    .await?;
                ensure!(
                    u64::try_from(count)? == self.rate_counts[i],
                    "level tier reference count mismatch"
                );
                sqlx::query("INSERT INTO legacy_level_ref_manifest VALUES(1,?,?)")
                    .bind(&self.source)
                    .bind(count)
                    .execute(&mut *db)
                    .await?;
            }
            if *label == "overrides" && self.want_history {
                let count: i64 = sqlx::query_scalar("SELECT count(*) FROM user_group_overrides")
                    .fetch_one(&mut *db)
                    .await?;
                ensure!(
                    u64::try_from(count)? == self.rate_counts[i],
                    "user group override count mismatch"
                );
                sqlx::query("INSERT INTO legacy_group_override_manifest(singleton,source_id,source_rows) VALUES(1,?,?)").bind(&self.source).bind(count).execute(&mut *db).await?;
            }
        }
        let valid:bool=sqlx::query_scalar("SELECT (SELECT count(*) FROM user_level_rules WHERE enabled=1 AND is_default=1)=1 AND NOT EXISTS(SELECT 1 FROM users u WHERE u.deleted_at IS NULL AND NOT EXISTS(SELECT 1 FROM user_level_assignments a JOIN user_level_rules r ON r.id=a.rule_id AND r.enabled=1 JOIN user_level_tiers t ON t.rule_id=r.id AND t.sort_order=0 WHERE a.user_id=u.id))")
            .fetch_one(db).await.context("cannot reconcile default level and assignments")?;
        ensure!(
            valid,
            "missing default level, usable tier or user assignment; rehearsal rejected"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection;

    async fn default_counts(db: &mut SqliteConnection) -> (i64, i64) {
        sqlx::query_as(
            "SELECT (SELECT count(*) FROM groups),(SELECT count(*) FROM user_level_rules)",
        )
        .fetch_one(db)
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn never_remove_defaults_in_a_persistent_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("panel.sqlite");
        let _store = easyapi::Store::open(&path).await.unwrap();
        let mut db = SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new().filename(path),
        )
        .await
        .unwrap();
        assert!(
            remove_install_defaults(&mut db)
                .await
                .unwrap_err()
                .to_string()
                .contains("in-memory")
        );
        assert_eq!(default_counts(&mut db).await, (1, 1));
    }

    #[tokio::test]
    async fn remove_only_rehearsal_defaults() {
        let (_store, pool) = easyapi::Store::login_rehearsal().await.unwrap();
        let mut db = pool.acquire().await.unwrap();
        assert_eq!(default_counts(&mut db).await, (1, 1));
        remove_install_defaults(&mut db).await.unwrap();
        assert_eq!(default_counts(&mut db).await, (0, 0));
    }
}
