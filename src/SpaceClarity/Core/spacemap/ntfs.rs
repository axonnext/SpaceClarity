//! The map of an NTFS drive, made from the drive's own table of files. Reading
//! it takes seconds where opening every folder takes minutes, but Windows only
//! lets administrators read a drive directly. Nothing is ever written to it.
//!
//! The table is a file of its own. It has a record for every file and folder,
//! with all of its names and the folders they are in. Whatever has no room in
//! a record is in others that refer to it. If anything about the table isn't
//! as expected, the folders are opened one by one instead.
use super::{
    Access, Assembly, BigFile, Entry, Frame, MapEntry, Mapped, Notes, SpaceMap, Watch,
    nature::{self, Nature, nature},
};
use crate::Core::{
    catalog::LeftOut,
    platform,
    threads::{self, Medium},
};
use std::{
    collections::HashMap,
    io,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

/// The record of the drive's root folder.
const ROOT: u32 = 5;
/// The records before this one belong to NTFS, such as the table itself.
const RESERVED: u32 = 16;
/// Each part of a record of this size ends with a check mark.
const SECTOR: usize = 512;
/// How much of the table is read at once, and how many of these parts are
/// read before they are put together.
const CHUNK: u64 = 1 << 20;
const AHEAD: usize = 64;
/// Folders whose names are read twice are looked at in groups of this size.
const FOLDERS: usize = 128;
/// How many folders are compared with what Windows lists in them.
const SAMPLES: usize = 24;

// The parts of a record that the map needs, in the order they come in.
const STANDARD: u32 = 0x10;
const LIST: u32 = 0x20;
const NAME: u32 = 0x30;
const DATA: u32 = 0x80;
const REPARSE: u32 = 0xC0;

/// A drive that can be read directly.
trait Drive: Sync {
    fn read(&self, at: u64, buffer: &mut [u8]) -> io::Result<()>;
}

/// The sizes of a record and of the drive's clusters, the cluster that the
/// table begins with, and how much of the table is in use.
#[derive(Clone, Copy, Debug)]
struct Shape {
    record: usize,
    cluster: u64,
    start: u64,
    length: u64,
}

impl Shape {
    fn sound(&self) -> bool {
        (SECTOR..=1 << 16).contains(&self.record)
            && self.record.is_power_of_two()
            && (SECTOR as u64..=1 << 21).contains(&self.cluster)
            && self.cluster.is_power_of_two()
            && self.start > 0
            && self.length >= self.record as u64 * u64::from(RESERVED)
            && self.length / (self.record as u64) < u64::from(u32::MAX)
    }
}

// A damaged table can hold any number, so no position is taken for granted.
fn part<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at.checked_add(N)?)?.try_into().ok()
}
fn short(bytes: &[u8], at: usize) -> Option<u16> {
    part(bytes, at).map(u16::from_le_bytes)
}
fn long(bytes: &[u8], at: usize) -> Option<u32> {
    part(bytes, at).map(u32::from_le_bytes)
}
fn wide(bytes: &[u8], at: usize) -> Option<u64> {
    part(bytes, at).map(u64::from_le_bytes)
}

/// The number of a record, and how often it had been used before.
fn reference(value: u64) -> Option<(u32, u16)> {
    let number = u32::try_from(value & 0xFFFF_FFFF_FFFF).ok()?;
    Some((number, (value >> 48) as u16))
}

/// Put back the last two bytes of each part. They are kept elsewhere in the
/// record, and the check marks in their place show if it was only half written.
fn restore(record: &mut [u8]) -> Option<()> {
    let (list, count) = (short(record, 4)? as usize, short(record, 6)? as usize);
    if count.checked_sub(1)? * SECTOR != record.len() || list + 2 * count > SECTOR - 2 {
        return None;
    }
    let mark: [u8; 2] = part(record, list)?;
    for number in 1..count {
        let end = number * SECTOR - 2;
        if part(record, end)? != mark {
            return None;
        }
        let bytes: [u8; 2] = part(record, list + 2 * number)?;
        record[end..end + 2].copy_from_slice(&bytes);
    }
    Some(())
}

/// Go through the parts of a record that the map may need. `None` if they
/// don't fit together.
fn attributes(record: &[u8], mut each: impl FnMut(u32, &[u8]) -> Option<()>) -> Option<()> {
    let mut at = short(record, 20)? as usize;
    loop {
        // The parts are in order, and the end has the highest number.
        let kind = long(record, at)?;
        if kind > REPARSE {
            return Some(());
        }
        let length = long(record, at + 4)? as usize;
        let bytes = record.get(at..at.checked_add(length)?)?;
        if length < 24 {
            return None;
        }
        each(kind, bytes)?;
        at += length;
    }
}

/// The contents of an attribute that is kept in the record itself.
fn value(attribute: &[u8]) -> Option<&[u8]> {
    if attribute.get(8) != Some(&0) {
        return None;
    }
    let (length, start) = (
        long(attribute, 16)? as usize,
        short(attribute, 20)? as usize,
    );
    attribute.get(start..start.checked_add(length)?)
}

/// Where the contents of an attribute are on the drive: the first of its
/// clusters that this describes, and the place and number of the clusters.
fn runs(attribute: &[u8]) -> Option<(u64, Vec<(u64, u64)>)> {
    if attribute.get(8) != Some(&1) {
        return None;
    }
    let mut at = short(attribute, 32)? as usize;
    let mut place = 0i64;
    let mut found = Vec::new();
    loop {
        let sizes = *attribute.get(at)?;
        if sizes == 0 {
            return Some((wide(attribute, 16)?, found));
        }
        at += 1;
        let mut number = |size: u8| -> Option<i64> {
            let size = usize::from(size);
            let bytes = attribute
                .get(at..at + size)
                .filter(|_| (1..=8).contains(&size))?;
            at += size;
            // The highest bit of the last byte is the sign.
            let fill = if bytes[size - 1] & 0x80 == 0 { 0 } else { 0xFF };
            let mut whole = [fill; 8];
            whole[..size].copy_from_slice(bytes);
            Some(i64::from_le_bytes(whole))
        };
        let count = u64::try_from(number(sizes & 15)?)
            .ok()
            .filter(|&count| count > 0)?;
        place = place.checked_add(number(sizes >> 4)?)?;
        found.push((u64::try_from(place).ok()?, count));
    }
}

/// The parts of the table on the drive, each with its place and size in bytes.
struct Extents(Vec<(u64, u64)>);

impl Extents {
    /// Read from the table as if it were in one piece.
    fn read(&self, drive: &impl Drive, at: u64, buffer: &mut [u8]) -> io::Result<()> {
        let (mut start, mut done) = (0u64, 0usize);
        for &(place, length) in &self.0 {
            let from = at + done as u64;
            if (start..start + length).contains(&from) {
                let inside = from - start;
                let count = (length - inside).min((buffer.len() - done) as u64) as usize;
                drive.read(place + inside, &mut buffer[done..done + count])?;
                done += count;
                if done == buffer.len() {
                    return Ok(());
                }
            }
            start += length;
        }
        Err(io::ErrorKind::UnexpectedEof.into())
    }

    fn length(&self) -> u64 {
        self.0.iter().map(|&(_, length)| length).sum()
    }

    fn add(&mut self, shape: &Shape, clusters: Vec<(u64, u64)>) -> Option<()> {
        for (place, count) in clusters {
            let length = count.checked_mul(shape.cluster)?;
            let place = place.checked_mul(shape.cluster)?;
            // Neither the piece nor the whole can be larger than any drive.
            place.checked_add(length)?;
            self.length().checked_add(length)?;
            self.0.push((place, length));
        }
        Some(())
    }

    /// The table's first record describes the table. If it is in very many
    /// pieces, that record only has a list of others with the rest.
    fn find(drive: &impl Drive, shape: &Shape) -> Option<Self> {
        let mut found = Self(Vec::new());
        let mut record = vec![0; shape.record];
        let place = shape.start.checked_mul(shape.cluster)?;
        drive.read(place, &mut record).ok()?;
        let mut list = None;
        look(&mut record, 0, |kind, bytes| {
            match kind {
                LIST => list = Some(bytes.to_vec()),
                DATA if bytes[9] == 0 && found.0.is_empty() => {
                    let (first, clusters) = runs(bytes)?;
                    if first != 0 {
                        return None;
                    }
                    found.add(shape, clusters)?;
                }
                _ => (),
            }
            Some(())
        })?;
        if found.0.first()?.0 != place {
            return None;
        }
        if let Some(list) = list.filter(|_| found.length() < shape.length) {
            let list = match value(&list) {
                Some(list) => list.to_vec(),
                None => {
                    let size = usize::try_from(wide(&list, 48)?).ok()?;
                    let mut parts = Self(Vec::new());
                    parts.add(shape, runs(&list)?.1)?;
                    // Windows reads whole clusters, and the list is small.
                    let whole = usize::try_from(parts.length()).ok()?;
                    if size > whole || whole > 1 << 22 {
                        return None;
                    }
                    let mut bytes = vec![0; whole];
                    parts.read(drive, 0, &mut bytes).ok()?;
                    bytes.truncate(size);
                    bytes
                }
            };
            found.follow(drive, shape, &list)?;
        }
        (found.length() >= shape.length).then_some(found)
    }

    /// Add the parts that other records describe. They come in order, and
    /// each of those records is in a part that is known by then.
    fn follow(&mut self, drive: &impl Drive, shape: &Shape, mut list: &[u8]) -> Option<()> {
        while let Some(kind) = long(list, 0) {
            let length = short(list, 4)? as usize;
            let (first, target) = (wide(list, 8)?, reference(wide(list, 16)?)?.0);
            let unnamed = *list.get(6)? == 0;
            list = list.get(length..).filter(|_| length >= 24)?;
            if kind != DATA || !unnamed || first == 0 {
                continue;
            }
            if first.checked_mul(shape.cluster)? != self.length() {
                return None;
            }
            let mut record = vec![0; shape.record];
            let place = u64::from(target) * shape.record as u64;
            self.read(drive, place, &mut record).ok()?;
            let mut clusters = None;
            look(&mut record, target, |kind, bytes| {
                if kind == DATA && bytes[9] == 0 {
                    clusters = runs(bytes).filter(|&(start, _)| start == first);
                }
                Some(())
            })?;
            self.add(shape, clusters?.1)?;
        }
        Some(())
    }
}

/// Go through a record that is in use. `None` if it is damaged, or if it isn't
/// the record that should be in this place.
fn look(record: &mut [u8], number: u32, each: impl FnMut(u32, &[u8]) -> Option<()>) -> Option<()> {
    if !record.starts_with(b"FILE") {
        return None;
    }
    restore(record)?;
    // Records have their own number since Windows XP.
    if short(record, 4)? >= 48 && long(record, 44)? != number {
        return None;
    }
    attributes(record, each)
}

/// What the table says about a file or folder.
#[derive(Clone, Copy, Debug, Default)]
struct Record {
    bytes: u64,
    attributes: u32,
    changed: u32,
    /// How often this place in the table was used before.
    turn: u16,
    used: bool,
    seen: bool,
}

impl Record {
    fn folder(&self) -> bool {
        self.used && self.attributes & nature::DIRECTORY != 0
    }
}

/// A name in a folder. A file can have several, in the same or other folders.
#[derive(Clone, Copy, Debug)]
struct Link {
    folder: u32,
    record: u32,
    /// The position of the name among all of them.
    name: u32,
    /// The turn of the folder that this is meant for.
    turn: u16,
    length: u8,
}

/// Something that belongs to another record.
enum More {
    Bytes(u64),
    Tag(u32),
    Name(Link),
}

/// What one part of the table says.
#[derive(Default)]
struct Batch {
    records: Vec<Record>,
    tags: Vec<(u32, u32)>,
    names: Vec<u16>,
    links: Vec<Link>,
    more: Vec<(u32, u16, More)>,
}

impl Batch {
    /// `None` if a record in use can't be read.
    fn parse(chunk: &mut [u8], size: usize, first: u32) -> Option<Self> {
        let mut batch = Self::default();
        batch.records.reserve_exact(chunk.len() / size);
        for (number, record) in (first..).zip(chunk.chunks_exact_mut(size)) {
            // Windows marks a record like this when it finds it damaged.
            if record.starts_with(b"BAAD") {
                return None;
            }
            // The rest of the table has no records yet, or some that are free.
            let used = record.starts_with(b"FILE") && short(record, 22)? & 1 != 0;
            let entry = if used {
                batch.add(record, number)?
            } else {
                Record::default()
            };
            batch.records.push(entry);
        }
        Some(batch)
    }

    fn add(&mut self, record: &mut [u8], number: u32) -> Option<Record> {
        let mut found = Record {
            turn: short(record, 16)?,
            used: true,
            ..Default::default()
        };
        let folder = short(record, 22)? & 2 != 0;
        let base = wide(record, 32)?;
        // A record with a base only has more about that one.
        let other = if base == 0 {
            None
        } else {
            Some(reference(base)?)
        };
        let mut tag = None;
        look(record, number, |kind, bytes| {
            match kind {
                STANDARD => {
                    let value = value(bytes)?;
                    found.attributes = long(value, 32)?;
                    // Ten million steps in a second, since 1601.
                    found.changed = (wide(value, 8)? / (86_400 * 10_000_000)) as u32;
                }
                NAME => {
                    let value = value(bytes)?;
                    let (folder, turn) = reference(wide(value, 0)?)?;
                    let (length, space) = (*value.get(64)?, *value.get(65)?);
                    let name = value.get(66..66 + 2 * usize::from(length))?;
                    // Short names for old programs belong to a long one.
                    if space != 2 {
                        let link = Link {
                            folder,
                            record: other.map_or(number, |(base, _)| base),
                            name: u32::try_from(self.names.len()).ok()?,
                            turn,
                            length,
                        };
                        let units = name.as_chunks().0.iter();
                        self.names
                            .extend(units.map(|&unit| u16::from_le_bytes(unit)));
                        match other {
                            None => self.links.push(link),
                            Some((base, turn)) => self.more.push((base, turn, More::Name(link))),
                        }
                    }
                }
                // Other contents of a file have a name of their own.
                DATA if bytes[9] == 0 => {
                    let size = if bytes[8] == 0 {
                        u64::from(long(bytes, 16)?)
                    } else if wide(bytes, 16)? == 0 {
                        wide(bytes, 48)?
                    } else {
                        return Some(());
                    };
                    match other {
                        None => found.bytes = size,
                        Some((base, turn)) => self.more.push((base, turn, More::Bytes(size))),
                    }
                }
                REPARSE => tag = value(bytes).and_then(|value| long(value, 0)),
                _ => (),
            }
            Some(())
        })?;
        if folder {
            found.attributes |= nature::DIRECTORY;
        }
        if let Some(tag) = tag {
            match other {
                None => self.tags.push((number, tag)),
                Some((base, turn)) => self.more.push((base, turn, More::Tag(tag))),
            }
        }
        // It has no name and no place of its own.
        found.used = other.is_none();
        Some(found)
    }
}

/// The whole table, as far as the map needs it.
#[derive(Default)]
struct Table {
    records: Vec<Record>,
    tags: Vec<(u32, u32)>,
    names: Vec<u16>,
    /// In the order of the folders they are in.
    links: Vec<Link>,
}

/// A folder of the map.
struct Visit {
    record: u32,
    level: usize,
    path: String,
    /// Its name or that of a folder above can't be represented, so it is
    /// counted with the folder above.
    grouped: bool,
}

impl Table {
    fn read(
        drive: &impl Drive,
        shape: &Shape,
        medium: Medium,
        cancel: &AtomicBool,
        watch: &Watch,
    ) -> Option<Self> {
        let extents = Extents::find(drive, shape)?;
        let mut table = Self::default();
        let mut more = Vec::new();
        let size = shape.record as u64;
        table.records.reserve_exact((shape.length / size) as usize);
        let count = shape.length.div_ceil(CHUNK);
        // One part more, for what comes after reading.
        watch.begin(count + 1);
        let load = |number: u64| -> Option<Batch> {
            let start = number * CHUNK;
            let length = (shape.length - start).min(CHUNK) / size * size;
            // A record can be in the middle of being written.
            for wait in [0, 5, 40] {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(wait));
                let mut chunk = vec![0; length as usize];
                extents.read(drive, start, &mut chunk).ok()?;
                let batch = Batch::parse(&mut chunk, shape.record, (start / size) as u32);
                if batch.is_some() {
                    watch.add(1);
                    return batch;
                }
            }
            None
        };
        let mut next = 0;
        while next < count {
            let some = (count - next).min(AHEAD as u64) as usize;
            for batch in threads::map_lanes(
                vec![medium],
                some,
                |_| 0,
                |number| load(next + number as u64),
            ) {
                table.take(batch?, &mut more)?;
            }
            next += some as u64;
        }
        table.complete(more);
        Some(table)
    }

    fn take(&mut self, batch: Batch, more: &mut Vec<(u32, u16, More)>) -> Option<()> {
        let first = u32::try_from(self.names.len()).ok()?;
        u32::try_from(self.names.len() + batch.names.len()).ok()?;
        let moved = |link: Link| Link {
            name: link.name + first,
            ..link
        };
        self.records.extend(batch.records);
        self.tags.extend(batch.tags);
        self.names.extend(batch.names);
        self.links.extend(batch.links.into_iter().map(moved));
        more.extend(batch.more.into_iter().map(|(base, turn, what)| {
            let what = match what {
                More::Name(link) => More::Name(moved(link)),
                other => other,
            };
            (base, turn, what)
        }));
        Some(())
    }

    /// Give every record what others have about it, and put the names in order.
    fn complete(&mut self, more: Vec<(u32, u16, More)>) {
        for (base, turn, what) in more {
            let Some(record) = self.records.get_mut(base as usize) else {
                continue;
            };
            if !record.used || record.turn != turn {
                continue;
            }
            match what {
                More::Bytes(bytes) => record.bytes = bytes,
                More::Tag(tag) => self.tags.push((base, tag)),
                More::Name(link) => self.links.push(link),
            }
        }
        self.tags.sort_unstable();
        let records = &self.records;
        self.links.retain(|link| {
            let folder = records
                .get(link.folder as usize)
                .filter(|folder| folder.folder());
            link.record >= RESERVED
                && records[link.record as usize].used
                // A folder that was removed can have left its place to another.
                && folder.is_some_and(|folder| link.turn == 0 || link.turn == folder.turn)
        });
        threads::sort(&mut self.links, |a, b| {
            (a.folder, a.name).cmp(&(b.folder, b.name))
        });
    }

    /// The names in a folder.
    fn inside(&self, folder: u32) -> &[Link] {
        let start = self.links.partition_point(|link| link.folder < folder);
        let count = self.links[start..].partition_point(|link| link.folder == folder);
        &self.links[start..start + count]
    }

    /// A name, and whether it could be represented as it is.
    fn name(&self, link: &Link) -> (String, bool) {
        const NEVER: [char; 3] = ['\\', '/', '\0'];
        let units = &self.names[link.name as usize..][..usize::from(link.length)];
        match String::from_utf16(units) {
            Ok(name) if !name.is_empty() && !name.contains(NEVER) => (name, true),
            _ => (
                String::from_utf16_lossy(units).replace(NEVER, "\u{fffd}"),
                false,
            ),
        }
    }

    fn nature(&self, number: u32) -> Nature {
        let mut attributes = self.records[number as usize].attributes;
        let mut tag = 0;
        if attributes & nature::REPARSE_POINT != 0 {
            let place = self.tags.partition_point(|&(other, _)| other < number);
            tag = self
                .tags
                .get(place)
                .filter(|&&(other, _)| other == number)
                .map_or(0, |&(_, tag)| tag);
            if tag == nature::PACKED {
                attributes &= !nature::REPARSE_POINT;
            }
        }
        nature(attributes, tag)
    }

    /// Every folder that can be reached from the root, each one before what is
    /// inside it and in the order of their names.
    fn walk(&mut self, root: &str, cancel: &AtomicBool, without: &LeftOut) -> Option<Vec<Visit>> {
        let mut visits = Vec::new();
        let mut waiting = vec![Visit {
            record: ROOT,
            level: 0,
            path: root.to_owned(),
            grouped: false,
        }];
        if !self.records.get(ROOT as usize)?.folder() {
            return None;
        }
        while let Some(visit) = waiting.pop() {
            // A folder has one place. Never go in circles in a damaged table.
            if std::mem::replace(&mut self.records[visit.record as usize].seen, true) {
                continue;
            }
            if visits.len().is_multiple_of(1024) && cancel.load(Ordering::Relaxed) {
                return None;
            }
            let mut folders: Vec<_> = self
                .inside(visit.record)
                .iter()
                .filter(|link| self.records[link.record as usize].folder())
                .filter(|link| self.nature(link.record) == Nature::Folder)
                .map(|link| {
                    let (name, whole) = self.name(link);
                    let key = name.to_uppercase();
                    let visit = Visit {
                        record: link.record,
                        level: visit.level + 1,
                        path: join(&visit.path, &name),
                        grouped: visit.grouped || !whole,
                    };
                    (key, visit)
                })
                .filter(|(_, visit)| !without.is(Path::new(&visit.path)))
                .collect();
            folders.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.path.cmp(&a.1.path)));
            waiting.extend(folders.into_iter().map(|(_, visit)| visit));
            visits.push(visit);
        }
        Some(visits)
    }

    /// The same as opening a folder and listing what is in it.
    fn list(&self, visit: &Visit, without: &LeftOut) -> Mapped {
        let mut found = Mapped::default();
        if visit.grouped {
            found.group(Path::new(&visit.path));
        } else {
            found.path = Some(visit.path.clone());
        }
        for link in self.inside(visit.record) {
            let record = &self.records[link.record as usize];
            let nature = self.nature(link.record);
            if nature == Nature::Folder && without.folders().is_empty() {
                continue;
            }
            let (name, whole) = self.name(link);
            let path = join(&visit.path, &name);
            if nature == Nature::Folder {
                if without.is(Path::new(&path)) {
                    found.excluded(Path::new(&path));
                }
                continue;
            }
            match nature {
                Nature::Link => found.link(Path::new(&path)),
                Nature::Gap(gap) => found.unavailable(Path::new(&path), gap),
                _ => {
                    if nature == Nature::Metadata {
                        found.metadata(Path::new(&path));
                    }
                    found.bytes = found.bytes.saturating_add(record.bytes);
                    found.files += 1;
                    if whole && !visit.grouped {
                        found.largest.push(BigFile {
                            path,
                            bytes: record.bytes,
                            changed: record.changed,
                        });
                    } else {
                        // The file remains part of the measured totals.
                        found.truncate();
                    }
                }
            }
        }
        found
    }

    /// Compare some folders with what Windows lists in them. Files come and go
    /// while a drive is in use, but only a few of them in so short a time.
    fn agrees(&self, visits: &[Visit], list: impl Fn(&str) -> Option<Listed>) -> bool {
        let (mut seen, mut other, mut sizes) = (0usize, 0usize, 0usize);
        let step = visits.len().div_ceil(SAMPLES).max(1);
        for visit in visits.iter().step_by(step).filter(|visit| !visit.grouped) {
            let Some(listed) = list(&visit.path) else {
                // Windows keeps some folders from administrators too.
                if visit.record == ROOT {
                    return false;
                }
                continue;
            };
            let mut known: HashMap<_, _> = self
                .inside(visit.record)
                .iter()
                .map(|link| (self.name(link).0, link.record))
                .collect();
            for (name, bytes) in listed {
                seen += 1;
                match known.remove(&name) {
                    None => other += 1,
                    Some(record) => {
                        let size = self.records[record as usize].bytes;
                        sizes += usize::from(bytes.is_some_and(|bytes| bytes != size));
                    }
                }
            }
            other += known.len();
        }
        other <= 4 + seen / 40 && sizes <= 4 + seen / 20
    }
}

/// The names in a folder, with the sizes of the files among them.
type Listed = Vec<(String, Option<u64>)>;

fn listed(path: &str) -> Option<Listed> {
    let mut frame = Frame::open_mode(Path::new(path), None, Access::MapList).ok()?;
    let mut found = Vec::new();
    while let Some(entry) = frame.next_map().ok()? {
        let (path, bytes) = match entry {
            MapEntry::Normal(Entry::File(path, bytes, ..)) | MapEntry::Metadata(path, bytes, _) => {
                (path, Some(bytes))
            }
            MapEntry::Normal(Entry::Directory(path, _))
            | MapEntry::Reference(path)
            | MapEntry::Unavailable(path, _) => (path, None),
            _ => continue,
        };
        found.push((path.file_name()?.to_str()?.to_owned(), bytes));
    }
    Some(found)
}

fn join(folder: &str, name: &str) -> String {
    let mut path = String::with_capacity(folder.len() + 1 + name.len());
    path.push_str(folder);
    if !folder.ends_with('\\') {
        path.push('\\');
    }
    path.push_str(name);
    path
}

fn map(
    drive: &impl Drive,
    shape: &Shape,
    medium: Medium,
    root: &str,
    list: impl Fn(&str) -> Option<Listed>,
    (cancel, watch): (&AtomicBool, &Watch),
    without: &LeftOut,
) -> Option<(SpaceMap, Notes)> {
    let mut table = Table::read(drive, shape, medium, cancel, watch)?;
    let visits = table.walk(root, cancel, without)?;
    if !table.agrees(&visits, list) {
        return None;
    }
    let mut whole = Assembly {
        whole_drive: true,
        ..Default::default()
    };
    whole.map.folders.reserve_exact(visits.len());
    whole
        .map
        .largest
        .reserve_exact(table.links.len().saturating_sub(visits.len()));
    let mut places = visits.iter();
    threads::batches(
        &visits,
        FOLDERS,
        |visits| {
            visits
                .iter()
                .map(|visit| table.list(visit, without))
                .collect::<Vec<_>>()
        },
        |found| {
            if cancel.load(Ordering::Relaxed) {
                return Err(());
            }
            // The results come first here: `zip` asks its first side for one
            // more, and a place that is taken out then would be lost.
            for (folder, visit) in found.into_iter().zip(places.by_ref()) {
                while whole.rows.len() > visit.level {
                    whole.leave();
                }
                whole.enter(folder);
            }
            Ok(())
        },
    )
    .ok()?;
    while !whole.rows.is_empty() {
        whole.leave();
    }
    watch.finish();
    Some((whole.map, whole.notes))
}

/// Make the map from the table. `None` if this window isn't an administrator's,
/// if the drive isn't an NTFS one, or if there is any doubt about the table.
pub(super) fn read(
    root: &Path,
    cancel: &AtomicBool,
    watch: &Watch,
    without: &LeftOut,
) -> Option<(SpaceMap, Notes)> {
    let text = root.to_str()?;
    if !platform::elevation().unwrap_or(false) {
        return None;
    }
    let (drive, shape) = open(super::drive_root(text)?)?;
    map(
        &drive,
        &shape,
        Medium::of(root),
        text,
        listed,
        (cancel, watch),
        without,
    )
}

#[cfg(not(windows))]
struct Volume;
#[cfg(not(windows))]
impl Drive for Volume {
    fn read(&self, _: u64, _: &mut [u8]) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
#[cfg(not(windows))]
fn open(_: u8) -> Option<(Volume, Shape)> {
    None
}

#[cfg(windows)]
use volume::open;

#[cfg(windows)]
mod volume {
    use super::{Drive, Shape};
    use std::{
        fs::{File, OpenOptions},
        io,
        os::windows::{
            fs::{FileExt, OpenOptionsExt},
            io::AsRawHandle,
        },
        ptr::{null, null_mut},
        sync::{Mutex, PoisonError},
    };
    use windows_sys::Win32::{
        Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE},
        System::{
            IO::DeviceIoControl,
            Ioctl::{FSCTL_GET_NTFS_VOLUME_DATA, NTFS_VOLUME_DATA_BUFFER},
        },
    };

    /// The largest sector there is, which reads have to begin and end with.
    const BLOCK: usize = 4096;

    pub(super) struct Volume {
        path: String,
        /// A handle does one thing at a time, so each thread has its own.
        idle: Mutex<Vec<File>>,
    }

    fn handle(path: &str) -> io::Result<File> {
        OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .open(path)
    }

    pub(super) fn open(letter: u8) -> Option<(Volume, Shape)> {
        let path = format!(r"\\.\{}:", char::from(letter));
        let file = handle(&path).ok()?;
        let mut data = NTFS_VOLUME_DATA_BUFFER::default();
        let mut returned = 0;
        // SAFETY: the handle is open for this synchronous call, and the output
        // has the size stated. Other file systems refuse the request.
        let ok = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_GET_NTFS_VOLUME_DATA,
                null(),
                0,
                (&mut data as *mut NTFS_VOLUME_DATA_BUFFER).cast(),
                size_of::<NTFS_VOLUME_DATA_BUFFER>() as u32,
                &mut returned,
                null_mut(),
            )
        };
        if ok == 0 || (returned as usize) < size_of::<NTFS_VOLUME_DATA_BUFFER>() {
            return None;
        }
        let shape = Shape {
            record: data.BytesPerFileRecordSegment as usize,
            cluster: u64::from(data.BytesPerCluster),
            start: u64::try_from(data.MftStartLcn).ok()?,
            length: u64::try_from(data.MftValidDataLength).ok()?,
        };
        let volume = Volume {
            path,
            idle: Mutex::new(vec![file]),
        };
        shape.sound().then_some((volume, shape))
    }

    impl Drive for Volume {
        fn read(&self, at: u64, buffer: &mut [u8]) -> io::Result<()> {
            // Windows only reads whole sectors, into memory that is aligned.
            let before = (at % BLOCK as u64) as usize;
            let length = (before + buffer.len()).next_multiple_of(BLOCK);
            let mut room = vec![0u8; length + BLOCK];
            let start = room.as_ptr().align_offset(BLOCK);
            let block = room
                .get_mut(start..start.saturating_add(length))
                .ok_or(io::ErrorKind::OutOfMemory)?;
            let lock = || self.idle.lock().unwrap_or_else(PoisonError::into_inner);
            let idle = lock().pop();
            let file = idle.map_or_else(|| handle(&self.path), Ok)?;
            let from = at - before as u64;
            let mut done = 0;
            while done < length {
                match file.seek_read(&mut block[done..], from + done as u64) {
                    // The drive can end with a part of a block.
                    Ok(0) if done >= before + buffer.len() => break,
                    Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                    Ok(count) => done += count,
                    Err(e) => return Err(e),
                }
            }
            lock().push(file);
            buffer.copy_from_slice(&block[before..before + buffer.len()]);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core::spacemap::Gap;

    struct Image(Vec<u8>);
    impl Drive for Image {
        fn read(&self, at: u64, buffer: &mut [u8]) -> io::Result<()> {
            let at = at as usize;
            let bytes = self.0.get(at..at + buffer.len());
            buffer.copy_from_slice(bytes.ok_or(io::ErrorKind::UnexpectedEof)?);
            Ok(())
        }
    }

    const SIZE: usize = 1024;
    const CLUSTER: usize = 4096;
    const USED: u16 = 1;
    const DIRECTORY: u16 = 3;

    fn put(bytes: &mut [u8], at: usize, value: &[u8]) {
        bytes[at..at + value.len()].copy_from_slice(value);
    }

    /// A record as NTFS keeps it on the drive. Its turn is its number.
    fn record(number: u32, flags: u16, base: u64, parts: &[Vec<u8>]) -> Vec<u8> {
        let mut bytes = vec![0; SIZE];
        put(&mut bytes, 0, b"FILE");
        put(&mut bytes, 4, &48u16.to_le_bytes());
        put(&mut bytes, 6, &3u16.to_le_bytes());
        put(&mut bytes, 16, &(number as u16).to_le_bytes());
        put(&mut bytes, 20, &56u16.to_le_bytes());
        put(&mut bytes, 22, &flags.to_le_bytes());
        put(&mut bytes, 32, &base.to_le_bytes());
        put(&mut bytes, 44, &number.to_le_bytes());
        let mut at = 56;
        for part in parts {
            put(&mut bytes, at, part);
            at += part.len();
        }
        put(&mut bytes, at, &u32::MAX.to_le_bytes());
        protect(&mut bytes);
        bytes
    }

    fn protect(bytes: &mut [u8]) {
        put(bytes, 48, b"ok");
        for sector in 1..=2 {
            let end = sector * SECTOR - 2;
            let kept = [bytes[end], bytes[end + 1]];
            put(bytes, 48 + 2 * sector, &kept);
            put(bytes, end, b"ok");
        }
    }

    fn resident(kind: u32, name: &str, value: &[u8]) -> Vec<u8> {
        let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let start = (24 + name.len()).next_multiple_of(8);
        let mut bytes = vec![0; (start + value.len()).next_multiple_of(8)];
        let length = bytes.len() as u32;
        put(&mut bytes, 0, &kind.to_le_bytes());
        put(&mut bytes, 4, &length.to_le_bytes());
        bytes[9] = (name.len() / 2) as u8;
        put(&mut bytes, 10, &24u16.to_le_bytes());
        put(&mut bytes, 16, &(value.len() as u32).to_le_bytes());
        put(&mut bytes, 20, &(start as u16).to_le_bytes());
        put(&mut bytes, 24, &name);
        put(&mut bytes, start, value);
        bytes
    }

    fn elsewhere(kind: u32, first: u64, size: u64, runs: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0; (64 + runs.len()).next_multiple_of(8)];
        let length = bytes.len() as u32;
        put(&mut bytes, 0, &kind.to_le_bytes());
        put(&mut bytes, 4, &length.to_le_bytes());
        bytes[8] = 1;
        put(&mut bytes, 16, &first.to_le_bytes());
        put(&mut bytes, 32, &64u16.to_le_bytes());
        put(&mut bytes, 48, &size.to_le_bytes());
        put(&mut bytes, 64, runs);
        bytes
    }

    /// The last moment of the year 2000 in Windows' time.
    const TIME: u64 = 146_097 * 864_000_000_000 - 1;

    fn standard(attributes: u32) -> Vec<u8> {
        let mut value = vec![0; 48];
        put(&mut value, 8, &TIME.to_le_bytes());
        put(&mut value, 32, &attributes.to_le_bytes());
        resident(STANDARD, "", &value)
    }

    fn to(number: u32) -> u64 {
        u64::from(number) | u64::from(number as u16) << 48
    }

    fn named(folder: u32, name: &str) -> Vec<u8> {
        spelled(folder, &name.encode_utf16().collect::<Vec<_>>(), 1)
    }

    fn spelled(folder: u32, name: &[u16], space: u8) -> Vec<u8> {
        let mut value = vec![0; 66];
        put(&mut value, 0, &to(folder).to_le_bytes());
        value[64] = name.len() as u8;
        value[65] = space;
        value.extend(name.iter().flat_map(|unit| unit.to_le_bytes()));
        resident(NAME, "", &value)
    }

    fn data(size: u64) -> Vec<u8> {
        elsewhere(DATA, 0, size, &[0])
    }

    fn tag(tag: u32) -> Vec<u8> {
        resident(REPARSE, "", &[&tag.to_le_bytes()[..], &[0; 8]].concat())
    }

    /// Lay the records out on a drive, with the table in these pieces: the
    /// first cluster of each and the number of clusters.
    fn drive(mut records: Vec<Vec<u8>>, pieces: &[(usize, usize)]) -> (Image, Shape) {
        let mut runs = Vec::new();
        let mut before = 0i32;
        for &(place, count) in pieces {
            runs.extend([0x41, count as u8]);
            runs.extend((place as i32 - before).to_le_bytes());
            before = place as i32;
        }
        runs.push(0);
        let length = (records.len() * SIZE) as u64;
        records[0] = record(0, USED, 0, &[elsewhere(DATA, 0, length, &runs)]);
        lay(records, pieces)
    }

    fn lay(records: Vec<Vec<u8>>, pieces: &[(usize, usize)]) -> (Image, Shape) {
        let end = pieces
            .iter()
            .map(|&(place, count)| place + count)
            .max()
            .unwrap();
        let mut image = vec![0xEE; end * CLUSTER];
        let length = (records.len() * SIZE) as u64;
        let mut table = records.concat().into_iter();
        for &(place, count) in pieces {
            for byte in &mut image[place * CLUSTER..(place + count) * CLUSTER] {
                *byte = table.next().unwrap_or(0);
            }
        }
        assert!(table.next().is_none());
        let shape = Shape {
            record: SIZE,
            cluster: CLUSTER as u64,
            start: pieces[0].0 as u64,
            length,
        };
        assert!(shape.sound());
        (Image(image), shape)
    }

    fn empty() -> Vec<Vec<u8>> {
        // The root folder is in itself, and the first records belong to NTFS.
        let own = |number| {
            let folder = matches!(number, ROOT | 11);
            let flags = if folder { DIRECTORY } else { USED };
            let name = if number == ROOT { "." } else { "$Own" };
            record(
                number,
                flags,
                0,
                &[standard(6), named(ROOT, name), data(1 << 30)],
            )
        };
        (0..RESERVED).map(own).collect()
    }

    fn scan(image: &Image, shape: &Shape) -> Option<(SpaceMap, Notes)> {
        scan_without(image, shape, &LeftOut::default())
    }

    fn scan_without(image: &Image, shape: &Shape, without: &LeftOut) -> Option<(SpaceMap, Notes)> {
        let (stop, watch) = (AtomicBool::new(false), Watch::default());
        let mut table = Table::read(image, shape, Medium::Memory, &stop, &watch)?;
        assert!(
            watch
                .share()
                .is_some_and(|share| (0.5..1.0).contains(&share))
        );
        // Windows lists what the table says.
        let visits = table.walk(r"C:\", &stop, &LeftOut::default())?;
        let list = |path: &str| {
            let visit = visits.iter().find(|visit| visit.path == path)?;
            let links = table.inside(visit.record).iter();
            Some(links.map(|link| (table.name(link).0, None)).collect())
        };
        let medium = Medium::Memory;
        let watching = (&stop, &watch);
        let found = map(image, shape, medium, r"C:\", list, watching, without);
        assert!(found.is_none() || watch.share() == Some(1.0));
        found
    }

    #[test]
    fn files_and_folders_are_counted_as_if_every_folder_was_opened() {
        let mut records = empty();
        let mut add = |flags, parts: &[Vec<u8>]| {
            let number = records.len() as u32;
            records.push(record(number, flags, 0, parts));
            number
        };
        let users = add(DIRECTORY, &[standard(0), named(ROOT, "Users")]);
        let apps = add(DIRECTORY, &[standard(0), named(ROOT, "apps")]);
        // Small contents are kept in the record. Other contents have a name.
        let note = resident(DATA, "", b"hello");
        let hidden = resident(DATA, "Zone.Identifier", &[0; 40]);
        add(USED, &[standard(0), named(users, "note.txt"), note, hidden]);
        // A second name counts again, a short one for old programs doesn't.
        let short: Vec<u16> = "LARGEF~1.BIN".encode_utf16().collect();
        add(
            USED,
            &[
                standard(0),
                named(users, "large file.bin"),
                spelled(users, &short, 2),
                named(apps, "again.bin"),
                data(3_000_000_000),
            ],
        );
        add(USED, &[standard(6), named(ROOT, "pagefile.sys"), data(700)]);
        // Windows unpacks its own compression and doesn't mention it.
        let packed = standard(nature::REPARSE_POINT | 0x200);
        add(
            USED,
            &[
                packed,
                named(apps, "packed.exe"),
                data(5000),
                tag(nature::PACKED),
            ],
        );
        let online = standard(nature::REPARSE_POINT | nature::RECALL_ON_DATA_ACCESS);
        add(
            USED,
            &[
                online,
                named(users, "online.mov"),
                data(90),
                tag(nature::CLOUD),
            ],
        );
        let link = standard(nature::REPARSE_POINT);
        add(
            DIRECTORY,
            &[link.clone(), named(ROOT, "Old Users"), tag(0xA000_0003)],
        );
        add(DIRECTORY, &[link, named(ROOT, "Strange"), tag(0x8000_0099)]);
        // What was removed, and what is in a folder that was, isn't there.
        add(0, &[standard(0), named(users, "removed.txt"), data(1)]);
        let mut lost = named(users, "lost.txt");
        put(&mut lost, 24 + 6, &99u16.to_le_bytes());
        add(USED, &[standard(0), lost, data(1)]);
        // Neither are NTFS' own files.
        add(USED, &[standard(6), named(11, "$ObjId"), data(1)]);
        records.push(vec![0; SIZE]);
        let (image, shape) = drive(records, &[(3, 5), (1, 2), (20, 3)]);
        let (map, notes) = scan(&image, &shape).unwrap();
        let rows: Vec<_> = map
            .folders
            .iter()
            .map(|row| (row.path.as_str(), row.bytes, row.files))
            .collect();
        assert_eq!(
            rows,
            [
                (r"C:\", 6_000_005_795, 6),
                (r"C:\apps", 3_000_005_000, 2),
                (r"C:\Users", 3_000_000_095, 3),
            ]
        );
        assert_eq!(map.root, r"C:\");
        let mut files: Vec<_> = map.largest.iter().map(|f| (&*f.path, f.bytes)).collect();
        files.sort_unstable();
        assert_eq!(
            files,
            [
                (r"C:\Users\large file.bin", 3_000_000_000),
                (r"C:\Users\note.txt", 5),
                (r"C:\Users\online.mov", 90),
                (r"C:\apps\again.bin", 3_000_000_000),
                (r"C:\apps\packed.exe", 5000),
                (r"C:\pagefile.sys", 700),
            ]
        );
        assert!(map.largest.iter().all(|file| file.changed == 146_096));
        assert_eq!(map.system_files.len(), 1);
        let counts = &map.coverage;
        assert_eq!((counts.links, counts.metadata, counts.other), (1, 1, 1));
        assert_eq!((map.skipped, map.truncated), (1, false));
        assert_eq!(notes.errors[0].path, r"C:\Strange");
        assert_eq!(notes.errors[0].cause, Gap::Other as u8);
        let paths: Vec<_> = notes.extra.iter().map(|note| note.path.as_str()).collect();
        assert_eq!(paths, [r"C:\Old Users", r"C:\Users\online.mov"]);
    }

    #[test]
    fn folders_that_settings_leaves_out_are_not_added_up() {
        let mut records = empty();
        let mut add = |flags, folder, name: &str| {
            let number = records.len() as u32;
            let parts = [standard(0), named(folder, name), data(100)];
            let parts = &parts[..if flags == USED { 3 } else { 2 }];
            records.push(record(number, flags, 0, parts));
            number
        };
        let users = add(DIRECTORY, ROOT, "Users");
        let out = add(DIRECTORY, users, "Out");
        let deeper = add(DIRECTORY, out, "Deeper");
        for folder in [users, out, deeper] {
            add(USED, folder, "file");
        }
        let (image, shape) = drive(records, &[(1, 20)]);
        let without = |folder: &str| {
            let folders = LeftOut::of(vec![folder.into()]);
            scan_without(&image, &shape, &folders).unwrap()
        };
        let (map, notes) = without(r"C:\Users\Out");
        assert_eq!(map.folders.len(), 2);
        assert_eq!(map.coverage.excluded, [r"C:\Users\Out"]);
        assert_eq!((map.folders[0].files, map.folders[0].bytes), (1, 100));
        assert_eq!(notes.extra[0].path, r"C:\Users\Out");
        let (map, _) = without(r"C:\");
        assert_eq!((map.folders[0].files, map.coverage.excluded.len()), (3, 0));
    }

    #[test]
    fn many_folders_keep_their_own_files() {
        // Every folder is in one of the first ones or in the one before it,
        // and has a file whose size is its number.
        let mut records = empty();
        let count = 700u32;
        let above = |number: u32| match number {
            0 => ROOT,
            _ if number.is_multiple_of(3) => RESERVED + 2 * (number / 7),
            _ => RESERVED + 2 * (number - 1),
        };
        for number in 0..count {
            let folder = RESERVED + 2 * number;
            let names = [
                named(above(number), &format!("f{number}")),
                named(folder, "file"),
            ];
            let size = data(u64::from(number) + 1);
            records.push(record(
                folder,
                DIRECTORY,
                0,
                &[standard(0), names[0].clone()],
            ));
            records.push(record(
                folder + 1,
                USED,
                0,
                &[standard(0), names[1].clone(), size],
            ));
        }
        let (image, shape) = drive(records, &[(1, 120), (300, 120), (500, 120)]);
        let (map, _) = scan(&image, &shape).unwrap();
        assert_eq!((map.folders.len(), map.largest.len()), (701, 700));
        let mut totals = vec![0u64; count as usize];
        for number in (0..count).rev() {
            totals[number as usize] += u64::from(number) + 1;
            if number > 0 {
                let parent = (above(number) - RESERVED) / 2;
                totals[parent as usize] += totals[number as usize];
            }
        }
        for folder in &map.folders[1..] {
            let number: usize = folder.path.rsplit_once(r"\f").unwrap().1.parse().unwrap();
            assert_eq!(folder.bytes, totals[number], "{}", folder.path);
        }
        for file in &map.largest {
            let folder = file.path.strip_suffix(r"\file").unwrap();
            assert!(folder.ends_with(&format!(r"\f{}", file.bytes - 1)));
        }
    }

    #[test]
    fn what_has_no_room_in_a_record_is_found_in_others() {
        let mut records = empty();
        let file = RESERVED;
        let list = resident(LIST, "", &[0; 64]);
        records.push(record(
            file,
            USED,
            0,
            &[standard(0), list, named(ROOT, "a.bin")],
        ));
        let more = [named(ROOT, "b.bin"), data(1 << 40), tag(nature::CLOUD)];
        records.push(record(file + 1, USED, to(file), &more));
        // These clusters aren't the first ones, so the size isn't theirs.
        let rest = elsewhere(DATA, 500, 77, &[0]);
        records.push(record(file + 2, USED, to(file), &[rest]));
        // This one was meant for an earlier file in the same place.
        let stale = u64::from(file) | 3 << 48;
        records.push(record(
            file + 3,
            USED,
            stale,
            &[named(ROOT, "c.bin"), data(5)],
        ));
        let (image, shape) = drive(records, &[(1, 5)]);
        let (map, _) = scan(&image, &shape).unwrap();
        let mut files: Vec<_> = map.largest.iter().map(|f| (&*f.path, f.bytes)).collect();
        files.sort_unstable();
        assert_eq!(files, [(r"C:\a.bin", 1 << 40), (r"C:\b.bin", 1 << 40)]);
        assert_eq!((map.folders[0].files, map.folders[0].bytes), (2, 1 << 41));
    }

    #[test]
    fn a_table_in_many_pieces_is_put_together() {
        let file = |number: u32| {
            let name = format!("{number}.txt");
            record(number, USED, 0, &[standard(0), named(ROOT, &name), data(1)])
        };
        for inside in [true, false] {
            let mut records = empty();
            records.extend((RESERVED..40).map(file));
            let length = (records.len() * SIZE) as u64;
            // The first record only knows the first piece. The list leads to
            // record 15 for the next one, and that one to record 30.
            let mut list = Vec::new();
            for (first, target) in [(0u64, 0u32), (4, 15), (8, 30)] {
                let mut entry = vec![0; 32];
                put(&mut entry, 0, &DATA.to_le_bytes());
                put(&mut entry, 4, &32u16.to_le_bytes());
                put(&mut entry, 8, &first.to_le_bytes());
                put(&mut entry, 16, &to(target).to_le_bytes());
                list.extend(entry);
            }
            let kept = if inside {
                resident(LIST, "", &list)
            } else {
                elsewhere(LIST, 0, list.len() as u64, &[0x11, 1, 30, 0])
            };
            let first = elsewhere(DATA, 0, length, &[0x11, 4, 2, 0]);
            records[0] = record(0, USED, 0, &[kept, first]);
            let base = 1 << 48;
            records[15] = record(15, USED, base, &[elsewhere(DATA, 4, 0, &[0x11, 4, 10, 0])]);
            records[30] = record(30, USED, base, &[elsewhere(DATA, 8, 0, &[0x11, 2, 20, 0])]);
            let (mut image, shape) = lay(records, &[(2, 4), (10, 4), (20, 2)]);
            image.0.resize(31 * CLUSTER, 0);
            put(&mut image.0, 30 * CLUSTER, &list);
            let (map, _) = scan(&image, &shape).unwrap();
            assert_eq!(map.folders[0].files, 23);
            // A piece that is missing is noticed.
            let mut short = shape;
            short.length += CLUSTER as u64;
            assert!(scan(&image, &short).is_none());
        }
    }

    #[test]
    fn names_that_cannot_be_represented_are_counted_with_the_folder_above() {
        let mut records = empty();
        let folder = RESERVED;
        let broken = [0xD800u16, u16::from(b'x')];
        records.push(record(
            folder,
            DIRECTORY,
            0,
            &[standard(0), spelled(ROOT, &broken, 0)],
        ));
        records.push(record(
            17,
            DIRECTORY,
            0,
            &[standard(0), named(folder, "inner")],
        ));
        records.push(record(
            18,
            USED,
            0,
            &[standard(0), named(17, "file"), data(7)],
        ));
        records.push(record(
            19,
            USED,
            0,
            &[standard(0), spelled(ROOT, &broken, 0), data(2)],
        ));
        records.push(record(
            20,
            USED,
            0,
            &[standard(0), named(ROOT, r"a\b"), data(1)],
        ));
        let (image, shape) = drive(records, &[(1, 6)]);
        let (map, _) = scan(&image, &shape).unwrap();
        assert_eq!(map.folders.len(), 1);
        let root = &map.folders[0];
        assert_eq!((root.bytes, root.files), (10, 3));
        assert_eq!((root.grouped_bytes, root.grouped_files), (7, 1));
        assert!(map.truncated && map.largest.is_empty());
        assert_eq!(map.coverage.compacted, 2);
    }

    #[test]
    fn a_damaged_table_is_never_trusted() {
        let mut records = empty();
        records.push(record(16, DIRECTORY, 0, &[standard(0), named(ROOT, "a")]));
        records.push(record(17, USED, 0, &[standard(0), named(16, "b"), data(7)]));
        let (image, shape) = drive(records, &[(1, 5)]);
        assert!(scan(&image, &shape).is_some());
        let place = |number: usize| CLUSTER + number * SIZE;
        let changes: [(usize, &[u8]); 7] = [
            // A part that wasn't written, one that is too long, another
            // number, a mark by Windows, and a root that isn't a folder.
            (place(17) + SIZE - 2, b"no"),
            (place(17) + 56 + 4, &[0xFF, 0xFF, 0, 0]),
            (place(17) + 44, &[9]),
            (place(17), b"BAAD"),
            (place(5) + 22, &[1]),
            (place(17) + 20, &[0xF0, 3]),
            (place(17) + 6, &[200]),
        ];
        for (at, bytes) in changes {
            let mut image = Image(image.0.clone());
            put(&mut image.0, at, bytes);
            assert!(scan(&image, &shape).is_none(), "{at}");
        }
        // Anything at all can be on the drive.
        let mut state = 7u32;
        let mut random = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 16) as usize
        };
        for _ in 0..3000 {
            let mut image = Image(image.0.clone());
            for _ in 0..1 + random() % 6 {
                let at = CLUSTER + (random() << 4 ^ random()) % (18 * SIZE);
                image.0[at] = random() as u8;
            }
            let _ = scan(&image, &shape);
        }
    }

    #[test]
    fn the_table_is_compared_with_what_windows_lists() {
        let mut records = empty();
        for number in RESERVED..300 {
            let name = named(ROOT, &format!("{number}"));
            records.push(record(number, USED, 0, &[standard(0), name, data(1)]));
        }
        let (image, shape) = drive(records, &[(1, 75)]);
        let (stop, watch) = (AtomicBool::new(false), Watch::default());
        let run = |list: &dyn Fn(&str) -> Option<Listed>| {
            let none = LeftOut::default();
            let medium = Medium::Memory;
            let watching = (&stop, &watch);
            map(&image, &shape, medium, r"C:\", list, watching, &none).is_some()
        };
        let files = |from: u32, to: u32, bytes: u64| -> Option<Listed> {
            Some((from..to).map(|n| (n.to_string(), Some(bytes))).collect())
        };
        assert!(run(&|_| files(16, 300, 1)));
        // A few files more or less are no surprise.
        assert!(run(&|_| files(19, 303, 1)));
        assert!(!run(&|_| files(16, 200, 1)));
        assert!(!run(&|_| files(16, 500, 1)));
        assert!(!run(&|_| files(16, 300, 2)));
        assert!(!run(&|_| None));
    }
}
