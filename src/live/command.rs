//! What the model may say in live mode, one short command a line, turned into actions. Everything it writes is checked here first: a line that
//! isn't one of these does nothing, and the model is told why.
use crate::image::Region;

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// A thought the model leaves itself.
    Note(String),
    /// It wants to work this one out first.
    Think,
    /// Actions in Ghosthand's own words. `name` is what the model says it presses, `at` where, in screenshot pixels.
    Do { actions: Vec<String>, name: String, at: Option<(f64, f64)> },
    /// Show me this part, larger.
    Zoom(f64, f64),
    Wait,
    Done(String),
    Stuck(String),
    /// Words for the person. Only a conversation has somebody to hear them.
    Say(String),
    /// Nothing to do, or that wasn't meant for it.
    Idle,
    /// One of the named actions it was given, with its arguments.
    Run { name: String, args: Vec<String> },
}

/// How the numbers of an answer map onto the screen: the part of it the model was shown, and how many steps it counts across that.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View { pub region: Region, pub across: f64, pub down: f64 }

impl View {
    fn point(&self, (x, y): (f64, f64)) -> Result<(f64, f64), String> {
        if !(0.0..=self.across).contains(&x) || !(0.0..=self.down).contains(&y) {
            return Err(format!("{x},{y} is outside the picture: x goes from 0 to {}, y from 0 to {}", self.across, self.down));
        }
        let [left, top, w, h] = self.region.map(|v| v as f64);
        Ok(((left + x / self.across * w).min(left + w - 1.0).round(), (top + y / self.down * h).min(top + h - 1.0).round()))
    }
}

/// The first two numbers in a piece of text: `531,392`, `(531, 392)`, `x=531 y=392`.
fn two(text: &str) -> Option<(f64, f64)> {
    let mut n = text.split(|c: char| !c.is_ascii_digit() && c != '.').filter_map(|t| t.trim_matches('.').parse::<f64>().ok());
    Some((n.next()?, n.next()?))
}

fn unquote(s: &str) -> &str {
    let s = s.trim();
    ['"', '\'', '`'].iter().find_map(|q| s.strip_prefix(*q)?.strip_suffix(*q)).unwrap_or(s)
}

/// `NAME @ X,Y`: the name and the place.
fn target(rest: &str) -> Result<(String, (f64, f64)), String> {
    let (name, place) = rest.rsplit_once('@').ok_or("say where: NAME @ X,Y")?;
    Ok((unquote(name).to_string(), two(place).ok_or("say where: NAME @ X,Y")?))
}

const MODIFIERS: &[&str] = &["super", "ctrl", "control", "alt", "shift", "meta", "win", "hyper"];

/// Where an action's keys go. The desktop takes a shortcut like super+space whatever is in front. Everything else lands in the window that has the
/// keyboard, whichever that is.
#[derive(Debug, PartialEq)]
pub enum Keys { None, Desktop, Window }

pub fn keys(action: &str) -> Keys {
    let Some((verb, rest)) = action.split_once(' ') else { return Keys::None };
    let combo = rest.to_ascii_lowercase();
    match verb {
        "type" => Keys::Window,
        "key" if ["super+", "meta+", "win+", "hyper+"].iter().any(|m| combo.contains(m)) || combo == "alt+tab" => Keys::Desktop,
        "key" if combo != "escape" => Keys::Window,
        _ => Keys::None,
    }
}

/// One line of the model's answer. None for a line with nothing in it.
pub fn parse(line: &str, view: &View) -> Option<Result<Command, String>> {
    let line = line.trim().trim_start_matches(['-', '*', '>']).trim().trim_matches('`').trim();
    let line = match line.split_once(['.', ')']) { Some((n, rest)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => rest.trim(), _ => line };
    if line.is_empty() { return None }
    let (verb, rest) = line.split_once([' ', ':']).map_or((line, ""), |(v, r)| (v, r.trim()));
    Some(command(&verb.trim_end_matches(':').to_ascii_lowercase(), rest, view))
}

fn command(verb: &str, rest: &str, view: &View) -> Result<Command, String> {
    let press = |action: &str| -> Result<Command, String> {
        let (name, p) = target(rest)?;
        let (x, y) = view.point(p)?;
        Ok(Command::Do { actions: vec![format!("{action} {x} {y}")], name, at: Some((x, y)) })
    };
    let plain = |action: String| Ok(Command::Do { actions: vec![action], name: String::new(), at: None });
    match verb {
        "click" => press("click"),
        "double" => press("dclick"),
        "right" => press("rclick"),
        "hover" => press("move"),
        "drag" => {
            let (from, to) = rest.rsplit_once(" to ").ok_or("drag needs NAME @ X,Y to X,Y")?;
            let (name, a) = target(from)?;
            let (a, b) = (view.point(a)?, view.point(two(to.rsplit('@').next().unwrap_or(to)).ok_or("drag needs NAME @ X,Y to X,Y")?)?);
            Ok(Command::Do { actions: vec![format!("drag {} {} {} {}", a.0, a.1, b.0, b.1)], name, at: Some(a) })
        }
        "type" if !unquote(rest).is_empty() => plain(format!("type {}", unquote(rest).replace('\\', "\\\\"))),
        "key" | "press" if MODIFIERS.contains(&unquote(rest).to_ascii_lowercase().as_str()) => Err(format!("{} alone does nothing, write the whole shortcut on one line, like key super+space", unquote(rest))),
        "key" | "press" if !rest.is_empty() => plain(format!("key {}", unquote(rest).replace(" + ", "+"))),
        "scroll" => {
            let (what, place) = rest.rsplit_once('@').map_or((rest, None), |(w, p)| (w, two(p)));
            let n = what.split_whitespace().find_map(|w| w.parse::<f64>().ok()).unwrap_or(5.0).abs().clamp(1.0, 30.0);
            let n = if what.to_ascii_lowercase().contains("up") { -n } else { n };
            let at = place.map(|p| view.point(p)).transpose()?;
            plain(at.map_or(format!("scroll {n}"), |(x, y)| format!("scroll {n} {x} {y}")))
        }
        "zoom" => { let (x, y) = view.point(two(rest.rsplit('@').next().unwrap_or(rest)).ok_or("zoom needs @ X,Y")?)?; Ok(Command::Zoom(x, y)) }
        "wait" => Ok(Command::Wait),
        "note" => Ok(Command::Note(rest.into())),
        // it thought out loud right there, so that was it
        "think" if rest.len() > 3 => Ok(Command::Note(rest.into())),
        "think" => Ok(Command::Think),
        "done" => Ok(Command::Done(rest.into())),
        "stuck" => Ok(Command::Stuck(rest.into())),
        "say" if !unquote(rest).is_empty() => Ok(Command::Say(unquote(rest).into())),
        "idle" => Ok(Command::Idle),
        "run" if !rest.is_empty() => {
            let mut words = rest.split_whitespace().map(|w| unquote(w).to_string());
            Ok(Command::Run { name: words.next().unwrap_or_default(), args: words.collect() })
        }
        _ => Err(format!("'{}' isn't a command", verb.chars().take(30).collect::<String>())),
    }
}

/// Buttons that can't be taken back, by the name the model gives them. A help, not a guarantee: it can call a button anything.
pub fn risky(name: &str) -> bool {
    const WORDS: &[&str] = &["delete", "remove", "erase", "format", "send", "submit", "post", "publish", "pay", "buy", "purchase", "order", "checkout", "transfer", "uninstall", "discard", "reset", "wipe"];
    name.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| WORDS.contains(&w))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: View = View { region: [0, 0, 2560, 1600], across: 1000.0, down: 1000.0 };
    fn p(line: &str) -> Result<Command, String> { parse(line, &FULL).unwrap() }
    fn actions(line: &str) -> Vec<String> { match p(line) { Ok(Command::Do { actions, .. }) => actions, other => panic!("{line}: {other:?}") } }

    #[test]
    fn commands_become_actions_in_screen_pixels() {
        assert_eq!(p("click Save @ 500,250"), Ok(Command::Do { actions: vec!["click 1280 400".into()], name: "Save".into(), at: Some((1280.0, 400.0)) }));
        for same in ["1. click \"Save\" @ (500, 250)", "- `click Save @ 500 , 250`", "Click: Save @ x=500 y=250"] { assert_eq!(p(same), p("click Save @ 500,250"), "{same}"); }
        assert_eq!(actions("double Report.pdf @ 0,0"), ["dclick 0 0"]);
        assert_eq!(actions("right the desktop @ 1000,1000"), ["rclick 2559 1599"], "the edge is still on the screen");
        assert_eq!(actions("drag card @ 100,100 to 200,100"), ["drag 256 160 512 160"]);
        assert_eq!(actions("drag a to b @ 100,100 to bin @ 200,100"), ["drag 256 160 512 160"]);
        assert_eq!(actions("scroll down 5 @ 500,500"), ["scroll 5 1280 800"]);
        assert_eq!(actions("scroll up"), ["scroll -5"]);
        assert_eq!(actions("key ctrl + s"), ["key ctrl+s"]);
        assert_eq!(actions("type \"a 'b' c\""), ["type a 'b' c"]);
        assert_eq!(actions(r"type C:\new"), [r"type C:\\new"], "a backslash is typed, never a line break");
        assert_eq!(p("done it's saved"), Ok(Command::Done("it's saved".into())));
        assert_eq!(p("wait"), Ok(Command::Wait));
    }

    #[test]
    fn a_zoomed_view_maps_back() {
        let v = View { region: [1000, 600, 640, 400], across: 1000.0, down: 1000.0 };
        assert_eq!(parse("zoom @ 500,500", &v), Some(Ok(Command::Zoom(1320.0, 800.0))));
    }

    #[test]
    fn nonsense_does_nothing() {
        assert_eq!(parse("  ", &FULL), None);
        for bad in ["click Save", "click Save @ 1200,5", "click @", "type", "key", "I will now click the button", "sudo reboot", "drag a @ 1,1", "click x @ 5"] { assert!(p(bad).is_err(), "{bad}"); }
    }

    #[test]
    fn thinking_out_loud_is_a_note() {
        assert_eq!((p("think"), p("think: I need the launcher")), (Ok(Command::Think), Ok(Command::Note("I need the launcher".into()))));
    }

    #[test]
    fn risky_goes_by_whole_words() {
        assert!(risky("Delete file") && risky("send") && risky("Place order"));
        assert!(!risky("Sender") && !risky("Formatting") && !risky("Open"));
    }

    #[test]
    fn a_shortcut_is_one_line_and_its_keys_go_somewhere() {
        assert!(p("key super").is_err() && p("press Ctrl").is_err() && p("key super+space").is_ok());
        for (action, to) in [("key super+space", Keys::Desktop), ("key alt+Tab", Keys::Desktop), ("key Return", Keys::Window), ("key ctrl+w", Keys::Window), ("type hi", Keys::Window), ("key Escape", Keys::None), ("click 1 2", Keys::None)] {
            assert_eq!(keys(action), to, "{action}");
        }
    }
}
