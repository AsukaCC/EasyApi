//! Capture one full, read-only PG snapshot. Install only in the unpublished disk copy.
use super::stage::{MAX_ROW, Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::{
    ConnectOptions, Connection, PgConnection, SqliteConnection,
    sqlite::{SqliteConnectOptions, SqliteJournalMode},
};
use std::{collections::BTreeMap, path::Path};
use zeroize::Zeroizing;
mod live;
mod rollups;

// Explicit column list, not a serialization of a provider account or admin usage DTO.
const FIELDS: &str = "id,user_id,api_key_id,account_id,request_id,model,requested_model,upstream_model,group_id,subscription_id,input_tokens,output_tokens,cache_creation_tokens,cache_read_tokens,cache_creation_5m_tokens,cache_creation_1h_tokens,cache_creation_30m_tokens,cache_creation_12h_tokens,input_cost,output_cost,cache_creation_cost,cache_read_cost,total_cost,actual_cost,coalesce(account_stats_cost,total_cost)*coalesce(account_rate_multiplier,1) AS account_billed_points,rate_multiplier,long_context_billing_applied,billing_type,request_type,stream,openai_ws_mode,native_compaction_v2,duration_ms,first_token_ms,image_count,image_size,image_input_size,image_output_size,image_input_tokens,image_input_cost,image_output_tokens,image_output_cost,image_size_source,image_size_breakdown,user_agent,ip_address,session_id,cache_ttl_overridden,billing_mode,service_tier,reasoning_effort,requested_reasoning_effort,inbound_endpoint,created_at";
#[derive(sqlx::FromRow, serde::Serialize)]
pub(super) struct Audit {
    pub(super) records: i64,
    first_us: Option<i64>,
    last_us: Option<i64>,
    tokens: String,
    base_e10: String,
    paid_e10: String,
    #[sqlx(flatten)]
    alpha_search: SearchAudit,
    #[sqlx(flatten)]
    grok_search: GrokSearchAudit,
    #[sqlx(flatten)]
    fingerprint: FingerprintAudit,
    #[sqlx(skip)]
    grok_voice: BTreeMap<String, VoiceAmounts>,
    #[sqlx(skip)]
    openai_live: live::Audit,
    #[sqlx(skip)]
    openai_live_groups: live::GroupAudit,
}

#[derive(sqlx::FromRow, serde::Serialize, PartialEq)]
struct SearchAudit {
    #[sqlx(rename = "search_records")]
    records: i64,
    #[sqlx(rename = "search_responses")]
    via_responses: i64,
    #[sqlx(rename = "search_base")]
    base_e10: String,
    #[sqlx(rename = "search_paid")]
    paid_e10: String,
}

#[derive(sqlx::FromRow, serde::Serialize, PartialEq)]
struct GrokSearchAudit {
    #[sqlx(rename = "grok_web")]
    web_records: i64,
    #[sqlx(rename = "grok_x")]
    x_records: i64,
    #[sqlx(rename = "grok_base")]
    base_e10: String,
    #[sqlx(rename = "grok_paid")]
    paid_e10: String,
}

#[derive(sqlx::FromRow, serde::Serialize, PartialEq)]
struct FingerprintAudit {
    #[sqlx(rename = "fingerprint_records")]
    records: i64,
    #[sqlx(rename = "fingerprint_free")]
    zero_cost_records: i64,
    #[sqlx(rename = "fingerprint_tokens")]
    tokens: String,
    #[sqlx(rename = "fingerprint_base")]
    base_e10: String,
    #[sqlx(rename = "fingerprint_paid")]
    paid_e10: String,
}

#[derive(serde::Serialize, PartialEq)]
struct VoiceAmounts {
    records: i64,
    base_e10: String,
    paid_e10: String,
}

const VOICE_AMOUNTS: &str = "SELECT regexp_replace(inbound_endpoint,'^/(v1/)?','') AS mode, count(*),
    trunc(sum(total_cost)*10000000000)::text,trunc(sum(actual_cost)*10000000000)::text
    FROM public.usage_logs WHERE inbound_endpoint IN ('/tts','/v1/tts','/stt','/v1/stt','/realtime','/v1/realtime')
    GROUP BY 1";

const AUDIT: &str = "SELECT count(*) records,
    (extract(epoch FROM min(created_at))*1000000)::bigint first_us,
    (extract(epoch FROM max(created_at))*1000000)::bigint last_us,
    coalesce(sum(input_tokens::bigint+output_tokens+cache_creation_tokens+cache_read_tokens),0)::text tokens,
    trunc(coalesce(sum(total_cost),0)*10000000000)::text base_e10,
    trunc(coalesce(sum(actual_cost),0)*10000000000)::text paid_e10,
    count(*) FILTER (WHERE fingerprint) fingerprint_records,
    count(*) FILTER (WHERE fingerprint AND actual_cost=0) fingerprint_free,
    coalesce(sum(input_tokens::bigint+output_tokens+cache_creation_tokens+cache_read_tokens) FILTER (WHERE fingerprint),0)::text fingerprint_tokens,
    trunc(coalesce(sum(total_cost) FILTER (WHERE fingerprint),0)*10000000000)::text fingerprint_base,
    trunc(coalesce(sum(actual_cost) FILTER (WHERE fingerprint),0)*10000000000)::text fingerprint_paid,
    count(*) FILTER (WHERE search) search_records,
    count(*) FILTER (WHERE search AND upstream_endpoint='/v1/responses') search_responses,
    trunc(coalesce(sum(total_cost) FILTER (WHERE search),0)*10000000000)::text search_base,
    trunc(coalesce(sum(actual_cost) FILTER (WHERE search),0)*10000000000)::text search_paid,
    count(*) FILTER (WHERE inbound_endpoint IN ('/v1/web_search','/web_search')) grok_web,
    count(*) FILTER (WHERE inbound_endpoint IN ('/v1/x_search','/x_search')) grok_x,
    trunc(coalesce(sum(total_cost) FILTER (WHERE grok_search),0)*10000000000)::text grok_base,
    trunc(coalesce(sum(actual_cost) FILTER (WHERE grok_search),0)*10000000000)::text grok_paid
    FROM (SELECT created_at,input_tokens,output_tokens,cache_creation_tokens,cache_read_tokens,
        total_cost,actual_cost,upstream_endpoint,inbound_endpoint,
        request_type=6 AND request_id LIKE 'fingerprint:%' AS fingerprint,
        inbound_endpoint IN ('/v1/web_search','/web_search','/v1/x_search','/x_search') AS grok_search,
        inbound_endpoint IN ('/v1/alpha/search','/alpha/search','/backend-api/codex/alpha/search') AS search
        FROM public.usage_logs) h";
#[cfg(test)]
pub(super) async fn empty_copy(path: &Path) -> Result<SqliteConnection> {
    Ok(empty_copy_with_store(path).await?.1)
}

#[cfg(test)]
pub(super) async fn empty_copy_with_store(
    path: &Path,
) -> Result<(easyapi::Store, SqliteConnection)> {
    // Exercise the same standalone file as the importer; no live WAL pool is attached.
    let (store, pool) =
        easyapi::Store::candidate_projection(&path.with_added_extension("session-key")).await?;
    sqlx::query("VACUUM INTO ?")
        .bind(path.to_str().context("invalid fixture path")?)
        .execute(&pool)
        .await?;
    pool.close().await;
    Ok((store, open_copy(path).await?))
}

pub(super) async fn open_copy(path: &Path) -> Result<SqliteConnection> {
    SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(false)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Delete)
            .pragma("trusted_schema", "off")
            .disable_statement_logging(),
    )
    .await
    .context("cannot open private candidate copy")
}

// Both history import and Live receipt recovery use the same definition of a
// video measurement, including historical schemas that predate these columns.
pub(super) async fn video_meter_sql(pg: &mut PgConnection) -> Result<&'static str> {
    let columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns WHERE table_schema='public' AND table_name='usage_logs'
         AND column_name IN ('video_count','video_resolution','video_duration_seconds')",
    ).fetch_one(pg).await.context("cannot inspect historical video measurements")?;
    match columns {
        0 => Ok("NULL"),
        3 => Ok("CASE WHEN u.video_count<>0 OR u.video_resolution IS NOT NULL OR u.video_duration_seconds IS NOT NULL
            THEN json_build_object('count',u.video_count,'resolution',u.video_resolution,'seconds',u.video_duration_seconds) END"),
        _ => anyhow::bail!("incomplete historical video measurement columns"),
    }
}

impl Stage {
    pub(super) async fn collect_history(&mut self, pg: &mut PgConnection) -> Result<()> {
        let shape: bool = sqlx::query_scalar("SELECT count(*)=3 FROM information_schema.columns WHERE table_schema='public' AND table_name='usage_logs' AND ((column_name='account_stats_cost' AND data_type='numeric' AND numeric_precision=20 AND numeric_scale=10) OR (column_name='account_rate_multiplier' AND data_type='numeric' AND numeric_precision=10 AND numeric_scale=4) OR (column_name='upstream_model_mismatch' AND data_type='boolean'))").fetch_one(&mut *pg).await.context("cannot inspect administrative usage types")?;
        ensure!(shape, "unsupported administrative usage accounting schema");
        let mut audit: Audit = sqlx::query_as(AUDIT)
            .fetch_one(&mut *pg)
            .await
            .context("cannot inventory historical usage")?;
        audit.openai_live = live::Audit::source(pg).await?;
        audit.openai_live_groups = live::GroupAudit::source(pg).await?;
        for (mode, records, base_e10, paid_e10) in
            sqlx::query_as::<_, (String, i64, String, String)>(VOICE_AMOUNTS)
                .fetch_all(&mut *pg)
                .await
                .context("cannot inventory historical voice amounts")?
        {
            audit.grok_voice.insert(
                mode,
                VoiceAmounts {
                    records,
                    base_e10,
                    paid_e10,
                },
            );
        }
        // Explicit projection: never materialize an account's credentials or a raw request.
        let admin = "json_build_object('upstream_response_model',upstream_response_model,
            'upstream_model_mismatch',upstream_model_mismatch,'upstream_endpoint',upstream_endpoint,
            'upstream_request_id',upstream_request_id,'channel_id',channel_id,'model_mapping_chain',model_mapping_chain,
            'billing_tier',billing_tier,'account_rate_multiplier',account_rate_multiplier,'account_stats_cost',account_stats_cost,
            'account',(SELECT json_build_object('id',a.id,'name',a.name) FROM public.accounts a WHERE a.id=u.account_id AND a.deleted_at IS NULL))";
        let video = video_meter_sql(pg).await?;
        let open = format!(
            "DECLARE history_rows NO SCROLL CURSOR FOR SELECT CASE WHEN octet_length(row_to_json(r)::text)<={MAX_ROW} THEN row_to_json(r)::text END FROM (SELECT {FIELDS}, {video} AS video_meter, {admin} AS admin_fields, coalesce((SELECT a.platform FROM public.accounts a WHERE a.id=u.account_id),'') AS source_account_platform, NOT coalesce(actual_cost>0 OR request_type<>6 OR request_id NOT LIKE 'fingerprint:%', false) AS hide_old_test FROM public.usage_logs u) r"
        );
        sqlx::query(&open)
            .execute(&mut *pg)
            .await
            .context("cannot open historical usage cursor")?;
        let mut n = 0;
        loop {
            let batch: Vec<Option<String>> =
                sqlx::query_scalar("FETCH FORWARD 32 FROM history_rows")
                    .fetch_all(&mut *pg)
                    .await
                    .context("cannot read historical usage")?;
            if batch.is_empty() {
                break;
            }
            for raw in batch {
                let row =
                    Zeroizing::new(raw.context("historical usage record exceeds size bound")?);
                self.write_frame(&format!("usage:{n}"), row.as_bytes())?;
                n += 1;
            }
        }
        sqlx::query("CLOSE history_rows")
            .execute(&mut *pg)
            .await
            .context("cannot close historical usage cursor")?;
        ensure!(
            audit.records == n,
            "historical usage snapshot count mismatch"
        );
        self.history = Some(audit);
        self.collect_group_rollups(pg).await?;
        Ok(())
    }
    pub(super) async fn install_history(&mut self, path: &Path) -> Result<Audit> {
        let expected = self
            .history
            .take()
            .context("missing historical usage snapshot")?;
        let mut db = open_copy(path).await?;
        let mut tx = db
            .begin()
            .await
            .context("cannot begin archive installation")?;
        for n in 0..expected.records {
            let data = self.read_frame(&format!("usage:{n}"))?;
            let mut v: Value =
                serde_json::from_slice(&data).context("invalid usage snapshot row")?;
            let row = v
                .as_object_mut()
                .context("invalid historical usage fields")?;
            let mut admin = row
                .remove("admin_fields")
                .context("missing administrative usage snapshot")?;
            admin
                .as_object_mut()
                .context("invalid administrative usage snapshot")?
                .retain(|k, v| k == "account_rate_multiplier" || !v.is_null());
            let video_meter = row
                .remove("video_meter")
                .filter(|v| !v.is_null())
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?;
            let raw_model = row.remove("model").context("missing model")?;
            let account_platform = row
                .remove("source_account_platform")
                .context("missing historical account projection")?;
            let original = row
                .remove("requested_model")
                .context("missing requested model column")?;
            let upstream = row
                .remove("upstream_model")
                .context("missing upstream model column")?;
            let hide_old = row
                .remove("hide_old_test")
                .and_then(|v| v.as_bool())
                .context("missing list visibility flag")?;
            let us = chrono::DateTime::parse_from_rfc3339(
                row["created_at"]
                    .as_str()
                    .context("missing usage timestamp")?,
            )
            .context("invalid usage timestamp")?
            .timestamp_micros();
            let key = row["api_key_id"].as_str().map(str::to_owned);
            for field in [
                "input_tokens",
                "output_tokens",
                "cache_creation_tokens",
                "cache_read_tokens",
            ] {
                ensure!(
                    row[field].as_i64().is_some_and(|n| n >= 0),
                    "invalid historical usage token count"
                );
            }
            // The baseline exposes only a nonempty map of integer counts, never arbitrary source JSON.
            let breakdown = &mut row["image_size_breakdown"];
            if !breakdown.as_object().is_some_and(|m| {
                !m.is_empty() && m.values().all(|v| v.is_null() || v.as_i64().is_some())
            }) {
                *breakdown = Value::Null;
            } else if let Some(m) = breakdown.as_object_mut() {
                for v in m.values_mut().filter(|v| v.is_null()) {
                    *v = json!(0);
                }
            }
            row.insert("api_key_id".into(), json!(key.as_deref().unwrap_or("")));
            let raw_kind = row["request_type"]
                .as_i64()
                .context("missing usage request type")?;
            let stream = row["stream"].as_bool().context("missing stream flag")?;
            let ws = row["openai_ws_mode"]
                .as_bool()
                .context("missing websocket flag")?;
            let kind = match raw_kind {
                0 => {
                    if ws {
                        3
                    } else if stream {
                        2
                    } else {
                        1
                    }
                }
                1..=6 => raw_kind,
                _ => anyhow::bail!("unsupported source request type"),
            };
            row.insert(
                "request_type".into(),
                json!(
                    [
                        "unknown", "sync", "stream", "ws_v2", "cyber", "live", "test"
                    ][kind as usize]
                ),
            );
            if kind <= 3 {
                row.insert("stream".into(), json!(kind != 1));
                row.insert("openai_ws_mode".into(), json!(kind == 3));
            }
            row.insert(
                "model".into(),
                json!(
                    original
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                        .or(raw_model.as_str())
                        .context("missing historical model")?
                ),
            );
            if row["request_id"].is_null() {
                row.insert("request_id".into(), json!(""));
            }
            row.insert("media_type".into(), Value::Null);
            for k in [
                "ip_address",
                "session_id",
                "service_tier",
                "reasoning_effort",
                "requested_reasoning_effort",
                "inbound_endpoint",
                "billing_mode",
            ] {
                if row[k].is_null() {
                    row.remove(k);
                }
            }
            let doc = serde_json::to_string(&v).context("cannot encode historical usage DTO")?;
            let admin = serde_json::to_string(&admin)?;
            let raw_request = v["request_id"]
                .as_str()
                .context("invalid usage request ID")?;
            let raw_name = raw_model.as_str().context("invalid usage model")?;
            let request_label = self.history_request_id("request_id", raw_request);
            let model_label = self.history_model(raw_name);
            let request_label = (request_label != raw_request).then_some(request_label);
            let model_label =
                (!raw_name.is_empty() && model_label != raw_name).then_some(model_label);
            let (saved,stored_request,stored_model,stored_video):(String,Option<String>,Option<String>,Option<String>)=sqlx::query_as("INSERT INTO legacy_usage_history(id,user_id,key_id,group_id,measured_us,raw_model,original_requested_model,upstream_model,raw_kind,raw_stream,hide_old_test,doc,admin_doc,source_account_platform,ops_request_label,ops_model_label,video_meter) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) RETURNING admin_doc,ops_request_label,ops_model_label,video_meter")
                .bind(v["id"].as_str()).bind(v["user_id"].as_str()).bind(key).bind(v["group_id"].as_str()).bind(us).bind(raw_model.as_str()).bind(original.as_str()).bind(upstream.as_str()).bind(raw_kind).bind(stream).bind(hide_old).bind(doc).bind(&admin).bind(account_platform.as_str().context("invalid historical account platform")?).bind(&request_label).bind(&model_label).bind(&video_meter).fetch_one(&mut *tx).await.context("cannot install historical usage row")?;
            ensure!(
                stored_request == request_label && stored_model == model_label,
                "historical request labels mismatch"
            );
            ensure!(
                stored_video == video_meter,
                "historical video measurements mismatch"
            );
            ensure!(saved == admin, "administrative usage snapshot mismatch");
        }
        let wrong:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_usage_history h JOIN personal_keys k ON k.id=h.key_id WHERE k.user_id<>h.user_id)").fetch_one(&mut *tx).await.context("cannot verify usage ownership")?;
        ensure!(!wrong, "historical usage key owner mismatch");
        let bounds: (i64, Option<i64>, Option<i64>) = sqlx::query_as(
            "SELECT count(*),min(measured_us),max(measured_us) FROM legacy_usage_history",
        )
        .fetch_one(&mut *tx)
        .await
        .context("cannot verify usage range")?;
        ensure!(
            bounds == (expected.records, expected.first_us, expected.last_us),
            "installed historical usage range or count mismatch"
        );
        let mut voice_totals = BTreeMap::<&str, (i64, i128, i128)>::new();
        let mut sums = [0_i128; 3];
        let (mut search_records, mut via_responses) = (0_i64, 0_i64);
        let (mut search_base, mut search_paid) = (0_i128, 0_i128);
        let (mut grok_web, mut grok_x) = (0_i64, 0_i64);
        let (mut grok_base, mut grok_paid) = (0_i128, 0_i128);
        let (mut probe_records, mut free_probes) = (0_i64, 0_i64);
        let mut probe_sums = [0_i128; 3];
        let mut rows = sqlx::query_as::<_, (i64, String, String, Option<String>,Option<String>,Option<bool>)>(
            "SELECT input_tokens+output_tokens+cache_create+cache_read,base_cost,actual_cost,
                CASE WHEN doc->>'inbound_endpoint' IN ('/v1/alpha/search','/alpha/search','/backend-api/codex/alpha/search')
                     THEN coalesce(admin_doc->>'upstream_endpoint','') END,doc->>'inbound_endpoint',
                CASE WHEN raw_kind=6 AND (doc->>'request_id') GLOB 'fingerprint:*' THEN hide_old_test END
             FROM legacy_usage_history"
        ).fetch(&mut *tx);
        while let Some((t, b, p, search_upstream, inbound, fingerprint_hidden_when_old)) = rows
            .try_next()
            .await
            .context("cannot verify installed usage totals")?
        {
            let base = easyapi::usage_cost_e10(&b).context("invalid source base cost")?;
            let paid = easyapi::usage_cost_e10(&p).context("invalid source actual cost")?;
            if let Some(hidden_when_old) = fingerprint_hidden_when_old {
                ensure!(
                    hidden_when_old == (paid == 0),
                    "historical fingerprint visibility mismatch"
                );
                probe_records += 1;
                free_probes += i64::from(hidden_when_old);
                for (sum, part) in probe_sums.iter_mut().zip([i128::from(t), base, paid]) {
                    *sum = sum
                        .checked_add(part)
                        .context("historical fingerprint totals exceed range")?;
                }
            }
            if let Some(endpoint) = search_upstream {
                search_records += 1;
                via_responses += i64::from(endpoint == "/v1/responses");
                search_base = search_base
                    .checked_add(base)
                    .context("search base total exceeds range")?;
                search_paid = search_paid
                    .checked_add(paid)
                    .context("search paid total exceeds range")?;
            }
            let voice = match inbound.as_deref() {
                Some("/tts" | "/v1/tts") => Some("tts"),
                Some("/stt" | "/v1/stt") => Some("stt"),
                Some("/realtime" | "/v1/realtime") => Some("realtime"),
                _ => None,
            };
            if let Some(mode) = voice {
                let (count, base_sum, paid_sum) = voice_totals.entry(mode).or_default();
                *count += 1;
                *base_sum = base_sum
                    .checked_add(base)
                    .context("voice base total exceeds range")?;
                *paid_sum = paid_sum
                    .checked_add(paid)
                    .context("voice paid total exceeds range")?;
            }
            let counter = match inbound.as_deref() {
                Some("/web_search" | "/v1/web_search") => Some(&mut grok_web),
                Some("/x_search" | "/v1/x_search") => Some(&mut grok_x),
                _ => None,
            };
            if let Some(counter) = counter {
                *counter += 1;
                grok_base = grok_base
                    .checked_add(base)
                    .context("Grok search base total exceeds range")?;
                grok_paid = grok_paid
                    .checked_add(paid)
                    .context("Grok search paid total exceeds range")?;
            }
            for (sum, part) in sums.iter_mut().zip([i128::from(t), base, paid]) {
                *sum = sum
                    .checked_add(part)
                    .context("historical usage totals exceed range")?;
            }
        }
        drop(rows);
        let [tokens, base_e10, paid_e10] = probe_sums.map(|n| n.to_string());
        let fingerprint = FingerprintAudit {
            records: probe_records,
            zero_cost_records: free_probes,
            tokens,
            base_e10,
            paid_e10,
        };
        ensure!(
            fingerprint == expected.fingerprint,
            "historical fingerprint usage mismatch"
        );
        let voice = voice_totals
            .into_iter()
            .map(|(mode, (records, base, paid))| {
                (
                    mode.to_owned(),
                    VoiceAmounts {
                        records,
                        base_e10: base.to_string(),
                        paid_e10: paid.to_string(),
                    },
                )
            })
            .collect::<BTreeMap<_, _>>();
        ensure!(
            voice == expected.grok_voice,
            "historical voice usage by mode mismatch"
        );
        let search = SearchAudit {
            records: search_records,
            via_responses,
            base_e10: search_base.to_string(),
            paid_e10: search_paid.to_string(),
        };
        ensure!(
            search == expected.alpha_search,
            "historical alpha search usage mismatch"
        );
        let grok_search = GrokSearchAudit {
            web_records: grok_web,
            x_records: grok_x,
            base_e10: grok_base.to_string(),
            paid_e10: grok_paid.to_string(),
        };
        ensure!(
            grok_search == expected.grok_search,
            "historical Grok search usage mismatch"
        );
        ensure!(
            sums.map(|n| n.to_string())
                == [
                    expected.tokens.clone(),
                    expected.base_e10.clone(),
                    expected.paid_e10.clone()
                ],
            "historical usage amount or token totals mismatch"
        );
        sqlx::query("INSERT INTO legacy_usage_manifest VALUES(1,?,?,?,?,?,?,?)")
            .bind(&self.source)
            .bind(expected.records)
            .bind(expected.first_us)
            .bind(expected.last_us)
            .bind(&expected.tokens)
            .bind(&expected.base_e10)
            .bind(&expected.paid_e10)
            .execute(&mut *tx)
            .await
            .context("cannot seal historical usage")?;
        let rows: i64 = sqlx::query_scalar("SELECT count(admin_doc) FROM legacy_usage_history")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(
            rows == expected.records,
            "incomplete administrative usage snapshot"
        );
        sqlx::query("INSERT INTO ops_usage_drilldown_manifest VALUES(1,?,?)")
            .bind(&self.source)
            .bind(expected.records)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO legacy_admin_usage_manifest VALUES(1,?,?)")
            .bind(&self.source)
            .bind(rows)
            .execute(&mut *tx)
            .await?;
        ensure!(
            live::Audit::installed(&mut tx).await? == expected.openai_live,
            "historical Live session ownership, duration or charges differ"
        );
        ensure!(
            live::GroupAudit::installed(&mut tx).await? == expected.openai_live_groups,
            "Live group switches, availability or per-minute prices differ"
        );
        self.install_group_rollups(&mut tx).await?;
        tx.commit()
            .await
            .context("cannot finalize historical usage")?;
        db.close()
            .await
            .context("cannot close historical usage copy")?;
        Ok(expected)
    }
}
