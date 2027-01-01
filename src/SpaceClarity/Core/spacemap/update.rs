//! The map after some of its files and folders have gone, without another
//! scan of the drive.
use super::{BigFile, Folder, SpaceMap};
use crate::Core::threads;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

/// Files looked at by one thread at a time.
const BATCH: usize = 4096;
const SEPARATORS: [char; 2] = ['/', '\\'];

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Stays,
    Gone,
    /// It is in a folder that has gone.
    Inside,
}

/// A path and every folder above it.
fn upwards(path: &str) -> impl Iterator<Item = &str> {
    let path = path.trim_end_matches(SEPARATORS);
    std::iter::successors(Some(path), |path| Some(&path[..path.rfind(SEPARATORS)?]))
}

impl SpaceMap {
    /// Leave these files and folders out. `freed` is how much of that isn't
    /// on the drive any more. The rest is in the Recycle Bin.
    pub(crate) fn without(&self, gone: &HashSet<PathBuf>, freed: u64) -> Self {
        let gone = gone.iter().filter_map(|path| path.to_str());
        let gone: HashSet<&str> = gone.map(|path| path.trim_end_matches(SEPARATORS)).collect();
        let state = |path: &str| {
            let mut state = State::Stays;
            for (level, path) in upwards(path).enumerate() {
                if gone.contains(path) {
                    if level > 0 {
                        return State::Inside;
                    }
                    state = State::Gone;
                }
            }
            state
        };
        // What each folder loses, by its path.
        let mut lost: HashMap<&str, (u64, u64)> = HashMap::new();
        let mut total = (0u64, 0u64);
        let mut folders = Vec::with_capacity(self.folders.len());
        for folder in &self.folders {
            match state(&folder.path) {
                State::Stays => folders.push(folder.clone()),
                State::Gone => lose(
                    &folder.path,
                    (folder.bytes, folder.files),
                    &mut lost,
                    &mut total,
                ),
                State::Inside => (),
            }
        }
        let mut largest: Vec<BigFile> = Vec::with_capacity(self.largest.len());
        let mut files = self.largest.iter();
        let Ok(()) = threads::batches(
            &self.largest,
            BATCH,
            |files| {
                let states = files.iter().map(|file| state(&file.path));
                states.collect::<Vec<_>>()
            },
            |states| {
                // The states come first here: `zip` asks its first side for
                // one more, and a file that is taken out then would be lost.
                for (state, file) in states.into_iter().zip(files.by_ref()) {
                    match state {
                        State::Stays => largest.push(file.clone()),
                        State::Gone => lose(&file.path, (file.bytes, 1), &mut lost, &mut total),
                        State::Inside => (),
                    }
                }
                Ok::<_, std::convert::Infallible>(())
            },
        );
        for Folder {
            path, bytes, files, ..
        } in &mut folders
        {
            if let Some((less, fewer)) = lost.get(path.trim_end_matches(SEPARATORS)) {
                *bytes = bytes.saturating_sub(*less);
                *files = files.saturating_sub(*fewer);
            }
        }
        Self {
            bytes: self.bytes.saturating_sub(total.0),
            files: self.files.saturating_sub(total.1),
            used_bytes: self.used_bytes.map(|used| used.saturating_sub(freed)),
            folders,
            largest,
            root: self.root.clone(),
            coverage: self.coverage.clone(),
            system_files: self.system_files.clone(),
            unreadable: self.unreadable.clone(),
            ..*self
        }
    }
}

fn lose<'a>(
    path: &'a str,
    (bytes, files): (u64, u64),
    lost: &mut HashMap<&'a str, (u64, u64)>,
    total: &mut (u64, u64),
) {
    for folder in upwards(path).skip(1) {
        let sum = lost.entry(folder).or_default();
        *sum = (sum.0.saturating_add(bytes), sum.1 + files);
    }
    *total = (total.0.saturating_add(bytes), total.1 + files);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core::platform::native;
    use std::sync::atomic::AtomicBool;

    fn map(rows: &[(&str, u64)]) -> SpaceMap {
        let mut map = SpaceMap {
            root: r"C:\".into(),
            used_bytes: Some(10_000),
            ..Default::default()
        };
        let mut folders: HashMap<String, (u64, u64)> = HashMap::new();
        for &(path, bytes) in rows {
            map.bytes += bytes;
            map.files += 1;
            map.largest.push(BigFile {
                path: path.into(),
                bytes,
                ..Default::default()
            });
            for folder in upwards(path).skip(1) {
                let sum = folders.entry(folder.into()).or_default();
                *sum = (sum.0 + bytes, sum.1 + 1);
            }
        }
        let mut names: Vec<_> = folders.into_iter().collect();
        names.sort();
        map.folders = names
            .into_iter()
            .map(|(path, (bytes, files))| Folder {
                path: if path == "C:" { r"C:\".into() } else { path },
                bytes,
                files,
                ..Default::default()
            })
            .collect();
        map
    }

    #[test]
    fn what_is_left_adds_up_as_after_another_scan() {
        let rows = [
            (r"C:\top", 5),
            (r"C:\a\one", 10),
            (r"C:\a\two", 20),
            (r"C:\a\b\three", 30),
            (r"C:\a\b\c\four", 40),
            (r"C:\ab\five", 50),
        ];
        let whole = map(&rows);
        let left = |gone: &[&str], freed| {
            let gone = gone.iter().map(PathBuf::from).collect();
            whole.without(&gone, freed)
        };
        let expected = |stay: &[usize], folders: &[&str]| {
            let rows: Vec<_> = stay.iter().map(|&row| rows[row]).collect();
            let mut map = map(&rows);
            // A folder stays when the last file in it goes.
            for folder in folders {
                map.folders.push(Folder {
                    path: (*folder).into(),
                    ..Default::default()
                });
            }
            map.folders.sort_by(|a, b| a.path.cmp(&b.path));
            map
        };
        assert_eq!(left(&[], 0), whole);
        assert_eq!(left(&[r"C:\a\one"], 0), expected(&[0, 2, 3, 4, 5], &[]));
        assert_eq!(left(&[r"C:\a\b"], 0), expected(&[0, 1, 2, 5], &[]));
        assert_eq!(left(&[r"C:\a\"], 0), expected(&[0, 5], &[]));
        assert_eq!(
            left(&[r"C:\ab\five", r"C:\a\b\c\four"], 0),
            expected(&[0, 1, 2, 3], &[r"C:\ab", r"C:\a\b\c"])
        );
        // What is in a folder isn't taken off twice, and other names are
        // nothing on this map.
        let both = left(&[r"C:\a\b", r"C:\a\b\c\four", r"C:\a\b\c", r"C:\x"], 0);
        assert_eq!(both, expected(&[0, 1, 2, 5], &[]));
        assert_eq!(left(&[r"C:\top"], 5).used_bytes, Some(9_995));
    }

    #[test]
    fn a_real_folder_gives_the_same_map_as_a_new_scan() {
        let root = std::env::temp_dir().join(format!("spaceclarity-less-{}", std::process::id()));
        let write = |name: &str, length: usize| {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, vec![1; length]).unwrap();
        };
        write("a/film", 900);
        write("a/deep/er/x", 70);
        write("b/y", 8);
        let scan = || super::super::scan(&root, &AtomicBool::new(false)).unwrap();
        let before = scan();
        // The map has its paths as Windows writes them.
        let gone = ["a/deep", "b/y"].map(|name| native(&root.join(name)));
        std::fs::remove_dir_all(&gone[0]).unwrap();
        std::fs::remove_file(&gone[1]).unwrap();
        let (mut left, mut after) = (before.without(&gone.into(), 0), scan());
        std::fs::remove_dir_all(&root).unwrap();
        // A scan puts the largest folders first.
        left.folders.sort_by(|a, b| a.path.cmp(&b.path));
        after.folders.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(left, after);
    }
}
