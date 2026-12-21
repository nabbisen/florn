use super::*;
use std::io::{Read, Write};
use std::net::TcpStream;

static TABLE: Files = &[
    ("/index.html", b"<!doctype html>page"),
    ("/app.js", b"let a = 1;"),
    ("/florn_host.wasm", b"\0asm\x01\0\0\0"),
    ("/shell.css", b"body {}"),
    ("/scenarios/echo.toml", b"name = 'echo'"),
    ("/data.bin", b"\x01\x02\x03"),
];

/// A server on a free port of the loopback address, with the table above.
fn start() -> u16 {
    let listener = listen(0).expect("listen");
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || serve(listener, TABLE));
    port
}

struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Send the bytes as they are and read the answer to the end of the connection.
fn ask(port: u16, bytes: &[u8]) -> Answer {
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    s.write_all(bytes).unwrap();
    let mut all = Vec::new();
    s.read_to_end(&mut all).expect("read the answer");
    let split = all
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("an answer has a head");
    let head = String::from_utf8(all[..split].to_vec()).unwrap();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers = lines
        .map(|l| {
            let (n, v) = l.split_once(": ").expect("a header line");
            (n.to_string(), v.to_string())
        })
        .collect();
    Answer {
        status,
        headers,
        body: all[split + 4..].to_vec(),
    }
}

fn get(port: u16, path: &str) -> Answer {
    ask(
        port,
        format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").as_bytes(),
    )
}

fn carries_the_headers(a: &Answer, what: &str) {
    for (name, value) in HEADERS {
        assert_eq!(a.header(name), Some(*value), "{what}: {name}");
    }
    assert_eq!(a.header("Cache-Control"), Some("no-cache"), "{what}");
    assert_eq!(a.header("Connection"), Some("close"), "{what}");
}

/// The two lists of `ci/browser/serve.js`, read from its text: the file the browser checks run
/// against. The media types and the headers of `florn app` are those, or a person gets a page the
/// checks never saw.
fn serve_js() -> String {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ci/browser/serve.js");
    std::fs::read_to_string(path).expect("ci/browser/serve.js")
}

fn quoted(rest: &str) -> Option<(&str, &str)> {
    let rest = rest.trim_start().strip_prefix('"')?;
    let end = rest.find('"')?;
    Some((&rest[..end], &rest[end + 1..]))
}

fn js_types(text: &str) -> Vec<(String, String)> {
    let block = text
        .split("export const TYPES = {")
        .nth(1)
        .expect("TYPES")
        .split("};")
        .next()
        .unwrap();
    block
        .lines()
        .filter_map(|l| {
            let (ext, rest) = quoted(l)?;
            let (value, _) = quoted(rest.trim_start().strip_prefix(':')?)?;
            Some((ext.to_string(), value.to_string()))
        })
        .collect()
}

fn js_header(text: &str, name: &str) -> String {
    let at = text
        .find(&format!("\"{name}\":"))
        .unwrap_or_else(|| panic!("{name} in serve.js"));
    let rest = &text[at + name.len() + 3..];
    let (value, _) = quoted(rest.trim_start().strip_prefix(':').unwrap_or(rest)).expect("a value");
    value.to_string()
}

#[test]
fn the_media_types_are_those_of_the_test_server() {
    let js = js_types(&serve_js());
    assert!(js.len() >= 9, "read {} types from serve.js", js.len());
    let ours: Vec<(String, String)> = TYPES
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    assert_eq!(ours, js);
}

#[test]
fn the_headers_are_those_of_the_test_server() {
    let text = serve_js();
    for (name, value) in HEADERS {
        assert_eq!(&js_header(&text, name), value, "{name}");
    }
    assert_eq!(
        HEADERS.len(),
        3,
        "serve.js sets three headers beside the cache's"
    );
}

#[test]
fn a_type_outside_the_list_is_a_byte_stream() {
    assert_eq!(media_type("/data.bin"), "application/octet-stream");
    assert_eq!(media_type("/no-extension"), "application/octet-stream");
    assert_eq!(media_type("/florn_host.wasm"), "application/wasm");
    assert_eq!(media_type("/a.js"), "text/javascript; charset=utf-8");
}

#[test]
fn every_file_is_served_with_its_headers_and_type() {
    let port = start();
    for (path, bytes) in TABLE {
        let a = get(port, path);
        assert_eq!(a.status, 200, "{path}");
        assert_eq!(a.body, *bytes, "{path}");
        assert_eq!(a.header("Content-Type"), Some(media_type(path)), "{path}");
        assert_eq!(
            a.header("Content-Length"),
            Some(bytes.len().to_string().as_str()),
            "{path}"
        );
        carries_the_headers(&a, path);
    }
    let root = get(port, "/");
    assert_eq!(
        (root.status, root.body.as_slice()),
        (200, &b"<!doctype html>page"[..])
    );
    assert_eq!(
        root.header("Content-Type"),
        Some("text/html; charset=utf-8")
    );
}

#[test]
fn head_answers_the_headers_of_get_and_no_body() {
    let port = start();
    for (path, bytes) in TABLE {
        let a = ask(port, format!("HEAD {path} HTTP/1.1\r\n\r\n").as_bytes());
        assert_eq!(a.status, 200, "{path}");
        assert!(a.body.is_empty(), "{path}");
        assert_eq!(
            a.header("Content-Length"),
            Some(bytes.len().to_string().as_str()),
            "{path}"
        );
        carries_the_headers(&a, path);
    }
    let missing = ask(port, b"HEAD /nothing HTTP/1.1\r\n\r\n");
    assert_eq!((missing.status, missing.body.len()), (404, 0));
}

#[test]
fn a_query_does_not_change_the_path_and_http_1_0_is_answered() {
    let port = start();
    assert_eq!(
        get(port, "/index.html?scenario=echo-pair&seed=42").status,
        200
    );
    assert_eq!(get(port, "/app.js#top").status, 200);
    let a = ask(port, b"GET /app.js HTTP/1.0\r\n\r\n");
    assert_eq!((a.status, a.body.as_slice()), (200, &b"let a = 1;"[..]));
}

#[test]
fn a_path_outside_the_table_is_not_found_with_the_headers() {
    let port = start();
    for path in [
        "/missing",
        "/serve.py",
        "/../secret",
        "/..",
        "/%2e%2e/secret",
        "/%2E%2E/secret",
        "/..%2fsecret",
        "/scenarios/../index.html",
        "/scenarios/%2e%2e/index.html",
        "/./index.html",
        "//index.html",
        "/index.html/",
        "/INDEX.HTML",
        "/index.html%00",
        "/index%2ehtml",
        "/scenarios/",
        "/scenarios",
        "\\index.html",
        "/%",
        "/..\\secret",
    ] {
        let a = get(port, path);
        let want = if path.starts_with('/') { 404 } else { 400 };
        assert_eq!(a.status, want, "{path}");
        carries_the_headers(&a, path);
        assert!(
            !a.body.windows(5).any(|w| w == b"</htm" || w == b"let a"),
            "{path} leaked a file"
        );
    }
}

#[test]
fn a_method_other_than_get_and_head_is_refused() {
    let port = start();
    for method in [
        "POST", "PUT", "DELETE", "PATCH", "OPTIONS", "TRACE", "CONNECT", "PROPFIND",
    ] {
        let a = ask(
            port,
            format!("{method} /index.html HTTP/1.1\r\nContent-Length: 0\r\n\r\n").as_bytes(),
        );
        assert_eq!(a.status, 405, "{method}");
        assert_eq!(a.header("Allow"), Some("GET, HEAD"), "{method}");
        carries_the_headers(&a, method);
    }
    // A body after the head is not read as another request.
    let a = ask(
        port,
        b"POST /index.html HTTP/1.1\r\nContent-Length: 29\r\n\r\nGET /index.html HTTP/1.1\r\n\r\n",
    );
    assert_eq!(a.status, 405);
    // Not a method: lower case, a number, nothing.
    for line in [
        "get /index.html HTTP/1.1",
        "G3T /index.html HTTP/1.1",
        " /index.html HTTP/1.1",
    ] {
        assert_eq!(
            ask(port, format!("{line}\r\n\r\n").as_bytes()).status,
            400,
            "{line}"
        );
    }
}

#[test]
fn a_request_that_cannot_be_read_is_refused() {
    let port = start();
    let long_line = format!("GET /{} HTTP/1.1\r\n\r\n", "a".repeat(request::MAX_LINE));
    assert_eq!(ask(port, long_line.as_bytes()).status, 414);
    // A line that never ends is refused at its limit, without waiting for its end.
    let endless = vec![b'a'; request::MAX_LINE + 1];
    assert_eq!(ask(port, &endless).status, 414);
    let big_head = format!(
        "GET /index.html HTTP/1.1\r\nX: {}\r\n\r\n",
        "a".repeat(request::MAX_HEAD)
    );
    assert_eq!(ask(port, big_head.as_bytes()).status, 431);
    let many: String = (0..=request::MAX_HEADERS)
        .map(|i| format!("H{i}: v\r\n"))
        .collect();
    assert_eq!(
        ask(
            port,
            format!("GET /index.html HTTP/1.1\r\n{many}\r\n").as_bytes()
        )
        .status,
        431
    );
    for (bytes, want) in [
        (&b"GET /index.html HTTP/2.0\r\n\r\n"[..], 505),
        (b"GET /index.html HTTP/1.2\r\n\r\n", 505),
        (b"GET /index.html HTTP/x\r\n\r\n", 400),
        (b"GET /index.html\r\n\r\n", 400),
        (b"GET  /index.html HTTP/1.1\r\n\r\n", 400),
        (b"GET /index.html HTTP/1.1 extra\r\n\r\n", 400),
        (b"GET http://127.0.0.1/index.html HTTP/1.1\r\n\r\n", 400),
        (b"GET * HTTP/1.1\r\n\r\n", 400),
        (b"GET index.html HTTP/1.1\r\n\r\n", 400),
        (b"GET /a\x00b HTTP/1.1\r\n\r\n", 400),
        (b"GET /\xc3\xa9 HTTP/1.1\r\n\r\n", 400),
        (b"GET /index.html HTTP/1.1\nHost: x\n\n", 400),
        (b"GET /index.html HTTP/1.1\r\nno colon\r\n\r\n", 400),
        (b"GET /index.html HTTP/1.1\r\n: nameless\r\n\r\n", 400),
        (b"GET /index.html HTTP/1.1\r\nA: b\r\n folded\r\n\r\n", 400),
        (b"GET /index.html HTTP/1.1\r\nA: b\x01\r\n\r\n", 400),
    ] {
        let a = ask(port, bytes);
        assert_eq!(a.status, want, "{:?}", String::from_utf8_lossy(bytes));
        carries_the_headers(&a, "a refusal");
    }
}

#[test]
fn a_request_cut_short_is_dropped_and_the_server_goes_on() {
    let port = start();
    for cut in [&b"GET /index"[..], b"GET /index.html HTTP/1.1\r\nHost", b""] {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(cut).unwrap();
        drop(s);
    }
    assert_eq!(get(port, "/index.html").status, 200);
}

#[test]
fn it_listens_on_the_loopback_address_only() {
    let listener = listen(0).expect("listen");
    let addr = listener.local_addr().unwrap();
    assert_eq!(addr.ip(), std::net::IpAddr::from(Ipv4Addr::LOCALHOST));
    assert!(addr.ip().is_loopback());
    // The address is the function's, not an argument: there is no way to ask for another.
    let again = listen(addr.port());
    assert!(
        again.is_err(),
        "the port is taken, and the error is the caller's to report"
    );
}

#[test]
fn connections_beyond_the_limit_are_closed_unanswered_and_the_server_recovers() {
    let port = start();
    // Hold the most connections open with nothing sent.
    let held: Vec<TcpStream> = (0..MAX_CONNECTIONS)
        .map(|_| TcpStream::connect(("127.0.0.1", port)).unwrap())
        .collect();
    // The server counts a connection when it accepts it: give it the moment to accept them all.
    std::thread::sleep(Duration::from_millis(500));
    let mut extra = TcpStream::connect(("127.0.0.1", port)).unwrap();
    extra
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    extra
        .write_all(b"GET /index.html HTTP/1.1\r\n\r\n")
        .unwrap_or_default();
    let mut got = Vec::new();
    let _ = extra.read_to_end(&mut got);
    assert!(
        got.is_empty(),
        "a connection beyond the limit was answered: {} bytes",
        got.len()
    );
    drop(held);
    // The slots come free as the held connections are seen to be closed.
    let mut status = 0;
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(b"GET /index.html HTTP/1.1\r\n\r\n")
            .unwrap_or_default();
        let mut all = Vec::new();
        let _ = s.read_to_end(&mut all);
        if all.starts_with(b"HTTP/1.1 200") {
            status = 200;
            break;
        }
    }
    assert_eq!(status, 200, "the server did not recover");
}

#[cfg(not(florn_app_embedded))]
#[test]
fn a_build_from_source_holds_nothing_and_says_where_to_get_the_application() {
    assert!(files().is_empty());
    let args = crate::parse_args(&["app".into()]).unwrap();
    let err = crate::cmd_app(&args).unwrap_err();
    assert!(err.contains("built from source"), "{err}");
    assert!(err.contains("/releases/latest"), "{err}");
    assert!(err.contains("serve.py"), "{err}");
}

#[cfg(florn_app_embedded)]
#[test]
fn an_embedded_table_is_the_bundles_files_without_serve_py() {
    let paths: Vec<&str> = files().iter().map(|(p, _)| *p).collect();
    assert!(paths.contains(&"/index.html"), "{paths:?}");
    assert!(paths.contains(&"/florn_host.wasm") && paths.contains(&"/scenarios/digests.toml"));
    assert!(
        !paths.contains(&"/serve.py"),
        "the bundle's server is not served"
    );
    assert!(
        paths
            .iter()
            .all(|p| p.starts_with('/') && !p.contains(".."))
    );
    assert!(files().iter().all(|(_, b)| !b.is_empty()));
}

#[test]
fn florn_app_takes_no_file_and_a_port_that_is_a_number() {
    let args = crate::parse_args(&["app".into(), "scenario.toml".into()]).unwrap();
    assert!(crate::cmd_app(&args).unwrap_err().contains("takes no file"));
    assert!(crate::parse_args(&["app".into(), "--port".into(), "99999".into()]).is_err());
    assert!(crate::parse_args(&["app".into(), "--port".into(), "x".into()]).is_err());
    let args = crate::parse_args(&["app".into(), "--port".into(), "0".into()]).unwrap();
    assert_eq!(args.port, Some(0));
}

#[test]
fn the_connection_limit_is_the_number_the_rfc_states() {
    assert_eq!(MAX_CONNECTIONS, 64);
    assert_eq!(DEFAULT_PORT, 8765);
}

fn start_with(files: Files, deadlines: Deadlines) -> u16 {
    let listener = listen(0).expect("listen");
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || serve_with(listener, files, deadlines));
    port
}

const SHORT: Deadlines = Deadlines {
    head: Duration::from_secs(1),
    answer: Duration::from_secs(1),
    drain: Duration::from_secs(1),
};

#[test]
fn the_shipped_deadlines_are_the_numbers_the_rfc_states() {
    assert_eq!(DEADLINES.head, Duration::from_secs(10));
    assert_eq!(DEADLINES.answer, Duration::from_secs(30));
    assert_eq!(DEADLINES.drain, Duration::from_secs(2));
    assert_eq!(DRAIN_LIMIT, 256 * 1024);
}

/// The head's time is in total: a client that sends a byte every 300 ms, which no single read
/// would call slow, is dropped at the deadline, and another client is answered meanwhile.
#[test]
fn a_client_that_sends_a_byte_at_a_time_is_dropped_at_the_heads_deadline() {
    let port = start_with(TABLE, SHORT);
    let began = std::time::Instant::now();
    let trickler = std::thread::spawn(move || {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let request = b"GET /index.html HTTP/1.1\r\nX: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        for byte in request {
            if s.write_all(&[*byte]).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(300));
            if began.elapsed() > Duration::from_secs(8) {
                break;
            }
        }
        began.elapsed()
    });
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        get(port, "/index.html").status,
        200,
        "another client waits for the slow one"
    );
    let ended = trickler.join().unwrap();
    // The server drops it at one second; the client learns by a failed write within a few more.
    assert!(
        ended < Duration::from_secs(4),
        "the connection held for {ended:?}"
    );
}

/// The answer's time is in total: a client that asks for a file larger than the sockets hold and
/// reads nothing is dropped at the deadline, not kept for ever.
#[test]
fn a_client_that_does_not_read_the_answer_is_dropped_at_its_deadline() {
    let big: Files = Box::leak(Box::new([(
        "/big.bin",
        Box::leak(vec![7u8; 96 << 20].into_boxed_slice()) as &'static [u8],
    )]));
    let port = start_with(big, SHORT);
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(b"GET /big.bin HTTP/1.1\r\n\r\n").unwrap();
    std::thread::sleep(Duration::from_secs(3));
    // The server has dropped the connection: what is left to read ends, and not in a wait.
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut got = 0usize;
    let mut buf = vec![0u8; 1 << 20];
    let ended = loop {
        match s.read(&mut buf) {
            Ok(0) => break "eof".to_string(),
            Ok(n) => got += n,
            Err(e) => break format!("{:?}", e.kind()),
        }
    };
    assert!(
        got < 96 << 20,
        "the whole answer was written to a client that did not read"
    );
    assert!(
        ended == "eof" || ended == "ConnectionReset",
        "ended by {ended}"
    );
}

/// The drain's time is in total: a client that keeps sending after its refusal is let go.
#[test]
fn a_client_that_goes_on_sending_after_its_answer_is_let_go() {
    let port = start_with(TABLE, SHORT);
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(b"POST /index.html HTTP/1.1\r\n\r\n").unwrap();
    let mut answer = Vec::new();
    s.read_to_end(&mut answer).unwrap();
    assert!(answer.starts_with(b"HTTP/1.1 405"));
    let began = std::time::Instant::now();
    while s.write_all(b"x").is_ok() {
        std::thread::sleep(Duration::from_millis(100));
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "still being read after 5 s"
        );
    }
}
