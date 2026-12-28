//! Resumable, verified file download.

use crate::{MlError, Result};
use futures_util::StreamExt;
use kara_core::held;
use reqwest::{
    Client, StatusCode,
    header::{CONTENT_RANGE, RANGE},
};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

const STALL: Duration = Duration::from_secs(60);
const ATTEMPTS: u32 = 5;

pub fn client() -> Client {
    Client::builder()
        .user_agent("karaoke/0.1")
        .connect_timeout(Duration::from_secs(20))
        .build()
        .unwrap_or_default()
}

fn part_path(dest: &Path) -> PathBuf {
    let mut n = dest.file_name().unwrap_or_default().to_os_string();
    n.push(".part");
    dest.with_file_name(n)
}

enum Step {
    Retry(MlError),
    Fatal(MlError),
}

/// Downloads `url` to `dest`. A partial `dest.part` is continued. `dest` appears only when complete
/// and verified. `on_bytes` gets the number of bytes present so far, `on_held` hears when a virus
/// scanner keeps the finished file.
#[allow(clippy::too_many_arguments)]
pub async fn fetch(
    client: &Client,
    url: &str,
    dest: &Path,
    sha256: Option<&str>,
    size: Option<u64>,
    cancel: &CancellationToken,
    on_bytes: &(dyn Fn(u64) + Send + Sync),
    on_held: &(dyn Fn(bool) + Send + Sync),
) -> Result<()> {
    if let Some(p) = dest.parent() {
        tokio::fs::create_dir_all(p).await?
    }
    let part = part_path(dest);
    let mut failures = 0;
    let mut restarted = false;
    loop {
        let before = tokio::fs::metadata(&part).await.map(|m| m.len()).unwrap_or(0);
        match attempt(client, url, &part, size, cancel, on_bytes).await {
            Ok(()) => {
                let ok = match sha256 {
                    Some(want) => {
                        held::retry(cancel, held::SCAN, on_held, || tokio::fs::File::open(&part))
                            .await?;
                        hash_file(&part, cancel).await?
                    }
                    .eq_ignore_ascii_case(want),
                    None => true,
                };
                if ok {
                    break;
                }
                // A stale partial file from an older version is the usual cause, so start over
                // once.
                tokio::fs::remove_file(&part).await?;
                if restarted {
                    return Err(MlError::ModelFailed(format!("checksum mismatch: {}", name(dest))));
                }
                restarted = true;
            }
            Err(Step::Fatal(e)) => return Err(e),
            Err(Step::Retry(e)) => {
                let after = tokio::fs::metadata(&part).await.map(|m| m.len()).unwrap_or(0);
                failures = if after > before { 1 } else { failures + 1 };
                if failures >= ATTEMPTS {
                    return Err(e);
                }
                tracing::warn!(error = %e, file = name(dest), "download interrupted, retrying");
                let wait = if cfg!(test) {
                    Duration::from_millis(5)
                } else {
                    Duration::from_secs(1 << failures)
                };
                tokio::select! { _ = cancel.cancelled() => return Err(MlError::Cancelled), _ = tokio::time::sleep(wait) => {} }
            }
        }
    }
    // Replaces an old file. If it stays held, the finished part is still there and the next attempt
    // goes on from here.
    Ok(held::retry(cancel, held::SCAN, on_held, || tokio::fs::rename(&part, dest)).await?)
}

fn name(p: &Path) -> &str {
    p.file_name().and_then(|n| n.to_str()).unwrap_or("?")
}

async fn attempt(
    client: &Client,
    url: &str,
    part: &Path,
    size: Option<u64>,
    cancel: &CancellationToken,
    on_bytes: &(dyn Fn(u64) + Send + Sync),
) -> Result<(), Step> {
    let io = |e: std::io::Error| Step::Fatal(e.into());
    let mut have = tokio::fs::metadata(part).await.map(|m| m.len()).unwrap_or(0);
    if let Some(s) = size {
        if have == s {
            on_bytes(have);
            return Ok(());
        }
        if have > s {
            tokio::fs::remove_file(part).await.map_err(io)?;
            have = 0
        }
    }
    let mut req = client.get(url);
    if have > 0 {
        req = req.header(RANGE, format!("bytes={have}-"))
    }
    let resp = tokio::select! { _ = cancel.cancelled() => return Err(Step::Fatal(MlError::Cancelled)), r = tokio::time::timeout(STALL, req.send()) => match r {
        Ok(r) => r.map_err(|e| Step::Retry(e.into()))?,
        Err(_) => return Err(Step::Retry(MlError::Timeout("no response".into()))),
    } };
    let status = resp.status();
    let append = match status {
        StatusCode::PARTIAL_CONTENT => {
            let start = resp
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("bytes ")?.split('-').next()?.parse::<u64>().ok());
            if start != Some(have) {
                let _ = tokio::fs::remove_file(part).await;
                return Err(Step::Retry(MlError::Offline("server returned another range".into())));
            }
            true
        }
        StatusCode::RANGE_NOT_SATISFIABLE if have > 0 => {
            // Without a known size, 416 means that everything is here. The checksum decides.
            if size.is_none() {
                return Ok(());
            }
            tokio::fs::remove_file(part).await.map_err(io)?;
            return Err(Step::Retry(MlError::Offline("range not satisfiable".into())));
        }
        s if s.is_success() => false,
        s if s.is_server_error()
            || s == StatusCode::TOO_MANY_REQUESTS
            || s == StatusCode::REQUEST_TIMEOUT =>
        {
            return Err(Step::Retry(MlError::Offline(format!("HTTP {s}"))));
        }
        s => {
            return Err(Step::Fatal(MlError::ModelMissing(format!("HTTP {s} for {}", name(part)))));
        }
    };
    if !append {
        have = 0
    }
    let expected = resp.content_length().map(|n| n + have).or(size);
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(append)
        .truncate(!append)
        .open(part)
        .await
        .map_err(io)?;
    on_bytes(have);
    let mut body = resp.bytes_stream();
    let r = loop {
        let chunk = tokio::select! { _ = cancel.cancelled() => break Err(Step::Fatal(MlError::Cancelled)), c = tokio::time::timeout(STALL, body.next()) => c };
        match chunk {
            Ok(Some(Ok(b))) => {
                if let Err(e) = file.write_all(&b).await {
                    break Err(io(e));
                }
                have += b.len() as u64;
                on_bytes(have);
            }
            Ok(Some(Err(e))) => break Err(Step::Retry(e.into())),
            Ok(None) => break Ok(()),
            Err(_) => break Err(Step::Retry(MlError::Timeout("download stalled".into()))),
        }
    };
    // Flush in every case so that a retry resumes from what is on disk.
    file.flush().await.map_err(io)?;
    file.sync_all().await.map_err(io)?;
    r?;
    if expected.is_some_and(|e| e != have) {
        return Err(Step::Retry(MlError::Offline("connection closed early".into())));
    }
    if size.is_some_and(|s| s != have) {
        let _ = tokio::fs::remove_file(part).await;
        return Err(Step::Fatal(MlError::ModelFailed(format!(
            "{}: got {have} bytes, expected {}",
            name(part),
            size.unwrap_or(0)
        ))));
    }
    Ok(())
}

pub async fn hash_file(path: &Path, cancel: &CancellationToken) -> Result<String> {
    let mut f = tokio::fs::File::open(path).await?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if cancel.is_cancelled() {
            return Err(MlError::Cancelled);
        }
        let n = f.read(&mut buf).await?;
        if n == 0 {
            return Ok(crate::hex(&h.finalize()));
        }
        h.update(&buf[..n]);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };
    use tokio::net::TcpListener;

    /// Tiny HTTP server with Range support. `cut` closes the first connection after that many body
    /// bytes.
    pub(crate) async fn serve(
        body: Vec<u8>,
        cut: Option<usize>,
    ) -> (String, Arc<AtomicUsize>, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let paths = Arc::new(Mutex::new(vec![]));
        let (h, p) = (hits.clone(), paths.clone());
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = l.accept().await else { return };
                let n = h.fetch_add(1, Ordering::SeqCst);
                let (body, p) = (body.clone(), p.clone());
                tokio::spawn(async move {
                    let mut req = vec![0u8; 4096];
                    let got = s.read(&mut req).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&req[..got]).to_lowercase();
                    p.lock().unwrap().push(req.split(' ').nth(1).unwrap_or("").to_string());
                    let from = req
                        .lines()
                        .find_map(|l| l.strip_prefix("range: bytes="))
                        .and_then(|r| r.trim_end_matches('-').parse::<usize>().ok())
                        .unwrap_or(0);
                    let rest = &body[from.min(body.len())..];
                    let status = if from > 0 {
                        format!(
                            "206 Partial Content\r\nContent-Range: bytes {from}-{}/{}",
                            body.len() - 1,
                            body.len()
                        )
                    } else {
                        "200 OK".into()
                    };
                    let _ = s.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", rest.len()).as_bytes()).await;
                    let end = match cut {
                        Some(c) if n == 0 => c.min(rest.len()),
                        _ => rest.len(),
                    };
                    let _ = s.write_all(&rest[..end]).await;
                    let _ = s.shutdown().await;
                });
            }
        });
        (format!("http://{addr}/f.bin"), hits, paths)
    }

    #[tokio::test]
    async fn resumes_after_a_dropped_connection_and_verifies() {
        let body: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let sha = crate::hex(&Sha256::digest(&body));
        let (url, hits, _) = serve(body.clone(), Some(100_000)).await;
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("a/f.bin");
        fetch(
            &client(),
            &url,
            &dest,
            Some(&sha),
            Some(body.len() as u64),
            &CancellationToken::new(),
            &|_| {},
            &|_| {},
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), body);
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        assert!(!part_path(&dest).exists());
    }
    #[tokio::test]
    async fn stale_partial_is_replaced_and_a_wrong_checksum_fails() {
        let body = vec![1u8; 5000];
        let sha = crate::hex(&Sha256::digest(&body));
        let (url, ..) = serve(body.clone(), None).await;
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("f.bin");
        std::fs::write(part_path(&dest), vec![9u8; 1000]).unwrap();
        fetch(
            &client(),
            &url,
            &dest,
            Some(&sha),
            None,
            &CancellationToken::new(),
            &|_| {},
            &|_| {},
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), body);
        let bad = d.path().join("bad.bin");
        assert!(matches!(
            fetch(
                &client(),
                &url,
                &bad,
                Some("00"),
                None,
                &CancellationToken::new(),
                &|_| {},
                &|_| {}
            )
            .await,
            Err(MlError::ModelFailed(_))
        ));
        assert!(!bad.exists());
    }
    /// The first attempt is stopped while a scanner holds the file; the second one needs no
    /// download.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_held_file_is_kept_and_used_later() {
        use std::os::windows::fs::OpenOptionsExt;
        let body = vec![3u8; 5000];
        let sha = crate::hex(&Sha256::digest(&body));
        let (url, hits, _) = serve(body.clone(), None).await;
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("f.bin");
        std::fs::write(part_path(&dest), &body).unwrap();
        // Others may read, nobody may rename.
        let lock =
            std::fs::OpenOptions::new().read(true).share_mode(1).open(part_path(&dest)).unwrap();
        let (c, told) = (CancellationToken::new(), Arc::new(AtomicUsize::new(0)));
        let (c2, t) = (c.clone(), told.clone());
        let r = fetch(&client(), &url, &dest, Some(&sha), Some(5000), &c, &|_| {}, &move |w| {
            t.fetch_add(1, Ordering::SeqCst);
            if w {
                c2.cancel()
            }
        })
        .await;
        assert!(
            matches!(r, Err(MlError::Cancelled))
                && told.load(Ordering::SeqCst) == 2
                && part_path(&dest).exists()
        );
        drop(lock);
        fetch(
            &client(),
            &url,
            &dest,
            Some(&sha),
            Some(5000),
            &CancellationToken::new(),
            &|_| {},
            &|_| {},
        )
        .await
        .unwrap();
        assert_eq!((std::fs::read(&dest).unwrap(), hits.load(Ordering::SeqCst)), (body, 0));
    }
    #[tokio::test]
    async fn cancel_keeps_the_partial_file() {
        let (url, ..) = serve(vec![0; 1 << 20], None).await;
        let d = tempfile::tempdir().unwrap();
        let c = CancellationToken::new();
        let c2 = c.clone();
        let r = fetch(
            &client(),
            &url,
            &d.path().join("x"),
            None,
            None,
            &c,
            &move |n| {
                if n > 0 {
                    c2.cancel()
                }
            },
            &|_| {},
        )
        .await;
        assert!(matches!(r, Err(MlError::Cancelled)));
        assert!(d.path().join("x.part").exists());
    }
}
