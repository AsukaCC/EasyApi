use super::{
    super::jobs::now_us,
    config::Config,
    output::{Level, Output},
};
use crate::Store;
use serde_json::{Value, json};
use sqlx::QueryBuilder;
use std::sync::{
    OnceLock,
    atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
};
use std::time::Duration;
use tokio::{
    sync::{mpsc, oneshot},
    time::{Instant, MissedTickBehavior},
};

const CAPACITY: usize = 5000;
const BATCH: usize = 200;
struct Event {
    created_us: i64,
    level: Level,
    extra: Value,
    component: &'static str,
    message: &'static str,
}

#[derive(Default)]
pub(crate) struct Sink {
    pub(super) updates: tokio::sync::Mutex<()>,
    pub(super) output: std::sync::Mutex<Output>,
    sender: OnceLock<mpsc::Sender<Event>>,
    dropped: AtomicU64,
    failed: AtomicU64,
    written: AtomicU64,
    delay_ns: AtomicU64,
    last_failed: AtomicBool,
}

impl Sink {
    pub(crate) fn profit_activity(&self, fields: Value) {
        self.emit(
            Level::Info,
            "gateway.profit_control",
            "profit_control_activity",
            fields,
            false,
        );
    }
    pub(crate) fn profit_refresh_failure(&self, group: &str, platform: &str, account: &str) {
        self.emit(
            Level::Warn,
            "gateway.profit_control",
            "profit_control_account_refresh_failed",
            json!({"group_id":group,"platform":platform,"account_id":account}),
            false,
        );
    }
    pub(super) fn configure(&self, cfg: &Config) {
        self.output
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .configure(cfg);
    }
    #[track_caller]
    pub(super) fn emit(
        &self,
        level: Level,
        component: &'static str,
        message: &'static str,
        extra: Value,
        skip_index: bool,
    ) {
        let Some(dest) = self
            .output
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .destinations(level, message, component == "http.access", skip_index)
        else {
            return;
        };
        let time = now_us();
        let mut line = json!({"time":chrono::DateTime::from_timestamp_micros(time),"level":level.name(),"component":component,"message":message});
        if let Some(fields) = extra.as_object() {
            line.as_object_mut().unwrap().extend(fields.clone());
        }
        if dest.caller {
            let caller = std::panic::Location::caller();
            line["caller"] = json!(format!("{}:{}", caller.file(), caller.line()));
        }
        if dest.stack {
            line["stacktrace"] = json!(std::backtrace::Backtrace::force_capture().to_string());
        }
        // A closed stdout/stderr must not panic inside the HTTP body destructor.
        use std::io::Write;
        if level >= Level::Warn {
            let _ = writeln!(std::io::stderr().lock(), "{line}");
        } else {
            let _ = writeln!(std::io::stdout().lock(), "{line}");
        }
        if dest.index
            && let Some(tx) = self.sender.get()
        {
            let event = Event {
                created_us: time,
                level,
                component,
                message,
                extra,
            };
            if matches!(tx.try_send(event), Err(mpsc::error::TrySendError::Full(_))) {
                self.dropped.fetch_add(1, Relaxed);
            }
        }
    }
    pub(super) fn emit_config_change(&self, extra: Value, failed: bool) {
        let (level, message) = if failed {
            (Level::Warn, "runtime log config change failed")
        } else {
            (Level::Info, "runtime log config changed")
        };
        self.emit(level, "audit.log_config_change", message, extra, false);
    }
    pub(super) fn health(&self) -> Value {
        let (capacity, depth) = self.sender.get().map_or((0, 0), |s| {
            (s.max_capacity(), s.max_capacity() - s.capacity())
        });
        let written = self.written.load(Relaxed);
        let delay = self
            .delay_ns
            .load(Relaxed)
            .checked_div(written)
            .unwrap_or(0)
            / 1_000_000;
        let last = if self.last_failed.load(Relaxed) {
            "system log batch write failed"
        } else {
            ""
        };
        json!({"queue_depth":depth,"queue_capacity":capacity,"dropped_count":self.dropped.load(Relaxed),
              "write_failed_count":self.failed.load(Relaxed),"written_count":written,"avg_write_delay_ms":delay,"last_error":last})
    }
}

impl Store {
    /// Fixed component and message keep request and provider payloads out of deferred diagnostics.
    #[track_caller]
    pub fn log_warning(&self, component: &'static str, message: &'static str) {
        self.2
            .system_logs
            .emit(Level::Warn, component, message, json!({}), false);
    }
    #[track_caller]
    pub(crate) fn log_error(&self, component: &'static str, message: &'static str) {
        self.2
            .system_logs
            .emit(Level::Error, component, message, json!({}), false);
    }
    pub(crate) fn log_openai_selection(&self, id: &str, decision: serde_json::Value) {
        self.2.system_logs.emit(
            Level::Info,
            "gateway.openai",
            "account_selected",
            json!({"account_id":id,"decision":decision}),
            false,
        );
    }
    pub(crate) fn log_missing_usage_price(&self, platform: &str, account: &str, receipt: &str) {
        self.2.system_logs.emit(
            Level::Warn,
            "service.openai_gateway",
            "openai_usage.pricing_missing_record_zero_cost",
            json!({"platform":platform,"account_id":account,"request_id":receipt}),
            false,
        );
    }
    pub(crate) fn log_responses_probe(&self, id: &str, status: u16, supported: bool) {
        let (level, message) = if supported {
            (Level::Info, "probe_done")
        } else {
            (Level::Warn, "openai_responses_probe_marked_unsupported")
        };
        self.2.system_logs.emit(
            level,
            "service.openai_probe",
            message,
            json!({"account_id": id, "upstream_status": status, "supported": supported}),
            false,
        );
    }
    pub(crate) fn log_grok_token_rotation(&self, id: &str, refreshed: bool) {
        let (level, message) = if refreshed {
            (Level::Info, "token_refresh.account_refreshed")
        } else {
            (Level::Warn, "token_refresh.account_refresh_failed")
        };
        self.2.system_logs.emit(
            level,
            "token_refresh.grok",
            message,
            json!({"platform":"grok","account_id":id}),
            false,
        );
    }
    pub(crate) fn log_grok_refresh_counts(&self, refreshed: usize, skipped: usize, failed: usize) {
        if refreshed + skipped + failed > 0 {
            self.2.system_logs.emit(Level::Info,"token_refresh.grok","token_refresh.cycle_completed",
                json!({"platform":"grok","needs_refresh":refreshed+skipped+failed,"refreshed":refreshed,"skipped":skipped,"failed":failed}),false);
        }
    }
    pub fn start_system_logs(
        &self,
    ) -> anyhow::Result<(oneshot::Sender<()>, tokio::task::JoinHandle<()>)> {
        let (tx, mut rx) = mpsc::channel(CAPACITY);
        anyhow::ensure!(
            self.2.system_logs.sender.set(tx).is_ok(),
            "system log worker already started"
        );
        let (stop, mut stopped) = oneshot::channel();
        let store = self.clone();
        let job = tokio::spawn(async move {
            let host = sysinfo::System::host_name().unwrap_or_default();
            let host: String = host.trim().chars().take(255).collect();
            let host = if host.is_empty() { "unknown" } else { &host };
            let mut writer = Writer {
                store: &store,
                host,
                batch: Vec::with_capacity(BATCH),
                backoff: Duration::ZERO,
                suppressed_until: Instant::now(),
            };
            let mut ticks = tokio::time::interval(Duration::from_secs(1));
            ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    biased;
                    _=&mut stopped=>break,
                    _=ticks.tick()=>writer.flush().await,
                    event=rx.recv()=>match event{
                        Some(e)=>writer.add(e).await,
                        None=>break
                    }
                }
            }
            rx.close();
            while let Some(event) = rx.recv().await {
                writer.add(event).await;
            }
            writer.flush().await;
        });
        Ok((stop, job))
    }
}

struct Writer<'a> {
    store: &'a Store,
    host: &'a str,
    batch: Vec<Event>,
    backoff: Duration,
    suppressed_until: Instant,
}
impl Writer<'_> {
    async fn add(&mut self, event: Event) {
        self.batch.push(event);
        if self.batch.len() >= BATCH {
            self.flush().await;
        }
    }
    async fn flush(&mut self) {
        if self.batch.is_empty() {
            return;
        }
        let count = self.batch.len() as u64;
        let sink = &self.store.2.system_logs;
        let start = Instant::now();
        if start < self.suppressed_until {
            sink.dropped.fetch_add(count, Relaxed);
        } else if self.insert().await.is_ok() {
            self.backoff = Duration::ZERO;
            sink.written.fetch_add(count, Relaxed);
            sink.delay_ns
                .fetch_add(start.elapsed().as_nanos() as u64, Relaxed);
            sink.last_failed.store(false, Relaxed);
        } else {
            sink.failed.fetch_add(count, Relaxed);
            sink.last_failed.store(true, Relaxed);
            self.backoff =
                (self.backoff * 2).clamp(Duration::from_secs(2), Duration::from_secs(60));
            self.suppressed_until = Instant::now() + self.backoff;
            eprintln!("System log batch write failed");
        }
        self.batch.clear();
    }
    async fn insert(&self) -> Result<(), sqlx::Error> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let err = |_| sqlx::Error::Protocol("system log write deadline exceeded".into());
        let mut tx = tokio::time::timeout_at(deadline, self.store.0.begin_with("BEGIN IMMEDIATE"))
            .await
            .map_err(err)??;
        let mut q = QueryBuilder::new(
            "INSERT INTO ops_system_logs(id,created_us,host,level,component,message,request_id,client_request_id,account_id,platform,model,extra) ",
        );
        q.push_values(&self.batch, |mut row, e| {
            row.push_bind(uuid::Uuid::now_v7().to_string())
                .push_bind(e.created_us)
                .push_bind(self.host)
                .push_bind(e.level.name())
                .push_bind(e.component)
                .push_bind(e.message);
            for name in [
                "request_id",
                "client_request_id",
                "account_id",
                "platform",
                "model",
            ] {
                row.push_bind(e.extra.get(name).and_then(Value::as_str));
            }
            row.push_bind(e.extra.to_string());
        });
        tokio::time::timeout_at(deadline, q.build().execute(&mut *tx))
            .await
            .map_err(err)??;
        tx.commit().await
    }
}
