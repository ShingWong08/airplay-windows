//! Reading requests and writing replies, and the short body descriptions in the log.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;

use plist::{Dictionary, Value};

use crate::Result;
use crate::bonjour::SOURCE_VERSION;

// Request bodies are plists of a few KB; anything far larger is not from an iPad.
const MAX_BODY_SIZE: usize = 1 << 20;

/// One parsed request.
pub struct Request {
    pub method: String,
    pub path: String,
    pub protocol: String,
    pub cseq: Option<String>,
    // Every header as received, for the log.
    pub headers: Vec<String>,
    pub body: Vec<u8>,
}

/// One reply; the status line and headers are added when it is written.
pub struct Reply {
    pub contentType: &'static str,
    pub body: Vec<u8>,
}

/// Read one request: a request line, headers and a Content-Length body.
///
/// Parameters:
///     Mandatory:
///         - reader (&mut BufReader<TcpStream>): The connection.
/// Returns:
///     Option<Request>: None when the iPad closed the connection.
/// Errors:
///     A malformed request line or header, a body over MAX_BODY_SIZE, or a socket error.
pub fn readRequest(reader: &mut BufReader<TcpStream>) -> Result<Option<Request>> {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let mut parts = line.split_whitespace();
    let (Some(method), Some(path), Some(protocol)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(format!("Unreadable request line: {line:?}").into());
    };
    let mut request = Request {
        method: method.into(),
        path: path.into(),
        protocol: protocol.into(),
        cseq: None,
        headers: Vec::new(),
        body: Vec::new(),
    };

    let mut contentLength = 0;
    loop {
        line.clear();
        reader.read_line(&mut line)?;
        let header = line.trim_end();
        if header.is_empty() {
            break;
        }
        let Some((name, value)) = header.split_once(':') else {
            return Err(format!("Unreadable header: {header:?}").into());
        };
        if name.eq_ignore_ascii_case("CSeq") {
            request.cseq = Some(value.trim().into());
        } else if name.eq_ignore_ascii_case("Content-Length") {
            contentLength = value.trim().parse()?;
        }
        request.headers.push(header.into());
    }
    if contentLength > MAX_BODY_SIZE {
        return Err(format!("Request body too large: {contentLength} bytes").into());
    }
    request.body = vec![0; contentLength];
    reader.read_exact(&mut request.body)?;

    Ok(Some(request))
}

/// Write a reply in one piece, echoing the request's protocol and CSeq.
///
/// Parameters:
///     Mandatory:
///         - writer (&mut TcpStream): The connection.
///         - request (&Request): The request being answered.
///         - status (&str): e.g. "200 OK".
///         - reply (&Reply): Content type and body.
/// Errors:
///     The connection is closed.
pub fn writeReply(
    writer: &mut TcpStream,
    request: &Request,
    status: &str,
    reply: &Reply,
) -> Result<()> {
    let mut head = format!(
        "{} {status}\r\nServer: AirTunes/{SOURCE_VERSION}\r\n",
        request.protocol
    );
    if let Some(cseq) = &request.cseq {
        head.push_str(&format!("CSeq: {cseq}\r\n"));
    }
    if !reply.body.is_empty() {
        head.push_str(&format!("Content-Type: {}\r\n", reply.contentType));
    }
    head.push_str(&format!("Content-Length: {}\r\n\r\n", reply.body.len()));

    let mut message = head.into_bytes();
    message.extend_from_slice(&reply.body);
    writer.write_all(&message)?;

    Ok(())
}

impl Reply {
    /// A reply without a body.
    pub fn empty() -> Self {
        Self {
            contentType: "",
            body: Vec::new(),
        }
    }

    /// A raw binary reply.
    pub fn binary(body: Vec<u8>) -> Self {
        Self {
            contentType: "application/octet-stream",
            body,
        }
    }

    /// A reply of RTSP parameters, e.g. the volume.
    pub fn text(body: Vec<u8>) -> Self {
        Self {
            contentType: "text/parameters",
            body,
        }
    }

    /// A binary-plist reply.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - dictionary (Dictionary): The reply's contents.
    /// Errors:
    ///     The plist cannot be encoded.
    pub fn plist(dictionary: Dictionary) -> Result<Self> {
        let mut body = Vec::new();
        plist::to_writer_binary(&mut body, &Value::Dictionary(dictionary))?;

        Ok(Self {
            contentType: "application/x-apple-binary-plist",
            body,
        })
    }
}

/// A readable summary of a request or reply body for the log: plists in full with binary
/// values shortened to their size, text as it is, anything else by its size.
///
/// Parameters:
///     Mandatory:
///         - body (&[u8]): The body.
/// Returns:
///     String: e.g. "{streams: [{type: 110, streamConnectionID: 42}], ekey: <72 bytes>}".
pub fn describeBody(body: &[u8]) -> String {
    if body.is_empty() {
        return "no body".into();
    }
    if (body.starts_with(b"bplist") || body.starts_with(b"<?xml"))
        && let Ok(value) = plist::from_bytes::<Value>(body)
    {
        return describeValue(&value);
    }

    match std::str::from_utf8(body) {
        Ok(text)
            if !text
                .chars()
                .any(|each| each.is_control() && !each.is_whitespace()) =>
        {
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        }
        _ => format!("{} bytes", body.len()),
    }
}

/// Build a plist dictionary from key and value pairs.
///
/// Parameters:
///     Mandatory:
///         - entries ([(&str, Value); N]): Keys and values in order.
/// Returns:
///     Dictionary: The plist dictionary.
pub fn dictionary<const N: usize>(entries: [(&str, Value); N]) -> Dictionary {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect()
}

/// One plist value as compact text, with binary data shortened to its size.
///
/// Parameters:
///     Mandatory:
///         - value (&Value): Any plist value.
/// Returns:
///     String: e.g. "{name: \"Shing's iPad\", ekey: <72 bytes>}".
fn describeValue(value: &Value) -> String {
    match value {
        Value::Dictionary(entries) => format!(
            "{{{}}}",
            entries
                .iter()
                .map(|(key, each)| format!("{key}: {}", describeValue(each)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Array(items) => format!(
            "[{}]",
            items
                .iter()
                .map(describeValue)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Data(bytes) => format!("<{} bytes>", bytes.len()),
        Value::String(text) => format!("{text:?}"),
        Value::Integer(number) => number.to_string(),
        Value::Real(number) => number.to_string(),
        Value::Boolean(flag) => flag.to_string(),
        other => format!("{other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Log summaries keep plist structure and text but only the size of binary data.
    #[test]
    fn bodiesAreDescribedForTheLog() {
        let setup = dictionary([
            ("ekey", Value::Data(vec![0; 72])),
            ("name", "Shing's iPad".into()),
            (
                "streams",
                Value::Array(vec![Value::Dictionary(dictionary([(
                    "type",
                    110u64.into(),
                )]))]),
            ),
        ]);
        let mut body = Vec::new();
        plist::to_writer_binary(&mut body, &Value::Dictionary(setup)).unwrap();
        assert_eq!(
            describeBody(&body),
            "{ekey: <72 bytes>, name: \"Shing's iPad\", streams: [{type: 110}]}"
        );
        assert_eq!(describeBody(b"volume: 0.000000\r\n"), "volume: 0.000000");
        assert_eq!(describeBody(&[0x46, 0x50, 0x4C, 0x59, 3, 1]), "6 bytes");
        assert_eq!(describeBody(&[]), "no body");
    }
}
