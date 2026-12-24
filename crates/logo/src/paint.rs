//! Makes a small PNG of whatever a logo came as.

use std::io::Cursor;

use image::{
    codecs::png::{CompressionType, FilterType as Filter, PngEncoder},
    imageops::{self, FilterType},
    ImageReader, Limits, RgbaImage,
};
use resvg::{tiny_skia, usvg};

use crate::{MAX_KEPT, SIDE};

const MAX_DRAWN: usize = 512 * 1024;
/// A drawing can use its parts in its parts, and be endless with few words.
const MAX_USES: usize = 16;
const MAX_DEPTH: usize = 64;
/// The smallest that still shows something.
const LEAST: u32 = 8;

/// Red, green, blue and how much covers, not multiplied.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Reads what [`shrink`] made.
pub fn pixels(png: &[u8]) -> Option<Pixels> {
    if png.len() > MAX_KEPT {
        return None;
    }
    let image = read(png)?;
    let fits = image.width() <= SIDE && image.height() <= SIDE;
    fits.then(|| Pixels {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    })
}

/// None when it is no picture, or one that shows nothing.
pub fn shrink(file: &[u8]) -> Option<Vec<u8>> {
    let mut image = match is_drawing(file) {
        true => draw(file)?,
        false => read(file)?,
    };
    if image.width() < LEAST || image.height() < LEAST {
        return None;
    }
    if image.pixels().all(|pixel| pixel.0[3] < 16) {
        return None;
    }
    let longer = image.width().max(image.height());
    if longer > SIDE {
        let side = |one: u32| (one * SIDE / longer).max(1);
        let (width, height) = (side(image.width()), side(image.height()));
        // What cannot be seen must not colour the edges.
        for pixel in image.pixels_mut() {
            let [r, g, b, a] = pixel.0;
            let times = |one: u8| (u16::from(one) * u16::from(a) / 255) as u8;
            pixel.0 = [times(r), times(g), times(b), a];
        }
        image = imageops::resize(&image, width, height, FilterType::CatmullRom);
        for pixel in image.pixels_mut() {
            let [r, g, b, a] = pixel.0;
            let over = |one: u8| (u16::from(one) * 255 / u16::from(a.max(1))).min(255) as u8;
            pixel.0 = [over(r), over(g), over(b), a];
        }
    }
    let mut png = Vec::new();
    let encoder = PngEncoder::new_with_quality(&mut png, CompressionType::Best, Filter::Adaptive);
    image.write_with_encoder(encoder).ok()?;
    (png.len() <= MAX_KEPT).then_some(png)
}

fn read(file: &[u8]) -> Option<RgbaImage> {
    let mut reader = ImageReader::new(Cursor::new(file))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    Some(reader.decode().ok()?.into_rgba8())
}

fn is_drawing(file: &[u8]) -> bool {
    let start = &file[..file.len().min(4096)];
    let start = String::from_utf8_lossy(start);
    let start = start.trim_start_matches('\u{feff}').trim_start();
    // A page can have a drawing in it, and is none.
    let page = start
        .get(..5)
        .is_some_and(|one| one.eq_ignore_ascii_case("<html"))
        || start
            .get(..14)
            .is_some_and(|one| one.eq_ignore_ascii_case("<!doctype html"));
    start.starts_with('<') && !page && start.contains("<svg")
}

fn draw(file: &[u8]) -> Option<RgbaImage> {
    let text = std::str::from_utf8(file).ok()?;
    if text.len() > MAX_DRAWN || text.matches("<use").count() > MAX_USES || depth(text) > MAX_DEPTH
    {
        return None;
    }
    let mut options = usvg::Options::default();
    // No file of this computer, and nothing from elsewhere, gets into it.
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    options.image_href_resolver.resolve_data = Box::new(|_, _, _| None);
    let tree = usvg::Tree::from_str(text, &options).ok()?;
    let size = tree.size();
    let scale = SIDE as f32 / size.width().max(size.height());
    let side = |one: f32| ((one * scale).round() as u32).clamp(1, SIDE);
    let mut picture = tiny_skia::Pixmap::new(side(size.width()), side(size.height()))?;
    let fit = tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, fit, &mut picture.as_mut());
    let (width, height) = (picture.width(), picture.height());
    let pixels = picture.pixels().iter().flat_map(|pixel| {
        let one = pixel.demultiply();
        [one.red(), one.green(), one.blue(), one.alpha()]
    });
    RgbaImage::from_raw(width, height, pixels.collect())
}

/// How deep the parts are inside each other.
fn depth(text: &str) -> usize {
    let (mut now, mut most) = (0usize, 0);
    for part in text.split('<').skip(1) {
        let tag = part.split('>').next().unwrap_or_default();
        match tag.as_bytes().first() {
            Some(b'/') => now = now.saturating_sub(1),
            Some(b'!' | b'?') | None => {}
            Some(_) if tag.ends_with('/') => {}
            Some(_) => now += 1,
        }
        most = most.max(now);
    }
    most
}
