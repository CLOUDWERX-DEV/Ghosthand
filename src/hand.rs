//! Your hand wins: when you really move the mouse while a program is using it, the program stops.
//!
//! No Wayland protocol tells a program where the cursor is, and reading the input devices would mean seeing every key you press. So this looks at
//! the screen: one small picture with the cursor drawn in and one without, and the difference is the cursor. A bumped desk or a nudge doesn't
//! count. It takes a stretch of real movement (`hand_seconds` in the config), and movement that Ghosthand made itself is never counted.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::geometry::Info;
use crate::image::Image;

/// Less than this between two looks (logical pixels) is a nudge, or the cursor changing its shape.
const NUDGE: f64 = 14.0;
/// And this far in all, so a slow drift isn't taken for a hand.
const FAR: f64 = 200.0;
/// Between two looks.
const EVERY: Duration = Duration::from_millis(90);
/// After Ghosthand moved the pointer itself, wait this long before looking.
const OURS: u64 = 60;
/// Around the last place, how far to look first (logical pixels).
const REACH: i32 = 160;
/// No cursor is bigger than this, in screenshot pixels. A larger difference is a film playing.
const LARGEST: usize = 220;

/// When Ghosthand last moved the pointer or pressed something, in milliseconds since the program started. 0: never.
static ACTED: AtomicU64 = AtomicU64::new(0);

fn clock() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// Ghosthand is moving the pointer: what happens now isn't the person.
pub fn acted() { ACTED.store(clock(), Ordering::Relaxed); }

/// The middle of the cursor: what's in `with` but not in `before`, unless the screen itself changed there by the time of `after`.
fn spot(before: &Image, with: &Image, after: &Image) -> Option<(f64, f64)> {
    let differs = |a: &[u8], b: &[u8]| a.iter().zip(b).any(|(m, n)| m.abs_diff(*n) > 40);
    if before.rgb.len() != with.rgb.len() || before.rgb.len() != after.rgb.len() { return None }
    let (mut left, mut right, mut top, mut bottom, mut count) = (usize::MAX, 0, usize::MAX, 0, 0);
    for (i, ((a, b), c)) in before.rgb.chunks_exact(3).zip(with.rgb.chunks_exact(3)).zip(after.rgb.chunks_exact(3)).enumerate() {
        if a != b && differs(a, b) && !differs(a, c) {
            let (x, y) = (i % before.width as usize, i / before.width as usize);
            (left, right, top, bottom, count) = (left.min(x), right.max(x), top.min(y), bottom.max(y), count + 1);
        }
    }
    (count >= 12 && right - left < LARGEST && bottom - top < LARGEST).then(|| ((left + right) as f64 / 2.0, (top + bottom) as f64 / 2.0))
}

/// Where the middle of the cursor is now, in logical pixels of the output. None when it's hidden, on another screen, or can't be told apart.
pub fn find(info: &Info, near: Option<(f64, f64)>) -> Result<Option<(f64, f64)>, String> {
    let name = Some(info.name.as_str()).filter(|n| !n.is_empty());
    let (w, h) = ((info.width as f64 / info.scale) as i32, (info.height as f64 / info.scale) as i32);
    let look = |part: Option<[i32; 4]>| -> Result<Option<(f64, f64)>, String> {
        let shot = |cursor| crate::wl::capture(name, cursor, part);
        let (before, with) = (shot(false)?, shot(true)?);
        if before.rgb == with.rgb { return Ok(None) }
        let at = spot(&before, &with, &shot(false)?);
        Ok(at.map(|(x, y)| (x / info.scale + part.map_or(0.0, |p| p[0].into()), y / info.scale + part.map_or(0.0, |p| p[1].into()))))
    };
    if let Some((x, y)) = near {
        let side = (REACH * 2).min(w).min(h);
        let part = [(x as i32 - side / 2).clamp(0, w - side), (y as i32 - side / 2).clamp(0, h - side), side, side];
        if let Some(p) = look(Some(part))? { return Ok(Some(p)) }
    }
    look(None)
}

/// Adds up how long and how far the cursor went without Ghosthand.
struct Movement { needed: f64, last: Option<(f64, (f64, f64))>, moves: VecDeque<(f64, f64, f64)> }

impl Movement {
    fn new(needed: f64) -> Movement { Movement { needed, last: None, moves: VecDeque::new() } }

    /// Ghosthand moved the pointer itself: start from the next place, but remember what the person did before.
    fn ours(&mut self) { self.last = None; }

    /// The cursor is here at this time (seconds). True: that's a hand.
    fn seen(&mut self, t: f64, at: (f64, f64)) -> bool {
        if let Some((then, p)) = self.last.replace((t, at)) {
            let (dt, far) = (t - then, (at.0 - p.0).hypot(at.1 - p.1));
            if far >= NUDGE && dt < 0.5 { self.moves.push_back((t, dt, far)); }
        }
        while self.moves.front().is_some_and(|m| t - m.0 > self.needed * 2.0 + 0.5) { self.moves.pop_front(); }
        // one jump is an app that moved the pointer, however far it went
        let (time, far) = self.moves.iter().fold((0.0, 0.0), |s, m| (s.0 + m.1, s.1 + m.2));
        self.moves.len() >= 3 && time >= self.needed && far >= FAR
    }
}

/// Watches from its own thread until it is dropped.
pub struct Watch { over: Arc<AtomicBool> }

impl Watch {
    /// `needed`: seconds of movement, after which `tripped` is set. `follow` hears where the cursor went when the person moves it.
    pub fn start(info: Info, needed: f64, tripped: Arc<AtomicBool>, mut follow: impl FnMut(f64, f64) + Send + 'static) -> Watch {
        let watch = Watch { over: Arc::default() };
        let over = watch.over.clone();
        std::thread::spawn(move || {
            let (mut movement, mut near, mut wait) = (Movement::new(needed), None, EVERY);
            loop {
                std::thread::sleep(wait);
                if over.load(Ordering::Relaxed) { return }
                let act = ACTED.load(Ordering::Relaxed);
                if act != 0 && clock() < act + OURS { movement.ours(); wait = EVERY; continue }
                let Ok(found) = find(&info, near) else { return }; // this desktop can't show it: the panic key is still there
                if ACTED.load(Ordering::Relaxed) != act { movement.ours(); continue }
                let Some(at) = found else { movement.ours(); wait = EVERY * 4; continue };
                wait = EVERY;
                if near.is_some_and(|(x, y): (f64, f64)| (x - at.0).hypot(y - at.1) >= NUDGE) { follow(at.0, at.1); }
                near = Some(at);
                if movement.seen(clock() as f64 / 1000.0, at) { tripped.store(true, Ordering::Relaxed); return }
            }
        });
        watch
    }
}

impl Drop for Watch {
    fn drop(&mut self) { self.over.store(true, Ordering::Relaxed); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(needed: f64, places: &[(f64, f64)]) -> bool {
        let mut m = Movement::new(needed);
        places.iter().enumerate().any(|(i, p)| m.seen(i as f64 * 0.1, *p))
    }

    #[test]
    fn a_nudge_a_jump_or_a_drift_is_not_a_hand() {
        assert!(!path(0.6, &[(0.0, 0.0), (30.0, 0.0), (45.0, 0.0), (45.0, 0.0), (45.0, 0.0), (45.0, 0.0), (45.0, 0.0), (45.0, 0.0)]), "a nudge");
        assert!(!path(0.6, &[(0.0, 0.0), (900.0, 500.0), (900.0, 500.0), (900.0, 500.0), (0.0, 0.0), (0.0, 0.0)]), "an app that moved it");
        assert!(!path(0.6, &(0..60).map(|i| (f64::from(i) * 5.0, 0.0)).collect::<Vec<_>>()), "a drift");
        // bumped again and again, but seconds apart
        assert!(!path(0.6, &(0..100).map(|i| (f64::from(i / 12) * 40.0, 0.0)).collect::<Vec<_>>()));
    }

    #[test]
    fn moving_it_for_a_bit_is() {
        let moving: Vec<_> = (0..12).map(|i| (f64::from(i) * 45.0, f64::from(i % 3) * 20.0)).collect();
        assert!(path(0.6, &moving));
        assert!(!path(0.6, &moving[..5]), "not long enough yet");
        assert!(!path(2.0, &moving), "the person wants to move it longer than that");
    }

    #[test]
    fn what_ghosthand_does_in_between_is_not_counted_and_does_not_wipe_it() {
        let mut m = Movement::new(0.6);
        for i in 0..20 { m.ours(); assert!(!m.seen(f64::from(i) * 0.1, (f64::from(i) * 100.0, 0.0))); }
        let mut m = Movement::new(0.6);
        let hand = (0..12).any(|i| { if i == 4 { m.ours(); } m.seen(f64::from(i) * 0.1, (f64::from(i) * 60.0, 0.0)) });
        assert!(hand);
    }

    #[test]
    fn the_cursor_is_what_the_picture_without_it_lacks() {
        let grey = || Image { width: 400, height: 300, rgb: vec![90; 400 * 300 * 3] };
        let paint = |i: &mut Image, x: usize, y: usize, side: usize| for row in y..y + side { for c in &mut i.rgb[(row * 400 + x) * 3..(row * 400 + x + side) * 3] { *c = 250; } };
        let (before, mut with) = (grey(), grey());
        paint(&mut with, 100, 50, 21);
        assert_eq!(spot(&before, &with, &before), Some((110.0, 60.0)));
        assert_eq!(spot(&before, &grey(), &before), None, "hidden");
        // something on the screen changed at the same time, and stayed
        let mut after = grey();
        paint(&mut with, 300, 200, 40);
        paint(&mut after, 300, 200, 40);
        assert_eq!(spot(&before, &with, &after), Some((110.0, 60.0)));
        let mut film = grey();
        paint(&mut film, 10, 10, 280);
        assert_eq!(spot(&before, &film, &before), None, "too big for a cursor");
    }

    /// `cargo test --release -- --ignored --nocapture where_is_it`: looks at the real screen, touches nothing.
    #[test]
    #[ignore]
    fn where_is_it() {
        let info = crate::wl::info(None).unwrap();
        let mut near = None;
        for _ in 0..12 {
            let t = Instant::now();
            let at = find(&info, near).unwrap();
            println!("{at:?} {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
            if at.is_some() { near = at; }
            std::thread::sleep(Duration::from_millis(150));
        }
    }
}
