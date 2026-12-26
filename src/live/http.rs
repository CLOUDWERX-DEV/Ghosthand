//! Just enough HTTP to talk to a model server on this computer or your own network: a GET, and a POST whose answer is read line by line as it
//! comes in. Plain http only.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

const CONNECT: Duration = Duration::from_millis(1500);

#[derive(Debug, PartialEq)]
struct Address { host: String, port: u16, path: String }

fn address(url: &str) -> Result<Address, String> {
    let rest = url.strip_prefix("http://").ok_or_else(|| format!("'{url}': live mode talks plain http, to a server on this computer or your own network"))?;
    let (place, path) = rest.split_once('/').map_or((rest, String::new()), |(p, r)| (p, format!("/{r}")));
    let (host, port) = match place.rsplit_once(':') {
        Some((h, p)) if !p.ends_with(']') => (h, p.parse().map_err(|_| format!("'{url}': not a port"))?),
        _ => (place, 80),
    };
    let clean = |s: &str| !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c.is_control());
    if !clean(host) || path.chars().any(|c| c.is_whitespace() || c.is_control()) { return Err(format!("'{url}': not an address")) }
    Ok(Address { host: host.trim_matches(['[', ']']).into(), port, path })
}

/// The body of an answer that comes in chunks.
struct Chunked<R> { inner: R, left: usize, over: bool }

impl<R: BufRead> Read for Chunked<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 && !self.over {
            let mut line = String::new();
            self.inner.read_line(&mut line)?;
            if line.trim().is_empty() { line.clear(); self.inner.read_line(&mut line)?; } // the line end after the last chunk
            let size = line.trim().split(';').next().unwrap_or("");
            self.left = usize::from_str_radix(size, 16).map_err(|_| std::io::Error::other("the answer broke off"))?;
            self.over = self.left == 0;
        }
        if self.over || buf.is_empty() { return Ok(0) }
        let most = buf.len().min(self.left);
        let n = self.inner.read(&mut buf[..most])?;
        if n == 0 { return Err(std::io::Error::other("the answer broke off")) }
        self.left -= n;
        Ok(n)
    }
}

fn send(url: &str, key: Option<&str>, body: Option<&str>, patience: Duration) -> Result<Box<dyn BufRead>, String> {
    let a = address(url)?;
    let there = || format!("{}:{}", a.host, a.port);
    let spot = (a.host.as_str(), a.port).to_socket_addrs().map_err(|e| format!("{}: {e}", there()))?.next().ok_or_else(|| format!("{}: no such computer", there()))?;
    let mut stream = TcpStream::connect_timeout(&spot, CONNECT).map_err(|e| format!("nothing answers at {} ({e})", there()))?;
    let _ = stream.set_nodelay(true);
    stream.set_read_timeout(Some(patience)).map_err(|e| e.to_string())?;
    let mut head = format!("{} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAccept: */*\r\n", if body.is_some() { "POST" } else { "GET" }, a.path, there());
    if let Some(k) = key.filter(|k| !k.chars().any(char::is_control)) { head += &format!("Authorization: Bearer {k}\r\n"); }
    if let Some(b) = body { head += &format!("Content-Type: application/json\r\nContent-Length: {}\r\n", b.len()); }
    stream.write_all(format!("{head}\r\n{}", body.unwrap_or("")).as_bytes()).map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(stream);
    let (mut line, mut chunked) = (String::new(), false);
    reader.read_line(&mut line).map_err(|e| format!("{} took too long ({e})", there()))?;
    let status: u16 = line.split_whitespace().nth(1).and_then(|s| s.parse().ok()).ok_or("that isn't a web server")?;
    loop {
        line.clear();
        if reader.read_line(&mut line).map_err(|e| e.to_string())? == 0 || line.trim().is_empty() { break }
        let l = line.to_ascii_lowercase();
        chunked |= l.starts_with("transfer-encoding:") && l.contains("chunked");
    }
    let mut body: Box<dyn BufRead> = if chunked { Box::new(BufReader::new(Chunked { inner: reader, left: 0, over: false })) } else { Box::new(reader) };
    if status == 200 { return Ok(body) }
    let mut said = String::new();
    let _ = body.by_ref().take(600).read_to_string(&mut said);
    Err(format!("the model server said {status}: {}", said.trim()))
}

pub fn get(url: &str, key: Option<&str>, patience: Duration) -> Result<String, String> {
    let mut text = String::new();
    send(url, key, None, patience)?.take(4 << 20).read_to_string(&mut text).map_err(|e| e.to_string())?;
    Ok(text)
}

/// Post `body` and hand every line of the answer to `each` as it comes in, until it says stop (false).
pub fn post_lines(url: &str, key: Option<&str>, body: &str, patience: Duration, mut each: impl FnMut(&str) -> Result<bool, String>) -> Result<(), String> {
    for line in send(url, key, Some(body), patience)?.lines() {
        if !each(&line.map_err(|e| format!("the model stopped answering ({e})"))?)? { break }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let a = |u| address(u).map(|a| (a.host, a.port, a.path));
        assert_eq!(a("http://127.0.0.1:8080/v1/models").unwrap(), ("127.0.0.1".into(), 8080, "/v1/models".into()));
        assert_eq!(a("http://[::1]:80/v1").unwrap().0, "::1");
        assert_eq!(a("http://box/v1").unwrap().1, 80);
        for bad in ["https://x/v1", "ftp://x", "http://", "http://a b/", "http://x:port/", "http://x/a\r\nEvil: 1"] { assert!(a(bad).is_err(), "{bad}"); }
    }

    #[test]
    fn chunks_become_lines_again_and_a_cut_is_an_error() {
        let read = |s: &'static str| { let mut t = String::new(); Chunked { inner: s.as_bytes(), left: 0, over: false }.read_to_string(&mut t).map(|_| t) };
        assert_eq!(read("4\r\nab\nc\r\n3;x=1\r\nd\ne\r\n0\r\n\r\n").unwrap(), "ab\ncd\ne");
        assert!(read("9\r\nab").is_err());
        assert!(read("zz\r\nab").is_err());
    }

    #[test]
    fn a_real_answer_over_a_socket() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            for answer in ["HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n6\r\none\ntw\r\n2\r\no\n\r\n0\r\n\r\n", "HTTP/1.1 503 Busy\r\n\r\nloading"] {
                let (mut s, _) = server.accept().unwrap();
                let mut seen = vec![0; 4096];
                let n = s.read(&mut seen).unwrap();
                assert!(String::from_utf8_lossy(&seen[..n]).contains("Authorization: Bearer k\r\n"));
                s.write_all(answer.as_bytes()).unwrap();
            }
        });
        let (url, mut lines) = (format!("http://127.0.0.1:{port}/v1"), vec![]);
        post_lines(&url, Some("k"), "{}", Duration::from_secs(5), |l| { lines.push(l.to_string()); Ok(true) }).unwrap();
        assert_eq!(lines, ["one", "two"]);
        assert_eq!(get(&url, Some("k"), Duration::from_secs(5)).unwrap_err(), "the model server said 503: loading");
        t.join().unwrap();
    }
}
