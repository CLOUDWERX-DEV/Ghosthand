//! The arena's web server: the built in page, saving a result, listing them. It listens on this computer only and answers only its own page:
//! another site open in the same browser can't read or fake scores (the Host and Origin have to be ours).
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::scores;

const MAX_BODY: usize = 64 * 1024;

pub const FILES: &[(&str, &str, &str)] = &[
    ("/", "text/html; charset=utf-8", include_str!("../../arena/index.html")),
    ("/arena.css", "text/css; charset=utf-8", include_str!("../../arena/arena.css")),
    ("/games.css", "text/css; charset=utf-8", include_str!("../../arena/games.css")),
    ("/arena.js", "text/javascript; charset=utf-8", include_str!("../../arena/arena.js")),
    ("/rng.js", "text/javascript; charset=utf-8", include_str!("../../arena/rng.js")),
    ("/dom.js", "text/javascript; charset=utf-8", include_str!("../../arena/dom.js")),
    ("/games/aim.js", "text/javascript; charset=utf-8", include_str!("../../arena/games/aim.js")),
    ("/games/mouse.js", "text/javascript; charset=utf-8", include_str!("../../arena/games/mouse.js")),
    ("/games/keys.js", "text/javascript; charset=utf-8", include_str!("../../arena/games/keys.js")),
    ("/games/find.js", "text/javascript; charset=utf-8", include_str!("../../arena/games/find.js")),
    ("/games/puzzles.js", "text/javascript; charset=utf-8", include_str!("../../arena/games/puzzles.js")),
    ("/games/traps.js", "text/javascript; charset=utf-8", include_str!("../../arena/games/traps.js")),
];

pub struct Arena {
    pub port: u16,
    pub scores: PathBuf,
    /// Set while a script plays: what the page says comes next, and the results since the script started.
    pub script: Option<Mutex<Script>>,
}

#[derive(Default)]
pub struct Script {
    pub state: Value,
    /// Goes up with every state that says something new.
    pub turn: u64,
    /// When the page last said anything.
    pub at: Option<Instant>,
    pub results: Vec<Value>,
}

pub struct Request {
    pub method: String,
    pub path: String,
    pub host: String,
    pub origin: Option<String>,
    pub body: Vec<u8>,
}

pub struct Reply {
    pub code: u16,
    pub kind: &'static str,
    pub body: Vec<u8>,
}

fn answer(code: u16, v: Value) -> Reply { Reply { code, kind: "application/json", body: v.to_string().into_bytes() } }

fn no(code: u16, why: &str) -> Reply { answer(code, json!({"error": why})) }

impl Arena {
    fn ours(&self, r: &Request) -> bool {
        let names = [format!("127.0.0.1:{}", self.port), format!("localhost:{}", self.port)];
        names.contains(&r.host) && r.origin.as_ref().map_or(r.method == "GET", |o| names.iter().any(|n| *o == format!("http://{n}")))
    }

    pub fn handle(&self, r: &Request) -> Reply {
        if !self.ours(r) {
            return no(403, "only the arena's own page may ask");
        }
        match (r.method.as_str(), r.path.as_str()) {
            ("GET", "/api/results") => answer(200, json!({"results": scores::list(&self.scores, 500)})),
            ("POST", "/api/result") => {
                let Ok(v) = serde_json::from_slice::<Value>(&r.body) else { return no(400, "that isn't JSON") };
                let result = match scores::clean(&v, env!("CARGO_PKG_VERSION"), crate::util::now()) { Ok(c) => c, Err(e) => return no(400, &e) };
                if let Err(e) = scores::add(&self.scores, &result) {
                    return no(500, &format!("couldn't save it: {e}"));
                }
                if let Some(mut s) = self.script.as_ref().and_then(|s| s.lock().ok()) {
                    s.results.push(result);
                }
                answer(200, json!({"saved": true}))
            }
            ("POST", "/api/state") => match (&self.script, serde_json::from_slice::<Value>(&r.body)) {
                (None, _) => no(404, "no script is playing"),
                (_, Err(_)) => no(400, "that isn't JSON"),
                (Some(script), Ok(v)) => {
                    if let Ok(mut s) = script.lock() {
                        s.at = Some(Instant::now());
                        if s.state != v { s.state = v; s.turn += 1; }
                    }
                    answer(200, json!({}))
                }
            },
            ("GET", path) => match FILES.iter().find(|(p, _, _)| *p == path) {
                Some((_, kind, text)) => Reply { code: 200, kind, body: text.as_bytes().to_vec() },
                None => no(404, "nothing here"),
            },
            _ => no(404, "nothing here"),
        }
    }
}

fn read(stream: &TcpStream) -> Option<Result<Request, Reply>> {
    let mut r = BufReader::new(stream.take(MAX_BODY as u64 + 16 * 1024));
    let mut line = String::new();
    r.read_line(&mut line).ok().filter(|n| *n > 0)?;
    let mut words = line.split_whitespace();
    let (method, target) = (words.next()?.to_string(), words.next()?.to_string());
    let (mut host, mut origin, mut length) = (String::new(), None, 0usize);
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).ok()? == 0 { return None }
        let Some((k, v)) = h.trim_end().split_once(':') else { break };
        match k.to_ascii_lowercase().as_str() {
            "host" => host = v.trim().to_string(),
            "origin" => origin = Some(v.trim().to_string()),
            "content-length" => length = v.trim().parse().ok()?,
            _ => {}
        }
    }
    if length > MAX_BODY {
        return Some(Err(no(413, "too much")));
    }
    let mut body = vec![0; length];
    r.read_exact(&mut body).ok()?;
    let path = target.split('?').next().unwrap_or("/").to_string();
    Some(Ok(Request { method, path, host, origin, body }))
}

fn serve_one(arena: &Arena, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_nodelay(true);
    let Some(request) = read(&stream) else { return };
    let reply = match request { Ok(r) => arena.handle(&r), Err(e) => e };
    let word = match reply.code { 200 => "OK", 400 => "Bad Request", 403 => "Forbidden", 404 => "Not Found", 413 => "Content Too Large", _ => "Error" };
    let head = format!("HTTP/1.1 {} {word}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'\r\nConnection: close\r\n\r\n", reply.code, reply.kind, reply.body.len());
    let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(&reply.body));
}

pub fn listen(port: u16) -> std::io::Result<TcpListener> { TcpListener::bind(("127.0.0.1", port)) }

pub fn serve(arena: Arc<Arena>, listener: TcpListener) {
    for stream in listener.incoming().flatten() {
        let arena = arena.clone();
        std::thread::spawn(move || serve_one(&arena, stream));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arena(script: bool) -> Arena {
        Arena { port: 7000, scores: crate::paths::use_temp_runtime_dir().join("arena.jsonl"), script: script.then(Mutex::default) }
    }

    fn ask(a: &Arena, method: &str, path: &str, origin: Option<&str>, body: &str) -> Reply {
        a.handle(&Request { method: method.into(), path: path.into(), host: "127.0.0.1:7000".into(), origin: origin.map(String::from), body: body.into() })
    }

    const HOME: Option<&str> = Some("http://127.0.0.1:7000");
    const RESULT: &str = r#"{"game":"click","seed":1,"level":1,"by":"me","ok":true,"ms":10,"actions":1,"hits":1,"wrong":0}"#;

    #[test]
    fn another_site_can_neither_read_nor_write() {
        let a = arena(true);
        assert_eq!(ask(&a, "POST", "/api/result", Some("https://evil.example"), RESULT).code, 403);
        assert_eq!(ask(&a, "POST", "/api/result", None, RESULT).code, 403, "a write has to say where it comes from");
        assert_eq!(ask(&a, "GET", "/api/results", Some("null"), "").code, 403);
        let rebind = Request { method: "GET".into(), path: "/".into(), host: "evil.example:7000".into(), origin: None, body: vec![] };
        assert_eq!(a.handle(&rebind).code, 403, "a name that points here is not us");
        assert!(scores::list(&a.scores, 9).is_empty());
    }

    #[test]
    fn a_result_is_saved_and_comes_back() {
        let a = arena(true);
        assert_eq!(ask(&a, "POST", "/api/result", HOME, RESULT).code, 200);
        let v: Value = serde_json::from_slice(&ask(&a, "GET", "/api/results", None, "").body).unwrap();
        assert_eq!(v["results"][0]["game"], "click");
        assert_eq!(a.script.as_ref().unwrap().lock().unwrap().results.len(), 1);
        assert_eq!(ask(&a, "POST", "/api/result", HOME, r#"{"ok":true}"#).code, 400);
        assert_eq!(ask(&a, "POST", "/api/result", HOME, "nope").code, 400);
    }

    #[test]
    fn pages_are_served_and_the_rest_is_not() {
        let a = arena(false);
        assert_eq!(ask(&a, "GET", "/", None, "").code, 200);
        for path in ["/nope", "/../Cargo.toml", "/api"] { assert_eq!(ask(&a, "GET", path, None, "").code, 404, "{path}"); }
        assert_eq!(ask(&a, "POST", "/api/state", HOME, "{}").code, 404, "the answers are only told to a script");
    }

    #[test]
    fn every_game_can_be_repeated_from_its_seed() {
        for (path, _, text) in FILES { assert!(!text.contains("Math.random"), "{path} must use the seeded numbers"); }
    }

    #[test]
    fn it_answers_over_a_real_socket() {
        let listener = listen(0).unwrap();
        let port = listener.local_addr().unwrap().port();
        let a = Arc::new(Arena { port, ..arena(false) });
        std::thread::spawn(move || serve(a, listener));
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET /rng.js?x=1 HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 200 OK") && out.contains("export"), "{out}");
    }
}
