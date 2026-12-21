//! `florn app` (RFC 005 rule 33, RFC 006 control C25; PR-74a): the runner serves the browser
//! application, for one person on this computer. The release builds embed the application
//! (`build.rs`); this module serves those bytes on 127.0.0.1 and nothing else.
//!
//! What it never does: listen on another address; read a file (every answer is a slice of the
//! table built into the binary, found by exact path); list a folder; decode a path; answer a
//! method other than GET and HEAD; read a request longer than the limits of [`request`]; keep a
//! connection open after its answer; hold more than [`MAX_CONNECTIONS`] connections at once. It
//! sends the headers of RFC 005 rule 33 and the media types of `ci/browser/serve.js` (the test
//! server of the browser checks) and `ci/serve.py` (the bundle's server): a test holds the lists
//! equal to the first.
//!
//! The table is empty in a build from source (`cargo install florn`): the command then says where
//! to get the application, and serves nothing.

pub mod request;

use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use request::{Method, Parsed, Refusal};

/// The files the build embedded, as `(path, bytes)`: empty in a build from source.
mod embedded {
    include!(concat!(env!("OUT_DIR"), "/app_files.rs"));
}

/// A table of served files: exact paths, as `/index.html`.
pub type Files = &'static [(&'static str, &'static [u8])];

/// The files this build holds.
pub fn files() -> Files {
    embedded::FILES
}

/// The port of `serve.py` and of the test server, when none is given.
pub const DEFAULT_PORT: u16 = 8765;
/// The most connections served at once; a connection beyond it is closed unanswered.
pub const MAX_CONNECTIONS: usize = 64;
/// What the client still sends after the answer is read for no more than this many bytes.
const DRAIN_LIMIT: usize = 256 * 1024;

/// The time a connection may take, each **in total** and not per read or write: a client that
/// sends or reads a byte at a time gets no more than the whole. Loopback is every user's of the
/// computer, and the connections are few (RFC 006 C25).
#[derive(Clone, Copy, Debug)]
pub struct Deadlines {
    /// From the accept to the end of the request's head.
    pub head: Duration,
    /// From the first byte of the answer to its last.
    pub answer: Duration,
    /// From the end of the answer to the end of what the client still sends.
    pub drain: Duration,
}

/// The deadlines of the command: 10 seconds, 30 seconds and 2 seconds.
pub const DEADLINES: Deadlines = Deadlines {
    head: Duration::from_secs(10),
    answer: Duration::from_secs(30),
    drain: Duration::from_secs(2),
};

/// What is left of `total` since `start`, or `None` when none is.
fn left(start: Instant, total: Duration) -> Option<Duration> {
    total.checked_sub(start.elapsed()).filter(|d| !d.is_zero())
}

/// The media types of `TYPES` in `ci/browser/serve.js`; anything else is a plain byte stream.
pub const TYPES: &[(&str, &str)] = &[
    (".html", "text/html; charset=utf-8"),
    (".js", "text/javascript; charset=utf-8"),
    (".css", "text/css; charset=utf-8"),
    (".wasm", "application/wasm"),
    (".toml", "text/plain; charset=utf-8"),
    (".json", "application/json"),
    (".webmanifest", "application/manifest+json"),
    (".png", "image/png"),
    (".svg", "image/svg+xml"),
];

/// The content policy and the isolation headers of `HEADERS` in `ci/browser/serve.js`, on every
/// answer, an error included.
pub const HEADERS: &[(&str, &str)] = &[
    ("Cross-Origin-Opener-Policy", "same-origin"),
    ("Cross-Origin-Embedder-Policy", "require-corp"),
    (
        "Content-Security-Policy",
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; style-src 'self'; img-src 'self'",
    ),
];

/// The media type of a served path.
pub fn media_type(path: &str) -> &'static str {
    let ext = path.rfind('.').map(|i| &path[i..]).unwrap_or("");
    TYPES
        .iter()
        .find(|(e, _)| *e == ext)
        .map(|(_, t)| *t)
        .unwrap_or("application/octet-stream")
}

/// Listen on the loopback address and nothing else. `port` 0 picks a free one.
pub fn listen(port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
}

/// Serve `files` on `listener` for ever, with the deadlines of the command.
pub fn serve(listener: TcpListener, files: Files) {
    serve_with(listener, files, DEADLINES)
}

/// [`serve`] with other deadlines: the tests' (short ones).
pub fn serve_with(listener: TcpListener, files: Files, deadlines: Deadlines) {
    let open = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            // A persistent error (no file descriptor left) must not spin a core.
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        if open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            open.fetch_sub(1, Ordering::SeqCst);
            continue; // dropped: closed with no answer
        }
        let spawned = std::thread::Builder::new().spawn({
            let open = Arc::clone(&open);
            move || {
                let _ = answer(stream, files, deadlines);
                open.fetch_sub(1, Ordering::SeqCst);
            }
        });
        if spawned.is_err() {
            open.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Read one request from the connection and answer it. The connection is closed after.
fn answer(mut stream: TcpStream, files: Files, deadlines: Deadlines) -> std::io::Result<()> {
    let accepted = Instant::now();
    let mut head = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    let parsed = loop {
        match request::parse(&head) {
            Parsed::More => {}
            done => break done,
        }
        // Each read waits for what is left of the head's time, so that a byte at a time buys none.
        let Some(rest) = left(accepted, deadlines.head) else {
            return Ok(());
        };
        stream.set_read_timeout(Some(rest))?;
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            return Ok(()); // closed before a request: nothing to answer
        }
        head.extend_from_slice(&chunk[..n]);
    };
    let reply = match parsed {
        Parsed::More => unreachable!("the loop leaves with a decision"),
        Parsed::Refused(why) => refusal(why),
        Parsed::Done(req) => match files
            .iter()
            .find(|(p, _)| *p == request::table_key(&req.path))
        {
            Some((path, bytes)) => found(path, bytes, req.method),
            None => not_found(req.method),
        },
    };
    let started = Instant::now();
    let mut sent = 0;
    while sent < reply.len() {
        let Some(rest) = left(started, deadlines.answer) else {
            return Ok(()); // a client that does not read: dropped
        };
        stream.set_write_timeout(Some(rest))?;
        let n = stream.write(&reply[sent..])?;
        if n == 0 {
            return Ok(());
        }
        sent += n;
    }
    stream.flush()?;
    // Close the way that lets the browser read the answer: end our side, then read what the
    // client is still sending (a request refused at its first bytes is often not all sent) for a
    // moment and a little, so that the close does not reset the connection under the answer.
    stream.shutdown(Shutdown::Write)?;
    let draining = Instant::now();
    let mut drained = 0usize;
    while drained < DRAIN_LIMIT {
        let Some(rest) = left(draining, deadlines.drain) else {
            break;
        };
        stream.set_read_timeout(Some(rest))?;
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => drained += n,
        }
    }
    Ok(())
}

/// The bytes of an answer: the status line, the headers and, unless `body` is `None`, the body.
fn message(
    status: (u16, &str),
    content_type: &str,
    length: usize,
    extra: &[(&str, &str)],
    body: Option<&[u8]>,
) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {} {}\r\n", status.0, status.1);
    out.push_str(&format!(
        "Content-Type: {content_type}\r\nContent-Length: {length}\r\n"
    ));
    // Revalidated on every request, as the test server does, and storable by the service
    // worker's cache.
    out.push_str("Cache-Control: no-cache\r\nConnection: close\r\n");
    for (name, value) in HEADERS.iter().chain(extra) {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str("\r\n");
    let mut bytes = out.into_bytes();
    if let Some(body) = body {
        bytes.extend_from_slice(body);
    }
    bytes
}

fn found(path: &str, bytes: &[u8], method: Method) -> Vec<u8> {
    let body = (method == Method::Get).then_some(bytes);
    message((200, "OK"), media_type(path), bytes.len(), &[], body)
}

fn not_found(method: Method) -> Vec<u8> {
    let text = b"not found";
    let body = (method == Method::Get).then_some(&text[..]);
    message(
        (404, "Not Found"),
        "text/plain; charset=utf-8",
        text.len(),
        &[],
        body,
    )
}

fn refusal(why: Refusal) -> Vec<u8> {
    let (code, reason) = why.status();
    let extra: &[(&str, &str)] = if why == Refusal::Method {
        &[("Allow", "GET, HEAD")]
    } else {
        &[]
    };
    let text = reason.as_bytes();
    message(
        (code, reason),
        "text/plain; charset=utf-8",
        text.len(),
        extra,
        Some(text),
    )
}

#[cfg(test)]
mod tests;
