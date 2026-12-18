mod copy_accounts;
mod create;
mod discounts;
mod dispatch_config;
mod fallback;
pub(super) use create::apply as create;
mod money;
mod selection;
use super::{Error, Result, account_rate, admin};
pub(super) use selection::scoped_models;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use sqlx::SqliteConnection;
use std::collections::{BTreeMap, BTreeSet};

type Fields = Map<String, Value>;
const BAD: Error = Error::BadUpdate("Invalid group update");
fn take<T: DeserializeOwned>(req: &mut Fields, key: &str) -> Result<Option<T>> {
    req.remove(key)
        .filter(|v| !v.is_null())
        .map(|v| serde_json::from_value(v).map_err(|_| BAD))
        .transpose()
}

fn translations(req: &mut Fields) -> Result<Option<String>> {
    let Some(input) = take::<BTreeMap<String, Option<super::locale::Text>>>(req, "i18n")? else {
        return Ok(None);
    };
    let mut result = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for (raw, text) in input {
        let mut tags = raw.split('-');
        let first = tags.next().unwrap_or_default();
        if !(2..=8).contains(&first.len())
            || !first.bytes().all(|b| b.is_ascii_alphabetic())
            || !tags
                .all(|s| (1..=8).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            return Err(Error::InvalidLocale(format!(
                "invalid locale {raw:?} in i18n"
            )));
        }
        let key = super::locale::canonical(&raw);
        if !seen.insert(key.clone()) {
            return Err(Error::InvalidLocale(format!(
                "duplicate locale {key:?} in i18n"
            )));
        }
        let mut text = text.unwrap_or_default();
        text.name = text.name.trim().to_owned();
        text.description = text.description.trim().to_owned();
        if text.name.chars().count() > 100 {
            return Err(Error::InvalidLocale(format!(
                "i18n name for locale {key:?} must be at most 100 characters"
            )));
        }
        if !text.name.is_empty() || !text.description.is_empty() {
            result.insert(key, text);
        }
    }
    Ok(Some(serde_json::to_string(&result)?))
}

fn forwarding_rules(req: &mut Fields) -> Result<Option<String>> {
    let Some(rules) = take::<BTreeMap<String, Option<String>>>(req, "model_forwarding")? else {
        return Ok(None);
    };
    let mut normalized = BTreeMap::new();
    for (source, target) in &rules {
        let source = source.trim();
        let target = target.as_deref().unwrap_or_default().trim();
        if source.is_empty()
            || target.is_empty()
            || source.contains(char::is_whitespace)
            || target.contains(char::is_whitespace)
            || source.strip_suffix('*').unwrap_or(source).contains('*')
            || target.contains('*')
        {
            return Err(Error::Policy(
                "INVALID_MODEL_FORWARDING",
                "invalid forwarding source or target",
            ));
        }
        if normalized.insert(source, target).is_some() {
            return Err(Error::Policy(
                "INVALID_MODEL_FORWARDING",
                "duplicate forwarding source",
            ));
        }
        if crate::accounts::dispatch::retired(target) {
            return Err(Error::Policy(
                "MODEL_RETIRED",
                "GPT-5.4 and GPT-5.5 model families have been retired",
            ));
        }
    }
    Ok(Some(serde_json::to_string(&normalized)?))
}

fn reasoning_policy(req: &mut Fields, platform: &str, cfg: &mut Value) -> Result<()> {
    use super::reasoning::{PLATFORM_ERROR, effort, rules, sanitize};
    let supported = matches!(platform, "openai");
    if let Some(raw) = take::<String>(req, "max_reasoning_effort")? {
        let cap = if raw.trim().is_empty() {
            ""
        } else if !supported {
            return Err(Error::Policy(
                "INVALID_MAX_REASONING_EFFORT",
                PLATFORM_ERROR,
            ));
        } else {
            effort(&raw).ok_or_else(|| Error::ReasoningPolicy(
                "INVALID_MAX_REASONING_EFFORT",
                format!("reasoning effort {raw:?} is not supported for platform {platform:?}; allowed values: minimal, low, medium, high, xhigh, max, ultra"),
            ))?
        };
        cfg["max_reasoning_effort"] = json!(cap);
    }
    if let Some(raw) = take::<String>(req, "max_reasoning_effort_over_limit")? {
        let action = match raw.trim().to_ascii_lowercase().as_str() {
            "" | "downgrade" => "downgrade",
            "deny" if supported => "deny",
            "deny" => {
                return Err(Error::Policy(
                    "INVALID_MAX_REASONING_EFFORT_OVER_LIMIT",
                    PLATFORM_ERROR,
                ));
            }
            _ => {
                return Err(Error::ReasoningPolicy(
                    "INVALID_MAX_REASONING_EFFORT_OVER_LIMIT",
                    format!(
                        "reasoning effort over-limit action {raw:?} is not supported; allowed values: downgrade, deny"
                    ),
                ));
            }
        };
        cfg["max_reasoning_effort_over_limit"] = json!(action);
    }
    if let Some(raw) = take::<Vec<Option<super::dto::Mapping>>>(req, "reasoning_effort_mappings")? {
        let items: Vec<_> = raw.into_iter().map(|rule| json!(rule)).collect();
        cfg["reasoning_effort_mappings"] = json!(
            rules(&items, supported)
                .map_err(|msg| Error::ReasoningPolicy("INVALID_REASONING_EFFORT_MAPPING", msg))?
        );
    }
    sanitize(platform, cfg);
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Stored {
    name: String,
    description: String,
    platform: String,
    status: String,
    subscription_type: String,
    is_exclusive: bool,
    rate_units: i64,
    config: String,
    admin_config: Option<String>,
}

pub(super) async fn apply(db: &mut SqliteConnection, id: &str, req: Fields) -> Result<Value> {
    let row=sqlx::query_as::<_,Stored>("SELECT name,description,platform,status,subscription_type,is_exclusive,rate_units,config,admin_config FROM managed_groups WHERE id=? AND deleted_at IS NULL").bind(id).fetch_optional(&mut *db).await?.ok_or(Error::GroupNotFound)?;
    // Validate the complete stored record before editing; retain unknown stored JSON keys.
    admin::by_id(db, id).await?;
    write(db, id, req, row, Mode::Update).await
}

enum Mode {
    Create,
    Update,
}

async fn write(
    db: &mut SqliteConnection,
    id: &str,
    mut req: Fields,
    mut row: Stored,
    mode: Mode,
) -> Result<Value> {
    let mut cfg: Value = serde_json::from_str(&row.config)?;
    let mut operator: Value =
        serde_json::from_str(row.admin_config.as_deref().ok_or(Error::Data)?)?;
    let mut sources =
        take::<Vec<Option<String>>>(&mut req, "copy_accounts_from_group_ids")?.unwrap_or_default();
    let i18n = translations(&mut req)?;
    let forwarding = forwarding_rules(&mut req)?;
    if !cfg.is_object() || !operator.is_object() {
        return Err(Error::Data);
    }
    if let Some(s) = take::<String>(&mut req, "name")?.filter(|s| !s.is_empty()) {
        if s.chars().count() > 100 {
            return Err(BAD);
        }
        row.name = s;
    }
    if let Some(s) = take(&mut req, "description")? {
        row.description = s;
    }
    if let Some(s) = take::<String>(&mut req, "status")?.filter(|s| !s.is_empty()) {
        if !matches!(s.as_str(), "active" | "inactive") {
            return Err(BAD);
        }
        row.status = s;
    }
    if let Some(platform) = take::<String>(&mut req, "platform")?.filter(|s| !s.is_empty()) {
        if platform != "openai" {
            return Err(Error::BadUpdate("Invalid group platform"));
        }
        row.platform = platform;
    }
    if let Some(s) = take::<String>(&mut req, "subscription_type")?.filter(|s| !s.is_empty()) {
        if !matches!(s.as_str(), "standard" | "subscription") {
            return Err(BAD);
        }
        row.subscription_type = s;
    }
    if let Some(v) = take(&mut req, "is_exclusive")? {
        row.is_exclusive = v;
    }
    if let Some(n) = take(&mut req, "rate_multiplier")? {
        row.rate_units = account_rate(&n).ok_or(BAD)?;
    }
    money::merge(&mut req, &mut cfg)?;
    money::profit(&mut req, &mut operator, &row.platform).map_err(|e| match (&mode, &e) {
        (Mode::Create, Error::UpdateService) => Error::BadUpdate("Invalid profit control ratios"),
        _ => e,
    })?;
    if let Some(prices) = req.remove("model_pricing").filter(|v| !v.is_null()) {
        operator["model_pricing"] = super::admin_config::normalize(prices, &row.platform)?;
    }
    if let Some(rpm) = take::<i32>(&mut req, "rpm_limit")? {
        if rpm < 0 {
            return Err(BAD);
        }
        cfg["rpm_limit"] = json!(rpm);
    }
    for key in [
        "long_context_pricing_enabled",
        "allow_image_generation",
        "image_count_billing",
        "image_rate_independent",
        "video_rate_independent",
        "claude_code_only",
        "require_oauth_only",
        "require_privacy_set",
    ] {
        if let Some(v) = take::<bool>(&mut req, key)? {
            cfg[key] = json!(v);
        }
    }
    if cfg["allow_image_generation"] != true || !matches!(row.platform.as_str(), "openai") {
        cfg["image_count_billing"] = json!(false);
    }
    for key in ["image_rate_multiplier", "video_rate_multiplier"] {
        if let Some(n) = take(&mut req, key)? {
            cfg[key] = json!(super::account_rate_number(account_rate(&n).ok_or(BAD)?));
        }
    }
    fallback::merge(
        db,
        id,
        &row,
        &mut req,
        &mut cfg,
        matches!(mode, Mode::Create),
    )
    .await?;
    dispatch_config::merge(&mut req, &row.platform, &mut cfg, &mut operator)?;
    reasoning_policy(&mut req, &row.platform, &mut cfg)?;
    if let Some(prices) = take::<super::dto::VideoPrices>(&mut req, "video_model_prices")? {
        if prices.is_empty() {
            cfg.as_object_mut()
                .ok_or(Error::Data)?
                .remove("video_model_prices");
        } else {
            cfg["video_model_prices"] = serde_json::to_value(prices)?;
        }
    }
    selection::merge(db, id, &row.platform, &mut req, &mut operator).await?;
    peak(&mut req, &mut cfg, &row.subscription_type).map_err(|e| match (&mode, &e) {
        (Mode::Create, Error::Policy(_, msg)) => Error::BadUpdate(msg),
        _ => e,
    })?;
    // The Go DTO still binds the retired level rates as numbers, but the
    // service does not write them. Unknown editor/response fields are ignored.
    if let Some(rates) =
        take::<BTreeMap<String, Option<serde_json::Number>>>(&mut req, "level_rate_multipliers")?
        && rates
            .values()
            .flatten()
            .any(|n| n.as_f64().is_none_or(|v| !v.is_finite()))
    {
        return Err(BAD);
    }
    let rules = take::<Vec<Value>>(&mut req, "dynamic_rate_rules")?;
    let edited_rules = rules.is_some();
    if let Some(rules) = rules {
        cfg["dynamic_rate_rules"] = discounts::normalize(rules)?;
    }
    // On create a missing source precedes a name conflict; validate in this same write transaction.
    let mut batch = if matches!(mode, Mode::Create) && !sources.is_empty() {
        Some(copy_accounts::validate(db, id, &row.platform, std::mem::take(&mut sources)).await?)
    } else {
        None
    };
    let statement = match &mode {
        Mode::Create => sqlx::query(
            "INSERT INTO groups(platform,i18n,model_forwarding,name,description,status,subscription_type,is_exclusive,rate_units,config,admin_config,id) VALUES(?,coalesce(?,'{}'),coalesce(?,'{}'),?,?,?,?,?,?,?,?,?)",
        ),
        Mode::Update => sqlx::query(
            "UPDATE groups SET platform=?,i18n=coalesce(?,i18n),model_forwarding=coalesce(?,model_forwarding),name=?,description=?,status=?,subscription_type=?,is_exclusive=?,rate_units=?,config=?,admin_config=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND deleted_at IS NULL",
        ),
    };
    let updated = statement
        .bind(&row.platform)
        .bind(i18n)
        .bind(forwarding)
        .bind(row.name)
        .bind(row.description)
        .bind(row.status)
        .bind(row.subscription_type)
        .bind(row.is_exclusive)
        .bind(row.rate_units)
        .bind(cfg.to_string())
        .bind(operator.to_string())
        .bind(id)
        .execute(&mut *db)
        .await;
    if let Err(sqlx::Error::Database(e)) = &updated
        && e.is_unique_violation()
    {
        return Err(Error::NameConflict);
    }
    updated?;
    if edited_rules {
        sqlx::query(
            "UPDATE groups SET dynamic_rules_edited=1 WHERE id=? AND dynamic_rules_edited=0",
        )
        .bind(id)
        .execute(&mut *db)
        .await?;
    }
    // Upstream returns the edited group's pre-copy counts. The next list/detail reloads them.
    let mut value = admin::by_id(db, id).await?;
    if !sources.is_empty() {
        batch = Some(copy_accounts::validate(db, id, &row.platform, sources).await?);
    }
    if let Some(batch) = batch {
        let inserted = copy_accounts::replace(
            db,
            id,
            &row.platform,
            cfg["require_oauth_only"] == true,
            batch,
        )
        .await?;
        if matches!(mode, Mode::Create) && inserted > 0 {
            value["account_count"] = json!(inserted);
        }
    }
    super::repo::record_change(db, id).await?;
    Ok(value)
}

fn minutes(s: &str) -> Option<u16> {
    let (h, m) = s.split_once(':')?;
    if !(1..=2).contains(&h.len())
        || m.len() != 2
        || !h.bytes().chain(m.bytes()).all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let h = h.parse::<u16>().ok()?;
    let m = m.parse::<u16>().ok()?;
    (h < 24 && m < 60).then_some(h * 60 + m)
}
fn peak(req: &mut Fields, cfg: &mut Value, kind: &str) -> Result<()> {
    for key in ["peak_start", "peak_end"] {
        if let Some(v) = take::<String>(req, key)? {
            cfg[key] = json!(v);
        }
    }
    if let Some(v) = take::<bool>(req, "peak_rate_enabled")? {
        cfg["peak_rate_enabled"] = json!(v);
    }
    if let Some(v) = take::<serde_json::Number>(req, "peak_rate_multiplier")? {
        cfg["peak_rate_multiplier"] = v.into();
    }
    if kind != "subscription" {
        cfg["peak_rate_enabled"] = json!(false);
        cfg["peak_start"] = json!("");
        cfg["peak_end"] = json!("");
        cfg["peak_rate_multiplier"] = json!(1);
        return Ok(());
    }
    let enabled = cfg["peak_rate_enabled"] == true;
    let start = cfg["peak_start"].as_str().and_then(minutes);
    let end = cfg["peak_end"].as_str().and_then(minutes);
    let rate = cfg.get("peak_rate_multiplier").and_then(Value::as_number);
    let n = rate
        .map(|n| super::fixed::units(n.as_str(), 4))
        .transpose()
        .map_err(|_| BAD)?
        .unwrap_or(10000);
    if enabled && (start.is_none() || end.is_none() || start >= end || n < 0) {
        return Err(Error::Policy(
            "INVALID_PEAK_RATE_CONFIG",
            "Invalid peak rate window or multiplier",
        ));
    }
    if n > 9_999_999_999 {
        return Err(BAD);
    }
    if start.is_none() {
        cfg["peak_start"] = json!("");
    }
    if end.is_none() {
        cfg["peak_end"] = json!("");
    }
    cfg["peak_rate_multiplier"] = json!(super::fixed::number(if n < 0 { 10000 } else { n }, 4));
    Ok(())
}
