//! The status query: one HTTP/1.1 `GET` over a Unix socket, read within a deadline.

use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::wire::StableStatus;
use crate::{CONTRACT_VERSION, STATUS_PATH, Status};

/// The longest response head read, in bytes.
const HEAD_MAX_BYTES: u64 = 16 * 1024;

/// The longest response body read, in bytes.
const BODY_MAX_BYTES: u64 = 1024 * 1024;

/// Sends `GET /contract/status` to the socket at `socket` and parses the answer.
///
/// The request carries only the `Host` header HTTP/1.1 requires. The whole exchange, from
/// connecting to the last body byte, must finish within `timeout`.
///
/// # Errors
///
/// Every way of not getting a `200` with a status body is a [`NotAnswering`] with its reason.
pub fn status(socket: &Path, timeout: Duration) -> Result<Status, NotAnswering> {
    let deadline = Instant::now() + timeout;
    let stream = UnixStream::connect(socket).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => NotAnswering::NoSocket,
        io::ErrorKind::ConnectionRefused => NotAnswering::Refused,
        _ => NotAnswering::Connect(error),
    })?;
    exchange(stream, deadline).map_err(|error| match error {
        NotAnswering::Io(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            NotAnswering::TimedOut(timeout)
        }
        other => other,
    })
}

/// Sends the request on `stream` and reads the answer, all before `deadline`.
fn exchange(mut stream: UnixStream, deadline: Instant) -> Result<Status, NotAnswering> {
    stream
        .set_write_timeout(Some(remaining(deadline).map_err(NotAnswering::Io)?))
        .map_err(NotAnswering::Io)?;
    write!(
        stream,
        "GET {STATUS_PATH} HTTP/1.1\r\nHost: localhost\r\n\r\n"
    )
    .map_err(NotAnswering::Io)?;
    stream.flush().map_err(NotAnswering::Io)?;

    let mut reader = BufReader::new(Deadlined { stream, deadline });
    let head = read_head(&mut reader)?;
    if head.code != 200 {
        return Err(NotAnswering::Status(head.code));
    }
    let body = read_body(&mut reader, &head.framing)?;
    parse_status(&body)
}

/// Parses a status body, refusing an identity of another contract version by the keys every
/// version keeps before reading the fields that version may have changed.
fn parse_status(body: &[u8]) -> Result<Status, NotAnswering> {
    let json = |error| NotAnswering::Body {
        error,
        body: String::from_utf8_lossy(body).into_owned(),
    };
    let stable: StableStatus = serde_json::from_slice(body).map_err(json)?;
    if stable.identity.contract != CONTRACT_VERSION {
        return Err(NotAnswering::UnsupportedContract {
            found: stable.identity.contract,
        });
    }
    serde_json::from_slice(body).map_err(json)
}

/// Why a Tool counts as not answering the status query.
#[derive(Debug)]
pub enum NotAnswering {
    /// Nothing exists at the socket path.
    NoSocket,
    /// The socket file exists but nothing accepts connections on it.
    Refused,
    /// Connecting failed for another reason.
    Connect(io::Error),
    /// No full answer arrived within the timeout.
    TimedOut(Duration),
    /// Sending the request or reading the answer failed.
    Io(io::Error),
    /// The answer is not well-formed HTTP/1.1.
    Malformed(String),
    /// The answer's status code is not 200.
    Status(u16),
    /// The `200` answer's identity is of a contract version other than [`CONTRACT_VERSION`].
    /// Only the identity's `name` and `contract` were read, as they are the same in every version.
    UnsupportedContract {
        /// The version in the identity's `contract`.
        found: u32,
    },
    /// The `200` answer's body is not a status.
    Body {
        /// The parse error.
        error: serde_json::Error,
        /// The body received.
        body: String,
    },
}

impl fmt::Display for NotAnswering {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not answering: ")?;
        match self {
            Self::NoSocket => f.write_str("no socket"),
            Self::Refused => f.write_str("connection refused"),
            Self::Connect(error) => write!(f, "could not connect: {error}"),
            Self::TimedOut(timeout) => write!(f, "no answer within {timeout:?}"),
            Self::Io(error) => write!(f, "the exchange failed: {error}"),
            Self::Malformed(why) => write!(f, "the answer is not HTTP/1.1: {why}"),
            Self::Status(code) => write!(f, "status code {code}, not 200"),
            Self::UnsupportedContract { found } => {
                write!(
                    f,
                    "the identity names contract {found}, not {CONTRACT_VERSION}"
                )
            }
            Self::Body { error, body } => write!(f, "the body is not a status ({error}): {body:?}"),
        }
    }
}

impl std::error::Error for NotAnswering {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Connect(error) | Self::Io(error) => Some(error),
            Self::Body { error, .. } => Some(error),
            _ => None,
        }
    }
}

/// A stream whose every read waits no later than `deadline`.
struct Deadlined {
    stream: UnixStream,
    deadline: Instant,
}

impl Read for Deadlined {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.stream
            .set_read_timeout(Some(remaining(self.deadline)?))?;
        self.stream.read(buf)
    }
}

/// The time left until `deadline`, or a timed-out error if none is left.
fn remaining(deadline: Instant) -> io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        Err(io::ErrorKind::TimedOut.into())
    } else {
        Ok(left)
    }
}

/// How the body's end is marked.
enum Framing {
    Length(u64),
    Chunked,
    Close,
}

struct Head {
    code: u16,
    framing: Framing,
}

type Parsed<T> = Result<T, NotAnswering>;

fn malformed<T>(why: impl Into<String>) -> Parsed<T> {
    Err(NotAnswering::Malformed(why.into()))
}

/// Reads one CRLF-terminated line within `limit` bytes. `None` means the connection closed or
/// the line ran past `limit`.
fn read_line(reader: &mut impl BufRead, limit: &mut u64) -> Parsed<Option<String>> {
    let mut line = Vec::new();
    let read = reader
        .take(*limit)
        .read_until(b'\n', &mut line)
        .map_err(NotAnswering::Io)?;
    *limit -= read as u64;
    if !line.ends_with(b"\n") {
        return Ok(None);
    }
    line.pop();
    if line.ends_with(b"\r") {
        line.pop();
    }
    Ok(Some(String::from_utf8_lossy(&line).into_owned()))
}

fn read_head(reader: &mut impl BufRead) -> Parsed<Head> {
    let mut limit = HEAD_MAX_BYTES;
    let Some(status_line) = read_line(reader, &mut limit)? else {
        return malformed("the connection closed before a status line");
    };
    let mut parts = status_line.splitn(3, ' ');
    let (Some(version), Some(code)) = (parts.next(), parts.next()) else {
        return malformed(format!("bad status line {status_line:?}"));
    };
    let Some(code) = version
        .starts_with("HTTP/1.")
        .then(|| code.parse::<u16>().ok())
        .flatten()
    else {
        return malformed(format!("bad status line {status_line:?}"));
    };

    let mut framing = Framing::Close;
    loop {
        let Some(line) = read_line(reader, &mut limit)? else {
            return malformed("the response head is cut short or too long");
        };
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            return malformed(format!("bad header line {line:?}"));
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("transfer-encoding") {
            if value.eq_ignore_ascii_case("chunked") {
                framing = Framing::Chunked;
            } else {
                return malformed(format!("unsupported transfer-encoding {value:?}"));
            }
        } else if name.eq_ignore_ascii_case("content-length")
            && !matches!(framing, Framing::Chunked)
        {
            let Ok(length) = value.parse() else {
                return malformed(format!("bad content-length {value:?}"));
            };
            framing = Framing::Length(length);
        }
    }
    Ok(Head { code, framing })
}

fn read_body(reader: &mut impl BufRead, framing: &Framing) -> Parsed<Vec<u8>> {
    let mut body = Vec::new();
    match *framing {
        Framing::Length(length) => {
            if length > BODY_MAX_BYTES {
                return malformed(format!("a {length}-byte body is too long"));
            }
            reader
                .take(length)
                .read_to_end(&mut body)
                .map_err(NotAnswering::Io)?;
            if body.len() as u64 != length {
                return malformed("the connection closed inside the body");
            }
        }
        Framing::Close => {
            reader
                .take(BODY_MAX_BYTES + 1)
                .read_to_end(&mut body)
                .map_err(NotAnswering::Io)?;
            if body.len() as u64 > BODY_MAX_BYTES {
                return malformed("the body is too long");
            }
        }
        Framing::Chunked => loop {
            let mut limit = HEAD_MAX_BYTES;
            let Some(size_line) = read_line(reader, &mut limit)? else {
                return malformed("the connection closed inside the body");
            };
            let size = size_line.split(';').next().unwrap_or_default().trim();
            let Ok(size) = u64::from_str_radix(size, 16) else {
                return malformed(format!("bad chunk size {size_line:?}"));
            };
            if size == 0 {
                // Trailer fields, if any, end with an empty line.
                while read_line(reader, &mut limit)?.is_some_and(|line| !line.is_empty()) {}
                break;
            }
            // A hostile size could overflow the sum, so an overflow counts as too long too.
            if (body.len() as u64)
                .checked_add(size)
                .is_none_or(|total| total > BODY_MAX_BYTES)
            {
                return malformed("the body is too long");
            }
            let before = body.len();
            reader
                .take(size)
                .read_to_end(&mut body)
                .map_err(NotAnswering::Io)?;
            if (body.len() - before) as u64 != size
                || read_line(reader, &mut limit)?.is_none_or(|line| !line.is_empty())
            {
                return malformed("a chunk is cut short");
            }
        },
    }
    Ok(body)
}
