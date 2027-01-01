//! Every file as a block that is as large as its share of the folder on
//! display. The files of a folder lie together. The blocks look like cushions,
//! which shows where a file ends and the next one begins.
use super::{
    super::{BlockData, BlockKind, BlockLabel, MainWindow, MapBlock, MapData},
    FileList, FileSource, FolderIndex, FolderList, Hit, MapState, TypeList, View, chart,
    layout::{Course, Layout, Space, divide},
    leaf, parent_of,
};
use crate::Core::{
    format_bytes,
    localise::{file_count, t},
    spacemap::{
        SpaceMap,
        kinds::{Kind, extension},
    },
    storage::Settings,
    threads,
};
use slint::{
    Color, ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel,
};

/// How high a cushion is for its width, and how much less that is for one in
/// another cushion.
const HEIGHT: f32 = 0.38;
const LESS: f32 = 0.91;
/// Light that comes from everywhere. The rest comes from the upper left.
const AROUND: f32 = 0.13;
/// How bright the brightest places are. Above one, they turn white, faster
/// than the light gets stronger.
const BRIGHT: f32 = 1.5;
const WHITE: f32 = 1.3;
/// The heading of a folder and the edge around it, as the window measures them.
const HEADING: f32 = 18.0;
const EDGE: f32 = 2.0;
/// The smallest folder with a heading, and the smallest one with an edge.
const NAMED: [f32; 2] = [56.0, 44.0];
const EDGED: f32 = 12.0;
/// A file type has no room in a block that is smaller than this.
const LABEL: [f32; 2] = [20.0, 15.0];
/// How many blocks have a label at most. The largest ones are the first.
const LABELS: usize = 1200;

/// How the blocks are shown. The settings keep it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::ViewModels) struct Look {
    /// One large box for all files that are for the same thing, and no block
    /// for each file.
    pub(super) categories: bool,
    pub(super) layout: Layout,
    /// Name the file type in every block that has room for it.
    types: bool,
    /// Give every folder an edge, and a heading if it has room for one.
    folders: bool,
}

impl Look {
    pub(in crate::ViewModels) fn of(settings: &Settings) -> Self {
        let chosen = if settings.treemap_categories {
            &settings.treemap_categories_layout
        } else {
            &settings.treemap_layout
        };
        let layout = Settings::LAYOUTS.iter().position(|name| name == chosen);
        Self {
            categories: settings.treemap_categories,
            layout: layout.map_or_else(Layout::default, |i| Layout::ALL[i]),
            types: settings.treemap_types,
            folders: settings.treemap_folders,
        }
    }
}

/// The room for the blocks as the window measures it, and the number of
/// device pixels for one of the window's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Canvas {
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) scale: f32,
}

/// A rectangle in device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Area {
    fn width(self) -> i32 {
        self.right - self.left
    }

    fn height(self) -> i32 {
        self.bottom - self.top
    }

    fn contains(self, x: i32, y: i32) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }

    fn space(self) -> Space {
        Space {
            left: f64::from(self.left),
            top: f64::from(self.top),
            right: f64::from(self.right),
            bottom: f64::from(self.bottom),
        }
    }

    fn of(space: Space) -> Self {
        Self {
            left: space.left.round() as i32,
            top: space.top.round() as i32,
            right: space.right.round() as i32,
            bottom: space.bottom.round() as i32,
        }
    }

    /// What is left inside an edge, below a heading.
    fn inside(self, edge: i32, heading: i32) -> Self {
        Self {
            left: self.left + edge,
            top: self.top + edge.max(heading),
            right: self.right - edge,
            bottom: self.bottom - edge,
        }
    }
}

/// How steep a cushion is at every place, across and down: the change from one
/// pixel to the next, and where that begins. Folders are cushions as well, and
/// what is inside them follows their curve.
#[derive(Clone, Copy, Debug, Default)]
struct Curve {
    across: [f32; 2],
    down: [f32; 2],
}

impl Curve {
    /// Put another cushion on this one. Van Wijk and van de Wetering published
    /// this in 1999: each is a parabola, so its slope is a straight line.
    fn cushion(self, area: Area, height: f32) -> Self {
        let bend = |[change, start]: [f32; 2], from: i32, to: i32| {
            let part = 4.0 * height / (to - from).max(1) as f32;
            [change - 2.0 * part, start + part * (from + to) as f32]
        };
        Self {
            across: bend(self.across, area.left, area.right),
            down: bend(self.down, area.top, area.bottom),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    File(u32),
    /// A folder that is too small to show what is in it.
    Folder(u32),
    /// Small files and folders, or files that a short report doesn't name.
    Rest(u64),
}

struct Block {
    area: Area,
    curve: Curve,
    what: What,
    /// The folder that this is directly in.
    folder: u32,
    kind: Option<Kind>,
}

/// What the pointer is on.
struct Spot {
    area: Area,
    what: What,
    folder: u32,
    kind: Option<Kind>,
}

impl Block {
    fn spot(&self) -> Spot {
        Spot {
            area: self.area,
            what: self.what,
            folder: self.folder,
            kind: self.kind,
        }
    }
}

/// A folder with an edge around it.
struct Frame {
    area: Area,
    folder: u32,
    /// The folder that this is directly in.
    parent: u32,
    heading: bool,
}

pub(super) struct Tree {
    width: usize,
    height: usize,
    scale: f32,
    blocks: Vec<Block>,
    /// Those of folders in others come later.
    frames: Vec<Frame>,
}

#[derive(Clone, Copy)]
enum Item {
    Folder(usize),
    File(usize),
}

/// What is directly in a folder, the largest first.
fn contents<'a>(
    map: &'a SpaceMap,
    index: &'a FolderIndex,
    folder: usize,
) -> impl Iterator<Item = (Item, u64)> + 'a {
    let mut folders = index.children[folder].iter().copied().peekable();
    let mut files = index.files_in(folder).iter().copied().peekable();
    std::iter::from_fn(move || {
        let child = folders.peek().map(|&i| map.folders[i].bytes);
        let file = files.peek().map(|&i| map.largest[i].bytes);
        // Both lists are in order.
        if child >= file {
            Some((Item::Folder(folders.next()?), child?))
        } else {
            Some((Item::File(files.next()?), file?))
        }
    })
}

/// The largest file in a folder, roughly: the largest one in its largest
/// folder, and so on. Its own folder comes first.
fn main_file(map: &SpaceMap, index: &FolderIndex, mut folder: usize) -> Option<(usize, usize)> {
    // A report from elsewhere can have folders nested without end.
    for _ in 0..64 {
        match contents(map, index, folder).next()?.0 {
            Item::File(file) => return Some((folder, file)),
            Item::Folder(child) => folder = child,
        }
    }
    None
}

impl Tree {
    pub(super) fn new(
        map: &SpaceMap,
        index: &FolderIndex,
        folder: usize,
        canvas: Canvas,
        look: Look,
    ) -> Self {
        let scale = f64::from(canvas.scale);
        let pixels = |length: f32| (f64::from(length) * scale).round().min(8192.0) as i32;
        let all = Area {
            left: 0,
            top: 0,
            right: pixels(canvas.width).max(0),
            bottom: pixels(canvas.height).max(0),
        };
        let mut tree = Self {
            width: all.right as usize,
            height: all.bottom as usize,
            scale: canvas.scale,
            blocks: Vec::new(),
            frames: Vec::new(),
        };
        let main_kind =
            |folder| main_file(map, index, folder).map(|(_, file)| index.types.kind(file));
        let course = Course::new(look.layout, all.space());
        let mut waiting = vec![(folder, all, Curve::default(), HEIGHT, course)];
        while let Some((folder, area, curve, height, course)) = waiting.pop() {
            let sizes = |bytes: u64| bytes as f64;
            let named = index.children[folder]
                .iter()
                .map(|&i| sizes(map.folders[i].bytes))
                .chain(
                    index
                        .files_in(folder)
                        .iter()
                        .map(|&i| sizes(map.largest[i].bytes)),
                )
                .sum::<f64>();
            // The parts of a damaged report can add up to more than the whole.
            let total =
                sizes(map.folders.get(folder).map_or(map.bytes, |row| row.bytes)).max(named);
            let space = area.space();
            if total <= 0.0 || space.size() < 1.0 {
                continue;
            }
            let block = |area, curve, what, kind| Block {
                area,
                curve,
                what,
                folder: folder as u32,
                kind,
            };
            let mut place = |item, space, course| {
                let area = Area::of(space);
                if area.width() < 1 || area.height() < 1 {
                    return;
                }
                let curve = curve.cushion(area, height);
                match item {
                    Item::File(file) => {
                        let kind = Some(index.types.kind(file));
                        tree.blocks
                            .push(block(area, curve, What::File(file as u32), kind));
                    }
                    Item::Folder(child) if area.width().min(area.height()) < 2 => {
                        let what = What::Folder(child as u32);
                        tree.blocks.push(block(area, curve, what, main_kind(child)));
                    }
                    Item::Folder(child) => {
                        let inside = if look.folders {
                            tree.frame(area, child, folder)
                        } else {
                            area
                        };
                        waiting.push((child, inside, curve, height * LESS, course));
                    }
                }
            };
            let items = contents(map, index, folder);
            let (left, small) = divide(look.layout, course, space, total, items, &mut place);
            let area = Area::of(left);
            if area.width() < 1 || area.height() < 1 {
                continue;
            }
            let bytes = left.size() / space.size() * total;
            // Most of it can be files without names, which have no kind.
            let kind = if (total - named) * 2.0 >= bytes.max(1.0) {
                None
            } else {
                match small {
                    Some(Item::File(file)) => Some(index.types.kind(file)),
                    Some(Item::Folder(child)) => main_kind(child),
                    None => main_kind(folder),
                }
            };
            tree.blocks
                .push(block(area, curve, What::Rest(bytes as u64), kind));
        }
        tree
    }

    /// Put an edge around a folder if it has room for one. Returns what is
    /// left for its contents.
    fn frame(&mut self, area: Area, folder: usize, parent: usize) -> Area {
        let pixels = |length: f32| (length * self.scale).round().max(1.0) as i32;
        let heading = area.width() >= pixels(NAMED[0]) && area.height() >= pixels(NAMED[1]);
        if !heading && area.width().min(area.height()) < pixels(EDGED) {
            return area;
        }
        self.frames.push(Frame {
            area,
            folder: folder as u32,
            parent: parent as u32,
            heading,
        });
        if heading {
            area.inside(pixels(EDGE), pixels(HEADING))
        } else {
            area.inside(pixels(EDGE / 2.0), 0)
        }
    }

    /// What is at this place, as the window measures it: a block, or else the
    /// edge or the heading of a folder.
    fn at(&self, x: f32, y: f32) -> Option<Spot> {
        let [x, y] = [x, y].map(|at| (at * self.scale).floor() as i32);
        let block = self.blocks.iter().find(|block| block.area.contains(x, y));
        block.map(Block::spot).or_else(|| {
            let frame = self
                .frames
                .iter()
                .rfind(|frame| frame.area.contains(x, y))?;
            Some(Spot {
                area: frame.area,
                what: What::Folder(frame.folder),
                folder: frame.parent,
                kind: None,
            })
        })
    }

    fn file(&self, file: usize) -> Option<&Block> {
        let file = What::File(u32::try_from(file).ok()?);
        self.blocks.iter().find(|block| block.what == file)
    }

    fn render(&self) -> Image {
        if self.width == 0 || self.height == 0 {
            return Image::default();
        }
        let mut pixels =
            SharedPixelBuffer::<Rgba8Pixel>::new(self.width as u32, self.height as u32);
        // Opening a folder waits for this, so the threads share it in bands.
        threads::parts(pixels.make_mut_slice(), self.width * 32, |first, band| {
            self.paint((first / self.width) as i32, band);
        });
        Image::from_rgba8(pixels)
    }

    /// Draw the rows of pixels from `top` on.
    fn paint(&self, top: i32, band: &mut [Rgba8Pixel]) {
        let end = top + (band.len() / self.width) as i32;
        for block in &self.blocks {
            let Area { left, right, .. } = block.area;
            let colour = tint(block.kind);
            let colour = [colour.red(), colour.green(), colour.blue()].map(f32::from);
            // Files too small to see are cushions of two pixels, all alike.
            let small = if matches!(block.what, What::Rest(_)) {
                [2.0 * HEIGHT, -2.0 * HEIGHT]
            } else {
                [0.0; 2]
            };
            let [across, first] = block.curve.across;
            let [down, start] = block.curve.down;
            for y in block.area.top.max(top)..block.area.bottom.min(end) {
                let row =
                    &mut band[(y - top) as usize * self.width..][left as usize..right as usize];
                let v = down * (y as f32 + 0.5) + start + small[(y & 1) as usize];
                for (x, pixel) in (left..).zip(row) {
                    let h = across * (x as f32 + 0.5) + first + small[(x & 1) as usize];
                    let [red, green, blue] = lit(colour, h, v);
                    *pixel = Rgba8Pixel::new(red, green, blue, 255);
                }
            }
        }
    }

    /// The file types, for the blocks that can have room for them.
    fn types(&self, map: &SpaceMap) -> Vec<BlockLabel> {
        let [width, height] = LABEL.map(|length| (length * self.scale) as i32);
        let mut found: Vec<_> = self
            .blocks
            .iter()
            .filter(|block| block.area.width() >= width && block.area.height() >= height)
            .filter_map(|block| match block.what {
                What::File(file) => Some((block.area, extension(&map.largest[file as usize].path))),
                _ => None,
            })
            .filter(|(_, extension)| !extension.is_empty())
            .collect();
        found.sort_by_key(|(area, _)| {
            std::cmp::Reverse(i64::from(area.width()) * i64::from(area.height()))
        });
        found.truncate(LABELS);
        found
            .into_iter()
            .map(|(area, extension)| self.label(area, format!(".{extension}")))
            .collect()
    }

    /// The folders that have a heading.
    fn headings(&self, map: &SpaceMap) -> Vec<BlockLabel> {
        let named = self.frames.iter().filter(|frame| frame.heading);
        named
            .map(|frame| {
                let name = leaf(&map.folders[frame.folder as usize].path);
                self.label(frame.area, name.into())
            })
            .collect()
    }

    fn label(&self, area: Area, title: String) -> BlockLabel {
        let MapBlock {
            x,
            y,
            width,
            height,
            ..
        } = self.place(area);
        BlockLabel {
            title: title.into(),
            x,
            y,
            width,
            height,
        }
    }

    /// A rectangle as the window measures it.
    fn place(&self, area: Area) -> MapBlock {
        let length = |pixels: i32| pixels as f32 / self.scale;
        MapBlock {
            shown: true,
            x: length(area.left),
            y: length(area.top),
            width: length(area.width()),
            height: length(area.height()),
            ..Default::default()
        }
    }
}

fn tint(kind: Option<Kind>) -> Color {
    kind.map_or(chart::rgb(chart::UNNAMED), chart::kind_colour)
}

/// A colour on a slope, with the light coming from the upper left.
fn lit(colour: [f32; 3], across: f32, down: f32) -> [u8; 3] {
    // The light is ten times as high as it is far to the left and up.
    let facing = (across + down + 10.0) / ((across * across + down * down + 1.0) * 102.0).sqrt();
    let light = (AROUND + (1.0 - AROUND) * facing.max(0.0)) * BRIGHT;
    colour.map(|part| {
        (if light <= 1.0 {
            part * light
        } else {
            part + (255.0 - part) * ((light - 1.0) * WHITE)
        }) as u8
    })
}

impl FileList {
    /// The position on the map's own list of the file in a row.
    fn position(&self, row: usize) -> Option<usize> {
        match &self.source {
            FileSource::Scan(_) => Some(row),
            FileSource::Recorded(_, indices) => indices.get(row).copied(),
            FileSource::Found(_, hits) => match hits.get(row)? {
                Hit::File(file) => Some(*file as usize),
                Hit::Folder(_) => None,
            },
            FileSource::Direct(_) => None,
        }
    }
}

impl MapState {
    /// The page gives the blocks another size.
    pub(super) fn arrange(&mut self, w: &MainWindow, canvas: Canvas) {
        if canvas != self.canvas {
            self.canvas = canvas;
            self.draw(w);
        }
    }

    pub(super) fn show_blocks(&mut self, w: &MainWindow) {
        let Some(report) = self.report.clone() else {
            return;
        };
        let Some(map) = report.space_map.as_ref() else {
            return;
        };
        let view = FolderList::new(report.clone(), &self.index, self.current);
        self.show_totals(w, map, &view);
        let ui = w.global::<MapData>();
        ui.set_total(format_bytes(view.total).into());
        ui.set_folders(Default::default());
        ui.set_slices(Default::default());
        if self.look.categories {
            self.close_blocks(w);
            return self.show_boxes(w, map);
        }
        self.close_boxes(w);
        let tally = self.tally_here(map);
        let kinds = TypeList::kinds(&self.index.types, &tally, view.total);
        let kinds: Vec<_> = (0..kinds.row_count())
            .filter_map(|row| kinds.row_data(row))
            .filter(|kind| kind.fraction >= 0.001)
            .map(|kind| BlockKind {
                title: kind.title,
                tint: kind.tint,
            })
            .collect();
        w.global::<BlockData>()
            .set_kinds(ModelRc::new(VecModel::from(kinds)));
        self.draw_blocks(w);
    }

    /// Draw what is on display once more.
    fn draw(&mut self, w: &MainWindow) {
        if self.tree.is_some() {
            self.draw_blocks(w);
        }
        if self.boxes.is_some() {
            self.draw_boxes(w);
        }
    }

    fn draw_blocks(&mut self, w: &MainWindow) {
        let Some(map) = self.map() else {
            return;
        };
        let tree = Tree::new(map, &self.index, self.current, self.canvas, self.look);
        let ui = w.global::<BlockData>();
        ui.set_picture(tree.render());
        let types = if self.look.types {
            tree.types(map)
        } else {
            Vec::new()
        };
        ui.set_types(ModelRc::new(VecModel::from(types)));
        ui.set_folders(ModelRc::new(VecModel::from(tree.headings(map))));
        ui.set_revision(ui.get_revision().wrapping_add(1));
        self.tree = Some(tree);
        self.mark(w);
    }

    /// The picture is only kept while it is shown.
    pub(super) fn close_blocks(&mut self, w: &MainWindow) {
        if self.tree.take().is_some() {
            let ui = w.global::<BlockData>();
            ui.set_picture(Default::default());
            ui.set_kinds(Default::default());
            ui.set_types(Default::default());
            ui.set_folders(Default::default());
            ui.set_marked(Default::default());
        }
    }

    pub(super) fn close_boxes(&mut self, w: &MainWindow) {
        if self.boxes.take().is_some() {
            let ui = w.global::<BlockData>();
            ui.set_kinds(Default::default());
            ui.set_boxes(Default::default());
            ui.set_marked_box(-1);
        }
    }

    /// Show the blocks in another way.
    pub(super) fn set_look(&mut self, w: &MainWindow, look: Look) {
        let other = look.categories != self.look.categories;
        self.look = look;
        self.name_look(w);
        if other && self.view == View::Blocks && self.report.is_some() {
            // The list of files takes on the colours of the boxes.
            self.show(w);
        } else {
            self.draw(w);
        }
    }

    pub(super) fn name_look(&self, w: &MainWindow) {
        let ui = w.global::<BlockData>();
        let layout = Layout::ALL
            .iter()
            .position(|&layout| layout == self.look.layout);
        ui.set_categories(self.look.categories);
        ui.set_layout(layout.unwrap_or(0) as i32);
        ui.set_show_types(self.look.types);
        ui.set_show_folders(self.look.folders);
    }

    /// The next folder on the way to the selected file.
    fn closer(&self, w: &MainWindow) -> Option<usize> {
        let mut folder = self.index.folder_of(self.selected(w)?)?;
        // A report from elsewhere can have folders nested without end.
        for _ in 0..self.index.parents.len() {
            let parent = *self.index.parents.get(folder)?;
            if folder == self.current || parent == folder {
                return None;
            }
            if parent == self.current {
                return Some(folder);
            }
            folder = parent;
        }
        None
    }

    /// Go one folder closer to the selected file, one back, or back to the
    /// whole drive. The list of files stays as it is.
    pub(super) fn zoom(&mut self, w: &MainWindow, step: i32) {
        if self.scan.is_some() || self.view != View::Blocks {
            return;
        }
        let target = match step {
            1 => self.closer(w),
            -1 => self.index.navigate(self.current, -1),
            _ => Some(self.index.root),
        };
        if let Some(target) = target.filter(|&target| target != self.current) {
            self.current = target;
            self.show_blocks(w);
        }
    }

    fn describe(&self, map: &SpaceMap, tree: &Tree, block: &Spot) -> MapBlock {
        let folder = self.index.path(map, block.folder as usize);
        let (title, detail, bytes, more) = match block.what {
            What::File(file) => {
                let file = &map.largest[file as usize];
                let kind = t(block.kind.unwrap_or(Kind::Other).label());
                let parent = parent_of(&file.path).unwrap_or(folder);
                (leaf(&file.path).to_owned(), parent, file.bytes, kind)
            }
            What::Folder(child) => {
                let child = &map.folders[child as usize];
                let name = leaf(&child.path).to_owned();
                (name, folder, child.bytes, file_count(child.files))
            }
            What::Rest(bytes) => (t("Other entries"), folder, bytes, String::new()),
        };
        let (whole, _) = self.totals_here(map);
        let mut amount = vec![format_bytes(bytes), chart::portion(bytes.min(whole), whole)];
        if !more.is_empty() {
            amount.push(more);
        }
        MapBlock {
            title: title.into(),
            detail: detail.into(),
            amount: amount.join("   ·   ").into(),
            folder: matches!(block.what, What::Folder(_)),
            tint: tint(block.kind),
            ..tree.place(block.area)
        }
    }

    pub(super) fn block_at(&self, x: f32, y: f32) -> MapBlock {
        self.map()
            .zip(self.tree.as_ref())
            .and_then(|(map, tree)| Some(self.describe(map, tree, &tree.at(x, y)?)))
            .unwrap_or_default()
    }

    /// The file that is selected in the list, by its position on the map's.
    fn selected(&self, w: &MainWindow) -> Option<usize> {
        let map = self.map()?;
        let row = usize::try_from(w.global::<MapData>().get_selected_file()).ok()?;
        match &self.direct {
            None => (row < map.largest.len()).then_some(row),
            Some(list) => list.position(row).or_else(|| {
                // A folder that was read again has a list of its own.
                let (path, _) = list.entry(row)?;
                let mut files = self.index.files_in(self.current).iter().copied();
                files.find(|&file| map.largest[file].path == path)
            }),
        }
    }

    /// Outline the file that is selected in the list, or the box whose files
    /// are listed.
    pub(super) fn mark(&self, w: &MainWindow) {
        let ui = w.global::<BlockData>();
        if self.boxes.is_some() {
            ui.set_marked_box(self.chosen_box().map_or(-1, |found| found as i32));
            return ui.set_closer(self.closer(w).is_some());
        }
        let Some(tree) = &self.tree else {
            return;
        };
        let block = self.selected(w).and_then(|file| tree.file(file));
        ui.set_marked(
            block
                .map(|block| tree.place(block.area))
                .unwrap_or_default(),
        );
        ui.set_closer(self.closer(w).is_some());
    }

    /// Show a file among the others in its folder.
    pub(super) fn choose_block(&mut self, w: &MainWindow, x: f32, y: f32) {
        if self.scan.is_some() {
            return;
        }
        let (Some(map), Some(tree)) = (self.map(), &self.tree) else {
            return;
        };
        let Some(block) = tree.at(x, y) else {
            return;
        };
        let (folder, file) = match block.what {
            What::File(file) => (block.folder as usize, Some(file as usize)),
            What::Rest(_) => (block.folder as usize, None),
            What::Folder(child) => match main_file(map, &self.index, child as usize) {
                Some((folder, file)) => (folder, Some(file)),
                None => return,
            },
        };
        self.show_file(w, folder, file);
    }

    fn show_file(&mut self, w: &MainWindow, folder: usize, file: Option<usize>) {
        let Some(report) = self.report.clone() else {
            return;
        };
        let Some(map) = report.space_map.as_ref() else {
            return;
        };
        let files = self.index.files_in(folder).to_vec();
        let row = file.and_then(|file| files.iter().position(|&other| other == file));
        let bytes = files.iter().fold(0u64, |sum, &file| {
            sum.saturating_add(map.largest[file].bytes)
        });
        self.reset_files(w, true);
        let ui = w.global::<MapData>();
        ui.set_file_heading(
            if folder == self.index.root {
                t("Files in this folder")
            } else {
                leaf(self.index.path(map, folder)).to_owned()
            }
            .into(),
        );
        ui.set_file_details(
            format!(
                "{}   ·   {}",
                file_count(files.len() as u64),
                format_bytes(bytes)
            )
            .into(),
        );
        if map.partial_index() {
            ui.set_file_status(map.report_summary().into());
        } else if files.is_empty() {
            ui.set_file_status(t("No files in this folder.").into());
        }
        let list = FileList::recorded(report.clone(), files);
        self.direct = Some(list.clone());
        self.list_files(w, list);
        ui.set_selected_file(row.unwrap_or(0) as i32);
        self.mark(w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core::spacemap::{BigFile, Folder};

    const WINDOW: Canvas = Canvas {
        width: 710.0,
        height: 390.0,
        scale: 1.25,
    };

    fn folder(path: &str, bytes: u64) -> Folder {
        Folder {
            path: path.into(),
            bytes,
            files: 1,
            ..Default::default()
        }
    }

    fn file(path: &str, bytes: u64) -> BigFile {
        BigFile {
            path: path.into(),
            bytes,
            ..Default::default()
        }
    }

    fn tree(map: &SpaceMap, canvas: Canvas) -> Tree {
        look(map, canvas, Look::default())
    }

    fn look(map: &SpaceMap, canvas: Canvas, look: Look) -> Tree {
        let index = FolderIndex::new(map);
        Tree::new(map, &index, index.root, canvas, look)
    }

    /// The blocks fill the picture, and none lies on another. Only edges and
    /// headings of folders stay empty.
    fn check(tree: &Tree) {
        let mut taken = vec![false; tree.width * tree.height];
        for block in &tree.blocks {
            let Area {
                left,
                top,
                right,
                bottom,
            } = block.area;
            assert!(left < right && top < bottom, "{:?}", block.area);
            for y in top..bottom {
                for x in left..right {
                    let pixel = &mut taken[y as usize * tree.width + x as usize];
                    assert!(!*pixel, "{:?} lies on another block", block.what);
                    *pixel = true;
                }
            }
        }
        let full = taken.iter().all(|&taken| taken);
        assert!(full || tree.blocks.is_empty() || !tree.frames.is_empty());
    }

    #[test]
    fn blocks_fill_the_picture_without_covering_each_other() {
        let map = crate::Core::demo::atlas(std::path::Path::new("C:")).unwrap();
        for (width, height, scale) in [
            (710.0, 390.0, 1.0),
            (710.0, 390.0, 1.5),
            (494.0, 180.0, 1.25),
            (60.0, 900.0, 2.0),
        ] {
            let canvas = Canvas {
                width,
                height,
                scale,
            };
            for layout in Layout::ALL {
                let tree = look(
                    &map,
                    canvas,
                    Look {
                        layout,
                        ..Default::default()
                    },
                );
                assert!(tree.blocks.len() > 5000, "{layout:?}");
                check(&tree);
                let picture = tree.render().size();
                assert_eq!(
                    (picture.width as usize, picture.height as usize),
                    (tree.width, tree.height)
                );
            }
        }
        // The largest file is as large as its share, and is found there.
        let tree = tree(&map, WINDOW);
        let largest = (0..map.largest.len())
            .max_by_key(|&i| map.largest[i].bytes)
            .unwrap();
        let block = tree.file(largest).unwrap();
        let pixels = f64::from(block.area.width() * block.area.height());
        let share = pixels / (tree.width * tree.height) as f64;
        let real = map.largest[largest].bytes as f64 / map.bytes as f64;
        assert!((share / real - 1.0).abs() < 0.03, "{share} {real}");
        let place = tree.place(block.area);
        let middle = tree.at(place.x + place.width / 2.0, place.y + place.height / 2.0);
        assert_eq!(middle.unwrap().what, block.what);
        assert!(tree.at(-1.0, 5.0).is_none() && tree.at(5.0, 1000.0).is_none());
    }

    #[test]
    fn cushions_are_light_on_the_upper_left_and_dark_on_the_other_edges() {
        let area = Area {
            left: 100,
            top: 40,
            right: 300,
            bottom: 140,
        };
        let curve = Curve::default().cushion(area, HEIGHT);
        let slope = |[change, start]: [f32; 2], at: f32| change * at + start;
        // Level in the middle, and equally steep on both edges.
        assert!(slope(curve.across, 200.0).abs() < 0.001);
        assert!(slope(curve.down, 90.0).abs() < 0.001);
        assert!((slope(curve.across, 100.0) - 4.0 * HEIGHT).abs() < 0.001);
        assert!((slope(curve.across, 300.0) + 4.0 * HEIGHT).abs() < 0.001);
        let grey =
            |x: f32, y: f32| lit([128.0; 3], slope(curve.across, x), slope(curve.down, y))[0];
        assert!(grey(195.0, 87.0) > 160);
        assert!(grey(299.0, 139.0) < 80 && grey(299.0, 139.0) < grey(101.0, 41.0));
        // A cushion inside another one follows its curve.
        let inner = Area {
            left: 200,
            right: 300,
            ..area
        };
        let inner = curve.cushion(inner, HEIGHT * LESS);
        assert!(slope(inner.across, 250.0) < -0.5);
    }

    #[test]
    fn many_small_files_share_a_block() {
        let mut map = SpaceMap {
            root: "/".into(),
            bytes: 2_000_000,
            files: 100_001,
            folders: vec![folder("/", 2_000_000)],
            largest: vec![file("/large.bin", 1_000_000)],
            ..Default::default()
        };
        map.largest
            .extend((0..100_000).map(|i| file(&format!("/{i}.txt"), 10)));
        // Every file that gets a pixel is drawn.
        assert!(tree(&map, WINDOW).blocks.len() > 80_000);
        let little = Canvas {
            width: 71.0,
            height: 39.0,
            scale: 1.0,
        };
        let found = tree(&map, little);
        assert_eq!(found.blocks.len(), 2);
        assert_eq!(found.blocks[1].what, What::Rest(1_000_000));
        assert_eq!(found.blocks[1].kind, Some(Kind::Document));
        // Without names, nothing is known about the rest.
        map.largest.truncate(1);
        assert_eq!(tree(&map, little).blocks[1].kind, None);
    }

    #[test]
    fn folders_can_have_an_edge_and_a_heading() {
        let map = crate::Core::demo::atlas(std::path::Path::new("C:")).unwrap();
        for layout in Layout::ALL {
            let tree = look(
                &map,
                WINDOW,
                Look {
                    layout,
                    types: true,
                    folders: true,
                    ..Default::default()
                },
            );
            check(&tree);
            let headings = tree.headings(&map);
            for name in ["Users", "Program Files", "Windows"] {
                assert!(
                    headings.iter().any(|label| label.title == name),
                    "{layout:?} {name}"
                );
            }
            // Every folder lies inside the one that it is in.
            for frame in &tree.frames {
                let outer = tree
                    .frames
                    .iter()
                    .find(|other| other.folder == frame.parent);
                let Some(outer) = outer else { continue };
                assert!(outer.area.left < frame.area.left && outer.area.right > frame.area.right);
                assert!(outer.area.top < frame.area.top && outer.area.bottom > frame.area.bottom);
            }
            // Its heading stands for the folder, and there are no pixels there.
            let users = headings
                .iter()
                .find(|label| label.title == "Users")
                .unwrap();
            let spot = tree.at(users.x + 9.0, users.y + 5.0).unwrap();
            let What::Folder(folder) = spot.what else {
                panic!("a block lies on a heading")
            };
            assert_eq!(leaf(&map.folders[folder as usize].path), "Users");
        }
    }

    #[test]
    fn file_types_are_named_on_the_largest_blocks() {
        let map = crate::Core::demo::atlas(std::path::Path::new("C:")).unwrap();
        let tree = tree(&map, WINDOW);
        let names = tree.types(&map);
        assert!(names.len() > 20 && names.len() <= LABELS);
        assert!(names[0].title == ".mkv" && names[0].width * names[0].height > 5000.0);
        for name in &names {
            assert!(name.width >= LABEL[0] - 1.0 && name.height >= LABEL[1] - 1.0);
            assert!(name.title.starts_with('.'));
        }
        // Without names, the files' blocks are all the same.
        assert!(tree.headings(&map).is_empty());
    }

    #[test]
    fn strange_reports_and_sizes_are_harmless() {
        let huge = SpaceMap {
            root: "/".into(),
            bytes: 5,
            files: 1,
            folders: vec![
                folder("/", 5),
                folder("/a", u64::MAX),
                folder("/a/b", u64::MAX),
            ],
            largest: vec![file("/a/b/c", u64::MAX), file("/d", 0)],
            ..Default::default()
        };
        let mut deep = huge.clone();
        let mut path = String::new();
        deep.folders.truncate(1);
        for _ in 0..3000 {
            path.push_str("/x");
            deep.folders.push(folder(&path, 5));
        }
        let empty = SpaceMap {
            root: "/".into(),
            ..Default::default()
        };
        for (map, least) in [(&huge, 1), (&deep, 0), (&empty, 0)] {
            for (width, height, scale) in [
                (710.0, 390.0, 1.0),
                (1.0, 1.0, 1.0),
                (0.0, 50.0, 1.0),
                (-5.0, 50.0, 2.0),
                (f32::NAN, 50.0, 1.0),
                (300.0, 200.0, 0.0),
            ] {
                for layout in Layout::ALL {
                    let look = look(
                        map,
                        Canvas {
                            width,
                            height,
                            scale,
                        },
                        Look {
                            layout,
                            types: true,
                            folders: layout == Layout::Moore,
                            ..Default::default()
                        },
                    );
                    check(&look);
                    look.render();
                    look.at(3.0, 3.0);
                    look.types(map);
                    if width > 100.0 && scale > 0.0 {
                        assert!(look.blocks.len() >= least);
                    }
                }
            }
        }
    }
}
