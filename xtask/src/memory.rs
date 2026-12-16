//! Peak memory of a command and every process it starts (S6-A1, rule of
//! ADR 0016 items 1 and 2).
//!
//! The command starts suspended, goes into a job object of its own and only
//! then runs, so no child (FFmpeg, FFprobe) escapes the count: children
//! inherit the job, and the job objects the command makes for them nest
//! inside it.

use std::io;
use std::mem::{size_of, zeroed};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, ExitStatus};
use std::ptr::null;

use anyhow::{Context, Result};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::{
    OpenThread, ResumeThread, CREATE_SUSPENDED, THREAD_SUSPEND_RESUME,
};

/// A job object that kills what is left in it when dropped.
pub(crate) struct MeasuredJob(HANDLE);

/// Peaks of committed memory and of the working set, in bytes.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Peaks {
    /// The most the processes of the job had committed at the same time.
    pub(crate) job_committed: u64,
    /// The most one process of the job committed.
    pub(crate) process_committed: u64,
    /// The largest working set of the command itself (not its children).
    pub(crate) command_working_set: u64,
}

impl MeasuredJob {
    pub(crate) fn new() -> Result<Self> {
        // SAFETY: null security attributes and a null name are valid.
        let handle = unsafe { CreateJobObjectW(null(), null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error()).context("CreateJobObjectW");
        }
        let job = Self(handle);
        // SAFETY: plain data, all-zero bytes is a valid value.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: valid job handle; `info` matches the class and its size.
        let ok = unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error()).context("SetInformationJobObject");
        }
        Ok(job)
    }

    /// Starts `command` inside the job, suspended until it is in. Dropping
    /// the job kills it and everything it started.
    pub(crate) fn spawn(&self, command: &mut Command) -> Result<Child> {
        let mut child = command
            .creation_flags(CREATE_SUSPENDED)
            .spawn()
            .context("failed to start the measured command")?;
        // SAFETY: both handles are valid; `child` is alive during the call.
        let ok = unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle()) };
        if ok == 0 {
            let error = io::Error::last_os_error();
            let _ = child.kill();
            return Err(error).context("AssignProcessToJobObject");
        }
        if let Err(error) = resume(child.id()) {
            let _ = child.kill();
            return Err(error);
        }
        Ok(child)
    }

    /// Runs `command` inside the job and waits for it. The peaks of the job
    /// cover every command run in it so far; the working set is this
    /// command's own.
    pub(crate) fn run(&self, command: &mut Command) -> Result<(ExitStatus, Peaks)> {
        let mut child = self.spawn(command)?;
        let status = child.wait().context("waiting for the measured command")?;
        // SAFETY: plain data, all-zero bytes is a valid value.
        let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { zeroed() };
        // SAFETY: the handle of `child` stays open until it is dropped, and
        // the size passed is that of `counters`.
        let ok = unsafe {
            GetProcessMemoryInfo(
                child.as_raw_handle(),
                &raw mut counters,
                size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error()).context("GetProcessMemoryInfo");
        }
        let mut peaks = self.peaks()?;
        peaks.command_working_set = counters.PeakWorkingSetSize as u64;
        Ok((status, peaks))
    }

    /// Processor time of every process that ran in the job, user and kernel
    /// time together, in seconds (Sprint 11 profile, ADR 0023 item 12).
    pub(crate) fn cpu_seconds(&self) -> Result<f64> {
        // SAFETY: plain data, all-zero bytes is a valid value.
        let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { zeroed() };
        // SAFETY: valid job handle; `info` matches the class and its size.
        let ok = unsafe {
            QueryInformationJobObject(
                self.0,
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast(),
                size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error()).context("QueryInformationJobObject");
        }
        // Both times count 100 ns ticks.
        Ok((info.TotalUserTime + info.TotalKernelTime) as f64 / 1e7)
    }

    fn peaks(&self) -> Result<Peaks> {
        // SAFETY: plain data, all-zero bytes is a valid value.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        // SAFETY: valid job handle; `info` matches the class and its size.
        let ok = unsafe {
            QueryInformationJobObject(
                self.0,
                JobObjectExtendedLimitInformation,
                (&raw mut info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error()).context("QueryInformationJobObject");
        }
        Ok(Peaks {
            job_committed: info.PeakJobMemoryUsed as u64,
            process_committed: info.PeakProcessMemoryUsed as u64,
            command_working_set: 0,
        })
    }
}

impl Drop for MeasuredJob {
    fn drop(&mut self) {
        // SAFETY: the handle is owned and closed once; closing it kills
        // whatever is still in the job.
        unsafe { CloseHandle(self.0) };
    }
}

/// Resumes every thread of the suspended process `pid` (only its first
/// thread exists at that point).
fn resume(pid: u32) -> Result<()> {
    // SAFETY: valid flags; the snapshot handle is closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error()).context("CreateToolhelp32Snapshot");
    }
    // SAFETY: plain data, all-zero bytes is a valid value.
    let mut entry: THREADENTRY32 = unsafe { zeroed() };
    entry.dwSize = size_of::<THREADENTRY32>() as u32;
    let mut resumed = 0;
    let mut failure = None;
    // SAFETY: valid snapshot handle and an entry with its size set.
    let mut more = unsafe { Thread32First(snapshot, &raw mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == pid {
            // SAFETY: plain call; a null handle is checked.
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
            if thread.is_null() {
                failure = Some(io::Error::last_os_error());
            } else {
                // SAFETY: `thread` is a valid handle opened above.
                if unsafe { ResumeThread(thread) } == u32::MAX {
                    failure = Some(io::Error::last_os_error());
                } else {
                    resumed += 1;
                }
                // SAFETY: closed once.
                unsafe { CloseHandle(thread) };
            }
        }
        // SAFETY: as for Thread32First.
        more = unsafe { Thread32Next(snapshot, &raw mut entry) } != 0;
    }
    // SAFETY: closed once.
    unsafe { CloseHandle(snapshot) };
    if let Some(error) = failure {
        return Err(error).context("ResumeThread");
    }
    if resumed == 0 {
        anyhow::bail!("no thread of process {pid} to resume");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_the_memory_of_a_child_of_the_command() {
        let job = MeasuredJob::new().unwrap();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/xtask-memoria");
        std::fs::create_dir_all(&dir).unwrap();
        // The outer PowerShell starts a second one that holds 300 MB.
        let inner = dir.join("filho.ps1");
        std::fs::write(
            &inner,
            "$b = New-Object byte[] 300MB\r\n[System.Array]::Clear($b, 0, $b.Length)\r\nStart-Sleep -Milliseconds 300\r\n",
        )
        .unwrap();
        let outer = dir.join("pai.ps1");
        std::fs::write(
            &outer,
            format!(
                "& powershell -NoProfile -File \"{}\"\r\nexit $LASTEXITCODE\r\n",
                inner.display()
            ),
        )
        .unwrap();
        let (status, peaks) = job
            .run(
                Command::new("powershell")
                    .arg("-NoProfile")
                    .arg("-File")
                    .arg(&outer),
            )
            .unwrap();
        assert!(status.success());
        assert!(peaks.job_committed > 300 << 20, "{peaks:?}");
        assert!(peaks.process_committed > 300 << 20, "{peaks:?}");
        // The outer PowerShell itself did not hold the 300 MB.
        assert!(peaks.command_working_set < 300 << 20, "{peaks:?}");
    }
}
