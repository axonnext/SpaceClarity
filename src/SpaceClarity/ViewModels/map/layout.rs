//! Four ways to divide a space among a folder's files and folders. The items
//! come in order of size, and each gets a rectangle as large as its share.

/// The device pixels of the smallest block. Anything smaller is drawn together
/// with what is left of its folder.
pub(super) const SMALLEST: f64 = 1.0;
/// In rows, a block is at least this wide for its height.
const NARROW: f64 = 0.4;
/// A space that is this much longer than wide is divided along its length,
const LONG: f64 = 1.5;
/// and this much is too long for a folder to have a curve of its own in it.
const LONGEST: f64 = 3.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Layout {
    /// Rows along the longer side, as KDirStat has them.
    #[default]
    Rows,
    /// Blocks as square as possible, after Bruls, Huizing and van Wijk.
    Squarified,
    /// Along a curve that fills the space, so that neighbours stay together.
    Hilbert,
    /// The same, but the curve ends where it began.
    Moore,
}

impl Layout {
    /// In the order that they are listed.
    pub(super) const ALL: [Self; 4] = [Self::Rows, Self::Squarified, Self::Hilbert, Self::Moore];
}

/// Room that is still to be divided. Spaces beside each other have the very
/// same edge, so no pixel is left over between them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Space {
    pub(super) left: f64,
    pub(super) top: f64,
    pub(super) right: f64,
    pub(super) bottom: f64,
}

impl Space {
    pub(super) fn width(self) -> f64 {
        self.right - self.left
    }

    pub(super) fn height(self) -> f64 {
        self.bottom - self.top
    }

    pub(super) fn size(self) -> f64 {
        self.width() * self.height()
    }

    /// Its length in a direction.
    fn along(self, way: Way) -> f64 {
        match way {
            Way::Right | Way::Left => self.width(),
            Way::Down | Way::Up => self.height(),
        }
    }

    /// Cut it in two. The first part has this share and comes first on the way.
    fn split(self, way: Way, share: f64) -> (Self, Self) {
        let length = self.along(way) * share.clamp(0.0, 1.0);
        let (mut first, mut second) = (self, self);
        match way {
            Way::Right => {
                first.right = self.left + length;
                second.left = first.right;
            }
            Way::Left => {
                first.left = self.right - length;
                second.right = first.left;
            }
            Way::Down => {
                first.bottom = self.top + length;
                second.top = first.bottom;
            }
            Way::Up => {
                first.top = self.bottom - length;
                second.bottom = first.top;
            }
        }
        (first, second)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Way {
    #[default]
    Right,
    Left,
    Down,
    Up,
}

impl Way {
    fn back(self) -> Self {
        match self {
            Self::Right => Self::Left,
            Self::Left => Self::Right,
            Self::Down => Self::Up,
            Self::Up => Self::Down,
        }
    }
}

/// How a curve goes through a space. It starts in a corner, goes in, and comes
/// out in the next corner along the edge where it started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Course {
    inward: Way,
    along: Way,
    /// Nothing else goes through the space.
    alone: bool,
}

impl Course {
    /// For a space that nothing else goes through. Hilbert's curve begins at the
    /// lower left, or at the upper right if the space is higher than wide.
    pub(super) fn new(layout: Layout, space: Space) -> Self {
        let wide = space.width() >= space.height();
        let (inward, along) = match (layout, wide) {
            // A closed one goes along one half and comes back on the other one.
            (Layout::Moore, true) => (Way::Right, Way::Down),
            (Layout::Moore, false) => (Way::Down, Way::Right),
            (_, true) => (Way::Up, Way::Right),
            (_, false) => (Way::Left, Way::Down),
        };
        Self {
            inward,
            along,
            alone: true,
        }
    }

    fn part(inward: Way, along: Way) -> Self {
        Self {
            inward,
            along,
            alone: false,
        }
    }

    fn turned(self) -> Self {
        Self::part(self.along, self.inward)
    }

    fn turned_back(self) -> Self {
        Self::part(self.along.back(), self.inward.back())
    }
}

/// Give every item its share of a space. Returns the space left over, and the
/// first item that would be too small to see.
pub(super) fn divide<T: Copy>(
    layout: Layout,
    course: Course,
    space: Space,
    total: f64,
    items: impl Iterator<Item = (T, u64)>,
    place: &mut impl FnMut(T, Space, Course),
) -> (Space, Option<T>) {
    let items = items.map(|(item, bytes)| (item, bytes as f64 / total * space.size()));
    match layout {
        Layout::Rows => rows(space, items, place),
        Layout::Squarified => squares(space, items, place),
        Layout::Hilbert | Layout::Moore => curve(layout, course, space, items, place),
    }
}

/// What the first of two parts has of both.
fn share(part: f64, other: f64) -> f64 {
    // Nothing divided by nothing isn't a number.
    if part > 0.0 {
        part / (part + other)
    } else {
        0.0
    }
}

fn visible(size: f64) -> bool {
    // A comparison with something that isn't a number is never true.
    size >= SMALLEST
}

/// The largest items are in the first row.
fn rows<T: Copy>(
    space: Space,
    items: impl Iterator<Item = (T, f64)>,
    place: &mut impl FnMut(T, Space, Course),
) -> (Space, Option<T>) {
    let wide = space.width() >= space.height();
    let (across, down) = if wide {
        (Way::Right, Way::Down)
    } else {
        (Way::Down, Way::Right)
    };
    let (length, depth) = (space.along(across), space.along(down));
    let mut items = items.peekable();
    let mut row: Vec<(T, f64)> = Vec::new();
    let mut left = space;
    while let Some((item, first)) = items.next() {
        if !visible(first) {
            return (left, Some(item));
        }
        row.clear();
        row.push((item, first));
        let mut sum = first;
        // Another item makes the row higher, and all that are in it narrower.
        while let Some((item, next)) = items.next_if(|&(_, next)| {
            let sum = sum + next;
            next / sum * length >= NARROW * sum / length
        }) {
            sum += next;
            row.push((item, next));
        }
        let (band, rest) = left.split(down, sum / length / left.along(down).min(depth));
        fill_row(band, across, &row, sum, place);
        left = rest;
    }
    (left, None)
}

/// Each row lies along the shorter side of what is left, and ends where one
/// more item would make its blocks less square.
fn squares<T: Copy>(
    space: Space,
    items: impl Iterator<Item = (T, f64)>,
    place: &mut impl FnMut(T, Space, Course),
) -> (Space, Option<T>) {
    let mut items = items.peekable();
    let mut row: Vec<(T, f64)> = Vec::new();
    let mut left = space;
    while let Some((item, first)) = items.next() {
        if !visible(first) {
            return (left, Some(item));
        }
        let (across, down) = if left.width() >= left.height() {
            (Way::Down, Way::Right)
        } else {
            (Way::Right, Way::Down)
        };
        let side = left.along(across).powi(2);
        // How far the largest and the smallest block of a row are from squares.
        let worst =
            |sum: f64, least: f64| (side * first / (sum * sum)).max(sum * sum / (side * least));
        row.clear();
        row.push((item, first));
        let (mut sum, mut last) = (first, first);
        while let Some((item, next)) =
            items.next_if(|&(_, next)| visible(next) && worst(sum + next, next) <= worst(sum, last))
        {
            sum += next;
            last = next;
            row.push((item, next));
        }
        let (band, rest) = left.split(down, sum / left.size());
        fill_row(band, across, &row, sum, place);
        left = rest;
    }
    (left, None)
}

fn fill_row<T: Copy>(
    band: Space,
    across: Way,
    row: &[(T, f64)],
    sum: f64,
    place: &mut impl FnMut(T, Space, Course),
) {
    let mut rest = band;
    let mut sum = sum;
    for (i, &(item, size)) in row.iter().enumerate() {
        // The last one takes whatever is left by rounding.
        let share = if i + 1 == row.len() { 1.0 } else { size / sum };
        let (part, others) = rest.split(across, share);
        place(item, part, Course::default());
        sum -= size;
        rest = others;
    }
}

/// Items along a curve, with everything that is too small at its end.
fn curve<T: Copy>(
    layout: Layout,
    course: Course,
    space: Space,
    items: impl Iterator<Item = (T, f64)>,
    place: &mut impl FnMut(T, Space, Course),
) -> (Space, Option<T>) {
    let mut small = None;
    let mut line = Line {
        items: Vec::new(),
        ends: vec![0.0],
        left: Space::default(),
        place,
    };
    for (item, size) in items {
        if !visible(size) {
            small = Some(item);
            break;
        }
        line.push(Some(item), size);
    }
    let rest = space.size() - line.ends[line.items.len()];
    if rest > SMALLEST / 1000.0 {
        line.push(None, rest);
    }
    let all = 0..line.items.len();
    if layout == Layout::Moore {
        line.close(all, space, Course::new(layout, space));
    } else {
        line.open(all, space, course);
    }
    (line.left, small)
}

/// What a curve goes through, in order.
struct Line<'a, T, P> {
    /// Nothing stands for all that is too small.
    items: Vec<Option<T>>,
    /// The sizes added up, from nothing to all of them.
    ends: Vec<f64>,
    left: Space,
    place: &'a mut P,
}

/// Four parts of a line, in order. Only the first one is never empty.
type Quarters = [std::ops::Range<usize>; 4];

impl<T: Copy, P: FnMut(T, Space, Course)> Line<'_, T, P> {
    fn push(&mut self, item: Option<T>, size: f64) {
        self.ends.push(self.ends[self.items.len()] + size);
        self.items.push(item);
    }

    fn sum(&self, items: &std::ops::Range<usize>) -> f64 {
        self.ends[items.end] - self.ends[items.start]
    }

    /// Where the sizes before and after are as equal as they get.
    fn middle(&self, items: &std::ops::Range<usize>) -> usize {
        let half = (self.ends[items.start] + self.ends[items.end]) / 2.0;
        let (first, last) = (items.start + 1, items.end - 1);
        let at = first + self.ends[first..last].partition_point(|&end| end < half);
        if at > first && half - self.ends[at - 1] < self.ends[at] - half {
            at - 1
        } else {
            at
        }
    }

    fn quarters(&self, items: &std::ops::Range<usize>) -> Quarters {
        let middle = self.middle(items);
        let (first, last) = (items.start..middle, middle..items.end);
        let a = if first.len() > 1 {
            self.middle(&first)
        } else {
            middle
        };
        let b = if last.len() > 1 {
            self.middle(&last)
        } else {
            middle
        };
        [first.start..a, a..middle, middle..b, b..last.end]
    }

    /// The same if the first item is about half of all, or more. The curve goes
    /// around it then, as long as there is room beside it.
    fn around(&self, items: &std::ops::Range<usize>, space: Space, course: Course) -> Quarters {
        let (first, end) = (items.start + 1, items.end);
        let third = self.ends[first] + self.sum(&(first..end)) / 3.0;
        let more = &self.ends[(first + 2).min(end)..end];
        let a = first + 1 + more.partition_point(|&end| end <= third);
        let b = if end - a > 1 {
            self.middle(&(a..end))
        } else {
            a
        };
        let (large, last) = (self.sum(&(items.start..first)), self.sum(&(b..end)));
        let depth = space.along(course.inward) * (large + last) / self.sum(items);
        let width = space.along(course.along) * share(last, large);
        if width < NARROW * depth {
            [items.start..first, first..end, end..end, end..end]
        } else {
            [items.start..first, first..a, a..b, b..end]
        }
    }

    /// Put each quarter into a corner, so that every one touches the next: the
    /// first two follow the curve in, the others come back beside them.
    fn corners(&self, quarters: &Quarters, space: Space, course: Course) -> [Space; 4] {
        let [a, b, c, d] = [0, 1, 2, 3].map(|i| self.sum(&quarters[i]));
        // Cut between the way in and the way back first,
        let (first, last) = space.split(course.along, share(a + b, c + d));
        let ((one, two), (four, three)) = (
            first.split(course.inward, share(a, b)),
            last.split(course.inward, share(d, c)),
        );
        let halves = [one, two, three, four];
        // or between the outer and the inner quarters.
        let rings = self.rings(quarters, space, course);
        // The one with the shorter edges has the better shapes.
        let edges = |spaces: &[Space; 4]| -> f64 {
            let used = spaces
                .iter()
                .zip(quarters)
                .filter(|(_, items)| !items.is_empty());
            used.map(|(space, _)| space.width() + space.height()).sum()
        };
        if edges(&rings) < edges(&halves) {
            rings
        } else {
            halves
        }
    }

    /// The first and the last quarter at the edge where the curve begins, and the
    /// others beyond them.
    fn rings(&self, quarters: &Quarters, space: Space, course: Course) -> [Space; 4] {
        let [a, b, c, d] = [0, 1, 2, 3].map(|i| self.sum(&quarters[i]));
        let (outer, inner) = space.split(course.inward, share(a + d, b + c));
        let ((one, four), (two, three)) = (
            outer.split(course.along, share(a, d)),
            inner.split(course.along, share(b, c)),
        );
        [one, two, three, four]
    }

    /// A curve that goes in, along the far edge, and back. That way, it can be
    /// seen even if there are only a few items. One after the other along the
    /// space, they would look just like squarified ones.
    fn open(&mut self, items: std::ops::Range<usize>, space: Space, course: Course) {
        let tall = space.along(course.inward) > space.along(course.along);
        let course = if tall { course.turned() } else { course };
        let longest = space.along(course.along) > LONGEST * space.along(course.inward);
        if items.len() < 2 || (longest && !course.alone) {
            return self.lay(items, space, course);
        }
        let quarters = if self.middle(&items) == items.start + 1 {
            self.around(&items, space, course)
        } else {
            self.quarters(&items)
        };
        let corners = self.rings(&quarters, space, course);
        self.follow(quarters, corners, course);
    }

    fn follow(&mut self, quarters: Quarters, corners: [Space; 4], course: Course) {
        let [one, two, three, four] = corners;
        let [a, b, c, d] = quarters;
        self.lay(a, one, course.turned());
        self.lay(b, two, course);
        self.lay(c, three, course);
        self.lay(d, four, course.turned_back());
    }

    fn lay(&mut self, items: std::ops::Range<usize>, space: Space, course: Course) {
        if items.len() < 2 {
            if let Some(&item) = self.items.get(items.start).filter(|_| !items.is_empty()) {
                match item {
                    Some(item) => (self.place)(item, space, course),
                    None => self.left = space,
                }
            }
            return;
        }
        let long = |course: Course| space.along(course.along) > LONG * space.along(course.inward);
        // A long space has to be followed along its length, even if the curve
        // then ends in another corner. Two items are also side by side there.
        let two = items.len() == 2;
        let tall = space.along(course.inward) > space.along(course.along);
        let course = if long(course.turned()) || (two && tall) {
            course.turned()
        } else {
            course
        };
        if two || long(course) {
            let middle = self.middle(&items);
            let first = items.start..middle;
            let (one, two) = space.split(course.along, self.sum(&first) / self.sum(&items));
            self.lay(first, one, course);
            self.lay(middle..items.end, two, course);
            return;
        }
        let quarters = self.quarters(&items);
        let corners = self.corners(&quarters, space, course);
        self.follow(quarters, corners, course);
    }

    /// Four curves that make up a closed one.
    fn close(&mut self, items: std::ops::Range<usize>, space: Space, course: Course) {
        if items.len() < 2 {
            return self.lay(items, space, course);
        }
        let quarters = self.quarters(&items);
        let corners = self.corners(&quarters, space, course);
        let Course { inward, along, .. } = course;
        let there = Course::part(along.back(), inward);
        let back = Course::part(along, inward.back());
        for ((items, space), course) in quarters
            .into_iter()
            .zip(corners)
            .zip([there, there, back, back])
        {
            self.lay(items, space, course);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPACE: Space = Space {
        left: 0.0,
        top: 0.0,
        right: 600.0,
        bottom: 400.0,
    };

    /// Divide the space among sizes that add up to the total.
    fn split(
        layout: Layout,
        space: Space,
        total: f64,
        sizes: &[u64],
    ) -> (Vec<Space>, Space, Option<usize>) {
        let mut found = vec![Space::default(); sizes.len()];
        let course = Course::new(layout, space);
        let items = sizes.iter().copied().enumerate();
        let (left, small) = divide(layout, course, space, total, items, &mut |i, part, _| {
            assert_eq!(found[i], Space::default());
            found[i] = part;
        });
        (found, left, small)
    }

    /// How far a rectangle is from a square, which has 1.
    fn shape(space: Space) -> f64 {
        (space.width() / space.height()).max(space.height() / space.width())
    }

    #[test]
    fn every_item_gets_its_share_of_the_space() {
        let sizes: Vec<u64> = (1..=300).rev().collect();
        let total = sizes.iter().sum::<u64>() as f64;
        for layout in Layout::ALL {
            for space in [
                SPACE,
                Space {
                    right: 4000.0,
                    ..SPACE
                },
                Space {
                    bottom: 5000.0,
                    ..SPACE
                },
            ] {
                let (found, left, small) = split(layout, space, total, &sizes);
                assert!(left.size() < 0.01 && small.is_none(), "{layout:?} {left:?}");
                for (part, &size) in found.iter().zip(&sizes) {
                    let share = size as f64 / total * space.size();
                    assert!((part.size() - share).abs() < 0.01, "{layout:?} {part:?}");
                    assert!(part.left >= space.left && part.right <= space.right + 0.001);
                    assert!(part.top >= space.top && part.bottom <= space.bottom + 0.001);
                }
            }
        }
    }

    #[test]
    fn rows_go_along_the_longer_side() {
        let sizes = [6, 6, 4, 3, 2, 2, 1];
        let (found, ..) = split(Layout::Rows, SPACE, 24.0, &sizes);
        assert!(
            found
                .iter()
                .all(|part| part.width() >= NARROW * part.height())
        );
        // Three have room in the first row, and the others in the second one.
        let rows: Vec<_> = found.iter().map(|part| part.top.round()).collect();
        assert_eq!(rows, [0.0, 0.0, 0.0, 267.0, 267.0, 267.0, 267.0]);
        assert_eq!(found[1].left, 225.0);
    }

    #[test]
    fn squarified_blocks_are_the_ones_of_the_published_example() {
        // Six units by four, as in the paper.
        let (found, ..) = split(Layout::Squarified, SPACE, 24.0, &[6, 6, 4, 3, 2, 2, 1]);
        let corner =
            |part: Space| [part.left, part.top].map(|at| (at / 100.0 * 100.0).round() / 100.0);
        assert_eq!(corner(found[0]), [0.0, 0.0]);
        assert_eq!(corner(found[1]), [0.0, 2.0]);
        assert_eq!(corner(found[2]), [3.0, 0.0]);
        assert_eq!(corner(found[3]), [4.71, 0.0]);
        assert_eq!(corner(found[4]), [3.0, 2.33]);
        assert!(found.iter().all(|&part| shape(part) < 3.0));
        let average = |layout| {
            let sizes: Vec<u64> = (1..=60).rev().map(|i| i * 10).collect();
            let total = sizes.iter().sum::<u64>() as f64;
            let (found, ..) = split(layout, SPACE, total, &sizes);
            found.iter().map(|&part| shape(part)).sum::<f64>() / 60.0
        };
        assert!(average(Layout::Squarified) < 1.3);
        assert!(average(Layout::Squarified) < average(Layout::Rows));
        assert!(average(Layout::Hilbert) < 2.2 && average(Layout::Moore) < 2.2);
    }

    #[test]
    fn whatever_is_too_small_stays_together() {
        for layout in Layout::ALL {
            let (found, left, small) = split(layout, SPACE, 1_000_000.0, &[500_000, 1, 1]);
            assert_eq!(small, Some(1), "{layout:?}");
            assert!((left.size() - 600.0 * 200.0).abs() < 0.001);
            assert_eq!(found[1], Space::default());
        }
    }

    /// Whether two rectangles share an edge, or a part of one.
    fn touch(a: Space, b: Space) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() < 0.001;
        let over = |a: [f64; 2], b: [f64; 2]| a[1].min(b[1]) - a[0].max(b[0]) > 0.001;
        (near(a.right, b.left) || near(b.right, a.left))
            && over([a.top, a.bottom], [b.top, b.bottom])
            || (near(a.bottom, b.top) || near(b.bottom, a.top))
                && over([a.left, a.right], [b.left, b.right])
    }

    #[test]
    fn a_curve_goes_from_neighbour_to_neighbour() {
        let square = Space {
            right: 512.0,
            bottom: 512.0,
            ..SPACE
        };
        for (layout, closed) in [(Layout::Hilbert, false), (Layout::Moore, true)] {
            for count in [16, 64, 256] {
                let (found, ..) = split(layout, square, f64::from(count), &vec![1; count as usize]);
                assert!(found.iter().all(|&part| shape(part) < 1.001));
                assert!(found.windows(2).all(|pair| touch(pair[0], pair[1])));
                // Only a closed one ends beside its beginning.
                let ends = touch(found[0], found[count as usize - 1]);
                assert_eq!(ends, closed, "{layout:?} {count}");
            }
        }
        // Hilbert's curve begins in one corner and ends in the next one.
        let (found, ..) = split(Layout::Hilbert, square, 16.0, &[1; 16]);
        assert_eq!((found[0].left, found[0].bottom), (0.0, 512.0));
        assert_eq!((found[15].right, found[15].bottom), (512.0, 512.0));
        // In a tall space, both are on the right.
        let tall = Space {
            bottom: 900.0,
            ..square
        };
        let (found, ..) = split(Layout::Hilbert, tall, 4.0, &[1; 4]);
        assert!(found.windows(2).all(|pair| touch(pair[0], pair[1])));
        assert_eq!((found[0].right, found[0].top), (512.0, 0.0));
        assert_eq!((found[3].right, found[3].bottom), (512.0, 900.0));
    }

    /// Every list of this many sizes, in order.
    fn lists(length: usize, sizes: &[u64]) -> Vec<Vec<u64>> {
        if length == 0 {
            return vec![Vec::new()];
        }
        let from = |i: usize| {
            lists(length - 1, &sizes[i..]).into_iter().map(move |rest| {
                let mut list = vec![sizes[i]];
                list.extend(rest);
                list
            })
        };
        (0..sizes.len()).flat_map(from).collect()
    }

    #[test]
    fn the_layouts_differ_even_if_there_are_only_a_few_blocks() {
        let spaces = [
            (702.0, 402.0),
            (1350.0, 760.0),
            (494.0, 180.0),
            (1350.0, 230.0),
        ];
        let spaces = spaces.into_iter().flat_map(|(a, b)| [(a, b), (b, a)]);
        for (right, bottom) in spaces.chain([(610.0, 600.0)]) {
            let space = Space {
                right,
                bottom,
                ..SPACE
            };
            for list in (2..=5).flat_map(|length| lists(length, &[900, 500, 300, 120, 40, 9])) {
                let total = list.iter().sum::<u64>() as f64;
                let [rows, squares, hilbert, moore] =
                    Layout::ALL.map(|layout| split(layout, space, total, &list).0);
                // Two blocks look alike if no edge is a pixel away.
                let alike = |a: &[Space], b: &[Space]| {
                    a.iter().zip(b).all(|(a, b)| {
                        let edges = [
                            a.left - b.left,
                            a.top - b.top,
                            a.right - b.right,
                            a.bottom - b.bottom,
                        ];
                        edges.iter().all(|edge| edge.abs() < 1.0)
                    })
                };
                assert!(!alike(&squares, &hilbert), "{right} {bottom} {list:?}");
                assert!(!alike(&squares, &moore), "{right} {bottom} {list:?}");
                assert!(!alike(&hilbert, &moore), "{right} {bottom} {list:?}");
                assert!(!alike(&hilbert, &rows), "{right} {bottom} {list:?}");
                // Two that share a row are as square as they get.
                assert!(
                    list.len() == 2 || !alike(&rows, &moore),
                    "{right} {bottom} {list:?}"
                );
            }
        }
    }

    #[test]
    fn a_curve_goes_around_a_large_block() {
        let corners = |sizes: &[u64]| {
            let total = sizes.iter().sum::<u64>() as f64;
            let (found, ..) = split(Layout::Hilbert, SPACE, total, sizes);
            let pairs = found.windows(2);
            assert!(
                pairs.clone().all(|pair| touch(pair[0], pair[1])),
                "{found:?}"
            );
            found
        };
        // Up, across, and back down.
        let found = corners(&[45, 30, 15, 10]);
        assert_eq!((found[0].left, found[0].bottom), (0.0, 400.0));
        assert_eq!((found[1].left, found[1].top), (0.0, 0.0));
        assert_eq!((found[2].right, found[2].top), (600.0, 0.0));
        assert_eq!((found[3].right, found[3].bottom), (600.0, 400.0));
        // The last one would be a narrow strip beside a block as large as this.
        let found = corners(&[92, 5, 2, 1]);
        assert_eq!(found[0].width(), 600.0);
        assert!(
            found[1..]
                .iter()
                .all(|part| part.top == 0.0 && shape(*part) < 12.0)
        );
    }
}
