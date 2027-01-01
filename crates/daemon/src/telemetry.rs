use std::{
    mem::size_of,
    time::{Duration, Instant},
};

use lunareth_shared::Telemetry;
use windows::{
    Win32::{
        Foundation::FILETIME,
        System::{
            Performance::*,
            ProcessStatus::{EmptyWorkingSet, GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX},
            Threading::{GetCurrentProcess, GetProcessTimes},
        },
    },
    core::{PCWSTR, w},
};

pub struct Sampler {
    last: Option<(Instant, u64)>,
    last_sample: Option<Instant>,
    counters: Option<Counters>,
    last_counter_attempt: Option<Instant>,
    values: Telemetry,
}

impl Sampler {
    pub fn new() -> Self {
        Self {
            last: None,
            last_sample: None,
            counters: None,
            last_counter_attempt: None,
            values: Telemetry::default(),
        }
    }

    pub fn update(&mut self) -> &Telemetry {
        let now = Instant::now();
        if self
            .last_sample
            .is_some_and(|sample| now.duration_since(sample) < Duration::from_millis(2000))
        {
            return &self.values;
        }
        self.last_sample = Some(now);
        let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
        let (mut started, mut exited, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        // SAFETY: Buffers are caller-owned; the pseudo-handle is this process.
        unsafe {
            let process = GetCurrentProcess();
            if GetProcessMemoryInfo(
                process,
                (&mut memory as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
                size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            )
            .is_ok()
            {
                self.values.ram_mb = Some(memory.WorkingSetSize as f64 / 1048576.0);
                let private = memory.PrivateUsage as f64 / 1048576.0;
                self.values.private_mb = Some(private);
                self.values.peak_private_mb = Some(self.values.peak_private_mb.unwrap_or(private).max(private));
            }
            if GetProcessTimes(process, &mut started, &mut exited, &mut kernel, &mut user).is_ok() {
                let ticks = |time: FILETIME| {
                    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
                };
                let total = ticks(kernel) + ticks(user);
                let cpus = std::thread::available_parallelism().map_or(1, |v| v.get()) as f64;
                self.values.cpu = self.last.map(|(then, previous)| {
                    total.saturating_sub(previous) as f64
                        / 100000.0
                        / now.duration_since(then).as_secs_f64()
                        / cpus
                });
                self.last = Some((now, total));
            }
        }
        if self.counters.is_none() && self.last_counter_attempt.is_none_or(|at| at.elapsed() >= Duration::from_secs(60)) {
            self.last_counter_attempt = Some(now);
            self.counters = Counters::new();
        }
        if let Some(counters) = &self.counters {
            let (gpu, vram) = counters.sample();
            self.values.gpu = gpu;
            self.values.vram_mb = vram;
        }
        &self.values
    }
}

struct Counters {
    query: PDH_HQUERY,
    gpu: PDH_HCOUNTER,
    vram: PDH_HCOUNTER,
    prefix: String,
}

impl Counters {
    fn new() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        // SAFETY: The query and counters stay live until this structure drops.
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let mut counters = Self {
                query,
                gpu: Default::default(),
                vram: Default::default(),
                prefix: format!("pid_{}_", std::process::id()),
            };
            let _ = PdhAddEnglishCounterW(
                query,
                w!("\\GPU Engine(*)\\Utilization Percentage"),
                0,
                &mut counters.gpu,
            );
            let _ = PdhAddEnglishCounterW(
                query,
                w!("\\GPU Process Memory(*)\\Dedicated Usage"),
                0,
                &mut counters.vram,
            );
            Some(counters)
        }
    }

    fn sample(&self) -> (Option<f64>, Option<f64>) {
        // SAFETY: self owns both PDH handles.
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return (None, None);
        }
        let gpu = self
            .values(self.gpu)
            .map(|v| v.into_iter().fold(0.0, f64::max));
        let memory = self
            .values(self.vram)
            .map(|v| v.iter().sum::<f64>() / 1048576.0);
        (gpu, memory)
    }

    fn values(&self, counter: PDH_HCOUNTER) -> Option<Vec<f64>> {
        let (mut bytes, mut count) = (0, 0);
        // SAFETY: The aligned buffer holds PDH's strings until they are copied.
        unsafe {
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None)
                != PDH_MORE_DATA
            {
                return None;
            }
            let mut storage = vec![0u64; (bytes as usize).div_ceil(size_of::<u64>())];
            let array = storage.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                Some(array),
            ) != 0
            {
                return None;
            }
            let items = std::slice::from_raw_parts(array, count as usize);
            Some(
                items
                    .iter()
                    .filter(|item| {
                        item.FmtValue.CStatus <= 1
                            && item
                                .szName
                                .to_string()
                                .is_ok_and(|name| name.starts_with(&self.prefix))
                    })
                    .map(|item| item.FmtValue.Anonymous.doubleValue.max(0.0))
                    .collect(),
            )
        }
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        // SAFETY: Closing the query closes its counters.
        let _ = unsafe { PdhCloseQuery(self.query) };
    }
}


const TRIM_THRESHOLD: usize = 100 * 1024 * 1024;
const TRIM_SAMPLE: Duration = Duration::from_secs(5);
const TRIM_COOLDOWN: Duration = Duration::from_secs(120);

#[derive(Default)]
pub struct MemoryTrim {
    last_sample: Option<Instant>,
    last_attempt: Option<Instant>,
    high_samples: u8,
    pub successful: u64,
}

impl MemoryTrim {
    fn should_trim(&mut self, now: Instant, bytes: usize) -> bool {
        self.high_samples = if bytes >= TRIM_THRESHOLD {
            self.high_samples.saturating_add(1)
        } else { 0 };
        if self.high_samples < 3 || self.last_attempt.is_some_and(|last| now.saturating_duration_since(last) < TRIM_COOLDOWN) {
            return false;
        }
        self.last_attempt = Some(now);
        self.high_samples = 0;
        true
    }

    pub fn tick(&mut self, enabled: bool, now: Instant) {
        if !enabled {
            self.high_samples = 0;
            self.last_sample = None;
            return;
        }
        if self.last_sample.is_some_and(|last| now.saturating_duration_since(last) < TRIM_SAMPLE) { return; }
        self.last_sample = Some(now);
        let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
        // Only query or trim this daemon, using documented Win32 APIs.
        let process = unsafe { GetCurrentProcess() };
        if unsafe { GetProcessMemoryInfo(process, (&mut memory as *mut PROCESS_MEMORY_COUNTERS_EX).cast(), size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32) }.is_err() {
            self.high_samples = 0;
            return;
        }
        if self.should_trim(now, memory.WorkingSetSize) {
            match unsafe { EmptyWorkingSet(process) } {
                Ok(()) => {
                    self.successful = self.successful.saturating_add(1);
                    lunareth_shared::append_log("daemon.log", "INFO", "Optional daemon working-set trim completed");
                }
                Err(error) => lunareth_shared::append_log("daemon.log", "WARN", &format!("Working-set trim failed: {error}")),
            }
        }
    }
}

#[cfg(test)]
mod trim_tests {
    use super::*;
    #[test]
    fn needs_three_high_samples_and_respects_cooldown() {
        let t = Instant::now();
        let mut trim = MemoryTrim::default();
        assert!(!trim.should_trim(t, TRIM_THRESHOLD));
        assert!(!trim.should_trim(t + TRIM_SAMPLE, TRIM_THRESHOLD));
        assert!(trim.should_trim(t + TRIM_SAMPLE * 2, TRIM_THRESHOLD));
        assert!(!trim.should_trim(t + TRIM_SAMPLE * 3, TRIM_THRESHOLD));
        assert!(!trim.should_trim(t + TRIM_SAMPLE * 4, TRIM_THRESHOLD));
        assert!(!trim.should_trim(t + TRIM_SAMPLE * 5, TRIM_THRESHOLD));
        assert!(trim.should_trim(t + TRIM_SAMPLE * 2 + TRIM_COOLDOWN, TRIM_THRESHOLD));
        assert!(!trim.should_trim(t + TRIM_SAMPLE * 2 + TRIM_COOLDOWN * 2, TRIM_THRESHOLD - 1));
    }
}
