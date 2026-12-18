use super::{
    AdminCredential, CleanupFilters, Error, Result, ScopedPermission, Store, Tz, ok, repo,
};
use crate::proxies;
use axum::{
    extract::{Json, State, rejection::JsonRejection},
    http::HeaderMap,
    response::Response,
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Input {
    start_date: Option<String>,
    end_date: Option<String>,
    user_id: Option<String>,
    api_key_id: Option<String>,
    account_id: Option<String>,
    group_id: Option<String>,
    model: Option<String>,
    request_type: Option<String>,
    stream: Option<bool>,
    billing_type: Option<i8>,
    timezone: Option<String>,
}

impl Input {
    fn filters(&mut self, zone: Tz) -> Result<CleanupFilters> {
        let zone = self
            .timezone
            .get_or_insert_with(String::new)
            .parse::<Tz>()
            .unwrap_or(zone);
        for field in [&mut self.start_date, &mut self.end_date] {
            let value = field.take().unwrap_or_default().trim().to_owned();
            if value.is_empty() {
                return Err(Error::Http(400, "", "start_date and end_date are required"));
            }
            *field = Some(value);
        }
        let date = |raw: &str, msg| {
            let date = NaiveDate::parse_from_str(raw, "%Y-%m-%d")
                .ok()
                .filter(|date| raw.len() == 10 && date.to_string() == raw)
                .ok_or(Error::Http(400, "", msg))?;
            DateTime::from_timestamp_micros(crate::usage_history::midnight(date, zone))
                .map(|utc| utc.with_timezone(&zone))
                .ok_or(Error::Storage)
        };
        let start = date(
            self.start_date.as_deref().unwrap_or_default(),
            "Invalid start_date format, use YYYY-MM-DD",
        )?;
        let end = date(
            self.end_date.as_deref().unwrap_or_default(),
            "Invalid end_date format, use YYYY-MM-DD",
        )? + Duration::hours(24)
            - Duration::nanoseconds(1);
        let kind = self.request_type.as_deref().map(|value| {
            ["unknown","sync","stream","ws_v2","cyber","live","test"].iter()
                .position(|kind| value.trim().eq_ignore_ascii_case(kind))
                .map(|index|index as i16)
                .ok_or(Error::Http(400,"","invalid request_type, allowed values: unknown, sync, stream, ws_v2, cyber, live, test"))
        }).transpose()?;
        let id = |value: &Option<String>| value.clone().filter(|v| !v.is_empty());
        Ok(CleanupFilters {
            start_time: start.fixed_offset(),
            end_time: end.fixed_offset(),
            user_id: id(&self.user_id),
            api_key_id: id(&self.api_key_id),
            account_id: id(&self.account_id),
            group_id: id(&self.group_id),
            model: self
                .model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            request_type: kind,
            stream: if kind.is_none() { self.stream } else { None },
            billing_type: self.billing_type.filter(|v| *v >= 0),
        })
    }
}

pub(super) async fn handle(
    State((store, zone)): State<(Store, Tz)>,
    headers: HeaderMap,
    credential: AdminCredential,
    body: std::result::Result<Json<Option<Input>>, JsonRejection>,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let (actor, scope, scoped) = match &credential {
        AdminCredential::Unrestricted(_) => {
            let id = credential
                .actor_on(&mut tx, ScopedPermission::FullAccess)
                .await?;
            let scope = format!("admin:{id}");
            (id, scope, false)
        }
        AdminCredential::Key(key) => {
            let (id, policy) = key.verified_policy(&mut tx).await?;
            ScopedPermission::FullAccess.authorize_policy(&policy)?;
            (id, key.receipt_scope(&policy)?, true)
        }
    };
    let mut input = body
        .map_err(|_| Error::Http(400, "", "Invalid request body"))?
        .0
        .unwrap_or_default();
    // Keep the native receipt representation used before importing Go confirmations.
    let native_payload = json!({"operator_id":actor,"body":input}).to_string();
    let filters = input.filters(zone)?;
    let key = proxies::create_key(&headers).map_err(Error::Receipt)?;
    if key.is_empty() && !store.8.idempotency.observe_only {
        return Err(Error::Http(
            400,
            "IDEMPOTENCY_KEY_REQUIRED",
            "idempotency key is required",
        ));
    }
    let receipt = if key.is_empty() {
        None
    } else {
        let (receipt, replay) = proxies::Receipt::prepare(
            &store,
            &mut tx,
            &scope,
            key,
            proxies::Creation::UsageCleanup { scoped },
            &native_payload,
        )
        .await
        .map_err(Error::Receipt)?;
        let replay = match replay {
            Some(data) => Some(data),
            None => {
                super::replay::lookup(&store, &mut tx, &actor, &scope, scoped, key, &input).await?
            }
        };
        if let Some(data) = replay {
            tx.commit().await?;
            let mut res = ok(data);
            res.headers_mut()
                .insert("x-idempotency-replayed", "true".parse().unwrap());
            return Ok(res);
        }
        Some(receipt)
    };
    let cfg = store.8.usage_cleanup;
    let delta = filters.end_time - filters.start_time;
    let result = if !cfg.enabled {
        Err(Error::Http(
            503,
            "USAGE_CLEANUP_DISABLED",
            "usage cleanup is disabled",
        ))
    } else if filters.missing_range() {
        Err(Error::Http(
            400,
            "USAGE_CLEANUP_MISSING_RANGE",
            "start_date and end_date are required",
        ))
    } else if delta < Duration::zero() {
        Err(Error::Http(
            400,
            "USAGE_CLEANUP_INVALID_RANGE",
            "end_date must be after start_date",
        ))
    } else if Duration::try_days(cfg.max_range_days).is_some_and(|max| delta > max) {
        Err(Error::CleanupRange(cfg.max_range_days))
    } else {
        repo::check_source(&mut tx).await?;
        Ok(repo::insert(
            &store,
            &mut tx,
            &actor,
            &filters,
            DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros(),
        )
        .await?)
    };
    if let Some(receipt) = receipt {
        receipt
            .finish(&store, &mut tx, result.as_ref().ok())
            .await
            .map_err(Error::Receipt)?;
    }
    tx.commit().await?;
    let task = result?;
    store.8.usage_cleanup_wake.notify_one();
    Ok(ok(task))
}
