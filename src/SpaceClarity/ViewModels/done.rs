//! Keep the private cleanup log separate from the shareable, aggregate-only receipt.
use super::{DoneData, MainWindow, SkipRow};
#[cfg(windows)]
use crate::Core::localise::diagnostic;
use crate::{
    Controls::{
        card::{self, Receipt},
        wordmark::resized,
    },
    Core::{
        engine::{Change, SkippedItem},
        format_bytes,
        localise::t,
        number,
    },
};
use image::RgbaImage;
use slint::{
    ComponentHandle, Image, Model, ModelRc, ModelTracker, Rgba8Pixel, SharedPixelBuffer,
    SharedString,
};
use std::{cell::RefCell, rc::Rc};

// This model belongs to the private results page only. Convert to display
// strings on demand so a large cancelled cleanup cannot double its whole log.
#[derive(Default)]
struct SkipRows(Rc<Vec<SkippedItem>>);

impl Model for SkipRows {
    type Data = SkipRow;

    fn row_count(&self) -> usize {
        self.0.len()
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &()
    }

    fn row_data(&self, row: usize) -> Option<SkipRow> {
        let item = self.0.get(row)?;
        Some(SkipRow {
            label: item.title.as_str().into(),
            name: item.name.as_str().into(),
            reason: t(item.reason).into(),
            advice: t(item.advice).into(),
        })
    }
}

#[derive(Default)]
pub(super) struct DoneState {
    receipt: Option<Receipt>,
    messages: Vec<String>,
    skips: Rc<Vec<SkippedItem>>,
}

impl DoneState {
    pub(super) fn load(
        &mut self,
        w: &MainWindow,
        mut receipt: Receipt,
        messages: Vec<String>,
        skips: Vec<SkippedItem>,
    ) {
        receipt.before = card::valid_space(receipt.before);
        receipt.after = card::valid_space(receipt.after);
        self.receipt = Some(receipt);
        self.messages = messages;
        self.skips = Rc::new(skips);
        let ui = w.global::<DoneData>();
        ui.set_show_preview(false);
        ui.set_show_details(false);
        ui.set_show_skips(false);
        ui.set_skip_index(0);
        ui.set_result_card(Image::default());
        ui.set_can_share(cfg!(windows));
        self.refresh(w);
    }

    pub(super) fn refresh(&mut self, w: &MainWindow) {
        let Some(r) = &self.receipt else { return };
        let ui = w.global::<DoneData>();
        ui.set_simulated(r.simulated);
        ui.set_heading(r.heading().into());
        ui.set_has_skips(r.skipped > 0);
        ui.set_amount(format_bytes(r.removed_bytes).into());
        ui.set_recycled_only(r.permanent_files == 0 && r.recycled_files > 0);
        let repacked = r.repacked.unwrap_or_default();
        ui.set_task(match r.repacked.map(|done| done.change) {
            None => 0,
            Some(Change::Compressed) => 1,
            Some(Change::Unpacked) => 2,
            Some(Change::Linked) => 3,
        });
        ui.set_space_title(
            r.drive
                .map_or_else(
                    || t("System drive free space"),
                    |letter| format!("{}   ·   {letter}:", t("Free space")),
                )
                .into(),
        );
        ui.set_repacked_amount(format_bytes(repacked.bytes).into());
        ui.set_repacked_files(number(repacked.files.into()).into());
        ui.set_recycled_amount(format_bytes(r.recycled_bytes).into());
        let (before, fraction) = reading(r.before);
        ui.set_before(before);
        ui.set_before_fraction(fraction);
        let (after, fraction) = reading(r.after);
        ui.set_after(after);
        ui.set_after_fraction(fraction);
        ui.set_removed(number(r.permanent_files.into()).into());
        ui.set_recycled(
            format!(
                "{}  ·  {}",
                format_bytes(r.recycled_bytes),
                crate::Core::localise::file_count(r.recycled_files)
            )
            .into(),
        );
        ui.set_handoffs(number(r.handoffs.into()).into());
        ui.set_actions(number(r.system_actions.into()).into());
        ui.set_skipped(number(r.skipped as u128).into());
        ui.set_skip_rows(ModelRc::new(SkipRows(self.skips.clone())));
        // Cleanup writes each message in full, with names exactly as found.
        // Nothing here may look a name up as interface text.
        ui.set_messages(self.messages.join("\n\n").into());
        if ui.get_show_preview() {
            self.preview(w);
        }
    }

    fn preview(&self, w: &MainWindow) {
        let Some(receipt) = &self.receipt else { return };
        let bitmap = card::render_receipt(receipt);
        let pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            bitmap.as_raw(),
            bitmap.width(),
            bitmap.height(),
        );
        let ui = w.global::<DoneData>();
        ui.set_result_card(Image::from_rgba8(pixels));
        ui.set_show_preview(true);
    }
}

// An invalid reading has no bar. A genuine zero has an empty bar.
fn reading(value: Option<(u64, u64)>) -> (SharedString, f32) {
    match card::valid_space(value) {
        Some((free, total)) => (
            format!("{} / {}", format_bytes(free), format_bytes(total)).into(),
            (free as f64 / total as f64) as f32,
        ),
        None => (t("Unavailable").into(), -1.0),
    }
}

#[cfg(windows)]
fn copy_card(receipt: &Receipt) -> Result<(), arboard::Error> {
    let image = card::render_receipt(receipt);
    arboard::Clipboard::new()?.set_image(arboard::ImageData {
        width: image.width() as usize,
        height: image.height() as usize,
        bytes: std::borrow::Cow::Borrowed(image.as_raw()),
    })
}

/// The card, this many pixels wide. The renderer takes single pixels from a
/// picture that is larger than its place, which makes small text hard to read.
fn scaled(card: Image, width: f32) -> Image {
    let pixels = card.to_rgba8();
    let whole = pixels.and_then(|pixels| {
        let bytes = pixels.as_bytes().to_vec();
        RgbaImage::from_raw(pixels.width(), pixels.height(), bytes)
    });
    match whole {
        Some(whole) if !whole.is_empty() => resized(&whole, width.clamp(1., 4096.).round() as u32),
        _ => card,
    }
}

pub(super) fn bind(w: &MainWindow, state: Rc<RefCell<DoneState>>) {
    let ui = w.global::<DoneData>();
    ui.on_scaled(scaled);
    let (s, weak) = (state.clone(), w.as_weak());
    ui.on_preview(move || {
        if let Some(w) = weak.upgrade() {
            s.borrow().preview(&w);
        }
    });

    #[cfg(windows)]
    {
        let (s, weak) = (state.clone(), w.as_weak());
        ui.on_copy_card(move || {
            let Some(w) = weak.upgrade() else { return };
            let Some(receipt) = s.borrow().receipt.clone() else {
                return;
            };
            let message = match copy_card(&receipt) {
                Ok(()) => t("Card copied"),
                Err(error) => diagnostic(error),
            };
            w.set_notice(message.into());
        });

        let weak = w.as_weak();
        ui.on_save_card(move || {
            let Some(w) = weak.upgrade() else { return };
            let Some(receipt) = state.borrow().receipt.clone() else {
                return;
            };
            let message = match card::save_receipt(&receipt) {
                Ok(path) => format!("{}  {}", t("Card saved"), path.display()),
                Err(error) => diagnostic(error),
            };
            w.set_notice(message.into());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skipped_items_keep_their_own_paths_and_guidance() {
        let rows = SkipRows(Rc::new(vec![
            SkippedItem {
                title: "a.tmp".into(),
                name: r"C:\one\a.tmp".into(),
                reason: "First reason",
                advice: "First action",
            },
            SkippedItem {
                title: "a.tmp".into(),
                name: r"D:\two\a.tmp".into(),
                reason: "Second reason",
                advice: "Second action",
            },
        ]));
        assert_eq!(rows.row_count(), 2);
        let first = rows.row_data(0).unwrap();
        let second = rows.row_data(1).unwrap();
        assert_eq!(first.label, "a.tmp");
        assert_eq!(first.label, second.label);
        assert_eq!(first.name, r"C:\one\a.tmp");
        assert_eq!(second.name, r"D:\two\a.tmp");
        assert_eq!(second.reason, "Second reason");
        assert_eq!(second.advice, "Second action");
        assert!(rows.row_data(2).is_none());
    }

    #[test]
    fn unchanged_full_and_unavailable_space_stay_distinct() {
        assert_eq!(reading(None).1, -1.0);
        assert_eq!(reading(Some((2, 1))).1, -1.0);
        assert_eq!(reading(Some((0, 0))).1, -1.0);
        assert_eq!(reading(Some((0, 32))).1, 0.0);
        assert_eq!(reading(Some((32, 32))).1, 1.0);
        assert_eq!(reading(Some((512, 2048))), ("512 B / 2.0 KiB".into(), 0.25));
    }
}
