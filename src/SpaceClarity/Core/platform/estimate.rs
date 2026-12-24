//! How small data would get with LZX and with LZNT1. Windows compresses files
//! with both, but only tells afterwards what came of it. This follows the two
//! published formats and counts the bits, without writing any.

/// NTFS gives out a drive in clusters of this size, unless it is very large.
const CLUSTER: usize = 4 << 10;

/// LZX compresses a file in pieces of this size, each on its own.
const PIECE: usize = 32 << 10;
/// LZNT1 does that with each of these.
const CHUNK: usize = 4 << 10;

/// Finds earlier places with the same bytes as the current one.
struct Finder<'a> {
    data: &'a [u8],
    heads: Vec<u16>,
    before: Vec<u16>,
    /// How many places are looked at.
    depth: usize,
}

const NOWHERE: u16 = u16::MAX;
const HASH_BITS: u32 = 13;

impl<'a> Finder<'a> {
    fn new(data: &'a [u8], depth: usize) -> Self {
        Self {
            data,
            heads: vec![NOWHERE; 1 << HASH_BITS],
            before: vec![NOWHERE; data.len()],
            depth,
        }
    }

    fn slot(&self, at: usize) -> Option<usize> {
        let &[a, b, c] = self.data.get(at..at + 3)?.first_chunk()?;
        let value = u32::from_le_bytes([a, b, c, 0]);
        Some((value.wrapping_mul(0x9e37_79b1) >> (32 - HASH_BITS)) as usize)
    }

    /// Remember this place. Every place has to be added, one after the other.
    fn add(&mut self, at: usize) {
        if let Some(slot) = self.slot(at) {
            self.before[at] = std::mem::replace(&mut self.heads[slot], at as u16);
        }
    }

    /// How many bytes are the same as those `distance` before them.
    fn same(&self, at: usize, distance: usize, most: usize) -> usize {
        if distance == 0 || distance > at {
            return 0;
        }
        let most = most.min(self.data.len() - at);
        let (here, there) = (&self.data[at..at + most], &self.data[at - distance..]);
        let mut length = 0;
        for (a, b) in here.as_chunks().0.iter().zip(there.as_chunks().0) {
            let differ = u64::from_le_bytes(*a) ^ u64::from_le_bytes(*b);
            if differ != 0 {
                return length + differ.trailing_zeros() as usize / 8;
            }
            length += 8;
        }
        let rest = here[length..].iter().zip(&there[length..]);
        length + rest.take_while(|(a, b)| a == b).count()
    }

    /// The longest match, and how far back it is. A nearer one wins.
    fn longest(&self, at: usize, most: usize, reach: usize) -> (usize, usize) {
        let mut best = (0, 0);
        let Some(slot) = self.slot(at) else {
            return best;
        };
        let mut place = self.heads[slot];
        for _ in 0..self.depth {
            if place == NOWHERE || at - usize::from(place) > reach {
                break;
            }
            let there = usize::from(place);
            // A longer match has to go on where the best one ended.
            if self.data.get(there + best.0) == self.data.get(at + best.0) {
                let distance = at - there;
                let length = self.same(at, distance, most);
                if length > best.0 {
                    best = (length, distance);
                    if length >= most {
                        break;
                    }
                }
            }
            place = self.before[usize::from(place)];
        }
        best
    }
}

/// The code lengths of a Huffman code for symbols that occur this often.
fn code_lengths(counts: &[u32]) -> Vec<u8> {
    use std::{cmp::Reverse, collections::BinaryHeap};
    let mut lengths = vec![0u8; counts.len()];
    let mut heap: BinaryHeap<_> = counts
        .iter()
        .enumerate()
        .filter(|&(_, &count)| count > 0)
        .map(|(symbol, &count)| Reverse((count, symbol)))
        .collect();
    if heap.len() < 2 {
        if let Some(Reverse((_, symbol))) = heap.pop() {
            lengths[symbol] = 1;
        }
        return lengths;
    }
    // The symbols come first, then the knots that join two others.
    let mut parents = vec![0usize; counts.len()];
    while let (Some(Reverse((a, one))), Some(Reverse((b, two)))) = (heap.pop(), heap.pop()) {
        let knot = parents.len();
        parents.push(knot);
        (parents[one], parents[two]) = (knot, knot);
        if heap.is_empty() {
            break;
        }
        heap.push(Reverse((a + b, knot)));
    }
    // A knot always comes after the two that it joins.
    let mut depths = vec![0u8; parents.len()];
    for knot in (counts.len()..parents.len() - 1).rev() {
        depths[knot] = depths[parents[knot]].saturating_add(1);
    }
    for (symbol, &count) in counts.iter().enumerate() {
        if count > 0 {
            // Both formats have no longer codes than this.
            lengths[symbol] = depths[parents[symbol]].saturating_add(1).min(16);
        }
    }
    lengths
}

fn code_bits(counts: &[u32], lengths: &[u8]) -> usize {
    counts
        .iter()
        .zip(lengths)
        .map(|(&count, &length)| count as usize * usize::from(length))
        .sum()
}

/// The bits that it takes to store code lengths. They are compressed as well:
/// runs get a symbol of their own, and all symbols another small code.
fn table_bits(lengths: &[u8]) -> usize {
    let mut counts = [0u32; 20];
    let mut bits = 20 * 4;
    let mut at = 0;
    while at < lengths.len() {
        let length = lengths[at];
        let run = lengths[at..]
            .iter()
            .take_while(|&&other| other == length)
            .count();
        let (symbol, extra, taken) = match (length, run) {
            (0, 20..) => (18, 5, run.min(51)),
            (0, 4..) => (17, 4, run.min(19)),
            (_, 4..) => {
                counts[usize::from(length)] += 1;
                (19, 1, run.min(5))
            }
            _ => (usize::from(length), 0, 1),
        };
        counts[symbol] += 1;
        bits += extra;
        at += taken;
    }
    bits + code_bits(&counts, &code_lengths(&counts))
}

/// Where a distance belongs, and the number of bits that tell it exactly.
fn position(distance: usize) -> (usize, usize) {
    if distance < 4 {
        return (distance, 0);
    }
    let top = distance.ilog2() as usize;
    (2 * top + (distance >> (top - 1) & 1), top - 1)
}

/// Calls in a program get the same bytes wherever they are, which is how LZX
/// is used for files.
fn translate_calls(data: &mut [u8]) {
    const SIZE: i32 = 12_000_000;
    let mut at = 0;
    while at + 10 < data.len() {
        if data[at] != 0xe8 {
            at += 1;
            continue;
        }
        let place = at as i32;
        if let Some(target) = data[at + 1..].first_chunk_mut::<4>() {
            let offset = i32::from_le_bytes(*target);
            if (-place..SIZE).contains(&offset) {
                let fixed = if offset < SIZE - place {
                    offset + place
                } else {
                    offset - SIZE
                };
                *target = fixed.to_le_bytes();
            }
        }
        at += 5;
    }
}

/// The size of up to 32 KiB after LZX.
fn lzx_piece(data: &[u8]) -> usize {
    const LONGEST: usize = 257;
    // Good enough to take without looking any further.
    const ENOUGH: usize = 64;
    let mut data = data.to_vec();
    translate_calls(&mut data);
    let mut finder = Finder::new(&data, 24);
    let mut symbols = [0u32; 256 + 8 * 32];
    let mut lengths = [0u32; 249];
    let mut low = [0u32; 8];
    // The bits that tell a distance, with its last three stored as they are.
    let mut bits = 0;
    let mut recent = [1usize; 3];
    // What a match is worth. A distance that was used before costs little.
    let look = |finder: &Finder, recent: &[usize; 3], at: usize| {
        let (length, distance) = finder.longest(at, LONGEST, PIECE);
        let mut best = (0, length, distance, None);
        if length > 3 || (length == 3 && distance < 4096) {
            best.0 = length + usize::from(distance < 4096) + usize::from(distance < 256);
        }
        for (index, &distance) in recent.iter().enumerate() {
            let length = finder.same(at, distance, LONGEST);
            if length >= 2 && length + 3 > best.0 {
                best = (length + 3, length, distance, Some(index));
            }
        }
        best
    };
    let mut at = 0;
    let mut found = look(&finder, &recent, 0);
    while at < data.len() {
        finder.add(at);
        let (worth, length, distance, again) = found;
        if worth > 0 && length < ENOUGH && at + 1 < data.len() {
            // One byte later there can be a better match.
            let next = look(&finder, &recent, at + 1);
            if next.0 > worth + 1 {
                symbols[usize::from(data[at])] += 1;
                at += 1;
                found = next;
                continue;
            }
        }
        if worth == 0 {
            symbols[usize::from(data[at])] += 1;
            at += 1;
        } else {
            let formatted = match again {
                Some(index) => {
                    recent.swap(0, index);
                    index
                }
                None => {
                    recent = [distance, recent[0], recent[1]];
                    distance + 2
                }
            };
            let (slot, extra) = position(formatted);
            let header = (length - 2).min(7);
            symbols[256 + 8 * slot + header] += 1;
            if header == 7 {
                lengths[length - 9] += 1;
            }
            bits += extra;
            if extra >= 3 {
                low[formatted & 7] += 1;
            }
            for place in at + 1..at + length {
                finder.add(place);
            }
            at += length;
        }
        if at < data.len() {
            found = look(&finder, &recent, at);
        }
    }
    let main = code_lengths(&symbols);
    let long = code_lengths(&lengths);
    bits += code_bits(&symbols, &main) + code_bits(&lengths, &long);
    bits += table_bits(&main[..256]) + table_bits(&main[256..]) + table_bits(&long);
    // The last three bits of the distances can have a code of their own.
    let plain = 3 * low.iter().sum::<u32>() as usize;
    let coded = 8 * 3 + code_bits(&low, &code_lengths(&low));
    bits = bits + coded.min(plain) - plain;
    // The kind of block and its size come first. Everything is stored in
    // pairs of bytes.
    (bits + 5).div_ceil(16) * 2
}

/// The size of this data after LZX. What doesn't get smaller is stored as it is.
pub(crate) fn lzx(data: &[u8]) -> usize {
    data.chunks(PIECE)
        .map(|piece| lzx_piece(piece).min(piece.len()))
        .sum()
}

/// The size of up to 4 KiB after LZNT1.
fn lznt1_chunk(data: &[u8]) -> usize {
    let mut finder = Finder::new(data, 8);
    let (mut bytes, mut items) = (0, 0usize);
    let mut at = 0;
    while at < data.len() {
        // A pair of bytes has room for a distance and a length. The farther
        // into the chunk, the more of it goes to the distance.
        let distance_bits = at
            .saturating_sub(1)
            .checked_ilog2()
            .map_or(4, |top| (top + 1).max(4));
        let longest = (1 << (16 - distance_bits)) + 2;
        let (length, _) = finder.longest(at, longest, CHUNK);
        let taken = if length >= 3 { length } else { 1 };
        bytes += if length >= 3 { 2 } else { 1 };
        items += 1;
        for place in at..at + taken {
            finder.add(place);
        }
        at += taken;
    }
    // One more bit for each item says which kind it is.
    (2 + bytes + items.div_ceil(8)).min(2 + data.len())
}

/// How much of the drive this data takes up after LZNT1. NTFS compresses 16
/// clusters at a time and can only leave out whole ones. Zeros need none.
pub(crate) fn lznt1(data: &[u8]) -> usize {
    data.chunks(16 * CLUSTER)
        .map(|unit| {
            if unit.iter().all(|&byte| byte == 0) {
                return 0;
            }
            let bytes: usize = unit.chunks(CHUNK).map(lznt1_chunk).sum();
            bytes.div_ceil(CLUSTER).min(unit.len().div_ceil(CLUSTER)) * CLUSTER
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words in no particular order, which compress like text does.
    fn text(bytes: usize) -> Vec<u8> {
        const WORDS: [&str; 16] = [
            "drive ", "folder ", "space ", "windows ", "the ", "of ", "and ", "clear ", "file ",
            "game ", "a ", "is ", "stored ", "less ", "in ", "program ",
        ];
        let mut state = 7u32;
        let mut text = Vec::new();
        while text.len() < bytes {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            text.extend(WORDS[(state >> 16) as usize % WORDS.len()].bytes());
        }
        text.truncate(bytes);
        text
    }

    fn noise(bytes: usize) -> Vec<u8> {
        let mut state = 88_172_645_463_325_252u64;
        (0..bytes)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 32) as u8
            })
            .collect()
    }

    #[test]
    fn estimates_are_close_to_what_other_programs_get() {
        let text = text(256 << 10);
        // wimlib's fast LZX makes 48,546 bytes of this text, and ntfs-3g
        // stores it with LZNT1 in 81,920 bytes on the drive.
        let ratio = lzx(&text) as f64 / 48_546.0;
        assert!((0.95..1.08).contains(&ratio), "{ratio}");
        assert_eq!(lznt1(&text), 81_920);
    }

    #[test]
    fn noise_stays_as_it_is_and_zeros_need_nothing() {
        let noise = noise(100_000);
        assert_eq!(lzx(&noise), noise.len());
        assert_eq!(lznt1(&noise), noise.len().div_ceil(CLUSTER) * CLUSTER);
        assert_eq!(lznt1(&[0; 200_000]), 0);
        assert!(lzx(&[0; 200_000]) < 1000);
        // Only whole clusters count, and an empty file has none.
        assert_eq!(lznt1(&[7; 5000]), CLUSTER);
        assert_eq!((lzx(&[]), lznt1(&[])), (0, 0));
        for bytes in 1..40 {
            assert!(lzx(&noise[..bytes]) <= bytes);
            assert_eq!(lznt1(&noise[..bytes]), CLUSTER);
        }
    }

    #[test]
    fn code_lengths_are_the_best_ones() {
        assert_eq!(code_lengths(&[5, 0, 1, 2, 9]), [2, 0, 3, 3, 1]);
        assert_eq!(code_lengths(&[0, 4, 0]), [0, 1, 0]);
        assert_eq!(code_lengths(&[0; 4]), [0; 4]);
        let counts: Vec<u32> = (0..300).map(|n| n * n % 97).collect();
        let lengths = code_lengths(&counts);
        // A complete code uses up all of the room there is.
        let room: f64 = lengths
            .iter()
            .filter(|&&l| l > 0)
            .map(|&l| 0.5f64.powi(l.into()))
            .sum();
        assert!((room - 1.0).abs() < 1e-9);
    }

    #[test]
    fn distances_have_the_place_and_bits_of_the_format() {
        for (distance, expected) in [
            (0, (0, 0)),
            (3, (3, 0)),
            (4, (4, 1)),
            (6, (5, 1)),
            (8, (6, 2)),
            (12, (7, 2)),
            (32_767, (29, 13)),
        ] {
            assert_eq!(position(distance), expected);
        }
    }
}
