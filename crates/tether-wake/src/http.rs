//! The little of HTTP that one page and two questions need.

/// The most a request may be, head and body together.
pub const LIMIT: usize = 4096;

#[derive(Debug, PartialEq, Eq)]
pub enum Route {
    Page,
    Icon,
    Manifest,
    State,
    Wake,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub route: Route,
    /// Bytes that follow the head. Nothing reads them, but they have to be taken.
    pub body: usize,
}

/// Where the head ends, once all of it is there.
pub fn head_end(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|w| w == b"\r\n\r\n").map(|at| at + 4)
}

/// The request, or the status of the refusal.
pub fn parse(head: &[u8]) -> Result<Request, u16> {
    let text = std::str::from_utf8(head).map_err(|_| 400u16)?;
    let mut lines = text.trim_end_matches("\r\n").split("\r\n");
    let mut first = lines.next().unwrap_or_default().split(' ');
    let (Some(method), Some(target), Some("HTTP/1.1" | "HTTP/1.0"), None) =
        (first.next(), first.next(), first.next(), first.next())
    else {
        return Err(400);
    };

    let (mut host, mut length, mut pressed) = (None, None, false);
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(400u16)?;
        let value = value.trim_matches([' ', '\t']);
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_graphic()) || value.chars().any(char::is_control) {
            return Err(400);
        }
        match name.to_ascii_lowercase().as_str() {
            "host" if host.replace(value).is_some() => return Err(400),
            "content-length" => {
                if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(400);
                }
                if length.replace(value.parse::<usize>().map_err(|_| 413u16)?).is_some() {
                    return Err(400);
                }
            }
            "transfer-encoding" => return Err(400),
            "x-tether" => pressed = value == "1",
            _ => {}
        }
    }
    if !host_is_ours(host.ok_or(400u16)?) {
        return Err(403);
    }
    let body = length.unwrap_or(0);
    if head.len().saturating_add(body) > LIMIT {
        return Err(413);
    }

    let path = target.split('?').next().unwrap_or_default();
    let (route, wanted) = match path {
        "/" => (Route::Page, "GET"),
        "/icon.png" => (Route::Icon, "GET"),
        "/manifest.webmanifest" => (Route::Manifest, "GET"),
        "/state" => (Route::State, "GET"),
        "/wake" => (Route::Wake, "POST"),
        _ => return Err(404),
    };
    if method != wanted {
        return Err(405);
    }
    // A foreign page cannot send this header without asking first, and that question
    // is never answered.
    if route == Route::Wake && !pressed {
        return Err(403);
    }
    Ok(Request { route, body })
}

/// Only names by which this computer is known on Tailscale: a foreign site that points
/// its own name here (DNS rebinding) is refused.
fn host_is_ours(host: &str) -> bool {
    if let Some(rest) = host.strip_prefix('[') {
        let Some((ip, port)) = rest.split_once(']') else { return false };
        return ip.parse::<std::net::Ipv6Addr>().is_ok()
            && (port.is_empty() || port.strip_prefix(':').is_some_and(digits));
    }
    let name = match host.split_once(':') {
        Some((name, port)) if digits(port) => name,
        Some(_) => return false,
        None => host,
    };
    let label = |l: &str| !l.is_empty() && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let name = name.to_ascii_lowercase();
    if name.parse::<std::net::Ipv4Addr>().is_ok() || label(&name) {
        return true;
    }
    name.strip_suffix(".ts.net").is_some_and(|front| front.split('.').all(label))
}

fn digits(port: &str) -> bool {
    !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit())
}

/// A whole answer. No header here ever allows another site anything.
pub fn answer(status: u16, kind: &str, more: &str, body: &[u8]) -> Vec<u8> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        _ => "Content Too Large",
    };
    let mut out = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\n\
         Referrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\n{more}\r\n",
        body.len()
    )
    .into_bytes();
    out.extend_from_slice(body);
    out
}

pub fn refusal(status: u16) -> Vec<u8> {
    let words: &[u8] = match status {
        403 => b"Not allowed.",
        404 => b"Nothing here.",
        405 => b"Not possible here.",
        408 => b"Too slow.",
        413 => b"Too long.",
        _ => b"Not understood.",
    };
    answer(status, "text/plain; charset=utf-8", "", words)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(path: &str, host: &str) -> Result<Request, u16> {
        parse(format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nAccept: */*\r\n\r\n").as_bytes())
    }

    fn post(more: &str) -> Result<Request, u16> {
        parse(format!("POST /wake HTTP/1.1\r\nHost: laptop\r\n{more}\r\n").as_bytes())
    }

    #[test]
    fn the_routes() {
        let route = |path| get(path, "100.101.102.104:47830").map(|r| r.route);
        assert_eq!(route("/"), Ok(Route::Page));
        assert_eq!(route("/?from=home"), Ok(Route::Page));
        assert_eq!(route("/state"), Ok(Route::State));
        assert_eq!(route("/icon.png"), Ok(Route::Icon));
        assert_eq!(route("/manifest.webmanifest"), Ok(Route::Manifest));
        assert_eq!(route("/../secret"), Err(404));
        assert_eq!(route("/wake"), Err(405));
        assert_eq!(parse(b"OPTIONS /wake HTTP/1.1\r\nHost: laptop\r\n\r\n"), Err(405));
        assert_eq!(parse(b"POST /state HTTP/1.1\r\nHost: laptop\r\n\r\n"), Err(405));
    }

    #[test]
    fn the_button_needs_its_header() {
        assert_eq!(post(""), Err(403));
        assert_eq!(post("X-Tether: 0\r\n"), Err(403));
        assert_eq!(post("X-Tether: 1\r\n"), Ok(Request { route: Route::Wake, body: 0 }));
        assert_eq!(post("x-tether:1\r\nContent-Length: 12\r\n"), Ok(Request { route: Route::Wake, body: 12 }));
    }

    #[test]
    fn only_our_own_names() {
        for good in [
            "100.101.102.104:47830",
            "100.101.102.104",
            "laptop",
            "Laptop:47830",
            "laptop.tail1234.ts.net",
            "LAPTOP.tail1234.TS.NET:47830",
            "[fd7a:115c:a1e0::1]:47830",
            "[fd7a:115c:a1e0::1]",
            "127.0.0.1:5000",
        ] {
            assert!(get("/", good).is_ok(), "{good}");
        }
        for bad in [
            "evil.example",
            "evil.example:47830",
            "ts.net.evil.example",
            "evilts.net",
            ".ts.net",
            "a..ts.net",
            "",
            "laptop:",
            "laptop:x",
            "laptop:123456",
            "a:1:2",
            "[::1",
            "[x]",
            "[::1]x",
            "100.101.102.104.evil.example",
            "user@laptop",
            "laptop.",
        ] {
            assert_eq!(get("/", bad), Err(403), "{bad}");
        }
    }

    #[test]
    fn broken_requests() {
        for bad in [
            &b"\r\n\r\n"[..],
            b"GET / HTTP/1.1\r\n\r\n",
            b"GET / HTTP/2\r\nHost: a\r\n\r\n",
            b"GET /\r\nHost: a\r\n\r\n",
            b"GET / / HTTP/1.1\r\nHost: a\r\n\r\n",
            b"GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n",
            b"GET / HTTP/1.1\r\nHost: a\r\nno colon\r\n\r\n",
            b"GET / HTTP/1.1\r\nHost: a\r\n folded: x\r\n\r\n",
            b"GET / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n",
            b"GET / HTTP/1.1\r\nHost: a\r\nContent-Length: -1\r\n\r\n",
            b"GET / HTTP/1.1\r\nHost: a\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\n",
            b"GET / HTTP/1.1\r\nHost: a\r\nX: \xff\r\n\r\n",
        ] {
            assert_eq!(parse(bad), Err(400), "{}", String::from_utf8_lossy(bad));
        }
    }

    #[test]
    fn too_long() {
        assert_eq!(post("X-Tether: 1\r\nContent-Length: 4096\r\n"), Err(413));
        assert_eq!(post("X-Tether: 1\r\nContent-Length: 99999999999999999999999\r\n"), Err(413));
        assert_eq!(post("X-Tether: 1\r\nContent-Length: 18446744073709551615\r\n"), Err(413));
    }

    #[test]
    fn the_end_of_the_head() {
        assert_eq!(head_end(b"GET / HTTP/1.1\r\nHost: a\r\n"), None);
        assert_eq!(head_end(b"a\r\n\r\nbody"), Some(5));
    }

    #[test]
    fn answers_allow_no_other_site() {
        let text = String::from_utf8(answer(200, "text/plain", "X: y\r\n", b"hi")).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(text.contains("Connection: close\r\n") && text.contains("Content-Length: 2\r\n"));
        assert!(text.ends_with("X: y\r\n\r\nhi"));
        assert!(!text.to_lowercase().contains("access-control"));
        assert!(refusal(403).starts_with(b"HTTP/1.1 403 Forbidden\r\n"));
    }
}
