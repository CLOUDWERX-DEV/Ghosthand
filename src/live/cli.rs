//! `ghosthand live` on the real desktop: the task, `check` (is there a model, can it see, how fast) and `calibrate` (the best picture for it).
use std::io::Write;
use std::time::Instant;

use serde_json::{json, Value};

use super::model::{Asking, Model};
use super::{command, run, Ask, Limits, Line, World};
use crate::config::Config;
use crate::gate::{EXIT_FAILED, EXIT_USAGE};
use crate::image::Image;
use crate::session::{Outcome, Services, SessionRequest};
use crate::util::{pause, Stop};

const HELP: &str = "ghosthand live [--steps N] [--minutes N] TASK   let a model on your computer do a task, looking at the screen as it goes
ghosthand live check                             which model it would use, whether that can see, and how fast it answers
ghosthand live calibrate                         try picture sizes and ways to count, and say which suits the model best
ghosthand live --talk [--rules FILE] [--actions FILE] [--tips DIR] [--context TOKENS] [--confirm risky|never|changes] [--steps N] [--minutes N]
                                                 a conversation: what the person says comes in on stdin and what it does goes out on stdout, as
                                                 lines of JSON. For programs that listen to a microphone";
pub(super) const SCOPE: &str = "mouse and keyboard";
/// What live mode never looks at unless `live_avoid` in the config says otherwise.
const PRIVATE: [&str; 5] = ["keepass", "bitwarden", "1password", "proton-pass", "keywerx"];

pub(super) struct Real { pub cfg: Config, pub svc: Services, pub model: Model, pub did: Vec<String>, pub asking: Option<Asking> }

impl World for Real {
    fn look(&mut self) -> Result<Image, String> { self.svc.stream.borrow_mut().here(); crate::screen::picture() }
    fn settle(&mut self) -> Result<(), String> {
        if crate::screen::direct().is_err() { pause(crate::settle::BLIND); return Ok(()) }
        let revoked = &self.svc.revoked;
        match crate::settle::settle(1.5, crate::screen::direct, &mut || if revoked() { Err(Stop::Revoked) } else { Ok(()) }, pause) {
            Err(Stop::Revoked) => Err(self.why()),
            Err(Stop::Failed(e)) => Err(e),
            Ok(_) => Ok(()),
        }
    }
    fn ask(&mut self, picture: &Image, ask: &Ask) -> Result<(), String> { self.asking = Some(self.model.start(picture.to_png()?, ask)); Ok(()) }
    fn line(&mut self) -> Result<Line, String> { self.asking.as_ref().map_or(Ok(Line::Over), Asking::line) }
    fn hush(&mut self) { self.asking = None; }
    fn act(&mut self, actions: &[String]) -> Outcome {
        self.did.extend_from_slice(actions);
        crate::session::execute("Live", "live mode", 0, actions, &mut self.svc, &self.cfg, crate::layout::current())
    }
    fn app(&mut self) -> String { crate::windows::focused().and_then(|w| w["app"].as_str().map(String::from)).unwrap_or_default() }
    fn allowed(&mut self) -> Result<(), String> {
        if (self.svc.revoked)() { return Err(self.why()) }
        if crate::sessions::current().is_some_and(|s| s.covers(SCOPE)) { Ok(()) } else { Err("the session is over".into()) }
    }
    fn say(&mut self, line: &str) { let mut out = std::io::stdout(); let _ = writeln!(out, "{line}"); let _ = out.flush(); }
    fn picture(&self) -> (u32, bool) { (self.model.width, self.model.pixels) }
}

impl Real {
    fn why(&self) -> String { if self.svc.hand.load(std::sync::atomic::Ordering::Relaxed) { crate::session::YOURS.into() } else { "taken back".into() } }
}

pub(super) fn limits(cfg: &Config) -> Limits {
    Limits {
        steps: cfg.number("live_steps").unwrap_or(40.0).clamp(1.0, 1000.0) as usize,
        seconds: cfg.number("live_minutes").unwrap_or(5.0).clamp(0.5, 240.0) * 60.0,
        careful: cfg.flag("live_careful", false),
        avoid: match cfg.value("live_avoid") {
            Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
            _ => PRIVATE.iter().map(|s| s.to_string()).collect(),
        },
    }
}

fn fail(code: i32, text: &str) -> i32 { eprintln!("{text}"); code }

pub fn main(args: &[String]) -> i32 {
    let cfg = Config::load();
    if args.first().is_some_and(|a| a == "--talk") { return super::talk_cli::main(cfg, &args[1..]) }
    let mut limits = limits(&cfg);
    let mut words = args;
    while let [flag, rest @ ..] = words {
        if !flag.starts_with("--") { break }
        let value = rest.first().and_then(|v| v.parse::<f64>().ok()).filter(|v| *v > 0.0);
        match (flag.as_str(), value) {
            ("--steps", Some(n)) => limits.steps = n.min(1000.0) as usize,
            ("--minutes", Some(n)) => limits.seconds = n.min(240.0) * 60.0,
            _ => return fail(EXIT_USAGE, HELP),
        }
        words = &rest[1..];
    }
    let task = words.join(" ").trim().to_string();
    if task.is_empty() { return fail(EXIT_USAGE, HELP) }
    if !cfg.keyboard_enabled() { return fail(EXIT_FAILED, "live mode needs the keyboard, and that is switched off in the config") }
    let model = match Model::find(&cfg) { Ok(m) => m, Err(e) => return fail(EXIT_FAILED, &e) };
    match task.as_str() {
        "check" => return check(&model),
        "calibrate" => return calibrate(&model),
        _ => {}
    }
    // the card says what it is for, and where the pictures go
    let had = crate::sessions::current().is_some_and(|s| s.covers(SCOPE));
    let mut svc = crate::app::services(&cfg);
    let ask = SessionRequest { who: "Live".into(), reason: format!("{task} (with {} at {})", model.name, model.url), scope: SCOPE.into(), seconds: limits.seconds + 30.0, idle: limits.seconds + 30.0, countdown: 0 };
    let asked = crate::session::start_session(&ask, &mut svc);
    if asked.code != 0 { return fail(asked.code, &asked.message) }
    let begun = crate::util::now();
    // one ring from start to end, instead of one that comes and goes with every step
    svc.held = true;
    { let mut s = svc.stream.borrow_mut(); s.begin("Live"); s.quiet(); }
    let hand = (svc.info)().ok().and_then(|i| crate::session::watch(&svc, &i));
    let mut real = Real { cfg, svc, model, did: Vec::new(), asking: None };
    let outcome = run(&task, &limits, &mut real);
    drop(hand);
    real.svc.stream.borrow_mut().end();
    if real.svc.activity { crate::activity::note(&crate::activity::Entry { who: "Live", why: &task, scope: SCOPE, actions: &real.did, begun, code: outcome.code }); }
    if !had { crate::sessions::end(); }
    outcome.code
}

/// A made up screen with one coloured square to find, small as a button. Returns where its middle is.
fn scene(n: usize) -> (Image, &'static str, (f64, f64)) {
    const COLOURS: [(&str, [u8; 3]); 6] = [("red", [225, 45, 45]), ("green", [40, 180, 70]), ("blue", [50, 90, 235]), ("yellow", [240, 215, 40]), ("white", [250, 250, 250]), ("orange", [245, 135, 25])];
    let mut picture = Image { width: 2560, height: 1600, rgb: [30, 32, 40].repeat(2560 * 1600) };
    let mut spots = Vec::new();
    for (i, (_, colour)) in COLOURS.iter().enumerate() {
        let (x, y) = (120 + (i * 7 + n * 5) % 6 * 400 + n * 37 % 90, 110 + (i * 5 + n * 3) % 6 * 240 + n * 53 % 90);
        for row in y..y + 48 { for p in picture.rgb[(row * 2560 + x) * 3..(row * 2560 + x + 96) * 3].chunks_exact_mut(3) { p.copy_from_slice(colour); } }
        spots.push((x as f64 + 48.0, y as f64 + 24.0));
    }
    (picture, COLOURS[n % 6].0, spots[n % 6])
}

struct Try { ms: f64, off: Option<f64>, hit: bool, said: String }

fn attempt(model: &Model, n: usize) -> Result<Try, String> {
    let (screen, colour, (x, y)) = scene(n);
    let picture = screen.shrink(model.width);
    let (across, down) = if model.pixels { (picture.width.into(), picture.height.into()) } else { (1000.0, 1000.0) };
    let view = command::View { region: [0, 0, 2560, 1600], across, down };
    let png = picture.to_png()?;
    let (begun, mut out) = (Instant::now(), None);
    model.ask(&png, &Ask { text: format!("Task: click the {colour} rectangle.\nWhat now?\n"), think: false }, |line| {
        let at = match command::parse(line, &view) { None => return Ok(true), Some(Ok(command::Command::Do { at, .. })) => at, _ => None };
        out = Some(Try {
            ms: begun.elapsed().as_secs_f64() * 1000.0, said: line.into(),
            off: at.map(|p| (p.0 - x).hypot(p.1 - y)), hit: at.is_some_and(|p| (p.0 - x).abs() <= 48.0 && (p.1 - y).abs() <= 24.0),
        });
        Ok(false)
    })?;
    out.ok_or_else(|| "the model said nothing".into())
}

fn check(model: &Model) -> i32 {
    let _ = attempt(model, 0); // the first one may still be waking the picture reader up
    match attempt(model, 1) {
        Ok(t) => { println!("{}", json!({"url": model.url, "model": model.name, "sees": t.hit, "ms": t.ms.round(), "said": t.said})); 0 }
        Err(e) => fail(EXIT_FAILED, &format!("{} at {}: {e}", model.name, model.url)),
    }
}

fn calibrate(model: &Model) -> i32 {
    const ROUNDS: usize = 6;
    let (mut best, mut rows) = (None::<(usize, f64, u32, bool)>, Vec::new());
    if let Err(e) = attempt(model, 0) { return fail(EXIT_FAILED, &e) }
    for pixels in [false, true] {
        for width in [640, 800, 1024, 1280] {
            let m = Model { width, pixels, ..model.clone() };
            let tries: Vec<Try> = (1..=ROUNDS).filter_map(|n| attempt(&m, n).ok()).collect();
            let hits = tries.iter().filter(|t| t.hit).count();
            let middle = |mut v: Vec<f64>| { v.sort_by(f64::total_cmp); v.get(v.len() / 2).copied() };
            let (ms, off) = (middle(tries.iter().map(|t| t.ms).collect()).unwrap_or(f64::MAX), middle(tries.iter().filter_map(|t| t.off).collect()));
            rows.push(json!({"live_width": width, "live_coordinates": if pixels { "pixels" } else { "1000" }, "hits": hits, "of": ROUNDS, "ms": ms.round(), "off_px": off.map(f64::round)}));
            eprintln!("{}", rows[rows.len() - 1]);
            // real buttons are smaller than these: a pixel closer is worth 15 ms
            let cost = ms + 15.0 * off.unwrap_or(500.0);
            if best.map_or(true, |(h, t, ..)| hits > h || (hits == h && cost < t)) { best = Some((hits, cost, width, pixels)); }
            if hits == 0 && width == 800 { break } // this way of counting isn't for this model
        }
    }
    let Some((hits, _, width, pixels)) = best.filter(|b| b.0 > 0) else { return fail(EXIT_FAILED, "this model never hit the target: it can't see, or it can't point") };
    println!("{}", json!({"model": model.name, "best": {"live_width": width, "live_coordinates": if pixels { "pixels" } else { "1000" }}, "hits": hits, "of": ROUNDS, "tried": rows}));
    0
}
