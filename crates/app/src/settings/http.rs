//! Just enough HTTP for one page: one request per connection.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

const MAX_HEAD: usize = 32 * 1024;
const MAX_BODY: usize = 4 * 1024 * 1024;

pub struct Request {
    pub method: String,
    /// Without the query.
    pub path: String,
    pub host: String,
    query: String,
    body: Vec<u8>,
}

impl Request {
    /// A decoded value from the query.
    pub fn query(&self, name: &str) -> Option<String> {
        self.query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(key, _)| *key == name)
            .map(|(_, value)| decode(value))
    }

    pub fn json(&self) -> Option<serde_json::Value> {
        serde_json::from_slice(&self.body).ok()
    }
}

/// `None` if the request makes no sense or is too large.
pub fn read(stream: &mut TcpStream) -> io::Result<Option<Request>> {
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    stream.set_write_timeout(Some(Duration::from_secs(20)))?;
    let mut data = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut more = |data: &mut Vec<u8>| match stream.read(&mut chunk)? {
        0 => Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
        count => {
            data.extend(&chunk[..count]);
            Ok(())
        }
    };
    let head_end = loop {
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break end;
        }
        if data.len() > MAX_HEAD {
            return Ok(None);
        }
        more(&mut data)?;
    };
    let head = String::from_utf8_lossy(&data[..head_end]).into_owned();
    let Some((mut request, length)) = parse_head(&head) else {
        return Ok(None);
    };
    if length > MAX_BODY {
        return Ok(None);
    }
    let body_start = head_end + 4;
    while data.len() < body_start + length {
        more(&mut data)?;
    }
    request.body = data[body_start..body_start + length].to_vec();
    Ok(Some(request))
}

/// The request without its body, and the length of that body.
fn parse_head(head: &str) -> Option<(Request, usize)> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, target) = (first.next()?, first.next()?);
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut request = Request {
        method: method.into(),
        path: path.into(),
        host: String::new(),
        query: query.into(),
        body: Vec::new(),
    };
    let mut length = 0;
    for line in lines {
        let (name, value) = line.split_once(':')?;
        if name.eq_ignore_ascii_case("host") {
            request.host = value.trim().into();
        } else if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().ok()?;
        }
    }
    Some((request, length))
}

/// Reads `%C3%A9`, as written by `encodeURIComponent`.
fn decode(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, after @ ..] = rest {
        let escaped = after
            .get(..2)
            .filter(|_| *first == b'%')
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        bytes.push(escaped.unwrap_or(*first));
        rest = if escaped.is_some() {
            &after[2..]
        } else {
            after
        };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

pub struct Response {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
}

impl Response {
    pub fn new(content_type: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: 200,
            content_type,
            body: body.into(),
        }
    }

    pub fn json(status: u16, value: &serde_json::Value) -> Self {
        Self {
            status,
            ..Self::new("application/json", value.to_string())
        }
    }

    pub fn status(status: u16) -> Self {
        Self {
            status,
            ..Self::new("text/plain", "")
        }
    }

    pub fn write(&self, stream: &mut TcpStream) -> io::Result<()> {
        // The page needs nothing from elsewhere, and must not be framed or leak its address.
        let head = format!(
            "HTTP/1.1 {} -\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\
             Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
             X-Content-Type-Options: nosniff\r\n\
             Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; \
             img-src 'self' data:; connect-src 'self'; base-uri 'none'; form-action 'none'; \
             frame-ancestors 'none'\r\n\r\n",
            self.status,
            self.content_type,
            self.body.len(),
        );
        stream.write_all(head.as_bytes())?;
        stream.write_all(&self.body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_requests() {
        let head = "GET /k/picture?icon=C%3A%5C%C3%A9%20a.png&x=1 HTTP/1.1\r\nhost: a:1\r\nContent-Length: 3";
        let (request, length) = parse_head(head).unwrap();
        assert_eq!((request.path.as_str(), length), ("/k/picture", 3));
        assert_eq!(request.host, "a:1");
        assert_eq!(request.query("icon").unwrap(), r"C:\é a.png");
        assert!(request.query("none").is_none());
        assert!(parse_head("oops").is_none());
        assert_eq!(decode("100%&%4"), "100%&%4");
    }
}
