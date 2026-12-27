//! One look, one answer and what it does: shared by a single task (`run`) and a conversation (`talk`), so both aim and check the same way.
use std::time::Instant;

use super::command::{self, Command, Keys, View};
use super::{Ask, Limits, Line, World};
use crate::gate::{EXIT_FAILED, EXIT_REVOKED, EXIT_USAGE};
use crate::image::{Image, Region};

/// Commands taken from one answer at most: what comes after was decided on a picture that is getting old.
const PER_LOOK: usize = 5;
/// The same command this often in a row means it's going round in circles.
pub const SAME: usize = 3;
/// How much of the target may look different from what the model saw before a click is held back, and how far around it that's checked.
const MOVED: f64 = 0.5;
const AROUND: i64 = 14;
/// A shortcut opened something when at least this much of the screen looks different. A launcher or a window is; a chat that prints a few lines is less.
const OPENED: f64 = 0.12;
/// After it was allowed to think, this many looks without.
const REST: usize = 6;
/// A note is no longer than about this.
const NOTE: usize = 600;
/// And a click did something when this much of it does.
const CHANGED: f64 = 0.001;

/// What one answer led to.
pub enum After {
    Look,
    Think,
    Done(String),
    /// Nothing to do, or that wasn't meant for it.
    Idle,
    End(i32, String),
    /// Somebody said something new, so the rest of the answer doesn't count.
    Cut,
}

/// The answer to "may I?".
pub enum Verdict { Go, Asked, No(String) }

/// Everything a task remembers from one look to the next.
#[derive(Default)]
pub struct Hands {
    pub history: Vec<String>,
    /// Looks taken for this task.
    pub looks: usize,
    /// It pressed or typed something, so "done" is worth another look.
    pub touched: bool,
    /// The last answer had words for the person and nothing else.
    pub only_spoke: bool,
    pub claimed: Option<String>,
    /// The named action that was just run, and the one that ran but left the screen as it was.
    ran: Option<String>,
    unseen: Option<String>,
    zoom: Option<Region>,
    /// Is the keyboard where the model wants it? Not until it clicked something, or a desktop shortcut opened something: before that, whatever
    /// happens to be in front (a chat, a terminal) would get the text, and Return would send it.
    aimed: bool,
    pressed: Option<Image>,
    /// The last click aimed on the whole screen, and what the screen looked like then.
    clicked: Option<(String, Image)>,
    misses: usize,
    think: bool,
    thought: Option<usize>,
}

/// Going round in circles: the same command came back this often among the last few.
pub fn circling(history: &[String]) -> bool {
    const LAST: usize = 9;
    let did: Vec<&String> = history.iter().rev().filter(|h| !h.starts_with("note ") && !h.starts_with("scroll") && !h.starts_with("key")).take(LAST).collect();
    did.first().is_some_and(|last| did.iter().filter(|h| h == &last).count() >= SAME)
}

/// The part of the screen to show for `zoom`: two fifths of it, around that place.
fn part(full: Region, (x, y): (f64, f64)) -> Region {
    let (w, h) = (full[2] * 2 / 5, full[3] * 2 / 5);
    [(x as i64 - w / 2).clamp(0, full[2] - w), (y as i64 - h / 2).clamp(0, full[3] - h), w, h]
}

/// Does the place look different now from the picture the model decided on?
fn moved(then: &Image, now: &Image, (x, y): (f64, f64)) -> bool {
    let around = [x as i64 - AROUND, y as i64 - AROUND, AROUND * 2, AROUND * 2];
    let (Ok(a), Ok(b)) = (then.crop(around), now.crop(around)) else { return true };
    if a.rgb.len() != b.rgb.len() { return true }
    let differ = a.rgb.chunks_exact(3).zip(b.rgb.chunks_exact(3)).filter(|(p, q)| p.iter().zip(*q).any(|(m, n)| m.abs_diff(*n) > 32)).count();
    differ as f64 > MOVED * (a.rgb.len() / 3) as f64
}

/// The words at the ring come and go by themselves, so they don't count: paint their place around the pointer the same in both. A bit more than
/// they can take at double size. What's at the pointer itself still counts.
fn wordless(mut a: Image, mut b: Image, (x, y): (f64, f64)) -> (Image, Image) {
    const WIDE: f64 = 1000.0;
    const CLOSE: f64 = 22.0;
    const FAR: f64 = 190.0;
    for i in [&mut a, &mut b] {
        for (from, to) in [(y - FAR, y - CLOSE), (y + CLOSE, y + FAR)] {
            for row in from.max(0.0) as usize..(to.max(0.0) as usize).min(i.height as usize) {
                let (l, r) = ((x - WIDE).max(0.0) as usize, ((x + WIDE).max(0.0) as usize).min(i.width as usize));
                let w = i.width as usize;
                if l < r { i.rgb[(row * w + l) * 3..(row * w + r) * 3].fill(0); }
            }
        }
    }
    (a, b)
}

/// Does more than this share of the screen look different?
fn changed(before: &Image, now: &Image, share: f64) -> bool {
    if before.rgb.len() != now.rgb.len() { return true }
    let differ = before.rgb.chunks_exact(3).zip(now.rgb.chunks_exact(3)).filter(|(p, q)| p.iter().zip(*q).any(|(m, n)| m.abs_diff(*n) > 24)).count();
    differ as f64 > share * (now.rgb.len() / 3) as f64
}

impl Hands {
    /// Look once, ask once, and do what the answer says. `question` gets this and whether the picture is only a part of the screen.
    pub fn step<W: World>(&mut self, w: &mut W, limits: &Limits, question: &dyn Fn(&Hands, bool) -> String) -> Result<After, (i32, String)> {
        self.looks += 1;
        let app = w.app();
        if limits.avoid.iter().any(|a| !a.is_empty() && app.to_lowercase().contains(&a.to_lowercase())) {
            return Err((EXIT_FAILED, format!("{app} is in front, and live mode doesn't look at that")));
        }
        let started = Instant::now();
        let screen = w.look().map_err(|e| (EXIT_FAILED, format!("couldn't look at the screen: {e}")))?;
        if let Some(before) = self.pressed.take() {
            self.aimed = changed(&before, &screen, OPENED);
            let ran = self.ran.take().filter(|_| !self.aimed);
            if ran.is_some() { self.history.push("(it worked, there's just little to see of it)".into()); }
            else if !self.aimed { self.history.push("(that shortcut opened nothing)".into()); }
            self.unseen = ran;
        }
        let full = [0, 0, i64::from(screen.width), i64::from(screen.height)];
        let region = self.zoom.take().unwrap_or(full);
        let (width, pixels) = w.picture();
        let shown = screen.crop(region).map_err(|e| (EXIT_FAILED, e))?.shrink(width);
        let view = View { region, across: if pixels { shown.width.into() } else { 1000.0 }, down: if pixels { shown.height.into() } else { 1000.0 } };
        let ask = Ask { text: question(self, region != full), think: std::mem::take(&mut self.think) };
        let (mut after, mut count, mut odd) = (After::Look, 0usize, None::<String>);
        let (mut noted, mut spoke, mut acted) = (false, false, false);
        let mut each = |w: &mut W, line: &str| -> Result<bool, String> {
            let Some(parsed) = command::parse(line, &view) else { return Ok(true) };
            if w.interrupted(true) { after = After::Cut; return Ok(false) }
            count += 1;
            let command = match parsed {
                Ok(c) => c,
                // a note that went on over several lines, like a board drawn out
                Err(_) if noted && count == 1 => {
                    count = 0;
                    if let Some(n) = self.history.last_mut().filter(|n| n.len() < NOTE) { *n += " / "; *n += line.trim(); }
                    return Ok(true);
                }
                Err(e) => { odd = Some(e); return Ok(false) }
            };
            w.say(&format!("{:5.2}s  {}", started.elapsed().as_secs_f64(), line.trim()));
            match command {
                Command::Note(t) => { self.history.push(format!("note {t}")); (noted, count) = (true, count - 1); return Ok(true) }
                Command::Say(t) => { w.tell(&t); self.history.push(format!("said: {t}")); (spoke, count) = (true, count - 1); return Ok(true) }
                Command::Think => { after = After::Think; return Ok(false) }
                Command::Wait => { self.history.push("wait".into()); acted = true; return Ok(false) }
                Command::Zoom(x, y) => { self.zoom = Some(part(full, (x, y))); self.history.push("zoom".into()); acted = true; return Ok(false) }
                Command::Done(t) => { after = After::Done(t); return Ok(false) }
                Command::Idle => { after = After::Idle; return Ok(false) }
                Command::Stuck(t) => { after = After::End(EXIT_FAILED, format!("the model is stuck: {t}")); return Ok(false) }
                // practising: one answer is all there is to see, because nothing on the screen will change
                Command::Run { .. } | Command::Do { .. } if w.dry() => { after = After::Done(String::new()); return Ok(count < PER_LOOK) }
                // it worked the last time and would change nothing now either
                Command::Run { .. } if self.unseen.as_deref() == Some(line.trim()) => { after = After::Done(String::new()); return Ok(false) }
                Command::Run { name, args } => {
                    acted = true;
                    match w.confirm(&Command::Run { name: name.clone(), args: args.clone() }) {
                        Verdict::No(why) => { self.history.push(format!("{} (not done: {why})", line.trim())); return Ok(false) }
                        Verdict::Go | Verdict::Asked => {}
                    }
                    if w.interrupted(true) { after = After::Cut; return Ok(false) }
                    if let Err(e) = w.allowed() { after = After::End(EXIT_REVOKED, e); return Ok(false) }
                    match w.run(&name, &args) {
                        Ok(said) => {
                            self.history.push(if said.is_empty() { line.trim().into() } else { format!("{} -> {said}", line.trim()) });
                            // like a shortcut: the next picture shows whether something opened that can take the keyboard
                            (self.aimed, self.pressed, self.ran) = (false, Some(screen.clone()), Some(line.trim().to_string()));
                        }
                        Err(e) => { self.history.push(format!("{} (failed: {e})", line.trim())); return Ok(false) }
                    }
                }
                Command::Do { actions, name, at } => {
                    acted = true;
                    if limits.careful && command::risky(&name) {
                        after = After::End(EXIT_FAILED, format!("the next step is '{name}': that one is yours"));
                        return Ok(false);
                    }
                    let to = actions.first().map_or(Keys::None, |a| command::keys(a));
                    if to == Keys::Window && !self.aimed {
                        self.history.push(format!("{} (not done: click the field or window it's for first)", line.trim()));
                        return Ok(false);
                    }
                    let asked = match w.confirm(&Command::Do { actions: actions.clone(), name: name.clone(), at }) {
                        Verdict::No(why) => { self.history.push(format!("{} (not done: {why})", line.trim())); return Ok(false) }
                        Verdict::Asked => true,
                        Verdict::Go => false,
                    };
                    // only the first one: what the model decided on is still what it saw. Later lines expect the earlier ones to change things.
                    // And when the person was asked first, time went by.
                    if let (true, Some(p)) = (count == 1 || asked, at) {
                        if moved(&screen, &w.look()?, p) { self.history.push(format!("{} (held back: it moved before you could)", line.trim())); return Ok(false) }
                    }
                    // the same click again, and the last one changed nothing: it's probably beside the target. Let it aim again, closer.
                    if let (true, Some(p), Some((same, before))) = (region == full, at, &self.clicked) {
                        let still = |a: &Image| { if w.words() { let (a, b) = wordless(a.clone(), screen.clone(), p); !changed(&a, &b, CHANGED) } else { !changed(a, &screen, CHANGED) } };
                        if same == line.trim() && still(before) {
                            self.misses += 1;
                            if self.misses >= SAME { after = After::End(EXIT_FAILED, format!("'{}' does nothing, {SAME} times in a row", line.trim())) } else { self.zoom = Some(part(full, p)); }
                            self.history.push(format!("{} (not done again: it changed nothing. Look closer and aim again)", line.trim()));
                            return Ok(false);
                        }
                    }
                    if w.interrupted(true) { after = After::Cut; return Ok(false) }
                    if let Err(e) = w.allowed() { after = After::End(EXIT_REVOKED, e); return Ok(false) }
                    let o = w.act(&actions);
                    self.touched = true;
                    (self.ran, self.unseen) = (None, None);
                    match o.code {
                        0 => {
                            self.history.push(if asked { format!("{} (they said yes and it's done, so don't do it again)", line.trim()) } else { line.trim().to_string() });
                            if to == Keys::Desktop { (self.aimed, self.pressed) = (false, Some(screen.clone())); }
                            else if at.is_some() {
                                self.aimed = true;
                                let aim = if region == full { line.trim().to_string() } else { self.clicked.take().map_or(String::new(), |c| c.0) };
                                self.clicked = Some((aim, screen.clone()));
                            }
                        }
                        EXIT_FAILED | EXIT_USAGE => { self.history.push(format!("{} (failed: {})", line.trim(), o.message)); return Ok(false) }
                        code => { after = After::End(code, o.message); return Ok(false) }
                    }
                    let h = &self.history;
                    if h.len() >= SAME && h[h.len() - SAME..].windows(2).all(|p| p[0] == p[1]) && at.is_none() && !line.trim_start().starts_with("scroll") && !line.trim_start().starts_with("key") {
                        after = if self.thought.is_some() { After::End(EXIT_FAILED, format!("it did '{}' {SAME} times in a row", line.trim())) } else { After::Think };
                        return Ok(false);
                    }
                }
            }
            Ok(count < PER_LOOK)
        };
        let mut heard = false;
        let mut answer = || -> Result<(), String> {
            w.ask(&shown, &ask)?;
            loop {
                match w.line()? {
                    Line::Is(l) => if !each(w, &l)? { return Ok(()) },
                    Line::Over => return Ok(()),
                    Line::Nothing => if w.interrupted(false) { heard = true; return Ok(()) },
                }
            }
        };
        let answer = answer();
        w.hush();
        answer.map_err(|e| (EXIT_FAILED, e))?;
        if heard { after = After::Cut; }
        self.only_spoke = spoke && !acted;
        if count == 0 && !noted && !spoke && !matches!(after, After::Cut) { odd = Some("your answer was empty".into()); }
        if let Some(e) = odd { self.history.push(format!("(that wasn't understood: {e})")); }
        let bad = self.history.iter().rev().take_while(|h| h.starts_with("(that wasn't")).count();
        if bad >= SAME { return Err((EXIT_FAILED, format!("the model doesn't answer in commands {}", self.history.last().map_or("", String::as_str)))) }
        // Thinking takes seconds, so only when it asks for it or gets nowhere, and not again right after.
        self.think = matches!(after, After::Think) || circling(&self.history);
        if self.think && self.thought.is_some_and(|t| self.looks - t < REST) { self.think = false; }
        if self.think { self.thought = Some(self.looks); }
        Ok(after)
    }

    /// The next look is at a part of the screen, so nothing has to settle first.
    pub fn zooming(&self) -> bool { self.zoom.is_some() }
}
