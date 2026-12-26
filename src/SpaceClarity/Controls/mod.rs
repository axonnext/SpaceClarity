//! Shared Rust renderers used alongside the Slint controls in this directory.
pub(crate) mod card;
pub(crate) mod spinner;
mod symbols;
pub(crate) mod wordmark;

/// One of the app's own drawings. A report can choose a known one, but cannot
/// contribute markup or an image path.
pub(crate) fn symbol(index: usize) -> slint::Image {
    thread_local! {
        static LOADED: [std::cell::OnceCell<slint::Image>; symbols::DRAWINGS.len()] =
            const { [const { std::cell::OnceCell::new() }; symbols::DRAWINGS.len()] };
    }
    LOADED.with(|loaded| {
        let load = || slint::Image::load_from_svg_data(symbols::DRAWINGS[index].as_bytes());
        let image = loaded[index].get_or_init(|| load().expect("bundled drawing"));
        image.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_drawing_can_be_shown() {
        for index in 0..symbols::DRAWINGS.len() {
            let image = symbol(index);
            assert_eq!(image, symbol(index));
            let pixels = image.to_rgba8().unwrap();
            assert_eq!(pixels.width(), pixels.height());
            let drawn = pixels.as_slice().iter().filter(|p| p.a > 0).count();
            assert!(drawn > pixels.width() as usize, "drawing {index}");
        }
    }
}
