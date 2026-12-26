// SPDX-License-Identifier: GPL-3.0-only
//! The AXON Next wordmark in the size in which it is shown. The renderer takes
//! single pixels from a picture that is larger than its place, which leaves
//! fine lines with rough edges.
use image::{ImageFormat, RgbaImage, imageops};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;

const WORDMARK: &[u8] = include_bytes!("../../../assets/axon-next.png");

/// The whole drawing, this many pixels wide.
pub(crate) fn axon_next(width: f32) -> Image {
    thread_local! {
        static LAST: RefCell<Option<(u32, Image)>> = const { RefCell::new(None) };
    }
    // The drawing itself is the largest that makes sense.
    let width = width.round().clamp(1., 3456.) as u32;
    LAST.with_borrow_mut(|last| match last {
        Some((shown, image)) if *shown == width => image.clone(),
        _ => {
            let image = scaled(width);
            *last = Some((width, image.clone()));
            image
        }
    })
}

fn scaled(width: u32) -> Image {
    let mut whole = image::load_from_memory_with_format(WORDMARK, ImageFormat::Png)
        .expect("bundled AXON Next wordmark")
        .into_rgba8();
    // Clear pixels have a colour too. It must not show at the edges.
    for pixel in whole.pixels_mut() {
        let [red, green, blue, alpha] = pixel.0;
        let part = |colour: u8| ((u16::from(colour) * u16::from(alpha) + 127) / 255) as u8;
        pixel.0 = [part(red), part(green), part(blue), alpha];
    }
    resized(&whole, width)
}

/// A picture in another width, with smooth edges. Its colours have to be
/// multiplied by how solid they are.
pub(crate) fn resized(whole: &RgbaImage, width: u32) -> Image {
    let height = (width * whole.height()).div_ceil(whole.width());
    let filter = imageops::FilterType::Lanczos3;
    let mut small: RgbaImage = imageops::resize(whole, width, height, filter);
    for pixel in small.pixels_mut() {
        let [red, green, blue, alpha] = pixel.0;
        pixel.0 = [red.min(alpha), green.min(alpha), blue.min(alpha), alpha];
    }
    Image::from_rgba8_premultiplied(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &small, width, height,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wordmark_has_the_size_asked_for_and_soft_edges() {
        for width in [276u32, 345, 552] {
            let image = axon_next(width as f32);
            assert_eq!(
                (image.size().width, image.size().height),
                (width, width / 3)
            );
            let pixels = image.to_rgba8_premultiplied().unwrap();
            let pixels = pixels.as_slice();
            assert!(pixels.iter().any(|p| p.a == 0) && pixels.iter().any(|p| p.a == 255));
            assert!(pixels.iter().any(|p| (60..200).contains(&p.a)));
            assert!(pixels.iter().all(|p| p.r.max(p.g).max(p.b) <= p.a));
            assert!(pixels.iter().any(|p| p.g > 180 && p.r < 90 && p.b < 110));
        }
        assert_eq!(axon_next(0.).size().width, 1);
    }
}
