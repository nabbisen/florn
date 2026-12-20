use super::*;

fn done(bytes: &[u8]) -> Request {
    match parse(bytes) {
        Parsed::Done(r) => r,
        other => panic!("{:?}: {other:?}", String::from_utf8_lossy(bytes)),
    }
}

fn refused(bytes: &[u8]) -> Refusal {
    match parse(bytes) {
        Parsed::Refused(r) => r,
        other => panic!("{:?}: {other:?}", String::from_utf8_lossy(bytes)),
    }
}

#[test]
fn a_get_and_a_head_of_a_path_are_read_with_the_query_cut_off() {
    let r = done(b"GET /index.html HTTP/1.1\r\nHost: 127.0.0.1:8765\r\nAccept: */*\r\n\r\n");
    assert_eq!((r.method, r.path.as_str()), (Method::Get, "/index.html"));
    let r = done(b"HEAD /a/b.js?x=1&y=2 HTTP/1.0\r\n\r\n");
    assert_eq!((r.method, r.path.as_str()), (Method::Head, "/a/b.js"));
    assert_eq!(done(b"GET /a#frag HTTP/1.1\r\n\r\n").path, "/a");
    assert_eq!(done(b"GET /?q HTTP/1.1\r\n\r\n").path, "/");
}

#[test]
fn the_path_is_returned_as_sent() {
    for path in [
        "/%2e%2e/x",
        "/../x",
        "//x",
        "/a%00",
        "/x/.",
        "/ü".trim_end_matches('ü'),
    ] {
        let bytes = format!("GET {path} HTTP/1.1\r\n\r\n");
        assert_eq!(done(bytes.as_bytes()).path, path);
    }
}

#[test]
fn the_root_is_the_page_and_nothing_else_is_renamed() {
    assert_eq!(table_key("/"), "/index.html");
    assert_eq!(table_key("/index.html"), "/index.html");
    assert_eq!(table_key("//"), "//");
    assert_eq!(table_key(""), "");
}

#[test]
fn a_head_that_is_not_complete_asks_for_more_until_a_limit() {
    for part in [
        &b""[..],
        b"GET",
        b"GET / HTTP/1.1",
        b"GET / HTTP/1.1\r\n",
        b"GET / HTTP/1.1\r\nHost: x\r\n",
    ] {
        assert_eq!(
            parse(part),
            Parsed::More,
            "{:?}",
            String::from_utf8_lossy(part)
        );
    }
    assert_eq!(refused(&vec![b'a'; MAX_LINE + 1]), Refusal::LineTooLong);
    let mut long_head = b"GET / HTTP/1.1\r\n".to_vec();
    while long_head.len() < MAX_HEAD {
        long_head.extend_from_slice(
            b"X: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\n",
        );
    }
    assert_eq!(refused(&long_head), Refusal::HeadTooLarge);
}

#[test]
fn the_limits_are_exact() {
    // A request line of exactly MAX_LINE bytes is read; one byte more is not.
    let pad = MAX_LINE - "GET / HTTP/1.1".len();
    let line = format!("GET /{} HTTP/1.1", "a".repeat(pad));
    assert_eq!(line.len(), MAX_LINE);
    assert!(matches!(
        parse(format!("{line}\r\n\r\n").as_bytes()),
        Parsed::Done(_)
    ));
    let line = format!("GET /{} HTTP/1.1", "a".repeat(pad + 1));
    assert_eq!(
        refused(format!("{line}\r\n\r\n").as_bytes()),
        Refusal::LineTooLong
    );
    // MAX_HEADERS header lines are read; one more is not.
    let lines = |n: usize| (0..n).map(|i| format!("H{i}: v\r\n")).collect::<String>();
    assert!(matches!(
        parse(format!("GET / HTTP/1.1\r\n{}\r\n", lines(MAX_HEADERS)).as_bytes()),
        Parsed::Done(_)
    ));
    assert_eq!(
        refused(format!("GET / HTTP/1.1\r\n{}\r\n", lines(MAX_HEADERS + 1)).as_bytes()),
        Refusal::HeadTooLarge
    );
}

#[test]
fn what_is_not_a_get_or_a_head_of_a_path_is_refused_with_its_reason() {
    assert_eq!(refused(b"POST / HTTP/1.1\r\n\r\n"), Refusal::Method);
    assert_eq!(refused(b"DELETE /x HTTP/1.0\r\n\r\n"), Refusal::Method);
    assert_eq!(refused(b"get / HTTP/1.1\r\n\r\n"), Refusal::Malformed);
    assert_eq!(refused(b"GET / HTTP/2.0\r\n\r\n"), Refusal::Version);
    assert_eq!(refused(b"POST / HTTP/3.0\r\n\r\n"), Refusal::Version);
    assert_eq!(
        refused(b"GET http://h/ HTTP/1.1\r\n\r\n"),
        Refusal::Malformed
    );
    assert_eq!(refused(b"GET x HTTP/1.1\r\n\r\n"), Refusal::Malformed);
    assert_eq!(refused(b"GET / HTTP/1.1\nA: b\n\n"), Refusal::Malformed);
    assert_eq!(refused(b"GET / HTTP/1.1\r\nA\r\n\r\n"), Refusal::Malformed);
}

#[test]
fn every_refusal_has_a_status() {
    let all = [
        (Refusal::Malformed, 400),
        (Refusal::Method, 405),
        (Refusal::LineTooLong, 414),
        (Refusal::HeadTooLarge, 431),
        (Refusal::Version, 505),
    ];
    for (why, code) in all {
        assert_eq!(why.status().0, code);
        assert!(!why.status().1.is_empty());
    }
}

/// The parser never panics, and says one of its three things, whatever the bytes: every prefix of
/// a request, and every request with one byte changed to each of a set of values.
#[test]
fn no_cut_and_no_changed_byte_of_a_request_panics() {
    let valid =
        b"GET /scenarios/a.toml?x=1 HTTP/1.1\r\nHost: 127.0.0.1:8765\r\nAccept: */*\r\n\r\nbody";
    for n in 0..=valid.len() {
        let _ = parse(&valid[..n]);
    }
    for at in 0..valid.len() {
        for byte in [
            0u8, b'\r', b'\n', b' ', b':', b'/', b'%', b'.', b'?', b'#', 0x7f, 0x80, 0xff, b'a',
        ] {
            let mut bytes = valid.to_vec();
            bytes[at] = byte;
            let _ = parse(&bytes);
        }
    }
}

/// RFC 006 control C25 states the numbers; the code holds them, written here as the RFC writes them.
#[test]
fn the_limits_are_the_numbers_the_rfc_states() {
    assert_eq!((MAX_LINE, MAX_HEAD, MAX_HEADERS), (2048, 8192, 64));
    // A line of 2,048 bytes is read and one of 2,049 is not, with the numbers written out.
    let at = |n: usize| {
        format!(
            "GET /{} HTTP/1.1\r\n\r\n",
            "a".repeat(n - "GET / HTTP/1.1".len())
        )
    };
    assert!(matches!(parse(at(2048).as_bytes()), Parsed::Done(_)));
    assert_eq!(refused(at(2049).as_bytes()), Refusal::LineTooLong);
}
