use super::config::Config;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Level {
    Info,
    Warn,
    Error,
}
impl Level {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}
#[derive(PartialEq)]
pub(super) struct Options {
    level: Level,
    sampling: Option<(u64, u64)>,
    caller: bool,
    trace_errors: bool,
    persist_access: bool,
}
impl From<&Config> for Options {
    fn from(cfg: &Config) -> Self {
        Self {
            level: match cfg.level.as_str() {
                "warn" => Level::Warn,
                "error" => Level::Error,
                _ => Level::Info,
            },
            sampling: cfg.enable_sampling.then_some((
                cfg.sampling_initial.max(1) as u64,
                cfg.sampling_thereafter.max(1) as u64,
            )),
            caller: cfg.caller,
            trace_errors: cfg.stacktrace_level == "error",
            persist_access: cfg.persist_access_logs,
        }
    }
}
pub(super) struct Output {
    options: Options,
    // Only compile-time diagnostic messages can become sampling keys.
    samples: HashMap<(Level, &'static str), (Instant, u64)>,
    reject_start: Instant,
    rejected: u32,
    dropped: u64,
    summary: Option<Instant>,
}
impl Default for Output {
    fn default() -> Self {
        Self {
            options: Options {
                level: Level::Info,
                sampling: None,
                caller: true,
                trace_errors: true,
                persist_access: false,
            },
            samples: HashMap::new(),
            reject_start: Instant::now(),
            rejected: 0,
            dropped: 0,
            summary: None,
        }
    }
}
pub(super) struct Destinations {
    pub caller: bool,
    pub stack: bool,
    pub index: bool,
}
impl Output {
    pub(super) fn persist_access(&mut self, enabled: bool) {
        self.options.persist_access = enabled;
    }
    pub(super) fn configure(&mut self, cfg: &Config) {
        let options = Options::from(cfg);
        if self.options != options {
            self.samples.clear();
            self.options = options;
        }
    }
    pub(super) fn destinations(
        &mut self,
        level: Level,
        message: &'static str,
        access: bool,
        skip_index: bool,
    ) -> Option<Destinations> {
        if level < self.options.level {
            return None;
        }
        if let Some((initial, thereafter)) = self.options.sampling {
            let now = Instant::now();
            let (start, count) = self.samples.entry((level, message)).or_insert((now, 0));
            if now.duration_since(*start) >= Duration::from_secs(1) {
                *start = now;
                *count = 0;
            }
            *count += 1;
            if *count > initial && !(*count - initial).is_multiple_of(thereafter) {
                return None;
            }
        }
        Some(Destinations {
            caller: self.options.caller,
            stack: self.options.trace_errors && level >= Level::Error,
            index: !skip_index && (!access || self.options.persist_access),
        })
    }
    pub(super) fn allow_rejection(&mut self) -> (bool, u64) {
        let now = Instant::now();
        if now.duration_since(self.reject_start) >= Duration::from_secs(1) {
            self.reject_start = now;
            self.rejected = 0;
        }
        if self.rejected < 20 {
            self.rejected += 1;
            return (true, 0);
        }
        self.dropped += 1;
        if self
            .summary
            .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(30))
        {
            self.summary = Some(now);
            return (false, std::mem::take(&mut self.dropped));
        }
        (false, 0)
    }
}
