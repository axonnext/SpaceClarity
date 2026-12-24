// SPDX-License-Identifier: GPL-3.0-only
use slint::Image;

/// What the drawing inside the ring stands for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Drawing {
    Scan,
    Clean,
    Pack,
}

// Only the arc changes at runtime. Paint into a fixed-size pixel buffer
// without passing any generated strings to the renderer.
pub(crate) fn ring(drawing: Drawing, fraction: Option<f32>, elapsed: f32, dark: bool) -> Image {
    use Drawing::*;
    use slint::{Rgba8Pixel, SharedPixelBuffer};
    use std::f32::consts::TAU;
    let base = match (drawing, dark) {
        (Scan, true) => include_bytes!(concat!(env!("OUT_DIR"), "/scan-dark.rgba")),
        (Clean, true) => include_bytes!(concat!(env!("OUT_DIR"), "/clean-dark.rgba")),
        (Pack, true) => include_bytes!(concat!(env!("OUT_DIR"), "/pack-dark.rgba")),
        (Scan, false) => include_bytes!(concat!(env!("OUT_DIR"), "/scan.rgba")),
        (Clean, false) => include_bytes!(concat!(env!("OUT_DIR"), "/clean.rgba")),
        (Pack, false) => include_bytes!(concat!(env!("OUT_DIR"), "/pack.rgba")),
    };
    let arc = if dark {
        [102.0, 225.0, 202.0, 255.0]
    } else {
        [8.0, 119.0, 109.0, 255.0]
    };
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(base, 216, 216);
    let start = if fraction.is_none() && elapsed.is_finite() {
        (elapsed / 1.8).rem_euclid(1.0)
    } else {
        0.0
    };
    let span = fraction
        .filter(|v| v.is_finite())
        .unwrap_or(0.28)
        .clamp(0.0, 1.0);
    let endpoint = |turn: f32| {
        let (s, c) = (turn * TAU).sin_cos();
        (100.0 * s, -100.0 * c)
    };
    let (ax, ay) = endpoint(start);
    let (bx, by) = endpoint(start + span);
    if span > 0.0 {
        for (i, pixel) in pixels.make_mut_bytes().chunks_exact_mut(4).enumerate() {
            let x = (i % 216) as f32 - 107.5;
            let y = (i / 216) as f32 - 107.5;
            let radial = (x.hypot(y) - 100.0).abs();
            if radial > 6.5 {
                continue;
            }
            let distance = if (x.atan2(-y) / TAU - start).rem_euclid(1.0) <= span {
                radial
            } else {
                (x - ax).hypot(y - ay).min((x - bx).hypot(y - by))
            };
            let alpha = (6.5 - distance).clamp(0.0, 1.0);
            for (channel, colour) in pixel.iter_mut().zip(arc) {
                *channel = (colour * alpha + f32::from(*channel) * (1.0 - alpha)).round() as u8;
            }
        }
    }
    Image::from_rgba8_premultiplied(pixels)
}
