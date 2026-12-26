//! `settle`: wait until the screen has stopped changing, instead of guessing how long a menu, a page or an animation takes.
use std::time::{Duration, Instant};

use crate::image::Image;
use crate::util::Stop;

/// The screen has to stay the same for this long. Also the least a settle takes: an app needs a moment before it shows anything at all.
const QUIET: Duration = Duration::from_millis(120);
const BETWEEN: f64 = 0.02;
/// Changes smaller than this share of the screen don't count: a blinking caret, a clock, a spinner.
const SMALL: f64 = 0.003;
/// Without a way to look, wait this long.
pub const BLIND: f64 = 0.4;

const CELL: usize = 16;
const STEP: usize = 4;

/// How much of the screen differs between two pictures, 0 to 1, counted in small squares.
pub fn changed(a: &Image, b: &Image) -> f64 {
    if (a.width, a.height) != (b.width, b.height) { return 1.0 }
    let (w, h) = (a.width as usize, a.height as usize);
    let differs = |x: usize, y: usize| {
        let at = (y * w + x) * 3;
        a.rgb[at..at + 3].iter().zip(&b.rgb[at..at + 3]).any(|(p, q)| p.abs_diff(*q) > 16)
    };
    let (mut cells, mut hit) = (0usize, 0usize);
    for top in (0..h).step_by(CELL) {
        for left in (0..w).step_by(CELL) {
            cells += 1;
            let mut spots = (top..(top + CELL).min(h)).step_by(STEP).flat_map(|y| (left..(left + CELL).min(w)).step_by(STEP).map(move |x| (x, y)));
            if spots.any(|(x, y)| differs(x, y)) { hit += 1; }
        }
    }
    hit as f64 / cells.max(1) as f64
}

/// Look again and again until nothing much changed for a moment. False when it was still moving after `most` seconds.
pub fn settle(most: f64, mut look: impl FnMut() -> Result<Image, String>, check: &mut dyn FnMut() -> Result<(), Stop>, pause: impl Fn(f64)) -> Result<bool, Stop> {
    let start = Instant::now();
    let (mut last, mut since) = (look()?, Instant::now());
    loop {
        if since.elapsed() >= QUIET { return Ok(true) }
        if start.elapsed().as_secs_f64() >= most { return Ok(false) }
        pause(BETWEEN);
        check()?;
        let next = look()?;
        if changed(&last, &next) > SMALL {
            (last, since) = (next, Instant::now()); // compared with the last picture that differed, so a slow fade adds up and counts
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(v: u8) -> Image { Image { width: 320, height: 320, rgb: vec![v; 320 * 320 * 3] } }
    fn sleep(s: f64) { std::thread::sleep(Duration::from_secs_f64(s)) }

    #[test]
    fn a_caret_does_not_count_but_a_menu_does() {
        let (a, mut b) = (grey(10), grey(10));
        for y in 0..12 { b.rgb[(y * 320 + 100) * 3] = 255; }
        assert!(changed(&a, &b) <= SMALL);
        b = grey(10);
        for y in 0..64 { for x in 0..64 { b.rgb[(y * 320 + x) * 3] = 255; } }
        assert_eq!(changed(&a, &b), 16.0 / 400.0);
        assert_eq!(changed(&a, &Image { width: 1, height: 1, rgb: vec![0; 3] }), 1.0);
    }

    #[test]
    fn it_waits_for_the_last_change_and_gives_up_on_a_video() {
        let mut n = 0;
        let quiet = settle(5.0, || { n += 1; Ok(grey(if n < 4 { n * 40 } else { 200 })) }, &mut || Ok(()), sleep);
        assert!(matches!(quiet, Ok(true)));
        assert!(n >= 6, "it kept looking after the last change");
        let mut v = 0u8;
        let film = settle(0.2, || { v = v.wrapping_add(60); Ok(grey(v)) }, &mut || Ok(()), sleep);
        assert!(matches!(film, Ok(false)));
    }

    #[test]
    fn a_revoke_ends_it() {
        assert!(matches!(settle(5.0, || Ok(grey(1)), &mut || Err(Stop::Revoked), sleep), Err(Stop::Revoked)));
    }
}
