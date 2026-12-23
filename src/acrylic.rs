//! Der halbdurchsichtige Fenstergrund über dem Acryl von Windows. Eine feine Körnung löst die
//! Stufen auf, die der weichgezeichnete Verlauf hinter der Farbschicht sonst als Bänder zeigt.

use std::cell::RefCell;
use std::sync::Arc;

use gpui::{
    Bounds, Corners, Hsla, IntoElement, RenderImage, Rgba, Styled, canvas, fill, point, px, size,
};

/// Kantenlänge der Kachel in Gerätepixeln.
const TILE: u32 = 256;

thread_local! {
    static GRAIN: RefCell<Option<(Hsla, Arc<RenderImage>)>> = const { RefCell::new(None) };
}

/// Füllt das Elternelement mit `color`, deren Deckkraft das Acryl durchscheinen lässt.
pub fn layer(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let tile = GRAIN.with_borrow_mut(|cached| match cached {
                Some((made_for, tile)) if *made_for == color => tile.clone(),
                _ => {
                    let tile = grain(color);
                    if let Some((_, old)) = cached.replace((color, tile.clone())) {
                        cx.defer(move |cx| cx.drop_image(old, None));
                    }
                    tile
                }
            });
            // Ein Texel je Gerätepixel, sonst verwischt die Körnung.
            let side = TILE as f32 / window.scale_factor();
            let columns = (f32::from(bounds.size.width) / side).ceil() as u32;
            let rows = (f32::from(bounds.size.height) / side).ceil() as u32;
            for (x, y) in (0..rows).flat_map(|y| (0..columns).map(move |x| (x, y))) {
                let offset = point(px(x as f32 * side), px(y as f32 * side));
                let at = Bounds::new(bounds.origin + offset, size(px(side), px(side)));
                let painted =
                    window.paint_image(bounds, at, Corners::default(), tile.clone(), 0, false);
                if painted.is_err() {
                    window.paint_quad(fill(at.intersect(&bounds), color));
                }
            }
        },
    )
    .absolute()
    .size_full()
}

/// Kachel in `color` (BGRA), jedes zweite Pixel zufällig eine Spur heller oder dunkler.
fn grain(color: Hsla) -> Arc<RenderImage> {
    let Rgba { r, g, b, a } = color.into();
    // Hinter der Deckkraft bleibt davon auf dem Schirm etwa eine Helligkeitsstufe.
    let step = (1.0 / a.max(0.25)).round();
    let mut seed = 0x9E37_79B9_u32;
    let image = image::RgbaImage::from_fn(TILE, TILE, |_, _| {
        // Xorshift
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let shift = [-step, 0.0, 0.0, step][(seed >> 16) as usize % 4];
        let channel = |v: f32| (v * 255.0 + shift).round().clamp(0.0, 255.0) as u8;
        image::Rgba([channel(b), channel(g), channel(r), (a * 255.0).round() as u8])
    });
    Arc::new(RenderImage::new(vec![image::Frame::new(image)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grain_keeps_color_and_opacity_on_average() {
        let tile = grain(gpui::rgba(0x4080_C099).into());
        let pixels = tile.as_bytes(0).unwrap().as_chunks::<4>().0;
        assert!(pixels.iter().all(|p| p[3] == 0x99));
        for (channel, expected) in [(0, 0xC0), (1, 0x80), (2, 0x40)] {
            let sum: u64 = pixels.iter().map(|p| p[channel] as u64).sum();
            let mean = sum as f64 / pixels.len() as f64;
            assert!((mean - expected as f64).abs() < 0.1, "Kanal {channel}: {mean}");
        }
    }
}
