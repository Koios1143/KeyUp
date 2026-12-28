//! Waiting for files that another program holds. Virus scanners keep a new program for minutes
//! before anyone else may rename or start it.

use std::{future::Future, io, time::Duration};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// For downloaded programs and models. Kaspersky was seen to take about five minutes.
pub const SCAN: Duration = Duration::from_secs(6 * 60);
/// For our own small files, which are only touched in passing.
pub const BRIEF: Duration = Duration::from_secs(3);

/// Access denied, sharing violation and lock violation. Linux refuses to start a program that is
/// still open for writing, which happens for a moment when another child is started while we write
/// it.
pub fn is_held(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::ExecutableFileBusy
        || cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

#[derive(Debug)]
pub enum Stuck {
    Cancelled,
    /** Still held at the end. */
    Held(io::Error),
    Io(io::Error),
}

/// Repeats `f` while the file is held, for at most `patience`. `waiting` hears `true` once it takes
/// longer than a moment, and `false` when it is over.
pub async fn retry<T, F: Future<Output = io::Result<T>>>(
    cancel: &CancellationToken,
    patience: Duration,
    waiting: impl Fn(bool),
    mut f: impl FnMut() -> F,
) -> Result<T, Stuck> {
    let start = Instant::now();
    let (mut pause, mut told) = (Duration::from_millis(20), false);
    let r = loop {
        if cancel.is_cancelled() {
            break Err(Stuck::Cancelled);
        }
        match f().await {
            Ok(v) => break Ok(v),
            Err(e) if !is_held(&e) => break Err(Stuck::Io(e)),
            Err(e) if start.elapsed() + pause > patience => break Err(Stuck::Held(e)),
            Err(_) => {}
        }
        if !told && start.elapsed() > Duration::from_secs(2) {
            told = true;
            waiting(true)
        }
        tokio::select! { _ = cancel.cancelled() => break Err(Stuck::Cancelled), _ = tokio::time::sleep(pause) => {} }
        pause = (pause * 2).min(Duration::from_secs(5));
    };
    if told {
        waiting(false)
    }
    r
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::{
        os::windows::fs::OpenOptionsExt,
        sync::atomic::{AtomicU32, Ordering::Relaxed},
    };

    #[tokio::test(start_paused = true)]
    async fn waits_for_minutes_and_says_so() {
        let (tries, told) = (AtomicU32::new(0), AtomicU32::new(0));
        let start = Instant::now();
        let free = start + Duration::from_secs(5 * 60);
        let r = retry(
            &CancellationToken::new(),
            SCAN,
            |w| {
                told.fetch_add(if w { 1 } else { 10 }, Relaxed);
            },
            || {
                tries.fetch_add(1, Relaxed);
                async {
                    if Instant::now() < free {
                        Err(io::Error::from_raw_os_error(32))
                    } else {
                        Ok(7)
                    }
                }
            },
        )
        .await;
        assert!(matches!(r, Ok(7)) && told.load(Relaxed) == 11 && tries.load(Relaxed) < 100);
    }
    #[tokio::test(start_paused = true)]
    async fn gives_up_stops_on_cancel_and_passes_other_errors_on() {
        let start = Instant::now();
        let held = || async { Err::<(), _>(io::Error::from_raw_os_error(5)) };
        assert!(matches!(
            retry(&CancellationToken::new(), SCAN, |_| {}, held).await,
            Err(Stuck::Held(_))
        ));
        assert!((350..=360).contains(&start.elapsed().as_secs()));
        let c = CancellationToken::new();
        let (r, ()) = tokio::join!(retry(&c, SCAN, |_| {}, held), async {
            tokio::time::sleep(Duration::from_secs(10)).await;
            c.cancel()
        });
        assert!(matches!(r, Err(Stuck::Cancelled)));
        let start = Instant::now();
        assert!(matches!(
            retry(
                &CancellationToken::new(),
                SCAN,
                |_| {},
                || async { Err::<(), _>(io::Error::from_raw_os_error(112)) }
            )
            .await,
            Err(Stuck::Io(_))
        ));
        assert_eq!(start.elapsed(), Duration::ZERO);
    }
    /// What Windows really answers while someone has the file open.
    #[tokio::test]
    async fn a_real_lock_is_recognised() {
        let d = std::env::temp_dir().join(format!("kara-held-{}", std::process::id()));
        std::fs::create_dir_all(d.join("in")).unwrap();
        let (a, b) = (d.join("in/a.exe"), d.join("in/b.exe"));
        std::fs::write(&a, "x").unwrap();
        let lock = std::fs::OpenOptions::new().read(true).share_mode(1).open(&a).unwrap();
        assert!(
            is_held(&std::fs::rename(&a, &b).unwrap_err())
                && is_held(&std::fs::rename(d.join("in"), d.join("out")).unwrap_err())
        );
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            drop(lock)
        });
        retry(&CancellationToken::new(), BRIEF, |_| {}, || async { std::fs::rename(&a, &b) })
            .await
            .unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }
}

#[cfg(all(test, target_os = "linux"))]
mod linux_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn a_program_still_open_for_writing_is_started_later() {
        let p = std::env::temp_dir().join(format!("kara-held-{}", std::process::id()));
        std::fs::copy("/bin/true", &p).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        let open = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
        assert!(is_held(&std::process::Command::new(&p).status().unwrap_err()));
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            drop(open)
        });
        assert!(
            retry(
                &CancellationToken::new(),
                BRIEF,
                |_| {},
                || async { std::process::Command::new(&p).status() }
            )
            .await
            .unwrap()
            .success()
        );
        std::fs::remove_file(&p).unwrap();
    }
}
