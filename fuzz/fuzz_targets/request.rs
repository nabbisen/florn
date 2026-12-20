//! The request `florn app` reads from a browser (RFC 005 rule 33, RFC 006 control C25 and rule 7):
//! bytes from any program on this computer that connects to the port. The parser is the file of
//! the runner itself, included by its path (it uses nothing but the standard library), so that the
//! target builds without the runner and fuzzes the code that ships.
//!
//! What must hold for any bytes: no panic; a request that is read has the form the server serves
//! (a GET or a HEAD, a path of printable characters that starts with a slash and holds no query,
//! no fragment and no space); a decision does not change when bytes are added after it (a head that
//! is complete, a request line already too long); no input is held for more than the limits.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/florn-cli/src/app/request.rs"]
#[allow(dead_code)]
mod request;

use request::{Method, Parsed, Refusal};

fuzz_target!(|data: &[u8]| {
    let parsed = request::parse(data);
    match &parsed {
        Parsed::Done(r) => {
            assert!(matches!(r.method, Method::Get | Method::Head));
            assert!(r.path.starts_with('/'));
            assert!(
                r.path
                    .bytes()
                    .all(|b| (0x21..=0x7e).contains(&b) && b != b'?' && b != b'#')
            );
            assert!(
                data.windows(4).any(|w| w == b"\r\n\r\n"),
                "a head with no end was read"
            );
            assert!(request::table_key(&r.path).starts_with('/'));
        }
        Parsed::Refused(why) => {
            let (code, reason) = why.status();
            assert!((400..=505).contains(&code) && !reason.is_empty());
            if *why == Refusal::LineTooLong {
                assert!(data.len() > request::MAX_LINE);
            }
        }
        Parsed::More => {
            assert!(data.len() < request::MAX_HEAD);
            assert!(!data.windows(4).any(|w| w == b"\r\n\r\n"));
        }
    }
    // What was decided stays decided: bytes after it (a body, the rest of a long line) change nothing.
    if !matches!(parsed, Parsed::More) {
        let mut more = data.to_vec();
        more.extend_from_slice(b"\r\nX: y\r\n\r\nGET /other HTTP/1.1\r\n\r\n");
        assert_eq!(request::parse(&more), parsed);
    }
});
