//! Named actions for a conversation, from a file: `run workspace 3` instead of hunting for a button. The file says which program each one
//! starts. The model only picks a name and fills in arguments, and those are checked and handed over as they are, never through a shell.
//!
//! {"actions": [{"name": "workspace", "args": ["number"], "help": "go to workspace N", "run": ["niri", "msg", "action", "focus-workspace", "{1}"]}]}
//! Kinds of arguments: number, word, text (the rest of the line), url, or a choice like "left|right". A `?` at the end makes one optional.
//! `"ask": true` asks the person first, every time.
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

const PATIENCE: Duration = Duration::from_secs(6);
/// How much of what a program says goes back to the model.
const ANSWER: usize = 300;

#[derive(Debug, Clone)]
struct Action { name: String, help: String, args: Vec<String>, run: Vec<String>, ask: bool }

#[derive(Debug, Clone, Default)]
pub struct Actions(Vec<Action>);

fn strings(v: &Value) -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect() }

fn check(kind: &str, given: &str) -> Result<String, String> {
    let bad = |what: &str| Err(format!("'{}' isn't {what}", super::context::cut(given, 40)));
    if given.chars().any(char::is_control) { return bad("plain text") }
    match kind {
        "number" => if !given.is_empty() && given.len() <= 5 && given.bytes().all(|b| b.is_ascii_digit()) { Ok(given.into()) } else { bad("a number") },
        "word" => if (1..=80).contains(&given.len()) && !given.starts_with(['-', '.']) && !given.contains("..") && given.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) { Ok(given.into()) } else { bad("a plain name") },
        // a dash in front would be an option for the program
        "text" => if (1..=400).contains(&given.chars().count()) && !given.starts_with('-') { Ok(given.into()) } else { bad("a short text") },
        "url" => {
            let url = if given.contains("://") { given.to_string() } else { format!("https://{given}") };
            let host = url.strip_prefix("https://").or(url.strip_prefix("http://")).map(|r| r.split(['/', '?', '#']).next().unwrap_or(""));
            let fine = host.is_some_and(|h| (h.contains('.') || h.starts_with("localhost")) && h.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b)));
            if fine && url.len() <= 1000 && !url.contains(char::is_whitespace) { Ok(url) } else { bad("a web address") }
        }
        choice => choice.split('|').find(|c| c.eq_ignore_ascii_case(given)).map(String::from).ok_or_else(|| format!("'{}' isn't one of {}", super::context::cut(given, 40), choice.replace('|', ", "))),
    }
}

impl Actions {
    pub fn parse(text: &str) -> Result<Actions, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("the actions file: {e}"))?;
        let mut all = Vec::new();
        for a in v["actions"].as_array().ok_or("the actions file needs a list called actions")? {
            let action = Action { name: a["name"].as_str().unwrap_or("").into(), help: a["help"].as_str().unwrap_or("").into(), args: strings(&a["args"]), run: strings(&a["run"]), ask: a["ask"] == true };
            if check("word", &action.name).is_err() || action.run.is_empty() || action.run[0].contains('{') { return Err(format!("the actions file: '{}' needs a plain name and a program to run", action.name)) }
            all.push(action);
        }
        Ok(Actions(all))
    }

    pub fn load(path: &str) -> Result<Actions, String> { Actions::parse(&std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?) }

    /// What the model reads about them.
    pub fn list(&self) -> String {
        self.0.iter().map(|a| {
            let args: String = a.args.iter().map(|k| format!(" {}", k.trim_end_matches('?').to_uppercase().replace("NUMBER", "N") + if k.ends_with('?') { "?" } else { "" })).collect();
            let args = if a.args.iter().any(|k| k.contains('|')) { a.args.iter().map(|k| format!(" {k}")).collect() } else { args };
            format!("run {}{args}: {}\n", a.name, a.help)
        }).collect()
    }

    pub fn asks(&self, name: &str) -> bool { self.0.iter().any(|a| a.name == name && a.ask) }

    /// The program and its arguments for one action.
    pub fn line(&self, name: &str, given: &[String]) -> Result<Vec<String>, String> {
        let a = self.0.iter().find(|a| a.name.eq_ignore_ascii_case(name)).ok_or_else(|| format!("there is no action called {}", super::context::cut(name, 40)))?;
        let (mut left, mut values) = (given.to_vec(), Vec::<Option<String>>::new());
        for (i, kind) in a.args.iter().enumerate() {
            let (kind, optional) = kind.strip_suffix('?').map_or((kind.as_str(), false), |k| (k, true));
            if left.is_empty() {
                if optional { values.push(None); continue }
                return Err(format!("{} needs {}", a.name, a.args.join(" ")));
            }
            // the last one may have spaces in it
            let one = if kind == "text" && i + 1 == a.args.len() { std::mem::take(&mut left).join(" ") } else { left.remove(0) };
            values.push(Some(check(kind, &one)?));
        }
        if !left.is_empty() { return Err(format!("{} takes {}", a.name, if a.args.is_empty() { "nothing after it".into() } else { a.args.join(" ") })) }
        Ok(a.run.iter().filter_map(|part| match part.strip_prefix('{').and_then(|p| p.strip_suffix('}')).and_then(|n| n.parse::<usize>().ok()) {
            Some(n) => values.get(n.wrapping_sub(1)).cloned().flatten(),
            None => Some(part.clone()),
        }).collect())
    }

    /// Start it. A program that goes on (an app) is left alone, one that ends has its say.
    pub fn start(&self, name: &str, given: &[String]) -> Result<String, String> {
        let line = self.line(name, given)?;
        let mut child = Command::new(&line[0]).args(&line[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{}: {e}", line[0]))?;
        let begun = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) if begun.elapsed() < PATIENCE => std::thread::sleep(Duration::from_millis(5)),
                Ok(None) => { std::thread::spawn(move || child.wait_with_output()); return Ok("still working on it".into()) }
                Err(e) => return Err(e.to_string()),
            }
        };
        // whatever it started may still hold the pipes open, so don't wait for their end
        use std::io::Read;
        use std::os::fd::AsRawFd;
        let read = |pipe: &mut dyn Read, fd: i32| {
            unsafe { libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK); }
            let mut buf = [0u8; 4096];
            pipe.read(&mut buf).map_or(String::new(), |n| super::context::cut(&String::from_utf8_lossy(&buf[..n]), ANSWER))
        };
        let out = child.stdout.take().map_or(String::new(), |mut p| { let fd = p.as_raw_fd(); read(&mut p, fd) });
        let err = child.stderr.take().map_or(String::new(), |mut p| { let fd = p.as_raw_fd(); read(&mut p, fd) });
        if status.success() { Ok(out) } else { Err(if err.is_empty() { format!("{} said no", line[0]) } else { err }) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> Actions {
        Actions::parse(r#"{"actions": [
            {"name": "workspace", "args": ["number"], "help": "go to workspace N", "run": ["niri", "focus", "{1}"]},
            {"name": "focus", "args": ["left|right"], "run": ["niri", "{1}"]},
            {"name": "app", "args": ["word"], "run": ["launch", "--", "{1}"]},
            {"name": "find", "args": ["text"], "run": ["search", "{1}"]},
            {"name": "web", "args": ["url"], "run": ["browser", "{1}"]},
            {"name": "terminal", "args": ["word?"], "run": ["term", "{1}"], "ask": true},
            {"name": "echo", "args": ["text"], "run": ["echo", "{1}"]},
            {"name": "fail", "run": ["false"]}
        ]}"#).unwrap()
    }
    fn line(l: &str) -> Result<String, String> {
        let mut w = l.split(' ').map(String::from);
        some().line(&w.next().unwrap(), &w.collect::<Vec<_>>()).map(|v| v.join("|"))
    }

    #[test]
    fn a_name_and_arguments_become_a_program() {
        for (said, is) in [("workspace 3", "niri|focus|3"), ("focus Left", "niri|left"), ("app org.gnome.Files", "launch|--|org.gnome.Files"), ("find my old notes; ls", "search|my old notes; ls"), ("web github.com/a?b=1", "browser|https://github.com/a?b=1"), ("web http://localhost:8080/", "browser|http://localhost:8080/"), ("terminal", "term"), ("terminal x", "term|x")] {
            assert_eq!(line(said).as_deref(), Ok(is), "{said}");
        }
    }

    #[test]
    fn anything_else_is_refused() {
        for bad in ["nope", "workspace", "workspace x", "workspace 3 4", "workspace 3;ls", "focus up", "app ../../bin/sh", "app a/b", "app --help", "app $(ls)", "find -rf", "find a\nb", "web javascript:alert(1)", "web file:///etc/passwd", "web https://a b", "web nodots", "web https://user@evil.com", "fail x"] {
            assert!(line(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_bad_file_is_said() {
        for bad in ["", "{}", r#"{"actions": [{"name": "a b", "run": ["x"]}]}"#, r#"{"actions": [{"name": "a"}]}"#, r#"{"actions": [{"name": "a", "args": ["text"], "run": ["{1}"]}]}"#] { assert!(Actions::parse(bad).is_err(), "{bad}"); }
    }

    #[test]
    fn what_a_program_says_comes_back_and_a_shell_never_sees_it() {
        let a = some();
        assert_eq!(a.start("echo", &["$HOME;".into(), "`id`".into()]).unwrap(), "$HOME; `id`");
        assert!(a.start("fail", &[]).is_err() && a.asks("terminal") && !a.asks("echo"));
        assert!(a.list().contains("run workspace N: go to workspace N\nrun focus left|right: "));
    }
}
