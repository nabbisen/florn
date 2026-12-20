//! The request of `florn app` (RFC 005 rule 33, RFC 006 control C25): what a browser may ask the
//! runner's server, read from the bytes it sends and nothing else. Standard library only: the
//! fuzz target `request` includes this file by its path, so that it builds without the runner.
//!
//! The server answers two methods, GET and HEAD, for a path it holds. Anything it cannot read
//! with certainty is refused before a path is looked at: a request line of more than
//! [`MAX_LINE`] bytes, a head of more than [`MAX_HEAD`], a method other than those two, a target
//! that is not an origin-form path, a version other than HTTP/1.0 and HTTP/1.1, a header line
//! with no name or no colon. The path is returned as sent (never decoded, never normalised); the
//! caller looks it up by exact match in a table, so that `..`, an encoded `..`, a doubled slash
//! and a percent sign are simply not in it.

/// The longest request line, in bytes, without its line break.
pub const MAX_LINE: usize = 2048;
/// The longest head (the request line and the header lines, with the empty line that ends it).
pub const MAX_HEAD: usize = 8192;
/// The most header lines.
pub const MAX_HEADERS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Head,
}

/// A request that is acceptable as to its form: the method and the path of the target (its
/// query, if any, is cut off and unread).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    pub path: String,
}

/// Why a request is refused, each with the status the server answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// 400: not a request this server can read.
    Malformed,
    /// 405: a method other than GET and HEAD.
    Method,
    /// 414: the request line is longer than [`MAX_LINE`].
    LineTooLong,
    /// 431: the head is longer than [`MAX_HEAD`], or has more than [`MAX_HEADERS`] lines.
    HeadTooLarge,
    /// 505: a version of HTTP other than 1.0 and 1.1.
    Version,
}

impl Refusal {
    pub fn status(self) -> (u16, &'static str) {
        match self {
            Refusal::Malformed => (400, "Bad Request"),
            Refusal::Method => (405, "Method Not Allowed"),
            Refusal::LineTooLong => (414, "URI Too Long"),
            Refusal::HeadTooLarge => (431, "Request Header Fields Too Large"),
            Refusal::Version => (505, "HTTP Version Not Supported"),
        }
    }
}

/// What the bytes read so far say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parsed {
    /// The head is not complete and is within its limits: read more.
    More,
    /// A request of an acceptable form.
    Done(Request),
    /// A request to refuse. It may be given before the head is complete, as soon as the
    /// bytes read are enough to know.
    Refused(Refusal),
}

/// Read the bytes of a request's head. Bytes after the empty line that ends the head (a body)
/// are not read: the server answers and closes the connection.
pub fn parse(bytes: &[u8]) -> Parsed {
    let end = find(bytes, b"\r\n\r\n");
    // A line feed that no carriage return precedes, in the head: not a line end of HTTP. Refused
    // as soon as it is seen, so that a client that ends its lines so is not left waiting.
    let head_end = end.map_or(bytes.len(), |n| n + 4);
    if (0..head_end).any(|i| bytes[i] == b'\n' && (i == 0 || bytes[i - 1] != b'\r')) {
        return Parsed::Refused(Refusal::Malformed);
    }
    // The line limit holds before the head is complete: a line that has not ended within its
    // limit is refused without waiting for more.
    let first_end = find(bytes, b"\r\n");
    match first_end {
        None if bytes.len() > MAX_LINE => return Parsed::Refused(Refusal::LineTooLong),
        Some(n) if n > MAX_LINE => return Parsed::Refused(Refusal::LineTooLong),
        _ => {}
    }
    let head_len = match end {
        Some(n) => n + 4,
        None => {
            return if bytes.len() >= MAX_HEAD {
                Parsed::Refused(Refusal::HeadTooLarge)
            } else {
                Parsed::More
            };
        }
    };
    if head_len > MAX_HEAD {
        return Parsed::Refused(Refusal::HeadTooLarge);
    }
    // The lines of the head, split at each carriage return and line feed. A line feed or a
    // carriage return alone is inside a line, where the checks below do not accept it.
    let mut lines = split_lines(&bytes[..head_len - 4]);
    let first = lines.next().unwrap_or(&[]);
    let request = match request_line(first) {
        Ok(r) => r,
        Err(why) => return Parsed::Refused(why),
    };
    let mut count = 0usize;
    for line in lines {
        count += 1;
        if count > MAX_HEADERS {
            return Parsed::Refused(Refusal::HeadTooLarge);
        }
        if !header_line(line) {
            return Parsed::Refused(Refusal::Malformed);
        }
    }
    Parsed::Done(request)
}

fn split_lines(head: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = Some(head);
    std::iter::from_fn(move || {
        let cur = rest?;
        match find(cur, b"\r\n") {
            Some(n) => {
                rest = Some(&cur[n + 2..]);
                Some(&cur[..n])
            }
            None => {
                rest = None;
                Some(cur)
            }
        }
    })
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn request_line(line: &[u8]) -> Result<Request, Refusal> {
    let mut parts = line.split(|b| *b == b' ');
    let (method, target, version) = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(m), Some(t), Some(v), None) => (m, t, v),
        _ => return Err(Refusal::Malformed),
    };
    // The version first: a client that speaks another protocol is told so, whatever its method.
    match version {
        b"HTTP/1.1" | b"HTTP/1.0" => {}
        v if is_version(v) => return Err(Refusal::Version),
        _ => return Err(Refusal::Malformed),
    }
    if method.is_empty() || !method.iter().all(|b| b.is_ascii_uppercase()) {
        return Err(Refusal::Malformed);
    }
    let method = match method {
        b"GET" => Method::Get,
        b"HEAD" => Method::Head,
        _ => return Err(Refusal::Method),
    };
    // Origin-form only: a path that starts with one slash, in printable ASCII with no space
    // (a space would have split the line). Absolute-form, an authority and `*` are not read.
    if target.first() != Some(&b'/') || !target.iter().all(|b| (0x21..=0x7e).contains(b)) {
        return Err(Refusal::Malformed);
    }
    let cut = target
        .iter()
        .position(|b| *b == b'?' || *b == b'#')
        .unwrap_or(target.len());
    // Printable ASCII is valid UTF-8.
    let path = String::from_utf8_lossy(&target[..cut]).into_owned();
    Ok(Request { method, path })
}

/// `HTTP/` and two digits around a point: a version this server does not speak.
fn is_version(v: &[u8]) -> bool {
    v.len() == 8
        && v.starts_with(b"HTTP/")
        && v[5].is_ascii_digit()
        && v[6] == b'.'
        && v[7].is_ascii_digit()
}

/// A header line: a name of token characters, a colon, a value with no control character.
/// A line that begins with a space or a tab (a folded line) is not read.
fn header_line(line: &[u8]) -> bool {
    let colon = match line.iter().position(|b| *b == b':') {
        Some(c) if c > 0 => c,
        _ => return false,
    };
    let (name, value) = (&line[..colon], &line[colon + 1..]);
    name.iter()
        .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(b))
        && value
            .iter()
            .all(|b| *b == b'\t' || (0x20..0x7f).contains(b) || *b >= 0x80)
}

/// The key a request's path is looked up by: the root is the page.
pub fn table_key(path: &str) -> &str {
    if path == "/" { "/index.html" } else { path }
}

#[cfg(test)]
mod tests;
