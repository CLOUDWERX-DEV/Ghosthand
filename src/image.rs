//! A picture in memory: read the raw one a capture tool gives, cut a region out of it in exact screenshot pixels, write it as a PNG.
//!
//! Doing it here is what keeps a cropped screenshot and a click in the same pixels: capture tools take regions in their own units (grim wants
//! logical pixels, so at a scale of 1.25 it cut out the wrong part of the screen).

pub type Region = [i64; 4];

#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Three bytes a pixel, row by row.
    pub rgb: Vec<u8>,
}

impl Image {
    /// A binary PPM (P6, 8 bits a channel), the format grim writes fastest.
    pub fn from_ppm(data: &[u8]) -> Result<Image, String> {
        let bad = |what: &str| format!("not a usable picture: {what}");
        if !data.starts_with(b"P6") {
            return Err(bad("no P6 header"));
        }
        let (mut at, mut numbers) = (2usize, [0usize; 3]);
        for n in numbers.iter_mut() {
            loop {
                match data.get(at) {
                    Some(b'#') => while data.get(at).is_some_and(|c| *c != b'\n') { at += 1 },
                    Some(c) if c.is_ascii_whitespace() => at += 1,
                    _ => break,
                }
            }
            let start = at;
            while data.get(at).is_some_and(u8::is_ascii_digit) { at += 1 }
            *n = std::str::from_utf8(&data[start..at]).ok().and_then(|s| s.parse().ok()).ok_or_else(|| bad("a broken header"))?;
        }
        let [w, h, max] = numbers;
        if max != 255 || w == 0 || h == 0 || w > 65535 || h > 65535 {
            return Err(bad("an odd size or depth"));
        }
        let body = data.get(at + 1..at + 1 + w * h * 3).ok_or_else(|| bad("it's cut short"))?;
        Ok(Image { width: w as u32, height: h as u32, rgb: body.to_vec() })
    }

    /// The part inside `region` (x, y, width, height). What hangs over the edge is left out.
    pub fn crop(&self, [x, y, w, h]: Region) -> Result<Image, String> {
        let (iw, ih) = (i64::from(self.width), i64::from(self.height));
        let (x0, y0) = (x.clamp(0, iw), y.clamp(0, ih));
        let (x1, y1) = (x.saturating_add(w).clamp(0, iw), y.saturating_add(h).clamp(0, ih));
        if x1 <= x0 || y1 <= y0 {
            return Err(format!("the region {x} {y} {w} {h} is outside the {iw}x{ih} screen"));
        }
        let mut rgb = Vec::with_capacity(((x1 - x0) * (y1 - y0) * 3) as usize);
        for row in y0..y1 {
            let start = ((row * iw + x0) * 3) as usize;
            rgb.extend_from_slice(&self.rgb[start..start + ((x1 - x0) * 3) as usize]);
        }
        Ok(Image { width: (x1 - x0) as u32, height: (y1 - y0) as u32, rgb })
    }

    pub fn to_png(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(self.rgb.len() / 4);
        let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        encoder.write_header().and_then(|mut w| w.write_image_data(&self.rgb)).map_err(|e| e.to_string())?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 4x4, every pixel its own value.
    fn sample() -> Image { Image { width: 4, height: 4, rgb: (0..48).collect() } }

    fn ppm(header: &str, body: &[u8]) -> Vec<u8> { [header.as_bytes(), body].concat() }

    #[test]
    fn a_ppm_is_read_with_or_without_a_comment() {
        let body: Vec<u8> = (0..48).collect();
        assert_eq!(Image::from_ppm(&ppm("P6\n4 4\n255\n", &body)).unwrap(), sample());
        assert_eq!(Image::from_ppm(&ppm("P6\n# made by a tool\n4 4\n255\n", &body)).unwrap(), sample());
    }

    #[test]
    fn broken_pictures_are_errors_not_panics() {
        for data in [&b""[..], b"P6", b"P5\n1 1\n255\nabc", b"P6\n4 4\n255\nabc", b"P6\n0 4\n255\n", b"P6\n1 1\n65535\nabcdef", b"P6\n99999999999999999999 1\n255\n"] {
            assert!(Image::from_ppm(data).is_err(), "{data:?}");
        }
    }

    #[test]
    fn a_crop_is_those_exact_pixels() {
        let c = sample().crop([2, 1, 2, 2]).unwrap();
        assert_eq!((c.width, c.height), (2, 2));
        assert_eq!(c.rgb, [18, 19, 20, 21, 22, 23, 30, 31, 32, 33, 34, 35]);
    }

    #[test]
    fn a_crop_over_the_edge_is_cut_and_one_outside_is_refused() {
        let c = sample().crop([-1, -1, 2, 2]).unwrap();
        assert_eq!((c.width, c.height, c.rgb), (1, 1, vec![0, 1, 2]));
        assert_eq!(sample().crop([3, 0, i64::MAX, 1]).unwrap().width, 1);
        for r in [[4, 0, 2, 2], [0, 9, 1, 1], [0, 0, 0, 5], [-5, 0, 3, 3]] {
            assert!(sample().crop(r).is_err(), "{r:?}");
        }
    }

    #[test]
    fn the_png_has_the_size_and_the_pixels() {
        let data = sample().to_png().unwrap();
        assert_eq!(crate::screen::png_size(&data), Some((4, 4)));
        let mut reader = png::Decoder::new(std::io::Cursor::new(&data)).read_info().unwrap();
        let mut back = vec![0; 48];
        reader.next_frame(&mut back).unwrap();
        assert_eq!(back, sample().rgb);
    }
}
