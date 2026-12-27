//! Ties a child process to this one, so that it ends even if we crash or are killed.

use tokio::process::{Child, Command};

/// Call before spawning.
pub(crate) fn die_with_us(cmd: &mut Command) {
    #[cfg(target_os = "linux")]
    // SAFETY: prctl is async-signal-safe and touches no memory of ours.
    unsafe {
        cmd.pre_exec(|| {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) == 0 {
                Ok(())
            } else {
                Err(std::io::Error::last_os_error())
            }
        });
    }
    #[cfg(not(target_os = "linux"))]
    let _ = cmd;
}

/// Windows ends the child when this handle closes, which happens at the latest with our process.
pub(crate) struct Leash {
    #[cfg(windows)]
    job: windows_sys::Win32::Foundation::HANDLE,
}
// SAFETY: a job handle is a kernel handle usable from any thread.
#[cfg(windows)]
unsafe impl Send for Leash {}
#[cfg(windows)]
unsafe impl Sync for Leash {}

impl Leash {
    #[cfg(windows)]
    pub(crate) fn attach(child: &Child) -> std::io::Result<Self> {
        use windows_sys::Win32::System::JobObjects::*;
        // SAFETY: plain Win32 calls; every handle and pointer is valid for the duration of the
        // call.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let me = Self { job };
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 {
                return Err(std::io::Error::last_os_error());
            }
            if let Some(h) = child.raw_handle()
                && AssignProcessToJobObject(job, h.cast()) == 0
            {
                return Err(std::io::Error::last_os_error());
            }
            Ok(me)
        }
    }
    #[cfg(not(windows))]
    pub(crate) fn attach(_: &Child) -> std::io::Result<Self> {
        Ok(Self {})
    }
}
#[cfg(windows)]
impl Drop for Leash {
    // SAFETY: the handle is ours and still open.
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.job) };
    }
}
