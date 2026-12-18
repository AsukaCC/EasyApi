//! Scheduling-only rolling token limit for explicitly free Grok OAuth accounts.
use super::PrivateFields;
use crate::gemini_config::FreeQuota;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

pub(in crate::accounts) fn explicit(fields: &PrivateFields) -> bool {
    std::iter::once(&fields.credentials)
        .chain(fields.extra.as_ref())
        .any(|map| {
            ["subscription_tier", "plan_type"].iter().any(|key| {
                map.get(*key)
                    .and_then(|v| v.as_str())
                    .is_some_and(|v| v.trim().eq_ignore_ascii_case("free"))
            })
        })
}

#[derive(Default)]
pub(crate) struct Cache(Mutex<State>);

#[derive(Default)]
struct State {
    samples: HashMap<String, Sample>,
    queue: VecDeque<String>,
    running: bool,
    swept: Option<Instant>,
}

enum Sample {
    Loading,
    Read { at: Instant, tokens: Option<i64> },
}

impl Sample {
    // Misses, failures and expired samples admit this request. A zero TTL
    // preserves a completed read until restart, as in the pinned scheduler.
    fn blocked(&self, policy: FreeQuota, now: Instant) -> Option<bool> {
        match self {
            Self::Loading => Some(false),
            Self::Read { at, tokens }
                if policy.ttl.is_zero() || now.duration_since(*at) < policy.ttl =>
            {
                Some(tokens.is_some_and(|n| n >= policy.threshold))
            }
            _ => None,
        }
    }
}

impl Cache {
    pub(in crate::accounts) fn blocked(
        &self,
        id: &str,
        policy: FreeQuota,
        missing: &mut Vec<String>,
    ) -> bool {
        let state = self.0.lock().expect("Grok usage cache poisoned");
        if let Some(decision) = state
            .samples
            .get(id)
            .and_then(|s| s.blocked(policy, Instant::now()))
        {
            return decision;
        }
        missing.push(id.to_owned());
        false
    }

    pub(in crate::accounts) fn refresh(
        self: &Arc<Self>,
        pool: &sqlx::SqlitePool,
        policy: FreeQuota,
        missing: Vec<String>,
    ) {
        if missing.is_empty() {
            return;
        }
        let mut state = self.0.lock().expect("Grok usage cache poisoned");
        let now = Instant::now();
        for id in missing {
            if state
                .samples
                .get(&id)
                .and_then(|s| s.blocked(policy, now))
                .is_none()
            {
                state.samples.insert(id.clone(), Sample::Loading);
                state.queue.push_back(id);
            }
        }
        if !state.running && !state.queue.is_empty() {
            state.running = true;
            tokio::spawn(self.clone().run(pool.clone(), policy));
        }
    }

    async fn run(self: Arc<Self>, pool: sqlx::SqlitePool, policy: FreeQuota) {
        loop {
            let ids = {
                let mut state = self.0.lock().expect("Grok usage cache poisoned");
                let count = state.queue.len().min(128);
                if count == 0 {
                    state.running = false;
                    return;
                }
                state.queue.drain(..count).collect::<Vec<_>>()
            };
            let now = chrono::DateTime::<chrono::Utc>::from(SystemTime::now());
            let since = now.timestamp_micros().saturating_sub(policy.window_us);
            let counts = crate::usage_history::account_window_tokens(&pool, &ids, since).await;
            let mut state = self.0.lock().expect("Grok usage cache poisoned");
            let at = Instant::now();
            for id in ids {
                let tokens = counts.as_ref().map(|m| m.get(&id).copied().unwrap_or(0));
                state.samples.insert(id, Sample::Read { at, tokens });
            }
            if !policy.ttl.is_zero()
                && state
                    .swept
                    .is_none_or(|last| at.duration_since(last) >= Duration::from_secs(300))
            {
                let keep = policy.ttl.saturating_mul(20).max(Duration::from_secs(300));
                state.samples.retain(|_, s| !matches!(s, Sample::Read { at: read, .. } if at.duration_since(*read) > keep));
                state.swept = Some(at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Store,
        accounts::{crypto, openai_ws, scheduling_pool::Pool},
    };
    use serde_json::json;

    #[test]
    fn gate_requires_an_explicit_plan_and_a_fresh_successful_read() {
        for (credentials, extra, expected) in [
            (json!({}), json!({"plan_type":" Free "}), true),
            (json!({"subscription_tier":"FREE"}), json!({}), true),
            (
                json!({"plan_type":"basic"}),
                json!({"grok_usage_snapshot":{"subscription_tier":"Free"}}),
                false,
            ),
        ] {
            let fields =
                serde_json::from_value(json!({"credentials":credentials,"extra":extra})).unwrap();
            assert_eq!(explicit(&fields), expected);
        }
        let at = Instant::now();
        let policy = FreeQuota::default();
        let next = at + policy.ttl;
        let high = Sample::Read {
            at,
            tokens: Some(475_000),
        };
        assert_eq!(high.blocked(policy, at), Some(true));
        assert_eq!(high.blocked(policy, next), None);
        assert_eq!(
            high.blocked(
                FreeQuota {
                    ttl: Duration::ZERO,
                    ..policy
                },
                next
            ),
            Some(true)
        );
        assert_eq!(
            Sample::Read { at, tokens: None }.blocked(policy, at),
            Some(false)
        );
    }

    async fn pick(store: &Store) -> Option<String> {
        let channel = Default::default();
        let target = openai_ws::Target {
            platform: "grok",
            model: "grok-4.5",
            standalone: Some(openai_ws::Standalone::GrokSearch),
            oauth_only: false,
            require_privacy: false,
            image: None,
            count_tokens: false,
            profit_gate: None,
            chat: false,
            responses_bridge: false,
            messages_ingress: false,
            scheduling: None,
            held_slot: None,
            session_preference: None,
            connected_account: None,
            owner_alias: None,
            http_selection_model: Some("grok-4.5"),
            messages_default_model: None,
            channel_billing_model: None,
            require_forwarding: false,
            use_result_price: false,
            channel: &channel,
            priced_model: None,
            group_forwarded: false,
            compact: false,
        };
        let mut db = store.0.acquire().await.unwrap();
        openai_ws::select(
            &mut db,
            store,
            &Pool::group(None),
            target,
            openai_ws::Transport::Http(None, &[]),
            &Default::default(),
        )
        .await
        .unwrap()
        .0
        .map(|row| row.id)
    }

    async fn refreshed(store: &Store) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while store.2.grok_free_quota.0.lock().unwrap().running {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn search_selection_reads_imported_usage_and_recovers_after_it_leaves_the_window() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("quota.sqlite")).await.unwrap();
        Arc::get_mut(&mut store.8).unwrap().url_allowlist =
            serde_yaml_ng::from_str("upstream_hosts: ['api.x.ai']").unwrap();
        for (id, priority, kind) in [("free", 1, "oauth"), ("api", 2, "apikey")] {
            let credentials = if kind == "oauth" {
                json!({"plan_type": "free", "access_token": "fixture-free",
                       "refresh_token": "fixture-refresh", "expires_at": "2099-01-01T00:00:00Z"})
            } else {
                json!({"plan_type": "free", "api_key": "fixture-api",
                       "base_url": "https://api.x.ai/v1"})
            };
            let fields: PrivateFields =
                serde_json::from_value(json!({"credentials": credentials})).unwrap();
            sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?1,?1,'grok',?2)")
                .bind(id).bind(kind).execute(&store.0).await.unwrap();
            sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,status)
                VALUES(?1,?2,zeroblob(32),?1,0,1,?3,10000,1,'active')")
                .bind(id).bind(crypto::seal(&store.1,id,&fields).ok().unwrap()).bind(priority).execute(&store.0).await.unwrap();
        }
        sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('owner','free@example.test','fixture','user');
            INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
            INSERT INTO legacy_usage_manifest VALUES(1,'fixture',1,1,1,'475000','0','0');
            INSERT INTO legacy_admin_usage_manifest VALUES(1,'fixture',1);
            INSERT INTO account_import_origins VALUES('fixture','source-free','free',zeroblob(32),'{}');
            INSERT INTO legacy_usage_history(id,user_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc,admin_doc)
            VALUES('receipt','owner',unixepoch()*1000000,'grok-4.5',1,0,0,
            '{\"account_id\":\"source-free\",\"input_tokens\":470000,\"output_tokens\":3000,\"cache_creation_tokens\":1000,\"cache_read_tokens\":1000}','{}');")
            .execute(&store.0).await.unwrap();
        // The scheduler never selects archived accounts. Exercise historical
        // accounting independently so we still check expiry and manifest drift.
        let sample = || {
            let cache = &store.2.grok_free_quota;
            let mut missing = Vec::new();
            let blocked = cache.blocked("free", store.8.grok_free_quota, &mut missing);
            cache.refresh(&store.0, store.8.grok_free_quota, missing);
            blocked
        };
        assert!(pick(&store).await.is_none());
        assert!(!sample());
        refreshed(&store).await;
        assert!(pick(&store).await.is_none());
        assert!(sample());
        sqlx::query("UPDATE legacy_usage_history SET measured_us=1 WHERE id='receipt'")
            .execute(&store.0)
            .await
            .unwrap();
        {
            let mut state = store.2.grok_free_quota.0.lock().unwrap();
            let Some(Sample::Read { at, .. }) = state.samples.get_mut("free") else {
                panic!("missing sample")
            };
            *at -= store.8.grok_free_quota.ttl;
        }
        assert!(pick(&store).await.is_none());
        assert!(!sample());
        refreshed(&store).await;
        assert!(pick(&store).await.is_none());
        assert!(!sample());
        assert!(matches!(
            store
                .2
                .grok_free_quota
                .0
                .lock()
                .unwrap()
                .samples
                .get("free"),
            Some(Sample::Read {
                tokens: Some(0),
                ..
            })
        ));

        // Changing the archive manifest makes the account statistics incomplete.
        // An incomplete read must not be persisted as a measured zero.
        sqlx::query("UPDATE legacy_admin_usage_manifest SET source_id='other'")
            .execute(&store.0)
            .await
            .unwrap();
        store.2.grok_free_quota.0.lock().unwrap().samples.clear();
        assert!(pick(&store).await.is_none());
        assert!(!sample());
        refreshed(&store).await;
        assert!(matches!(
            store
                .2
                .grok_free_quota
                .0
                .lock()
                .unwrap()
                .samples
                .get("free"),
            Some(Sample::Read { tokens: None, .. })
        ));
        assert!(pick(&store).await.is_none());
        assert!(!sample());
    }
}
