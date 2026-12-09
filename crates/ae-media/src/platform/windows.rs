use std::io;
use std::mem::{size_of, zeroed};
use std::os::windows::io::AsRawHandle;
use std::process::Child;
use std::ptr::null;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

/// Handle of the process-wide job. It is never closed on purpose: Windows
/// closes it when this process ends (cleanly, by a crash or by being killed),
/// and that is what terminates every process assigned to the job.
struct Job(HANDLE);

// SAFETY: a job object handle may be used from any thread; the API is thread-safe.
unsafe impl Send for Job {}
// SAFETY: same as above; the handle is only read after creation.
unsafe impl Sync for Job {}

fn create_job() -> io::Result<Job> {
    // SAFETY: null security attributes and a null name are valid arguments.
    let handle = unsafe { CreateJobObjectW(null(), null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the struct is plain data for which all-zero bytes is a valid value.
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: `handle` is a valid job handle and `info` matches the information
    // class, with its exact size passed alongside.
    let ok = unsafe {
        SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Job(handle))
}

pub fn assign_to_kill_on_close_job(child: &Child) -> io::Result<()> {
    static JOB: OnceLock<Result<Job, i32>> = OnceLock::new();
    let job = JOB
        .get_or_init(|| create_job().map_err(|error| error.raw_os_error().unwrap_or(0)))
        .as_ref()
        .map_err(|&code| io::Error::from_raw_os_error(code))?;
    // SAFETY: both handles are valid: the job lives for the whole process and
    // `child` is borrowed, so its process handle is open during the call.
    let ok = unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle()) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
