//! Getting a model's file: resumed where an earlier try stopped, and put in its place only once
//! its checksum is right. Progress goes to stdout, one JSON object a line.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

use serde::Serialize;
use sha2::{Digest, Sha256};

const REPORT_EVERY: Duration = Duration::from_millis(250);
/// No byte for this long: the connection is as good as gone, even if nobody said so.
const STALLED: Duration = Duration::from_secs(4);
/// So many connections in a row that brought next to nothing end the download.
const TRIES: u32 = 12;
const WORTHWHILE: u64 = 1024 * 1024;
const RETRY_AFTER: Duration = Duration::from_millis(300);
/// Left free besides the model.
const SPARE: u64 = 64 * 1024 * 1024;

pub struct Download {
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub to: PathBuf,
}

#[derive(Serialize)]
#[serde(tag = "event", rename_all = "kebab-case")]
enum Event {
    Progress { done: u64 },
    Finished,
    Failed { reason: Reason, done: u64, free: Option<u64> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    /// The connection broke off or there was none.
    Connection,
    /// The server does not have the file or refuses it.
    Refused,
    Space,
    /// What arrived is not the file expected; it is thrown away.
    Checksum,
    Disk,
}

struct Failure {
    reason: Reason,
    free: Option<u64>,
}

impl From<Reason> for Failure {
    fn from(reason: Reason) -> Self {
        Self { reason, free: None }
    }
}

/// Where an unfinished file waits.
pub fn partial(to: &Path) -> PathBuf {
    let mut name = to.file_name().unwrap_or_default().to_owned();
    name.push(".part");
    to.with_file_name(name)
}

/// Returns whether the file is there now.
pub fn download(what: &Download) -> bool {
    let part = partial(&what.to);
    match fetch(what, &part) {
        Ok(()) => {
            send(&Event::Finished);
            true
        }
        Err(Failure { reason, free }) => {
            let done = part.metadata().map_or(0, |file| file.len());
            send(&Event::Failed { reason, done, free });
            false
        }
    }
}

fn disk(error: &std::io::Error) -> Reason {
    if error.kind() == ErrorKind::StorageFull { Reason::Space } else { Reason::Disk }
}

fn fetch(what: &Download, part: &Path) -> Result<(), Failure> {
    if what.to.exists() {
        return Ok(());
    }
    let dir = what.to.parent().ok_or(Reason::Disk)?;
    std::fs::create_dir_all(dir).map_err(|error| disk(&error))?;
    // Two models share a file, and their downloads may want it at once: the second waits for
    // the first and finds it done.
    let lock = OpenOptions::new().create(true).append(true).open(part);
    let lock = lock.map_err(|error| disk(&error))?;
    let _ = rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive);
    if what.to.exists() {
        // Made just now, unless it is the first one's, renamed.
        let _ = std::fs::remove_file(part);
        return Ok(());
    }
    let (mut digest, mut done) = already_there(part, what.size)?;
    send(&Event::Progress { done });
    if done < what.size {
        let free = rustix::fs::statvfs(dir).map(|disk| disk.f_bavail * disk.f_frsize).ok();
        if free.is_some_and(|free| free < what.size - done + SPARE) {
            return Err(Failure { reason: Reason::Space, free });
        }
        receive(what, part, &mut digest, &mut done)?;
    }
    if done < what.size {
        return Err(Reason::Connection.into());
    }
    let sum: String = digest.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    if done != what.size || sum != what.sha256 {
        let _ = std::fs::remove_file(part);
        return Err(Reason::Checksum.into());
    }
    std::fs::rename(part, &what.to).map_err(|error| disk(&error))?;
    Ok(())
}

/// What an earlier try left, already counted into the checksum.
fn already_there(part: &Path, size: u64) -> Result<(Sha256, u64), Failure> {
    let mut digest = Sha256::new();
    let mut file = match File::open(part) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok((digest, 0)),
        Err(error) => return Err(disk(&error).into()),
    };
    let done = std::io::copy(&mut file, &mut digest).map_err(|error| disk(&error))?;
    if done > size {
        std::fs::remove_file(part).map_err(|error| disk(&error))?;
        return Ok((Sha256::new(), 0));
    }
    Ok((digest, done))
}

/// Keeps connecting until the file is whole: on some networks every other connection freezes
/// after a few kilobytes, and the next one is fine.
fn receive(
    what: &Download,
    part: &Path,
    digest: &mut Sha256,
    done: &mut u64,
) -> Result<(), Failure> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(10)))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        // A new connection each time, not the frozen one again.
        .max_idle_connections(0)
        .build()
        .into();
    let mut useless = 0;
    while *done < what.size {
        let before = *done;
        match receive_some(&agent, what, part, digest, done) {
            Ok(()) if *done >= what.size => break,
            Ok(()) | Err(Failure { reason: Reason::Connection, .. }) => {}
            Err(failure) => return Err(failure),
        }
        if *done >= before + WORTHWHILE {
            useless = 0;
            continue;
        }
        useless += 1;
        if useless == TRIES {
            return Err(Reason::Connection.into());
        }
        std::thread::sleep(RETRY_AFTER);
    }
    Ok(())
}

/// One connection, for as long as it brings anything.
fn receive_some(
    agent: &ureq::Agent,
    what: &Download,
    part: &Path,
    digest: &mut Sha256,
    done: &mut u64,
) -> Result<(), Failure> {
    let mut request = agent.get(&what.url).header("Accept-Encoding", "identity");
    if *done > 0 {
        request = request.header("Range", format!("bytes={done}-"));
    }
    let response = request.call().map_err(|error| match error {
        ureq::Error::StatusCode(status) if status < 500 && status != 429 => Reason::Refused,
        _ => Reason::Connection,
    })?;
    if *done > 0 && response.status() != 206 {
        // The server sends it all again.
        std::fs::remove_file(part).map_err(|error| disk(&error))?;
        *digest = Sha256::new();
        *done = 0;
    }
    let mut file =
        OpenOptions::new().create(true).append(true).open(part).map_err(|error| disk(&error))?;

    // Reads have no time limit of their own, so they happen on a thread that can be left behind.
    let (chunks, arrived) = sync_channel::<Vec<u8>>(4);
    let mut body = response.into_body().into_reader();
    std::thread::spawn(move || {
        loop {
            let mut chunk = vec![0; 256 * 1024];
            match body.read(&mut chunk) {
                Ok(read) if read > 0 => chunk.truncate(read),
                _ => return,
            }
            if chunks.send(chunk).is_err() {
                return;
            }
        }
    });
    let mut reported = Instant::now();
    while let Ok(chunk) = arrived.recv_timeout(STALLED) {
        file.write_all(&chunk).map_err(|error| disk(&error))?;
        digest.update(&chunk);
        *done += chunk.len() as u64;
        if reported.elapsed() >= REPORT_EVERY {
            reported = Instant::now();
            send(&Event::Progress { done: *done });
        }
    }
    send(&Event::Progress { done: *done });
    Ok(())
}

fn send(event: &Event) {
    let mut out = std::io::stdout().lock();
    // Nobody listens any more when this fails: the download goes on and is found next time.
    if let Ok(line) = serde_json::to_string(event) {
        let _ = writeln!(out, "{line}").and_then(|()| out.flush());
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    const BODY: &[u8] = b"the weights of a very small model";

    /// Serves `BODY` from where it is asked to, `most` bytes a connection, `times` times.
    fn server(most: usize, times: usize) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for _ in 0..times {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut byte = [0];
                while !request.ends_with(b"\r\n\r\n") {
                    stream.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                let request = String::from_utf8(request).unwrap().to_lowercase();
                let from = request
                    .split_once("range: bytes=")
                    .map_or(0, |(_, rest)| rest.split('-').next().unwrap().parse().unwrap());
                let rest = &BODY[from..];
                let status = if from > 0 { "206 Partial Content" } else { "200 OK" };
                write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n", rest.len())
                    .unwrap();
                stream.write_all(&rest[..most.min(rest.len())]).unwrap();
            }
        });
        format!("http://{address}/model")
    }

    fn sum(body: &[u8]) -> String {
        Sha256::digest(body).iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn what(url: String, dir: &Path) -> Download {
        Download { url, sha256: sum(BODY), size: BODY.len() as u64, to: dir.join("model") }
    }

    #[test]
    fn a_broken_download_goes_on_where_it_stopped() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!download(&what(server(10, 1), dir.path())));
        assert!(!dir.path().join("model").exists());
        assert_eq!(std::fs::read(dir.path().join("model.part")).unwrap(), &BODY[..10]);
        assert!(download(&what(server(usize::MAX, 1), dir.path())));
        assert_eq!(std::fs::read(dir.path().join("model")).unwrap(), BODY);
        assert!(!dir.path().join("model.part").exists());
    }

    #[test]
    fn a_connection_that_breaks_off_is_followed_by_another() {
        let dir = tempfile::tempdir().unwrap();
        assert!(download(&what(server(10, 4), dir.path())));
        assert_eq!(std::fs::read(dir.path().join("model")).unwrap(), BODY);
    }

    #[test]
    fn a_file_with_another_checksum_is_thrown_away() {
        let dir = tempfile::tempdir().unwrap();
        let mut wrong = what(server(usize::MAX, 1), dir.path());
        wrong.sha256 = sum(b"something else");
        assert!(!download(&wrong));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
