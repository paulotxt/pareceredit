use std::io;
use std::mem::{size_of, zeroed};
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::process::Child;
use std::ptr::null;

use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

/// The job of one child process and of everything it starts.
///
/// One job per child, not one for the whole app: killing the child alone
/// leaves its own children running, and a launcher such as the Chocolatey
/// shim of `ffmpeg.exe` starts the real FFmpeg as its child. Terminating the
/// job ends the whole tree. The job kills on close, and Windows closes the
/// handle when this process ends (cleanly, by a crash or by being killed),
/// so the tree still dies with the app.
pub struct TreeJob(HANDLE);

// SAFETY: a job object handle may be used from any thread; the API is thread-safe.
unsafe impl Send for TreeJob {}
// SAFETY: same as above; the handle is only read after creation.
unsafe impl Sync for TreeJob {}

impl Drop for TreeJob {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `create_job` and is closed once.
        // Closing it kills whatever is left in the job.
        unsafe { CloseHandle(self.0) };
    }
}

/// How long a terminated tree may take to be gone.
const TERMINATE_WAIT: Duration = Duration::from_secs(2);

impl TreeJob {
    /// Puts `child` (and what it starts from now on) in a new job.
    ///
    /// A process the child starts before this call would stay out of the
    /// job; the call runs right after the spawn, before a launcher has had
    /// the time to start anything.
    pub fn assign(child: &Child) -> io::Result<Self> {
        let job = create_job()?;
        // SAFETY: both handles are valid: `job` was just created and `child`
        // is borrowed, so its process handle is open during the call.
        let ok = unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle()) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    /// Terminates every process of the job and waits, for up to 2 s, until
    /// none is left, so the files they wrote are closed.
    pub fn terminate(&self) {
        // SAFETY: `self.0` is a valid job handle.
        if unsafe { TerminateJobObject(self.0, 1) } == 0 {
            tracing::warn!(
                error = %io::Error::last_os_error(),
                "could not terminate a process tree; it ends when its job is closed"
            );
        }
        let deadline = Instant::now() + TERMINATE_WAIT;
        while self.active_processes().is_some_and(|count| count > 0) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if let Some(left) = self.active_processes().filter(|count| *count > 0) {
            tracing::warn!(
                processes = left,
                "a terminated process tree was still running after {} s",
                TERMINATE_WAIT.as_secs()
            );
        }
    }

    fn active_processes(&self) -> Option<u32> {
        // SAFETY: plain data, all-zero bytes is a valid value.
        let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { zeroed() };
        // SAFETY: `self.0` is a valid job handle and `info` matches the
        // information class, with its exact size passed alongside.
        let ok = unsafe {
            QueryInformationJobObject(
                self.0,
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast(),
                size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        };
        (ok != 0).then_some(info.ActiveProcesses)
    }
}

fn create_job() -> io::Result<TreeJob> {
    // SAFETY: null security attributes and a null name are valid arguments.
    let handle = unsafe { CreateJobObjectW(null(), null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // Owned from here: an error below closes it.
    let job = TreeJob(handle);
    // SAFETY: the struct is plain data for which all-zero bytes is a valid value.
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: `job.0` is a valid job handle and `info` matches the information
    // class, with its exact size passed alongside.
    let ok = unsafe {
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

/// Set on files whose content is not fully on the local disk.
const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;

/// True for a cloud placeholder ("online-only" file). Reading the attributes
/// does not trigger the download.
pub fn is_cloud_placeholder(path: &Path) -> bool {
    const CLOUD: u32 = FILE_ATTRIBUTE_OFFLINE
        | FILE_ATTRIBUTE_RECALL_ON_OPEN
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    std::fs::metadata(path).is_ok_and(|metadata| metadata.file_attributes() & CLOUD != 0)
}
