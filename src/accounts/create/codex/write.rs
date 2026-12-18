use super::{Input, Request, identity::Identity};
use crate::{
    Store,
    accounts::{Result, bulk_groups, bulk_openai, crypto, dto, refresh, weekly},
};
use sqlx::SqliteConnection;

pub(super) async fn update(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
    request: &Request,
    mut input: Input,
) -> Result<(String, Identity, bool)> {
    let envelope: Vec<u8> =
        sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
            .bind(id)
            .fetch_one(&mut *db)
            .await?;
    let mut fields = crypto::open(&store.1, id, &envelope)?;
    let previous_flag = fields
        .extra
        .as_ref()
        .and_then(|m| m.get(bulk_openai::LONG_CONTEXT))
        .cloned();
    let has_refresh = |fields: &dto::Object| {
        fields
            .get("refresh_token")
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.trim().is_empty())
    };
    let preserve = !has_refresh(&input.credentials) && has_refresh(&fields.credentials);
    if !has_refresh(&input.credentials) && !preserve {
        fields.credentials.remove("refresh_token");
        fields.credentials.remove("client_id");
    }
    if !input.credentials.contains_key("id_token") {
        fields.credentials.remove("id_token");
    }
    fields.credentials.extend(input.credentials);
    input.credentials = fields.credentials;
    let mut incoming = input.extra.take().unwrap_or_default();
    dto::clear_imported_probe_state(&mut incoming);
    let mut extra = fields.extra.take().unwrap_or_default();
    // OAuth accounts may retain a historical billing observation. Imported JSON
    // may not supply managed probe/session state or re-enable API-key-only jobs.
    let previous_probe = extra.remove("upstream_billing_probe");
    extra.remove(crate::accounts::opencode::usage::AUTO);
    extra.remove(crate::accounts::opencode::usage::SNAPSHOT);
    extra.extend(incoming);
    input.extra = Some(extra);
    input.normalize_fields()?;
    fields.credentials = input.credentials;
    fields.extra = input.extra;
    if let Some(extra) = &mut fields.extra {
        if let Some(probe) = previous_probe.filter(|v| !v.is_null()) {
            extra.insert("upstream_billing_probe".into(), probe);
        }
        if extra.get(bulk_openai::LONG_CONTEXT) != previous_flag.as_ref() {
            bulk_openai::propagate(
                db,
                &store.1,
                id,
                extra[bulk_openai::LONG_CONTEXT].as_bool().unwrap_or(false),
            )
            .await?;
        }
    }
    if let Some(raw) = &input.proxy_id {
        crate::accounts::edit::set_proxy(db, store, id, Some(raw), "openai", "oauth", &mut fields)
            .await?;
    }
    if let Some(groups) = input.group_ids.as_ref().filter(|v| !v.is_empty()) {
        bulk_groups::validate(db, groups).await?;
        bulk_groups::replace_on(db, id, groups).await?;
    }
    sqlx::query("UPDATE upstream_account_data SET concurrency=coalesce(?,concurrency),priority=coalesce(?,priority),rate_units=coalesce(?,rate_units),
        load_factor=CASE WHEN ? IS NULL THEN load_factor WHEN ?>0 THEN ? ELSE NULL END,expires_at=coalesce(?,expires_at),auto_pause=coalesce(?,auto_pause) WHERE account_id=?")
        .bind(request.concurrency).bind(request.priority).bind(input.rate_multiplier.as_ref().and_then(crate::groups::account_rate))
        .bind(request.load_factor).bind(request.load_factor).bind(request.load_factor).bind(input.expires_at.filter(|_|!preserve)).bind(input.auto_pause_on_expired.filter(|_|!preserve)).bind(id).execute(&mut *db).await?;
    let stamp = refresh::persist(db, store, id, "openai", "oauth", &mut fields).await?;
    weekly::save(db, id, fields.extra.as_ref(), &stamp).await?;
    Ok((id.into(), Identity::stored(&fields.credentials), preserve))
}
