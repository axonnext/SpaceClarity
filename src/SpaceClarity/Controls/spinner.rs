// SPDX-License-Identifier: GPL-3.0-only
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::f32::consts::TAU;

/// What the drawing inside the ring stands for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Drawing {
    Scan = 14,
    Clean = 15,
    Pack = 16,
}

/// How much of the circle the arc covers while nobody knows the end.
const WANDERING: f32 = 0.28;

/// Where the arc starts. It goes around until somebody knows the end.
pub(crate) fn turn(known: bool, elapsed: f32) -> f32 {
    if known || !elapsed.is_finite() {
        0.
    } else {
        (elapsed / 1.8).rem_euclid(1.)
    }
}

/// The ring on the progress page, this many pixels wide. The renderer doesn't
/// smooth a picture that it has to scale, so the ring is drawn in the size in
/// which it's shown.
pub(crate) fn ring(start: f32, span: f32, dark: bool, side: f32) -> Image {
    let (paper, track, ink) = if dark {
        ([32., 63., 62.], [52., 72., 76.], [102., 225., 202.])
    } else {
        ([231., 245., 241.], [219., 230., 227.], [8., 119., 109.])
    };
    let side = side.clamp(1., 1024.).round() as u32;
    let unit = side as f32 / 108.;
    let (middle, radius, half) = (side as f32 / 2., 50. * unit, 3. * unit);
    let start = if start.is_finite() { start } else { 0. };
    let span = if span.is_finite() { span } else { WANDERING }.clamp(0., 1.);
    let end = |turn: f32| {
        let (s, c) = (turn * TAU).sin_cos();
        (radius * s, -radius * c)
    };
    let (ax, ay) = end(start);
    let (bx, by) = end(start + span);
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
    for (i, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
        let x = (i as u32 % side) as f32 + 0.5 - middle;
        let y = (i as u32 / side) as f32 + 0.5 - middle;
        let r = x.hypot(y);
        let off = (r - radius).abs();
        let arc = if span <= 0. || off > half + 0.5 {
            f32::INFINITY
        } else if (x.atan2(-y) / TAU - start).rem_euclid(1.) <= span {
            off
        } else {
            (x - ax).hypot(y - ay).min((x - bx).hypot(y - by))
        };
        // How much of the pixel a shape covers whose edge is this far away.
        let covers = |inside: f32| (inside + 0.5).clamp(0., 1.);
        let mut mixed = [0f32; 4];
        for (colour, part) in [
            (paper, covers(radius - r)),
            (track, covers(half - off)),
            (ink, covers(half - arc)),
        ] {
            for (channel, colour) in mixed.iter_mut().zip(colour.into_iter().chain([255.])) {
                *channel = colour * part + *channel * (1. - part);
            }
        }
        let [red, green, blue, alpha] = mixed.map(|channel| channel.round() as u8);
        *pixel = Rgba8Pixel::new(red, green, blue, alpha);
    }
    Image::from_rgba8_premultiplied(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(image: &Image, x: f32, y: f32) -> [u8; 4] {
        let pixels = image.to_rgba8_premultiplied().unwrap();
        let side = pixels.width();
        let at = |part: f32| ((part * side as f32) as u32).min(side - 1);
        let pixel = pixels.as_slice()[(at(y) * side + at(x)) as usize];
        [pixel.r, pixel.g, pixel.b, pixel.a]
    }

    #[test]
    fn the_ring_has_the_size_asked_for_and_the_same_parts_in_every_size() {
        const FAR: f32 = 50. / 108.;
        for side in [72, 106, 159, 212, 318] {
            for (dark, paper, track, ink) in [
                (false, [231, 245, 241], [219, 230, 227], [8, 119, 109]),
                (true, [32, 63, 62], [52, 72, 76], [102, 225, 202]),
            ] {
                let image = ring(0., 0.5, dark, side as f32);
                assert_eq!((image.size().width, image.size().height), (side, side));
                let solid = |[red, green, blue]: [u8; 3]| [red, green, blue, 255];
                assert_eq!(pixel(&image, 0.5 + FAR, 0.5), solid(ink));
                assert_eq!(pixel(&image, 0.5 - FAR, 0.5), solid(track));
                assert_eq!(pixel(&image, 0.5, 0.5), solid(paper));
                assert_eq!(pixel(&image, 0., 0.), [0; 4]);
                // The edge is soft, whatever the size.
                let pixels = image.to_rgba8_premultiplied().unwrap();
                assert!(pixels.as_slice().iter().any(|p| (64..192).contains(&p.a)));
            }
        }
    }

    #[test]
    fn numbers_that_make_no_sense_still_give_a_ring() {
        for (known, span, elapsed) in [
            (false, 0.28, f32::MAX),
            (false, 0.28, f32::INFINITY),
            (true, f32::NAN, 0.),
            (true, -1., 0.),
            (true, 0.75, 0.),
            (true, 2., 0.),
        ] {
            let start = turn(known, elapsed);
            assert!((0. ..1.).contains(&start));
            let size = ring(start, span, false, 106.).size();
            assert_eq!((size.width, size.height), (106, 106));
        }
        assert_eq!(ring(f32::NAN, 0.5, false, 0.).size().width, 1);
        assert_eq!(turn(false, 0.9), 0.5);
        assert_eq!(turn(true, 0.9), 0.);
    }
}
