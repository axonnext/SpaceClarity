//! The share card takes only aggregated counts and capacity readings: no paths, users, or timestamps.
use crate::Core::{
    engine::{Change, Repacked},
    localise::t,
    number,
};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use image::{Rgba, RgbaImage};
use std::{io, path::Path, sync::OnceLock};

const PAPER: Rgba<u8> = Rgba([247, 249, 246, 255]);
const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);
const INK: Rgba<u8> = Rgba([22, 46, 47, 255]);
const TEAL: Rgba<u8> = Rgba([4, 108, 92, 255]);
const MUTED: Rgba<u8> = Rgba([71, 93, 90, 255]);
const EDGE: Rgba<u8> = Rgba([207, 219, 213, 255]);
const TRACK: Rgba<u8> = Rgba([223, 232, 227, 255]);
const BEFORE: Rgba<u8> = Rgba([100, 129, 123, 255]);

// The exported icon is the same multi-size resource embedded by winresource.
// Slint and the share card use its 256 px PNG frame.
#[cfg(test)]
const APP_ICON: &[u8] = include_bytes!("../../../assets/spaceclarity.ico");
const LOGO: &[u8] = include_bytes!("../../../assets/logo.png");

fn receipt_logo() -> &'static RgbaImage {
    static MARK: OnceLock<RgbaImage> = OnceLock::new();
    MARK.get_or_init(|| {
        image::load_from_memory_with_format(LOGO, image::ImageFormat::Png)
            .expect("bundled SpaceClarity logo")
            .resize_exact(50, 50, image::imageops::FilterType::Lanczos3)
            .to_rgba8()
    })
}

pub fn save_icon(path: &Path) -> io::Result<()> {
    crate::Core::storage::in_user_scope(|| export_icon(path))
}

fn export_icon(path: &Path) -> io::Result<()> {
    let dest = std::path::absolute(path)?;
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ico"))
        || !crate::Core::engine::fs_guard::regular_absolute(&dest)
        || dest
            .file_name()
            .is_none_or(|n| n.to_string_lossy().contains([':', '\\', '/']))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Choose a new .ico file on a local drive.",
        ));
    }
    // Publish a complete file without following or replacing an existing name.
    crate::Core::storage::export_bundled_icon(&dest).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            io::Error::new(e.kind(), "The icon destination already exists.")
        } else {
            e
        }
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Receipt {
    pub removed_bytes: u64,
    pub permanent_files: u64,
    pub recycled_bytes: u64,
    pub recycled_files: u64,
    pub handoffs: u64,
    pub skipped: u64,
    pub system_actions: u64,
    pub before: Option<(u64, u64)>,
    pub after: Option<(u64, u64)>,
    pub simulated: bool,
    pub repacked: Option<Repacked>,
    /// The drive that the space was measured on, unless it is the system's.
    pub drive: Option<char>,
}

impl Receipt {
    /// Keep the window and exported image consistent when some or all of the
    /// selected operations were skipped. Counts alone cannot imply cancellation.
    pub(crate) fn heading(&self) -> String {
        let label = t(if let Some(done) = self.repacked {
            match done.change {
                Change::Compressed => "Compression complete",
                Change::Unpacked => "Decompression complete",
                Change::Linked => "Copies replaced",
            }
        } else if self.simulated {
            "Simulated cleanup"
        } else if self.skipped > 0 {
            "Cleanup results"
        } else {
            "Cleanup complete"
        });
        if self.skipped > 0 {
            format!(
                "{label}  ·  {}",
                crate::Core::localise::count(self.skipped as u128, "1 skipped", "{} skipped")
            )
        } else {
            label
        }
    }
}

pub fn valid_space(reading: Option<(u64, u64)>) -> Option<(u64, u64)> {
    reading.filter(|&(free, total)| total > 0 && free <= total)
}

struct Fonts {
    headings: FontRef<'static>,
    text: FontRef<'static>,
    /// Japanese writes many of the same characters in another way.
    japanese: FontRef<'static>,
    korean: FontRef<'static>,
}

fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(|| Fonts {
        headings: FontRef::try_from_slice(include_bytes!(
            "../../../assets/spaceclarity-display.ttf"
        ))
        .expect("bundled SpaceClarity Display font"),
        text: FontRef::try_from_slice(include_bytes!("../../../assets/interface.otf"))
            .expect("bundled SpaceClarity interface font"),
        japanese: FontRef::try_from_slice(include_bytes!("../../../assets/interface-ja.otf"))
            .expect("bundled Japanese font"),
        korean: FontRef::try_from_slice(include_bytes!("../../../assets/interface-ko.otf"))
            .expect("bundled Korean font"),
    })
}

/// The first font with this character, in the order for the language shown.
fn font_for(character: char, bold: bool) -> &'static FontRef<'static> {
    let fonts = fonts();
    let own = match crate::Core::localise::language().as_str() {
        "ja" => Some(&fonts.japanese),
        "ko" => Some(&fonts.korean),
        _ => None,
    };
    let latin = [&fonts.headings, &fonts.text];
    let mut order = own
        .into_iter()
        .chain([latin[usize::from(!bold)], latin[usize::from(bold)]]);
    order
        .find(|font| font.glyph_id(character).0 != 0)
        .unwrap_or(&fonts.headings)
}

fn blend(pixel: &mut Rgba<u8>, ink: Rgba<u8>, opacity: f32) {
    for i in 0..3 {
        pixel[i] = (f32::from(pixel[i]) + (f32::from(ink[i]) - f32::from(pixel[i])) * opacity)
            .round() as u8;
    }
}

struct Lettering {
    size: f32,
    bold: bool,
    ink: Rgba<u8>,
}

impl Lettering {
    fn width(&self, text: &str) -> f32 {
        text.chars()
            .map(|c| {
                let font = font_for(c, self.bold).as_scaled(self.size);
                font.h_advance(font.glyph_id(c))
            })
            .sum()
    }

    fn draw(&self, img: &mut RgbaImage, text: &str, x: u32, y: u32, max_width: u32) {
        // Scale long translated captions to their allotted column without censoring words.
        let size = self.size * (max_width as f32 / self.width(text).max(1.0)).min(1.0);
        let scale = PxScale::from(size);
        let baseline = y as f32 + size * 0.82;
        let mut left = x as f32;
        for ch in text.chars() {
            let font = font_for(ch, self.bold);
            let scaled = font.as_scaled(scale);
            let id = scaled.glyph_id(ch);
            let glyph = id.with_scale_and_position(scale, point(left, baseline));
            if let Some(outline) = font.outline_glyph(glyph) {
                let bounds = outline.px_bounds();
                outline.draw(|dx, dy, opacity| {
                    let px = bounds.min.x as i32 + dx as i32;
                    let py = bounds.min.y as i32 + dy as i32;
                    if px >= 0 && py >= 0 && px < img.width() as i32 && py < img.height() as i32 {
                        blend(img.get_pixel_mut(px as u32, py as u32), self.ink, opacity);
                    }
                });
            }
            left += scaled.h_advance(id);
        }
    }
}

fn rounded(img: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32, radius: u32, colour: Rgba<u8>) {
    let r = f64::from(radius.min(w / 2).min(h / 2));
    for row in 0..h {
        for col in 0..w {
            let px = f64::from(col) + 0.5;
            let py = f64::from(row) + 0.5;
            let dx = px - px.clamp(r, f64::from(w) - r);
            let dy = py - py.clamp(r, f64::from(h) - r);
            let alpha = if r == 0.0 {
                1.0
            } else {
                (r + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0)
            };
            if alpha > 0.0 {
                blend(img.get_pixel_mut(x + col, y + row), colour, alpha as f32);
            }
        }
    }
}

fn space_row(
    img: &mut RgbaImage,
    title: &str,
    reading: Option<(u64, u64)>,
    y: u32,
    tint: Rgba<u8>,
) {
    let caption = Lettering {
        size: 27.0,
        bold: true,
        ink: INK,
    };
    let value = Lettering {
        size: 25.0,
        bold: false,
        ink: MUTED,
    };
    caption.draw(img, &t(title), 670, y, 130);
    let reading = valid_space(reading);
    let text = reading.map_or_else(
        || t("Unavailable"),
        |(free, total)| {
            format!(
                "{} / {}",
                crate::Core::format_bytes(free),
                crate::Core::format_bytes(total)
            )
        },
    );
    let width = value.width(&text).ceil().min(315.0) as u32;
    value.draw(img, &text, 1114 - width, y, 315);
    if let Some((free, total)) = reading {
        rounded(img, 670, y + 43, 444, 12, 6, TRACK);
        let length = (444.0 * (free as f64 / total as f64)).round() as u32;
        rounded(img, 670, y + 43, length, 12, 6, tint);
    }
}

pub fn render_receipt(receipt: &Receipt) -> RgbaImage {
    let mut img = RgbaImage::from_pixel(1200, 620, PAPER);
    let display = |size, ink| Lettering {
        size,
        bold: true,
        ink,
    };
    let body = |size, ink| Lettering {
        size,
        bold: false,
        ink,
    };

    image::imageops::overlay(&mut img, receipt_logo(), 51, 36);
    display(39.0, INK).draw(&mut img, "SpaceClarity", 110, 39, 300);
    let category = receipt.heading();
    let category_text = display(23.0, TEAL);
    let width = category_text.width(&category).ceil().min(480.0) as u32;
    category_text.draw(&mut img, &category, 1144 - width, 48, 480);
    rounded(&mut img, 52, 107, 1096, 1, 0, EDGE);

    body(31.0, MUTED).draw(&mut img, &t("Permanently removed"), 53, 151, 537);
    display(98.0, TEAL).draw(
        &mut img,
        &crate::Core::format_bytes(receipt.removed_bytes),
        48,
        190,
        550,
    );
    display(40.0, INK).draw(
        &mut img,
        &number(receipt.permanent_files.into()),
        53,
        318,
        260,
    );
    body(25.0, MUTED).draw(&mut img, &t("Permanently removed items"), 53, 368, 540);

    rounded(&mut img, 637, 143, 511, 256, 20, EDGE);
    rounded(&mut img, 638, 144, 509, 254, 19, WHITE);
    display(33.0, INK).draw(&mut img, &t("System drive free space"), 669, 163, 446);
    space_row(&mut img, "Before", receipt.before, 226, BEFORE);
    space_row(&mut img, "After", receipt.after, 304, TEAL);

    rounded(&mut img, 52, 436, 1096, 1, 0, EDGE);
    let facts = [
        (
            "Moved to the Recycle Bin",
            crate::Core::format_bytes(receipt.recycled_bytes),
        ),
        ("Handed off", number(receipt.handoffs.into())),
        (
            "Completed system actions",
            number(receipt.system_actions.into()),
        ),
        ("Skipped", number(receipt.skipped as u128)),
    ];
    for (index, (title, amount)) in facts.iter().enumerate() {
        let x = 53 + 279 * index as u32;
        body(23.0, MUTED).draw(&mut img, &t(title), x, 465, 243);
        display(43.0, INK).draw(&mut img, amount, x, 503, 249);
        if index == 0 {
            body(22.0, MUTED).draw(
                &mut img,
                &format!("{}  {}", t("Files"), number(receipt.recycled_files.into())),
                x,
                556,
                249,
            );
        }
    }
    img
}

pub fn save_receipt(receipt: &Receipt) -> io::Result<std::path::PathBuf> {
    crate::Core::storage::in_user_scope(|| {
        let dir = crate::Core::storage::app_dir()?;
        let mut png = std::io::Cursor::new(Vec::new());
        render_receipt(receipt)
            .write_to(&mut png, image::ImageFormat::Png)
            .map_err(io::Error::other)?;
        let stamp = chrono::Local::now()
            .format("%Y-%m-%d_%H-%M-%S%.3f%z")
            .to_string();
        let path = dir.join(format!("spaceclarity-result-{stamp}.png"));
        crate::Core::storage::atomic_bytes(&path, png.get_ref(), false)?;
        Ok(path)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_export_rejects_existing_paths_and_unrelated_files() {
        let dir = std::env::temp_dir().join(format!(
            "spaceclarity-icon-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let settings = dir.join("settings.axn2");
        std::fs::write(&settings, b"keep me").unwrap();
        assert_eq!(
            export_icon(&settings).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(export_icon(&dir.join("settings.axn2:icon.ico")).is_err());
        let link = dir.join("linked.ico");
        std::fs::hard_link(&settings, &link).unwrap();
        assert!(export_icon(&link).is_err());
        #[cfg(unix)]
        {
            let alias = dir.join("alias.ico");
            std::os::unix::fs::symlink(&settings, &alias).unwrap();
            assert!(export_icon(&alias).is_err());
        }
        assert_eq!(std::fs::read(&settings).unwrap(), b"keep me");
        let icon = dir.join("fresh.ICO");
        export_icon(&icon).unwrap();
        assert_eq!(
            export_icon(&icon).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(std::fs::read(&icon).unwrap(), APP_ICON);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn packaged_and_exported_icons_have_native_tray_and_explorer_frames() {
        let sizes = [256u32, 128, 96, 64, 48, 40, 32, 24, 20, 16];
        assert_eq!(&APP_ICON[..4], &[0, 0, 1, 0]);
        assert_eq!(
            u16::from_le_bytes(APP_ICON[4..6].try_into().unwrap()) as usize,
            sizes.len()
        );
        let field = |i| u32::from_le_bytes(APP_ICON[i..i + 4].try_into().unwrap()) as usize;
        for (i, size) in sizes.into_iter().enumerate() {
            let at = 6 + i * 16;
            assert_eq!(&APP_ICON[at..at + 2], &[size as u8; 2]);
            let start = field(at + 12);
            let frame = &APP_ICON[start..start + field(at + 8)];
            if size == 256 {
                assert_eq!(frame, LOGO);
            }
            assert!(!frame.is_empty());
        }
        assert_eq!(
            image::load_from_memory(APP_ICON).unwrap().to_rgba8(),
            image::load_from_memory(LOGO).unwrap().to_rgba8()
        );
    }

    #[test]
    fn result_card_uses_the_multicolour_storage_ring() {
        let card = render_receipt(&Receipt::default());
        let badge = image::imageops::crop_imm(&card, 51, 36, 50, 50).to_image();
        for expected in [
            [88u8, 222, 193],
            [118, 170, 249],
            [255, 186, 96],
            [158, 139, 234],
            [167, 231, 223],
        ] {
            assert!(
                badge
                    .pixels()
                    .any(|p| (0..3).all(|i| p[i].abs_diff(expected[i]) < 12)),
                "Missing ring colour {expected:?}"
            );
        }
    }

    #[test]
    fn the_card_has_every_letter_in_every_language() {
        // All that can be on a card, whichever cleanup it is for.
        let source = include_str!("card.rs").split("mod tests {").next().unwrap();
        let mut texts: Vec<_> = source.split('"').skip(1).step_by(2).collect();
        texts.retain(|text| crate::Core::localise::in_every_language(text).is_some());
        assert!(texts.len() >= 19, "{texts:?}");
        for text in texts {
            for (language, shown) in crate::Core::localise::in_every_language(text).unwrap() {
                let fonts = fonts();
                let own = match language.as_str() {
                    "ja" => &fonts.japanese,
                    "ko" => &fonts.korean,
                    _ => &fonts.text,
                };
                for letter in shown.chars() {
                    let known = [own, &fonts.text, &fonts.headings]
                        .iter()
                        .any(|font| font.glyph_id(letter).0 != 0);
                    assert!(known, "{language}: {letter} in {shown}");
                }
            }
        }
    }

    #[test]
    fn skipped_operations_are_visible_on_both_live_and_simulated_receipts() {
        let mut receipt = Receipt::default();
        assert_eq!(receipt.heading(), t("Cleanup complete"));
        receipt.skipped = 17;
        for removed in [0, 5] {
            receipt.permanent_files = removed;
            assert!(receipt.heading().starts_with(&t("Cleanup results")));
            assert!(receipt.heading().contains("17"));
        }
        receipt.simulated = true;
        assert!(receipt.heading().starts_with(&t("Simulated cleanup")));
        assert!(receipt.heading().contains("17"));
    }

    #[test]
    fn the_card_uses_measured_capacity_and_tolerates_an_unavailable_reading() {
        let image = render_receipt(&Receipt {
            removed_bytes: 5 << 30,
            permanent_files: 17,
            recycled_files: 3,
            recycled_bytes: 2 << 20,
            before: Some((25, 100)),
            after: Some((40, 100)),
            simulated: true,
            ..Receipt::default()
        });
        assert_eq!(image.dimensions(), (1200, 620));
        assert_eq!(*image.get_pixel(700, 275), BEFORE);
        assert_eq!(*image.get_pixel(850, 275), TRACK);
        assert_eq!(*image.get_pixel(835, 353), TEAL);
        assert_eq!(*image.get_pixel(890, 353), TRACK);
        assert_eq!(valid_space(Some((4, 3))), None);
        assert_eq!(valid_space(Some((0, 0))), None);
        assert_eq!(valid_space(Some((0, 3))), Some((0, 3)));
    }
}
