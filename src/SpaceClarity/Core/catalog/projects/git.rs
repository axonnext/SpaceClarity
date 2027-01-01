//! Finds out from a repository's own list which files Git keeps versions of.
//! Some projects keep their packages or a finished build there, and then that
//! folder isn't left over. The list only has names. No file of the project is
//! read.
use super::*;
use crate::Core::threads;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, Read, Take},
};

/// More names than this are not looked through.
const MAX_FILES: u32 = 8_000_000;
/// The longest name in a list.
const MAX_NAME: u64 = 1 << 16;

fn unreadable() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

/// Nothing there is not an error.
fn found<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        result => result.map(Some),
    }
}

/// Where the data of the repository in this folder is, if it has one.
fn repository(folder: &Path) -> io::Result<Option<PathBuf>> {
    let data = folder.join(".git");
    let Some(meta) = found(fs::symlink_metadata(&data))? else {
        return Ok(None);
    };
    if meta.is_dir() {
        // Without this file, Git goes on to the folder above as well.
        return Ok(found(fs::symlink_metadata(data.join("HEAD")))?.map(|_| data));
    }
    if !meta.is_file() || meta.len() > MAX_NAME {
        return Err(unreadable());
    }
    // Submodules and extra work trees have a file with the place in it.
    let text = fs::read_to_string(&data)?;
    let place = text.strip_prefix("gitdir:").ok_or_else(unreadable)?;
    linked(folder, place).map(Some)
}

/// A place that a file in `folder` names. Usually it goes up first.
fn linked(folder: &Path, place: &str) -> io::Result<PathBuf> {
    let mut path = PathBuf::new();
    for part in folder.join(place.trim()).components() {
        match part {
            Component::ParentDir if !path.pop() => return Err(unreadable()),
            Component::ParentDir | Component::CurDir => (),
            part => path.push(part),
        }
    }
    if local_volume(&path) {
        Ok(path)
    } else {
        Err(unreadable())
    }
}

/// How many bytes the checksums in this repository have.
fn checksum(data: &Path) -> io::Result<usize> {
    let shared = match found(fs::read_to_string(data.join("commondir")))? {
        Some(place) => linked(data, &place)?,
        None => data.to_owned(),
    };
    // Every repository has this file.
    let mut settings = fs::read(shared.join("config"))?.to_ascii_lowercase();
    settings.retain(|b| !b.is_ascii_whitespace());
    let long = b"objectformat=sha256";
    Ok(if settings.windows(long.len()).any(|part| part == long) {
        32
    } else {
        20
    })
}

/// Calls `each` with the name of every file in the list, beginning at the
/// repository's folder. The format is in Git's own documentation, under
/// gitformat-index.
fn read_list(
    file: &mut Take<impl BufRead>,
    checksum: usize,
    stop: &AtomicBool,
    mut each: impl FnMut(&[u8]),
) -> io::Result<()> {
    let number = |bytes: &[u8]| bytes.iter().fold(0, |all, b| all << 8 | u32::from(*b));
    let mut head = [0; 12];
    file.read_exact(&mut head)?;
    let (version, count) = (number(&head[4..8]), number(&head[8..]));
    if &head[..4] != b"DIRC" || !(2..=4).contains(&version) || count > MAX_FILES {
        return Err(unreadable());
    }
    // Ten numbers about the file, the checksum of its contents and two flags.
    let mut about = vec![0; 40 + checksum + 2];
    let mut name = Vec::new();
    for _ in 0..count {
        if cancelled(stop) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        file.read_exact(&mut about)?;
        let mut used = about.len();
        if about[40 + checksum] & 0x40 != 0 {
            file.read_exact(&mut [0; 2])?;
            used += 2;
        }
        if version == 4 {
            // It only has what is different from the name before.
            let same = name.len().checked_sub(shorter(file)?);
            name.truncate(same.ok_or_else(unreadable)?);
        } else {
            name.clear();
        }
        used += file.by_ref().take(MAX_NAME).read_until(0, &mut name)?;
        if name.pop() != Some(0) || name.is_empty() {
            return Err(unreadable());
        }
        if version != 4 {
            // Zeros up to the next eight bytes.
            skip(file, (used.next_multiple_of(8) - used) as u64)?;
        }
        each(&name);
    }
    // Everything after the names begins with a word of four letters.
    let checksum = checksum as u64;
    while file.limit() > checksum {
        let mut head = [0; 8];
        file.read_exact(&mut head)?;
        // One with small letters changes what the names mean. "link" says
        // that there are more of them in another file.
        if !head[0].is_ascii_uppercase() && !head.starts_with(b"sdir") {
            return Err(unreadable());
        }
        skip(file, number(&head[4..]).into())?;
    }
    if file.limit() == checksum {
        Ok(())
    } else {
        Err(unreadable())
    }
}

fn skip(file: &mut impl Read, bytes: u64) -> io::Result<()> {
    if io::copy(&mut file.take(bytes), &mut io::sink())? == bytes {
        Ok(())
    } else {
        Err(unreadable())
    }
}

/// How many bytes to take off the name before. Seven bits are in each byte.
fn shorter(file: &mut impl Read) -> io::Result<usize> {
    let mut byte = [0];
    file.read_exact(&mut byte)?;
    let mut value = usize::from(byte[0] & 0x7f);
    while byte[0] & 0x80 != 0 {
        file.read_exact(&mut byte)?;
        if value as u64 > MAX_NAME {
            return Err(unreadable());
        }
        value = (value + 1) << 7 | usize::from(byte[0] & 0x7f);
    }
    Ok(value)
}

/// The rows that Git keeps versions of files for. A list that can't be read
/// doesn't clear any.
pub(super) fn tracked(rules: &[Rule], stop: &AtomicBool) -> Vec<bool> {
    let mut kept = vec![false; rules.len()];
    let mut folders = HashMap::new();
    let mut rows: HashMap<&Path, Vec<usize>> = HashMap::new();
    for (row, rule) in rules.iter().enumerate() {
        for folder in rule.path.ancestors() {
            match folders.entry(folder).or_insert_with(|| repository(folder)) {
                Ok(None) => continue,
                Ok(Some(_)) => rows.entry(folder).or_default().push(row),
                Err(_) => kept[row] = true,
            }
            break;
        }
    }
    let rows: Vec<_> = rows.into_iter().collect();
    let mut lanes = Lanes::default();
    let places: Vec<_> = rows.iter().map(|(root, _)| lanes.drive(root)).collect();
    let found = threads::map_lanes(
        lanes.media,
        rows.len(),
        |i| places[i],
        |i| {
            let (root, rows) = &rows[i];
            match &folders[root] {
                Ok(Some(data)) => {
                    listed(root, data, rows, rules, stop).unwrap_or_else(|_| rows.clone())
                }
                _ => rows.clone(),
            }
        },
    );
    for row in found.into_iter().flatten() {
        kept[row] = true;
    }
    kept
}

/// Which of these rows have something in the list of their repository.
fn listed(
    root: &Path,
    data: &Path,
    rows: &[usize],
    rules: &[Rule],
    stop: &AtomicBool,
) -> io::Result<Vec<usize>> {
    let checksum = checksum(data)?;
    // Nothing was added to a new repository yet.
    let Some(file) = found(File::open(data.join("index")))? else {
        return Ok(Vec::new());
    };
    // How the names in each row's folder begin, and the rows there.
    let mut starts: HashMap<String, Vec<usize>> = HashMap::new();
    for &row in rows {
        let path = rules[row].path.strip_prefix(root).ok();
        let path = path.and_then(Path::to_str).ok_or_else(unreadable)?;
        let start: String = Path::new(path)
            .components()
            .map(|part| part.as_os_str().to_string_lossy().to_lowercase() + "/")
            .collect();
        starts.entry(start).or_default().push(row);
    }
    let mut kept = Vec::new();
    // Names in the same folder follow each other.
    let mut folder = None;
    let mut near: Vec<(usize, usize)> = Vec::new();
    let length = file.metadata()?.len();
    let mut file = BufReader::with_capacity(1 << 16, file).take(length);
    read_list(&mut file, checksum, stop, |name| {
        let end = name.iter().rposition(|b| *b == b'/').map_or(0, |at| at + 1);
        if folder.as_deref() != Some(&name[..end]) {
            let start = String::from_utf8_lossy(&name[..end]).to_lowercase();
            near.clear();
            let ends = start.match_indices('/').map(|(at, _)| at + 1);
            for (down, end) in std::iter::once(0).chain(ends).enumerate() {
                let rows = starts.get(&start[..end]).into_iter().flatten();
                near.extend(rows.map(|&row| (row, down)));
            }
            if end == name.len() {
                // Only part of the files are on this PC. The list has one
                // name for each folder that isn't.
                let inside = starts.iter().filter(|(other, _)| other.starts_with(&start));
                kept.extend(inside.flat_map(|(_, rows)| rows));
                kept.extend(near.drain(..).map(|(row, _)| row));
            }
            folder = Some(name[..end].to_vec());
        }
        near.retain(|&(row, down)| {
            let part = name.splitn(down + 1, |b| *b == b'/').last();
            let covered = part
                .and_then(|part| std::str::from_utf8(part).ok())
                .is_none_or(|part| accepts_project_file(&rules[row], &rules[row].path.join(part)));
            if covered {
                kept.push(row);
            }
            !covered
        });
    })?;
    Ok(kept)
}

#[cfg(test)]
mod tests;
