//! Child processes: no shell, whole process tree killed on cancel, timeout or drop.

use crate::error::{MediaError, Result, says_disk_full};
use kara_core::{ErrorCode, held};
use std::ffi::OsStr;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio_util::sync::CancellationToken;

const STDERR_KEEP: usize = 64 * 1024;
const STDOUT_LIMIT: usize = 64 * 1024 * 1024;

/// Owns the tree: dropping it kills the child and everything it started.
struct Tree {
    #[cfg(windows)]
    job: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(unix)]
    pgid: Option<i32>,
}

// SAFETY: a job handle is a kernel handle usable from any thread.
#[cfg(windows)]
unsafe impl Send for Tree {}
#[cfg(windows)]
unsafe impl Sync for Tree {}

#[cfg(windows)]
impl Tree {
    fn attach(child: &Child, memory: Option<u64>) -> std::io::Result<Self> {
        use windows_sys::Win32::System::JobObjects::*;
        // SAFETY: plain Win32 calls; every handle and pointer is valid for the duration of the
        // call.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let tree = Self { job };
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if let Some(m) = memory {
                info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_JOB_MEMORY;
                info.JobMemoryLimit = usize::try_from(m).unwrap_or(usize::MAX);
            }
            let ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 {
                return Err(std::io::Error::last_os_error());
            }
            // The handle is gone when the child already exited: nothing left to guard then.
            if let Some(h) = child.raw_handle()
                && AssignProcessToJobObject(job, h.cast()) == 0
            {
                tracing::debug!("job object: {}", std::io::Error::last_os_error());
            }
            Ok(tree)
        }
    }
    fn kill(&mut self) {
        // SAFETY: `job` stays open until drop.
        unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.job, 1) };
    }
    fn release(&mut self) {}
}
#[cfg(windows)]
impl Drop for Tree {
    fn drop(&mut self) {
        // SAFETY: closing the last handle kills whatever is still in the job.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.job) };
    }
}

#[cfg(unix)]
impl Tree {
    fn attach(child: &Child, _: Option<u64>) -> std::io::Result<Self> {
        Ok(Self { pgid: child.id().map(|p| p as i32) })
    }
    fn kill(&mut self) {
        if let Some(p) = self.pgid.take() {
            // SAFETY: the child was started as leader of its own process group.
            unsafe { libc::killpg(p, libc::SIGKILL) };
        }
    }
    /// After a clean exit the group id may be reused, so forget it.
    fn release(&mut self) {
        self.pgid = None;
    }
}
#[cfg(unix)]
impl Drop for Tree {
    fn drop(&mut self) {
        self.kill();
    }
}

pub struct Output {
    pub success: bool,
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    /// Last part of stderr, lossily decoded.
    pub stderr: String,
}

impl Output {
    /// Turns a failed exit into an error with the last stderr lines.
    pub fn check(self, what: &str) -> Result<Self> {
        if self.success {
            return Ok(self);
        }
        let mut tail: Vec<&str> =
            self.stderr.lines().filter(|l| !l.trim().is_empty()).rev().take(4).collect();
        tail.reverse();
        let code =
            if says_disk_full(&self.stderr) { ErrorCode::DiskFull } else { ErrorCode::Internal };
        Err(MediaError::new(
            code,
            format!("{what} exited with {:?}: {}", self.code, tail.join(" | ")),
        ))
    }
}

#[derive(Default)]
pub struct RunOptions<'a> {
    pub cancel: Option<&'a CancellationToken>,
    pub timeout: Option<Duration>,
    /// Kills the child when it prints nothing for this long.
    pub idle_timeout: Option<Duration>,
    /// Runs below normal priority so that playback on the same machine is not disturbed.
    pub background: bool,
    /// Bytes that the child and everything it starts may use together. Beyond that it gets no more
    /// memory, and programs then usually give up. Windows and Linux; on Linux it holds for each
    /// process.
    pub memory: Option<u64>,
    /// Fails at once when the program cannot be started because another one, usually a virus
    /// scanner, holds it.
    pub impatient: bool,
    /// Hears `true` when that takes longer than a moment, `false` when it is over.
    pub waiting: Option<&'a (dyn Fn(bool) + Send + Sync)>,
}

/// A command with safe defaults: no console window, no inherited stdin, own process group.
pub fn command(program: impl AsRef<OsStr>, background: bool) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW,
        };
        c.creation_flags(
            CREATE_NO_WINDOW | if background { BELOW_NORMAL_PRIORITY_CLASS } else { 0 },
        );
    }
    #[cfg(unix)]
    {
        c.process_group(0);
        if background {
            // SAFETY: `nice` is async-signal-safe and touches only the new process.
            unsafe {
                c.pre_exec(|| {
                    libc::nice(10);
                    Ok(())
                });
            }
        }
    }
    c
}

/// Runs to completion and collects stdout.
pub async fn run(cmd: Command, opts: RunOptions<'_>) -> Result<Output> {
    let mut buf = Vec::new();
    let mut out = run_with(cmd, opts, |chunk: &[u8]| {
        if buf.len() + chunk.len() > STDOUT_LIMIT {
            return Err(MediaError::internal("child process printed too much"));
        }
        buf.extend_from_slice(chunk);
        Ok(())
    })
    .await?;
    out.stdout = buf;
    Ok(out)
}

/// Runs to completion and calls `on_line` for each stdout line.
pub async fn run_lines(
    cmd: Command,
    opts: RunOptions<'_>,
    mut on_line: impl FnMut(&str) + Send,
) -> Result<Output> {
    let mut pending: Vec<u8> = Vec::new();
    let out = run_with(cmd, opts, |chunk: &[u8]| {
        for &b in chunk {
            if b == b'\n' || b == b'\r' {
                if !pending.is_empty() {
                    on_line(&String::from_utf8_lossy(&pending));
                    pending.clear();
                }
            } else if pending.len() < 1 << 20 {
                pending.push(b);
            }
        }
        Ok(())
    })
    .await?;
    if !pending.is_empty() {
        on_line(&String::from_utf8_lossy(&pending));
    }
    Ok(out)
}

/// Runs to completion and hands raw stdout to `sink`.
pub async fn run_with(
    mut cmd: Command,
    opts: RunOptions<'_>,
    mut sink: impl FnMut(&[u8]) -> Result<()> + Send,
) -> Result<Output> {
    if opts.cancel.is_some_and(CancellationToken::is_cancelled) {
        return Err(MediaError::cancelled());
    }
    #[cfg(target_os = "linux")]
    if let Some(m) = opts.memory {
        // RLIMIT_DATA counts what is really writable, unlike RLIMIT_AS, but also 8 MB for the stack
        // of every thread.
        let m = (m + (512 << 20)) as libc::rlim_t;
        // SAFETY: `setrlimit` is async-signal-safe and touches only the new process.
        unsafe {
            cmd.pre_exec(move || {
                match libc::setrlimit(libc::RLIMIT_DATA, &libc::rlimit { rlim_cur: m, rlim_max: m })
                {
                    0 => Ok(()),
                    _ => Err(std::io::Error::last_os_error()),
                }
            })
        };
    }
    let never = CancellationToken::new();
    let cancel = opts.cancel.unwrap_or(&never);
    let patience = if opts.impatient { Duration::ZERO } else { held::SCAN };
    let waiting = |w| {
        if let Some(f) = opts.waiting {
            f(w)
        }
    };
    let started = held::retry(cancel, patience, waiting, || std::future::ready(cmd.spawn())).await;
    let mut child = started.map_err(|e| {
        MediaError::from(e).context(&format!("cannot start {:?}", cmd.as_std().get_program()))
    })?;
    let mut tree = Tree::attach(&child, opts.memory)?;
    let (Some(mut stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(MediaError::internal("child pipes missing"));
    };
    let (alive_tx, mut alive_rx) = tokio::sync::mpsc::channel::<()>(1);
    let err_task = AbortOnDrop(tokio::spawn(read_tail(stderr, alive_tx)));

    let work = async {
        let mut buf = vec![0u8; 64 * 1024];
        let mut stderr_open = true;
        loop {
            let idle = async {
                match opts.idle_timeout {
                    Some(d) => tokio::time::sleep(d).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                n = stdout.read(&mut buf) => match n? {
                    0 => break,
                    n => sink(&buf[..n])?,
                },
                alive = alive_rx.recv(), if stderr_open => stderr_open = alive.is_some(),
                () = idle => return Err(MediaError::new(ErrorCode::SourceUnavailable, "child process stopped responding")),
            }
        }
        Ok(child.wait().await?)
    };
    let timeout = async {
        match opts.timeout {
            Some(d) => tokio::time::sleep(d).await,
            None => std::future::pending().await,
        }
    };
    let status = tokio::select! {
        r = work => r,
        () = cancel.cancelled() => Err(MediaError::cancelled()),
        () = timeout => Err(MediaError::new(ErrorCode::SourceUnavailable, "child process timed out")),
    };
    let status = match status {
        Ok(s) => {
            tree.release();
            s
        }
        Err(e) => {
            tree.kill();
            // Reap, so that files the child held open can be deleted right away.
            let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
            return Err(e);
        }
    };
    let mut err_task = err_task;
    // A grandchild may keep stderr open; do not wait for it forever.
    let stderr = match tokio::time::timeout(Duration::from_secs(5), &mut err_task.0).await {
        Ok(Ok(s)) => s,
        _ => String::new(),
    };
    Ok(Output { success: status.success(), code: status.code(), stdout: Vec::new(), stderr })
}

/// Runs a program that stays open until `cancel` and calls `on_line` for each line of its log
/// (stderr). Returns when it ends; dropping the future or this process ends it too.
pub async fn run_service(
    mut cmd: Command,
    cancel: &CancellationToken,
    mut on_line: impl FnMut(&str) + Send,
) -> Result<Output> {
    cmd.stdout(Stdio::null());
    #[cfg(target_os = "linux")]
    // SAFETY: `prctl` is async-signal-safe and touches only the new process.
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    let started = held::retry(cancel, held::SCAN, |_| {}, || std::future::ready(cmd.spawn())).await;
    let mut child = started.map_err(|e| {
        MediaError::from(e).context(&format!("cannot start {:?}", cmd.as_std().get_program()))
    })?;
    let mut tree = Tree::attach(&child, None)?;
    let Some(stderr) = child.stderr.take() else {
        return Err(MediaError::internal("child pipes missing"));
    };
    let work = async {
        let (mut r, mut line) = (BufReader::new(stderr), Vec::new());
        // Bounded, so that a program that never ends a line cannot fill the memory.
        while (&mut r).take(16 * 1024).read_until(b'\n', &mut line).await? > 0 {
            on_line(String::from_utf8_lossy(&line).trim_end());
            line.clear();
        }
        Ok(child.wait().await?)
    };
    let ended = tokio::select! {
        r = work => r,
        () = cancel.cancelled() => Err(MediaError::cancelled()),
    };
    match ended {
        Ok(s) => {
            tree.release();
            Ok(Output {
                success: s.success(),
                code: s.code(),
                stdout: Vec::new(),
                stderr: String::new(),
            })
        }
        Err(e) => {
            tree.kill();
            let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
            Err(e)
        }
    }
}

struct AbortOnDrop(tokio::task::JoinHandle<String>);
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn read_tail(stderr: impl AsyncRead + Unpin, alive: tokio::sync::mpsc::Sender<()>) -> String {
    let mut r = BufReader::new(stderr);
    let mut keep: std::collections::VecDeque<u8> = std::collections::VecDeque::new();
    loop {
        let n = match r.fill_buf().await {
            Ok([]) | Err(_) => break,
            Ok(b) => {
                keep.extend(b);
                b.len()
            }
        };
        r.consume(n);
        let _ = alive.try_send(());
        if keep.len() > STDERR_KEEP {
            keep.drain(..keep.len() - STDERR_KEEP);
        }
    }
    String::from_utf8_lossy(keep.make_contiguous()).into_owned()
}
