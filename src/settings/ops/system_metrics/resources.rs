//! Sample cgroup counters in Linux deployments and fall back to host statistics.
use std::{fs, time::Instant};
use sysinfo::System;

const MIB: u64 = 1024 * 1024;

pub(super) struct Resources {
    pub cpu: Option<f64>,
    pub used_mb: Option<i64>,
    pub total_mb: Option<i64>,
    pub memory: Option<f64>,
}

#[derive(Default)]
pub(super) struct Sampler {
    host: System,
    previous_cpu: Option<(Instant, u64)>,
}

fn percent(used: f64, total: f64) -> Option<f64> {
    (total > 0.).then(|| (used / total * 1000.).round() / 10.)
}

fn counter(path: &str) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn memory() -> Option<(u64, Option<u64>)> {
    if let Some(used) = counter("/sys/fs/cgroup/memory.current") {
        return Some((
            used,
            counter("/sys/fs/cgroup/memory.max").filter(|n| *n > 0),
        ));
    }
    Some((
        counter("/sys/fs/cgroup/memory/memory.usage_in_bytes")?,
        counter("/sys/fs/cgroup/memory/memory.limit_in_bytes").filter(|n| (1..1 << 60).contains(n)),
    ))
}

fn cpu_nanos() -> Option<u64> {
    fs::read_to_string("/sys/fs/cgroup/cpu.stat")
        .ok()
        .and_then(|raw| {
            raw.lines().find_map(|line| {
                let mut fields = line.split_whitespace();
                if fields.next()? != "usage_usec" {
                    return None;
                }
                fields.next()?.parse::<u64>().ok()?.checked_mul(1000)
            })
        })
        .or_else(|| counter("/sys/fs/cgroup/cpuacct/cpuacct.usage"))
}

fn cpu_limit() -> Option<f64> {
    let quota_period = fs::read_to_string("/sys/fs/cgroup/cpu.max")
        .ok()
        .and_then(|raw| {
            let mut fields = raw.split_whitespace();
            Some((
                fields.next()?.parse::<u64>().ok()?,
                fields.next()?.parse::<u64>().ok()?,
            ))
        })
        .or_else(|| {
            Some((
                counter("/sys/fs/cgroup/cpu/cpu.cfs_quota_us")?,
                counter("/sys/fs/cgroup/cpu/cpu.cfs_period_us")?,
            ))
        });
    let (quota, period) = quota_period?;
    (quota > 0 && period > 0).then(|| quota as f64 / period as f64)
}

impl Sampler {
    pub fn sample(&mut self) -> Resources {
        let now = Instant::now();
        let current = cpu_nanos().map(|n| (now, n));
        let previous = std::mem::replace(&mut self.previous_cpu, current);
        let container_cpu = previous.zip(current).and_then(|((then, start), (_, end))| {
            let elapsed = now.duration_since(then).as_secs_f64();
            let used_seconds = end.checked_sub(start)? as f64 / 1e9;
            percent(used_seconds, elapsed * cpu_limit()?).map(|p| p.clamp(0., 100.))
        });
        if self.host.cpus().is_empty() {
            self.host.refresh_cpu_usage();
            std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        }
        self.host.refresh_cpu_usage();
        let cpu = container_cpu.or_else(|| {
            (!self.host.cpus().is_empty())
                .then(|| (f64::from(self.host.global_cpu_usage()) * 10.).round() / 10.)
        });
        let container_memory = memory();
        let (used, total) = match container_memory {
            Some((used, Some(total))) => (Some(used), Some(total)),
            _ => {
                self.host.refresh_memory();
                let total = self.host.total_memory();
                let used = container_memory
                    .map(|(n, _)| n)
                    .or_else(|| (total > 0).then(|| self.host.used_memory()));
                (used, (total > 0).then_some(total))
            }
        };
        let used_mb = used.map(|n| (n / MIB) as i64);
        let total_mb = total.map(|n| (n / MIB) as i64);
        let memory = match container_memory {
            Some((used, Some(total))) => percent(used as f64, total as f64),
            _ => used_mb
                .zip(total_mb)
                .and_then(|(used, total)| percent(used as f64, total as f64)),
        };
        Resources {
            cpu,
            used_mb,
            total_mb,
            memory,
        }
    }
}
