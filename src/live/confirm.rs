//! What a conversation asks about before doing it, and what counts as an answer. The program decides and listens. The model is never asked, so
//! it can't say yes to itself, and neither can a page.
use super::command::{risky, Command};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode { Risky, Never, Changes }

impl Mode {
    pub fn parse(text: &str) -> Option<Mode> {
        match text { "risky" => Some(Mode::Risky), "never" => Some(Mode::Never), "changes" => Some(Mode::Changes), _ => None }
    }
}

/// What it knows about the moment. `typed` is what was typed since the last click.
pub struct Now<'a> { pub app: &'a str, pub title: &'a str, pub typed: &'a str, pub always: bool }

const TERMINALS: &[&str] = &["kitty", "alacritty", "foot", "ghostty", "wezterm", "konsole", "terminal", "xterm", "herdr", "tilix", "rio"];
const CHATS: &[&str] = &["mail", "thunderbird", "geary", "outlook", "whatsapp", "telegram", "signal", "discord", "slack", "teams", "messenger", "messages", "chat", "element", "linkedin", "instagram", "reddit", "threads", "herdr", "claude", "chatgpt", "codex", "gemini"];
/// Words in a command line or a launcher that can't be taken back.
const DANGER: &[&str] = &["rm", "rmdir", "dd", "mkfs", "shred", "wipefs", "sudo", "doas", "pkexec", "shutdown", "poweroff", "reboot", "halt", "suspend", "hibernate", "logout", "kill", "killall", "pkill", "truncate"];

fn words(text: &str) -> Vec<String> { text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect() }
fn any(text: &str, of: &[&str]) -> bool { let w = words(text); of.iter().any(|o| w.iter().any(|x| x == o)) }
fn part(text: &str, of: &[&str]) -> bool { let t = text.to_lowercase(); of.iter().any(|o| t.contains(o)) }

fn unsaved(title: &str) -> bool {
    let t = title.trim();
    t.starts_with(['*', '●', '•']) || t.ends_with(['*', '●', '•']) || part(t, &["unsaved", "not saved", "[modified]", "(modified)"])
}

fn dangerous(typed: &str) -> bool {
    let t = typed.to_lowercase();
    any(typed, DANGER) || t.contains("power off") || t.contains("shut down") || t.contains("log out") || t.contains("git push") || t.contains("--force") || (t.contains('>') && !t.contains("->"))
}

/// The question to ask before this step, or None to go ahead.
pub fn needs(mode: Mode, c: &Command, now: &Now) -> Option<String> {
    if mode == Mode::Never { return None }
    match c {
        Command::Run { name, args } => {
            let what = format!("{name} {}", args.join(" ")).trim().to_string();
            let closes = words(name).iter().any(|w| w == "close" || w == "quit");
            if closes && (unsaved(now.title) || part(now.app, TERMINALS)) { return Some(format!("Close {}?", window(now))) }
            (now.always || mode == Mode::Changes).then(|| format!("Do this: {what}?"))
        }
        Command::Do { actions, name, .. } => {
            let action = actions.first().map_or("", String::as_str);
            let (verb, rest) = action.split_once(' ').unwrap_or((action, ""));
            let key = rest.to_lowercase().replace("enter", "return");
            if risky(name) { return Some(format!("Press \"{name}\"?")) }
            if verb == "key" {
                let last = key.split_whitespace().last().unwrap_or("");
                if last.ends_with("return") {
                    if part(now.app, TERMINALS) && dangerous(now.typed) { return Some(format!("Run \"{}\"?", now.typed.trim())) }
                    if dangerous(now.typed) { return Some(format!("Press Return on \"{}\"?", now.typed.trim())) }
                    if (part(now.app, CHATS) || any(now.title, CHATS)) && !now.typed.is_empty() { return Some(format!("Send \"{}\"?", super::context::cut(now.typed, 80))) }
                }
                if last == "delete" || last.ends_with("+delete") { return Some("Delete what's selected?".into()) }
                if ["super+q", "alt+f4", "ctrl+q", "ctrl+w", "ctrl+shift+w"].contains(&last) && (unsaved(now.title) || part(now.app, TERMINALS)) { return Some(format!("Close {}?", window(now))) }
            }
            // looking around changes nothing
            let looks = matches!(verb, "move" | "scroll") || matches!(key.as_str(), "escape" | "tab" | "page_down" | "page_up" | "pagedown" | "pageup" | "down" | "up" | "left" | "right" | "home" | "end");
            (mode == Mode::Changes && !looks).then(|| match verb {
                "type" => format!("Type \"{}\"?", super::context::cut(rest, 80)),
                "key" => format!("Press {rest}?"),
                _ => format!("Click \"{name}\"?"),
            })
        }
        _ => None,
    }
}

fn window(now: &Now) -> String { if now.title.is_empty() { "this window".into() } else { format!("\"{}\"", super::context::cut(now.title, 50)) } }

/// Lower case, no punctuation, single spaces: so "Yes!" is "yes", and an unfinished sentence can be compared with the finished one.
pub fn plain(text: &str) -> String { words(&text.replace(['\'', '’'], "")).join(" ") }

/// Yes, no, or something else.
pub fn answer(text: &str) -> Option<bool> {
    let t = plain(text);
    let t = t.strip_prefix("um ").or(t.strip_prefix("uh ")).unwrap_or(&t);
    match t {
        "yes" | "yeah" | "yep" | "yup" | "yes please" | "yes do it" | "do it" | "go ahead" | "yes go ahead" | "sure" | "ok" | "okay" | "confirm" | "yes send it" | "send it" | "yes delete it" | "thats right" | "yes thats right" | "yes yes" => Some(true),
        // "know" and "now" are how "no" is often heard. Taken for a no, the worst that happens is that nothing is done
        "no" | "know" | "now" | "oh no" | "nope" | "nah" | "dont" | "dont do it" | "no dont" | "no thanks" | "no no" | "not that" | "leave it" => Some(false),
        _ => None,
    }
}

#[derive(Debug, PartialEq)]
pub enum Order { Stop, Pause, GoOn }

/// Words the program answers itself, because they can't wait for a model. Only when they're all that was said.
pub fn order(text: &str) -> Option<Order> {
    let t = plain(text);
    let t = t.strip_prefix("please ").or(t.strip_suffix(" please")).unwrap_or(&t);
    match t {
        "stop" | "stop stop" | "stop stop stop" | "stop it" | "stop that" | "stop now" | "no stop" | "cancel" | "cancel that" | "cancel it" | "abort" | "never mind" | "nevermind" | "forget it" => Some(Order::Stop),
        "wait" | "hold on" | "wait wait" | "wait a second" | "wait a moment" | "one second" | "one moment" | "pause" | "hang on" => Some(Order::Pause),
        "go on" | "continue" | "carry on" | "keep going" | "resume" | "go ahead" | "ok go on" | "okay go on" => Some(Order::GoOn),
        _ => None,
    }
}

/// Could this unfinished sentence become an order? Then hold still until it's clear.
pub fn starts_like_an_order(text: &str) -> bool {
    let t = plain(text);
    matches!(t.split(' ').next(), Some("stop" | "no" | "wait" | "cancel" | "hold" | "never" | "dont" | "abort" | "pause" | "hang"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(action: &str, name: &str) -> Command { Command::Do { actions: vec![action.into()], name: name.into(), at: None } }
    fn run(line: &str) -> Command { let mut w = line.split(' ').map(String::from); Command::Run { name: w.next().unwrap(), args: w.collect() } }
    fn now<'a>(app: &'a str, title: &'a str, typed: &'a str) -> Now<'a> { Now { app, title, typed, always: false } }
    fn asks(c: Command, n: Now) -> bool { needs(Mode::Risky, &c, &n).is_some() }

    #[test]
    fn it_asks_before_what_cannot_be_taken_back() {
        let chrome = || now("google-chrome", "Inbox - Gmail mail", "see you at five");
        assert!(asks(act("click 1 1", "Send"), now("a", "", "")) && asks(act("click 1 1", "Delete file"), now("a", "", "")) && asks(act("click 1 1", "Buy now"), now("a", "", "")));
        assert!(asks(act("key Return", ""), chrome()) && asks(act("key ctrl+Return", ""), chrome()));
        assert!(asks(act("key Delete", ""), now("nemo", "Downloads", "")) && asks(act("key shift+Delete", ""), now("nemo", "", "")));
        assert!(asks(act("key Return", ""), now("kitty", "zsh", "rm -r old")) && asks(act("key Return", ""), now("kitty", "zsh", "sudo pacman -Syu")));
        assert!(asks(act("key Return", ""), now("", "", "shutdown")) && asks(act("key Return", ""), now("", "", "power off")));
        assert!(asks(act("key ctrl+w", ""), now("code", "● main.rs", "")) && asks(run("close-window"), now("noteism", "notes.md *", "")) && asks(run("close-window"), now("kitty", "zsh", "")));
    }

    #[test]
    fn a_message_to_an_agent_is_a_message() {
        for n in [now("herdr", "Ghosthand", "good morning"), now("google-chrome", "Claude - Google Chrome", "hi")] { assert!(asks(act("key Return", ""), n)); }
    }

    #[test]
    fn ordinary_work_goes_ahead() {
        for (c, n) in [
            (act("click 1 1", "Downloads"), now("nemo", "Home", "")), (act("key Return", ""), now("", "", "files")), (act("key Return", ""), now("google-chrome", "New Tab", "weather")),
            (act("key Return", ""), now("kitty", "zsh", "ls -la")), (act("type hello", ""), now("google-chrome", "Gmail", "")), (run("close-window"), now("nemo", "Home", "")), (run("workspace 3"), now("kitty", "zsh", "")),
        ] { assert_eq!(needs(Mode::Risky, &c, &n), None, "{c:?}"); }
    }

    #[test]
    fn the_other_ways() {
        let n = now("nemo", "Home", "");
        assert_eq!(needs(Mode::Never, &act("click 1 1", "Delete"), &n), None);
        assert!(needs(Mode::Changes, &act("click 1 1", "Downloads"), &n).is_some() && needs(Mode::Changes, &run("workspace 3"), &n).is_some());
        assert!(needs(Mode::Changes, &act("scroll 5", ""), &n).is_none() && needs(Mode::Changes, &act("key Escape", ""), &n).is_none());
        assert!(needs(Mode::Risky, &run("lock"), &Now { always: true, ..n }).is_some());
    }

    #[test]
    fn a_yes_is_only_a_yes_when_that_is_all() {
        for y in ["Yes.", "yeah", "Um, yes", "Do it!", "OK"] { assert_eq!(answer(y), Some(true), "{y}"); }
        for n in ["No.", "Know.", "Now", "nope", "Don't"] { assert_eq!(answer(n), Some(false), "{n}"); }
        for x in ["yes but not that one", "no, the other one", "yesterday", ""] { assert_eq!(answer(x), None, "{x}"); }
    }

    #[test]
    fn orders_are_whole_sentences() {
        for s in ["Stop.", "stop it", "Please stop", "Stop, please.", "Cancel that.", "Never mind"] { assert_eq!(order(s), Some(Order::Stop), "{s}"); }
        assert_eq!((order("Hold on."), order("Go on"), order("Stop the music.")), (Some(Order::Pause), Some(Order::GoOn), None));
        assert!(starts_like_an_order("Stop") && starts_like_an_order("No, the") && !starts_like_an_order("Notes") && !starts_like_an_order(""));
    }
}
