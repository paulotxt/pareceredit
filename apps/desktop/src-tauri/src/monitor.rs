//! Resource monitor of the tasks (docs/ESPECIFICACAO.md §6): the peak memory
//! of the app while each task runs, written to the log when it ends.
//!
//! The memory is the private memory of the app process, sampled twice a
//! second. Tasks that run at the same time share the process, so each one
//! records the peak of the whole process during its run. FFmpeg runs in its
//! own processes and is not included. VRAM is not recorded: Windows gives it
//! per adapter through DXGI, not per process, so it would not say which task
//! used it (docs/adr/0016, item 21).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

const SAMPLE_EVERY: Duration = Duration::from_millis(500);

/// Private memory of this process, in bytes.
#[cfg(windows)]
pub fn process_memory() -> Option<u64> {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: plain data, all-zero bytes is a valid value.
    let mut counters: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
    // SAFETY: the pseudo handle of the current process is always valid, and
    // the size passed is that of `counters`, which extends the base struct.
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        )
    };
    (ok != 0).then_some(counters.PrivateUsage as u64)
}

#[cfg(not(windows))]
pub fn process_memory() -> Option<u64> {
    None
}

/// Peak memory of the process per running task, by task id.
#[derive(Default)]
pub struct TaskMonitor {
    peaks: Mutex<HashMap<u64, u64>>,
}

impl TaskMonitor {
    /// A monitor and the thread that samples for it, which ends with it.
    pub fn start() -> Arc<Self> {
        let monitor = Arc::new(Self::default());
        let weak: Weak<Self> = Arc::downgrade(&monitor);
        let spawned = std::thread::Builder::new()
            .name("task-monitor".into())
            .spawn(move || {
                while let Some(monitor) = weak.upgrade() {
                    monitor.sample();
                    drop(monitor);
                    std::thread::sleep(SAMPLE_EVERY);
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "the task monitor could not start; task memory is not recorded");
        }
        monitor
    }

    fn sample(&self) {
        let mut peaks = self.peaks.lock().unwrap_or_else(PoisonError::into_inner);
        if peaks.is_empty() {
            return;
        }
        if let Some(now) = process_memory() {
            for peak in peaks.values_mut() {
                *peak = (*peak).max(now);
            }
        }
    }

    /// A task started running.
    pub fn started(&self, task: u64) {
        let now = process_memory().unwrap_or(0);
        self.peaks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(task)
            .or_insert(now);
    }

    /// A task ended: its peak, in bytes, if it was seen running.
    pub fn ended(&self, task: u64) -> Option<u64> {
        let now = process_memory().unwrap_or(0);
        self.peaks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&task)
            .map(|peak| peak.max(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_records_the_peak_of_its_run() {
        let monitor = TaskMonitor::default();
        assert!(monitor.ended(1).is_none());
        monitor.started(1);
        let held = vec![1u8; 64 << 20];
        monitor.sample();
        drop(held);
        let peak = monitor.ended(1).unwrap();
        if cfg!(windows) {
            assert!(peak >= 64 << 20, "{peak}");
        }
        assert!(monitor.ended(1).is_none());
    }
}
