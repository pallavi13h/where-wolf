use std::{path::PathBuf, time::Duration};

use serde::Serialize;
use tokio::{
    fs,
    time::{Instant, MissedTickBehavior, interval, timeout},
};

use crate::{App, unix_ms};

#[derive(Clone, Copy, Default, Serialize)]
pub struct HostSample {
    pub cpu_percent: Option<f64>,
    pub memory_used_mib: Option<f64>,
    pub memory_total_mib: Option<f64>,
    pub memory_percent: Option<f64>,
    pub temperature_c: Option<f64>,
}

pub enum Source {
    Mock,
    Host {
        stat: PathBuf,
        meminfo: PathBuf,
        thermal: PathBuf,
    },
}

impl Source {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Mock => "mock",
            Self::Host { .. } => "host",
        }
    }
}

type CpuTimes = [u64; 8];

fn cpu_times(contents: &str) -> Option<CpuTimes> {
    let mut fields = contents
        .lines()
        .find(|line| line.starts_with("cpu "))?
        .split_whitespace();
    fields.next()?;
    let mut times = [0; 8];
    for (index, field) in times.iter_mut().enumerate() {
        match fields.next() {
            Some(value) => *field = value.parse().ok()?,
            None if index >= 4 => break,
            None => return None,
        }
    }
    Some(times)
}

fn cpu_percent(previous: CpuTimes, current: CpuTimes) -> Option<f64> {
    let mut delta = [0; 8];
    for (index, value) in delta.iter_mut().enumerate() {
        *value = current[index].checked_sub(previous[index])?;
    }
    let total: u128 = delta.into_iter().map(u128::from).sum();
    let idle = u128::from(delta[3]) + u128::from(delta[4]);
    (total > 0).then(|| (total - idle) as f64 * 100.0 / total as f64)
}

fn memory(contents: &str) -> (Option<f64>, Option<f64>, Option<f64>) {
    let read = |key| -> Option<u64> {
        let (_, value) = contents
            .lines()
            .find_map(|line| line.split_once(':').filter(|(name, _)| *name == key))?;
        let mut fields = value.split_whitespace();
        let quantity = fields.next()?.parse().ok()?;
        (fields.next()? == "kB").then_some(quantity)
    };
    let total = read("MemTotal").filter(|size| *size > 0);
    let used = total.and_then(|total| total.checked_sub(read("MemAvailable")?));
    (
        used.map(|kib| kib as f64 / 1024.0),
        total.map(|kib| kib as f64 / 1024.0),
        used.zip(total)
            .map(|(used, total)| used as f64 * 100.0 / total as f64),
    )
}

fn temperature(contents: &str) -> Option<f64> {
    let millidegrees: i32 = contents.trim().parse().ok()?;
    (-40_000..=125_000)
        .contains(&millidegrees)
        .then_some(f64::from(millidegrees) / 1000.0)
}

fn mock(elapsed: Duration) -> HostSample {
    let t = elapsed.as_secs_f64();
    let used = 875.0 + 34.0 * (t / 14.0).sin() + 15.0 * (t / 5.0).sin();
    HostSample {
        cpu_percent: Some(31.0 + 10.0 * (t / 8.0).sin() + 7.0 * (t / 3.0).cos()),
        memory_used_mib: Some(used),
        memory_total_mib: Some(4096.0),
        memory_percent: Some(used * 100.0 / 4096.0),
        temperature_c: Some(48.5 + 2.2 * (t / 19.0).sin()),
    }
}

pub async fn collect(app: App, source: Source) {
    let start = Instant::now();
    let epoch = unix_ms();
    let mut ticks = interval(Duration::from_secs(1));
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut previous = None;
    loop {
        ticks.tick().await;
        let elapsed = start.elapsed();
        let readings = match &source {
            Source::Mock => mock(elapsed),
            Source::Host {
                stat,
                meminfo,
                thermal,
            } => {
                let (stat, meminfo, thermal) = tokio::join!(
                    timeout(Duration::from_millis(750), fs::read_to_string(stat)),
                    timeout(Duration::from_millis(750), fs::read_to_string(meminfo)),
                    timeout(Duration::from_millis(750), fs::read_to_string(thermal)),
                );
                let current = stat
                    .ok()
                    .and_then(Result::ok)
                    .as_deref()
                    .and_then(cpu_times);
                let cpu_percent = previous
                    .zip(current)
                    .and_then(|(old, new)| cpu_percent(old, new));
                previous = current;
                let (memory_used_mib, memory_total_mib, memory_percent) = meminfo
                    .ok()
                    .and_then(Result::ok)
                    .as_deref()
                    .map(memory)
                    .unwrap_or_default();
                let temperature_c = thermal
                    .ok()
                    .and_then(Result::ok)
                    .as_deref()
                    .and_then(temperature);
                HostSample {
                    cpu_percent,
                    memory_used_mib,
                    memory_total_mib,
                    memory_percent,
                    temperature_c,
                }
            }
        };
        app.sample(epoch.saturating_add(elapsed.as_millis() as u64), readings);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_aggregate_cpu_deltas_and_excludes_guest_counters() {
        let start = cpu_times("cpu  10 5 5 30 3 2 1 4 200 300\ncpu0 100 200 300 400").unwrap();
        let end = cpu_times("cpu  20 5 5 60 13 2 1 4 900 999").unwrap();
        assert_eq!(cpu_percent(start, end), Some(20.0));
        assert_eq!(cpu_percent(end, start), None);
        assert_eq!(cpu_percent(end, end), None);
        assert_eq!(cpu_times("cpu0 1 2 3 4"), None);
        assert_eq!(cpu_times("cpu  1 2 invalid 4"), None);
    }

    #[test]
    fn uses_available_memory_and_preserves_a_known_capacity() {
        assert_eq!(
            memory("MemTotal: 4096 kB\nMemFree: 64 kB\nMemAvailable: 1024 kB"),
            (Some(3.0), Some(4.0), Some(75.0))
        );
        assert_eq!(
            memory("MemTotal: 4096 kB\nMemAvailable: 8192 kB"),
            (None, Some(4.0), None)
        );
        assert_eq!(
            memory("MemTotal: 4096 MB\nMemAvailable: 1024 kB"),
            (None, None, None)
        );
        assert_eq!(
            memory("MemTotal: 4096 kB\nMemFree: 64 kB"),
            (None, Some(4.0), None)
        );
    }

    #[test]
    fn converts_millidegrees_and_rejects_invalid_sensor_values() {
        assert_eq!(temperature("45781\n"), Some(45.781));
        assert_eq!(temperature("-1250"), Some(-1.25));
        for value in ["", "NaN", "45000000", "51.25"] {
            assert_eq!(temperature(value), None);
        }
    }
}
