//! The exact bytes of the scheduled changes in the canonical encoding (RFC 004 section 5 and rule
//! 30; RFC 015 finding C-1): any change to how a change is encoded fails here, since it moves every
//! scenario hash.
use florn_model::{HostMaxima, Manifest};

/// Two changes written with `kind`: a `message` to an actor, whose kind is part of the encoding,
/// and a `link` of a connection, whose kind is the one it is read as without it and is left out.
const SCENARIO: &str = r#"
florn = 1
name = "format"
domains = ["d"]

[time]
tick = "1ns"
end = "100ns"

[order]
tie = "by-identity"

[seed]
root = 1

[modules.m]
sha256 = "0000000000000000000000000000000000000000000000000000000000000000"
contract = "florn:core/guest@0.1.0"

[[actors]]
id = 1
name = "a"
kind = "module"
module = "m"
class = "default"
ports = [{ id = 7, name = "p0", type = "d/pin" },
         { id = 8, name = "p1", type = "d/pin" }]

[[connections]]
id = 100
name = "w"
ports = ["a.p0", "a.p1"]

[[changes]]
at = "30ns"
target = "a"
kind = "message"
[changes.payload]
port = "p0"
payload = "c0ffee"

[[changes]]
at = "40ns"
target = "w"
kind = "link"
[changes.payload]
enabled = false
"#;

/// A text or a byte string: its length, little-endian, then the bytes.
fn text(s: &str) -> Vec<u8> {
    [&(s.len() as u32).to_le_bytes()[..], s.as_bytes()].concat()
}

#[test]
fn a_change_with_a_kind_has_these_bytes() {
    let manifest = Manifest::parse(SCENARIO, &HostMaxima::native())
        .unwrap_or_else(|e| panic!("{:?}", e.codes()));
    let message: Vec<u8> = [
        &[30, 0, 0, 0, 0, 0, 0, 0][..], // at
        &[16],                          // the target is an actor (0), and a kind follows (+16)
        &[1, 0, 0, 0],                  // the actor
        &text("message"),
        &[2, 0, 0, 0], // two entries, by key
        &text("payload"),
        &[2], // text
        &text("c0ffee"),
        &text("port"),
        &[2],
        &text("p0"),
    ]
    .concat();
    let link: Vec<u8> = [
        &[40, 0, 0, 0, 0, 0, 0, 0][..], // at
        &[1],                           // a connection; no kind is written for `link`
        &[100, 0, 0, 0],
        &[1, 0, 0, 0],
        &text("enabled"),
        &[3, 0], // boolean, false
    ]
    .concat();
    // The changes are followed by the domain tables, none here: the end of the encoding.
    let expected = [&[2, 0, 0, 0][..], &message, &link, &[0, 0, 0, 0]].concat();
    let bytes = manifest.canonical_bytes();
    let tail = &bytes[bytes.len().saturating_sub(expected.len())..];
    assert_eq!(tail, expected.as_slice());
}
