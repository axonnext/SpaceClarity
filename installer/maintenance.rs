// SPDX-License-Identifier: GPL-3.0-only
//! File operations for the machine-wide installer. Only these names are
//! managed. Never enumerate an account's documents or remove a directory tree.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Error, ErrorKind, Result};
use std::path::{Path, PathBuf};

// In ResourceFiles order, with the executable first. NSIS generates the
// uninstaller at run time, so only the first 18 digests come from the build.
const FILES: [&str; 19] = [
    "spaceclarity.exe",
    "demo-sample_report.axn2",
    "ThirdParty.txt",
    "SpaceClarity-Help.html",
    "LICENSE",
    "GPLv3.html",
    "Languages/en.axn2",
    "Languages/fr-CA.axn2",
    "Languages/ru.axn2",
    "Languages/vi.axn2",
    "Languages/pt-BR.axn2",
    "Languages/zh-CN.axn2",
    "Languages/de.axn2",
    "Languages/es.axn2",
    "Languages/ja.axn2",
    "Languages/ko.axn2",
    "Languages/tr.axn2",
    "Languages/SpaceClarity-Translation-Guide.html",
    "uninstall.exe",
];
const UNINSTALLER: usize = FILES.len() - 1;
pub const TRANSACTION: &str = ".SpaceClarity-transaction";
// Written in that folder once a new version is complete. Anything else in it
// is then only waiting to be deleted.
const FINISHED: &str = "finished";
type Digest = [u8; 32];

fn parse_manifest(text: &str) -> Result<Vec<Digest>> {
    let mut result = Vec::with_capacity(FILES.len());
    for word in text.split(';') {
        if word.len() != 64 || !word.is_ascii() || result.len() >= UNINSTALLER {
            return Err(Error::other("Invalid file manifest"));
        }
        let mut bytes = [0; 32];
        for (i, byte) in bytes.iter_mut().enumerate() {
            let pair = &word[2 * i..2 * i + 2];
            if !pair.as_bytes().iter().all(u8::is_ascii_hexdigit) {
                return Err(Error::other("Invalid file digest"));
            }
            *byte = u8::from_str_radix(pair, 16).map_err(Error::other)?;
        }
        result.push(bytes);
    }
    if result.len() != UNINSTALLER {
        return Err(Error::other("Incomplete file manifest"));
    }
    Ok(result)
}

// Stream through Windows CNG, bounding memory use even for damaged files.
#[cfg(windows)]
fn sha256(mut file: &File) -> Result<Digest> {
    use std::{ffi::c_void, io::Read, ptr::null_mut};
    type Handle = *mut c_void;
    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptOpenAlgorithmProvider(
            out: *mut Handle,
            id: *const u16,
            implementation: *const u16,
            flags: u32,
        ) -> i32;
        fn BCryptCloseAlgorithmProvider(alg: Handle, flags: u32) -> i32;
        fn BCryptCreateHash(
            alg: Handle,
            out: *mut Handle,
            object: *mut u8,
            size: u32,
            secret: *mut u8,
            len: u32,
            flags: u32,
        ) -> i32;
        fn BCryptHashData(hash: Handle, bytes: *const u8, count: u32, flags: u32) -> i32;
        fn BCryptFinishHash(hash: Handle, out: *mut u8, count: u32, flags: u32) -> i32;
        fn BCryptDestroyHash(hash: Handle) -> i32;
    }
    fn status(code: i32) -> Result<()> {
        if code < 0 {
            return Err(Error::other("Windows could not verify a file"));
        }
        Ok(())
    }
    let id: Vec<u16> = "SHA256".encode_utf16().chain([0]).collect();
    let mut alg = null_mut();
    let mut hash = null_mut();
    // SAFETY: Windows owns the opaque hash object. Each buffer lives through
    // its call, and both handles are released on every success or error path.
    unsafe {
        status(BCryptOpenAlgorithmProvider(
            &mut alg,
            id.as_ptr(),
            std::ptr::null(),
            0,
        ))?;
        let created = BCryptCreateHash(alg, &mut hash, null_mut(), 0, null_mut(), 0, 0);
        let result = status(created).and_then(|()| {
            let mut buf = [0u8; 65536];
            loop {
                match file.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => status(BCryptHashData(hash, buf.as_ptr(), n as u32, 0))?,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                }
            }
            let mut out = [0u8; 32];
            status(BCryptFinishHash(
                hash,
                out.as_mut_ptr(),
                out.len() as u32,
                0,
            ))?;
            Ok(out)
        });
        if created >= 0 {
            BCryptDestroyHash(hash);
        }
        BCryptCloseAlgorithmProvider(alg, 0);
        result
    }
}

#[cfg(all(test, unix))]
fn sha256(file: &File) -> Result<Digest> {
    use std::process::{Command, Stdio};
    let out = Command::new("sha256sum")
        .stdin(Stdio::from(file.try_clone()?))
        .output()?;
    if !out.status.success() {
        return Err(Error::other("Test hash failed"));
    }
    let mut result = [0; 32];
    for (i, byte) in result.iter_mut().enumerate() {
        *byte = u8::from_str_radix(
            std::str::from_utf8(&out.stdout[2 * i..2 * i + 2]).unwrap(),
            16,
        )
        .unwrap();
    }
    Ok(result)
}

// Pin the actual object, including short names in the NSIS temporary path.
// Never open a file for writing through its installed name.
fn opened(path: &Path, dir: bool) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // OPEN_REPARSE_POINT | BACKUP_SEMANTICS. Directories allow creation
        // inside them but cannot be renamed. Readers exclude file writers.
        options
            .custom_flags(0x0220_0000)
            .share_mode(if dir { 3 } else { 1 });
        if dir {
            options.access_mode(0x80); // FILE_READ_ATTRIBUTES
        }
    }
    #[cfg(unix)]
    if fs::symlink_metadata(path)?.is_symlink() {
        return Err(Error::other("Unexpected link"));
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if meta.is_dir() != dir || (!dir && !meta.is_file()) {
        return Err(Error::other("Unexpected file type"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 || (!dir && !crate::guard_win::single_link(&file)) {
            return Err(Error::other("Unexpected linked file"));
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if !dir && meta.nlink() != 1 {
            return Err(Error::other("Unexpected hard link"));
        }
    }
    Ok(file)
}

fn present(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn pin_tree(root: &Path, allow_missing: bool) -> Result<Vec<File>> {
    if !root.is_absolute()
        || root.file_name().is_none()
        || root
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return Err(Error::other("Invalid setup folder"));
    }
    let mut pins = Vec::new();
    let languages = root.join("Languages");
    for folder in languages.ancestors().collect::<Vec<_>>().into_iter().rev() {
        match opened(folder, true) {
            Ok(pin) => pins.push(pin),
            Err(e) if allow_missing && e.kind() == ErrorKind::NotFound => break,
            Err(e) => return Err(e),
        }
    }
    Ok(pins)
}

// Setup unpacks in the temporary folder. A person may have moved that folder
// or a whole profile and left a link, or mounted a drive as a folder. Follow
// the path once, then pin the folders it leads to. Some RAM disks can't
// resolve a path; use theirs as it is.
fn pin_source(source: &Path, allow_missing: bool) -> Result<(PathBuf, Vec<File>)> {
    let resolve = || fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
    let real = resolve();
    let above = real.ancestors().skip(1);
    let mut pins: Vec<_> = above.filter_map(|p| opened(p, true).ok()).collect();
    // Setup made these two itself, so neither is a link any more.
    pins.push(opened(&real, true)?);
    match opened(&real.join("Languages"), true) {
        Ok(pin) => pins.push(pin),
        Err(e) if allow_missing && e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    if resolve() != real {
        return Err(Error::other("The setup folder has moved"));
    }
    Ok((real, pins))
}

fn entry(root: &Path, i: usize) -> PathBuf {
    FILES[i]
        .split('/')
        .fold(root.to_path_buf(), |p, name| p.join(name))
}

// NSIS writes its own uninstaller into the private staging directory. Use
// that copy as the reference for this package, including in read-only mode.
fn reference_digests(source: &Path, manifest: &str) -> Result<Vec<Digest>> {
    let mut expected = parse_manifest(manifest)?;
    let reference = opened(&entry(source, UNINSTALLER), false)?;
    if reference.metadata()?.len() == 0 {
        return Err(Error::other("Missing reference uninstaller"));
    }
    expected.push(sha256(&reference)?);
    Ok(expected)
}

/// Whether a report says that every file is there and as it should be.
pub fn complete(report: &str) -> bool {
    report.ends_with("|0|0|0|")
}

/// Check bytes and the installed file policy against the same pinned handle.
/// Keep the report bounded and free of private paths.
pub fn audit(
    dest: &Path,
    source: &Path,
    manifest: &str,
    protected: impl Fn(&File, &Path) -> bool,
) -> Result<String> {
    let (source, _source) = pin_source(source, true)?;
    let expected = reference_digests(&source, manifest)?;
    let _pins = pin_tree(dest, true)?;
    let mut counts = [0usize; 4];
    let mut names = Vec::new();
    for (i, name) in FILES.iter().enumerate() {
        let path = entry(dest, i);
        let found = opened(&path, false)
            .and_then(|file| Ok(protected(&file, &path) && sha256(&file)? == expected[i]));
        let index = match found {
            Ok(true) => 0,
            Err(e) if e.kind() == ErrorKind::NotFound => 1,
            Ok(false) => 2,
            Err(_) => 3,
        };
        counts[index] += 1;
        if index != 0 {
            names.push(*name);
        }
    }
    let [good, missing, changed, unreadable] = counts;
    Ok(format!(
        "{good}|{missing}|{changed}|{unreadable}|{}",
        names.join(", ")
    ))
}

// Move within the protected destination volume. Never replace another file,
// even if a previously absent name reappears during rollback.
#[cfg(windows)]
fn rename_new(from: &Path, to: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    // SAFETY: two live nul-terminated paths. WRITE_THROUGH, no REPLACE_EXISTING.
    if unsafe { MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), 8) } == 0 {
        return Err(Error::last_os_error());
    }
    Ok(())
}

#[cfg(all(test, unix))]
fn rename_new(from: &Path, to: &Path) -> Result<()> {
    if present(to)? {
        return Err(ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to)
}

// Another program, such as a virus scanner, can have a file open for a
// moment. Keep trying for about two seconds.
fn patiently(work: impl Fn() -> Result<()>) -> Result<()> {
    #[cfg(test)]
    tests::power();
    for _ in 0..20 {
        match work() {
            // ERROR_ACCESS_DENIED, SHARING_VIOLATION, LOCK_VIOLATION and
            // DIR_NOT_EMPTY, while a deleted file is still open elsewhere
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33 | 145)) => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            result => return result,
        }
    }
    work()
}

fn move_new(from: &Path, to: &Path) -> Result<()> {
    patiently(|| rename_new(from, to))
}

// Delete a transaction folder that is no longer needed, by name. Delete as
// many files as possible, and the marker only once everything else is gone.
fn clear(work: &Path) -> Result<()> {
    let gone = |delete: &dyn Fn() -> Result<()>| match patiently(delete) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    };
    let folders = ["old", "new"].map(|name| work.join(name));
    let mut result = Ok(());
    for folder in &folders {
        for i in 0..FILES.len() {
            result = result.and(gone(&|| fs::remove_file(entry(folder, i))));
        }
    }
    result?;
    for folder in &folders {
        gone(&|| fs::remove_dir(folder.join("Languages")))?;
        gone(&|| fs::remove_dir(folder))?;
    }
    gone(&|| fs::remove_file(work.join(FINISHED)))?;
    gone(&|| fs::remove_dir(work))
}

// Accept only the files and folders that a transaction itself creates.
fn familiar(folder: &Path, prefix: &str) -> Result<()> {
    drop(opened(folder, true)?);
    for item in fs::read_dir(folder)? {
        let item = item?;
        let name = format!("{prefix}{}", item.file_name().to_string_lossy());
        if name == "Languages" {
            familiar(&item.path(), "Languages/")?;
        } else if FILES.contains(&name.as_str()) {
            drop(opened(&item.path(), false)?);
        } else {
            return Err(Error::other("Unexpected item in the transaction folder"));
        }
    }
    Ok(())
}

/// Whether an earlier Setup left its transaction folder behind, and whether
/// that Setup had finished. Read only. It is an error if the folder holds
/// anything that Setup doesn't put there.
pub fn leftover(dest: &Path) -> Result<Option<bool>> {
    let work = dest.join(TRANSACTION);
    if !present(&work)? {
        return Ok(None);
    }
    drop(opened(&work, true)?);
    let mut finished = false;
    for item in fs::read_dir(&work)? {
        let item = item?;
        match item.file_name().to_str() {
            Some("new" | "old") => familiar(&item.path(), "")?,
            Some(FINISHED) => {
                drop(opened(&item.path(), false)?);
                finished = true;
            }
            _ => return Err(Error::other("Unexpected item in the transaction folder")),
        }
    }
    Ok(Some(finished))
}

/// Deal with what an earlier Setup left when it stopped part way, for
/// example when the power went. If it had finished, only old copies are left
/// to delete. Otherwise put the earlier files back, as it would have done.
pub fn recover(dest: &Path) -> Result<()> {
    let Some(finished) = leftover(dest)? else {
        return Ok(());
    };
    let _dest = pin_tree(dest, true)?;
    let work = dest.join(TRANSACTION);
    if !finished {
        let new = work.join("new");
        for i in (0..FILES.len()).rev() {
            let saved = entry(&work.join("old"), i);
            if !present(&saved)? {
                continue;
            }
            let path = entry(dest, i);
            if present(&path)? {
                let aside = entry(&new, i);
                if present(&aside)? {
                    // It never placed this one, so another Setup has since.
                    continue;
                }
                fs::create_dir_all(new.join("Languages"))?;
                move_new(&path, &aside)?;
            }
            move_new(&saved, &path)?;
        }
    }
    clear(&work)
}

/// Delete what an earlier Setup left, when SpaceClarity is being removed.
pub fn discard(dest: &Path) -> Result<()> {
    if leftover(dest)?.is_none() {
        return Ok(());
    }
    clear(&dest.join(TRANSACTION))
}

#[cfg(windows)]
pub fn deploy(dest: &Path, source: &Path, manifest: &str) -> Result<String> {
    let raw = dest
        .to_str()
        .ok_or_else(|| Error::other("Invalid installation path"))?;
    transact(dest, source, manifest, || {
        crate::check(crate::Mode::Confirm, raw)
            .map_err(|_| Error::other("Cannot protect installed files"))
    })
}

// The caller ran Install or Repair under the machine-wide setup lock. The
// backup is on the same volume, so an old file keeps its ACL when restored.
fn transact(
    dest: &Path,
    source: &Path,
    manifest: &str,
    confirm: impl FnOnce() -> Result<()>,
) -> Result<String> {
    let _dest = pin_tree(dest, false)?;
    let (source, _source) = pin_source(source, false)?;
    let expected = reference_digests(&source, manifest)?;
    let work = dest.join(TRANSACTION);
    let new = work.join("new");
    let old = work.join("old");
    // An interrupted installation must never be mistaken for our workspace.
    fs::create_dir(&work)?;
    let mut saved = Vec::new();
    let mut placed = Vec::new();
    let result = (|| -> Result<()> {
        for folder in [&new, &old] {
            fs::create_dir(folder)?;
            fs::create_dir(folder.join("Languages"))?;
        }
        // Verify the complete incoming payload before replacing anything.
        // Even an unchanged installed file must have a valid replacement.
        for i in 0..FILES.len() {
            let mut input = opened(&entry(&source, i), false)?;
            let path = entry(&new, i);
            let mut output = File::create_new(&path)?;
            if io::copy(&mut input, &mut output)? == 0 {
                return Err(Error::other("Empty setup payload file"));
            }
            output.sync_all()?;
            drop(output);
            let digest = sha256(&opened(&path, false)?)?;
            if digest != expected[i] {
                return Err(Error::other("Setup payload verification failed"));
            }
        }
        for i in 0..FILES.len() {
            let path = entry(dest, i);
            if present(&path)? {
                let file = opened(&path, false)?;
                if i != UNINSTALLER && sha256(&file)? == expected[i] {
                    continue;
                }
                // A read-only file can be renamed on Windows, but its backup
                // couldn't be deleted afterwards.
                if file.metadata()?.permissions().readonly() {
                    return Err(Error::other("Cannot replace a read-only program file"));
                }
                drop(file);
                move_new(&path, &entry(&old, i))?;
                saved.push(i);
            }
            move_new(&entry(&new, i), &path)?;
            placed.push(i);
        }
        // Hold the verified files against writes until all permissions have
        // been confirmed. Drop those handles before attempting any rollback.
        let mut verified = Vec::with_capacity(FILES.len());
        for (i, digest) in expected.iter().enumerate() {
            let file = opened(&entry(dest, i), false)?;
            if sha256(&file)? != *digest {
                return Err(Error::other("Installed file verification failed"));
            }
            verified.push(file);
        }
        confirm()
    })();
    if let Err(e) = result {
        let mut restored = true;
        for &i in placed.iter().rev() {
            restored &= move_new(&entry(dest, i), &entry(&new, i)).is_ok();
        }
        for &i in saved.iter().rev() {
            restored &= move_new(&entry(&old, i), &entry(dest, i)).is_ok();
        }
        if !restored {
            return Err(Error::other("Keep the transaction folder for recovery"));
        }
        // Only copies are left now. The next Setup can delete the rest.
        let _ = clear(&work);
        return Err(e);
    }
    // The new version is in place and checked. An old copy that is still in
    // use can't be deleted yet, which doesn't undo that. With the marker, the
    // next Setup or the uninstaller deletes it.
    let marked = File::create_new(work.join(FINISHED)).and_then(|file| file.sync_all());
    clear(&work).or(marked)?;
    Ok(format!("{}|{}", placed.len(), FILES.len() - placed.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::atomic::{AtomicUsize, Ordering};

    thread_local! {
        static STEPS: Cell<usize> = const { Cell::new(usize::MAX) };
    }

    // Every move and deletion passes here first.
    pub fn power() {
        let left = STEPS.get();
        assert!(left != 0, "power cut");
        STEPS.set(left - 1);
    }

    // Do `work`, but lose power after a number of moves and deletions.
    // Nothing after that point runs, not even the way back.
    fn with_power_for<T>(steps: usize, work: impl FnOnce() -> T) -> Option<T> {
        STEPS.set(steps);
        let result = catch_unwind(AssertUnwindSafe(work));
        STEPS.set(usize::MAX);
        result.ok()
    }

    struct Example {
        root: PathBuf,
        dest: PathBuf,
        src: PathBuf,
        hashes: String,
    }

    impl Example {
        fn new() -> Self {
            static INDEX: AtomicUsize = AtomicUsize::new(0);
            let tag = INDEX.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir().join(format!("sc-files-{}-{tag}", std::process::id()));
            fs::create_dir(&root).unwrap();
            let dest = root.join("installed");
            let src = root.join("incoming");
            for dir in [&dest, &src] {
                fs::create_dir(dir).unwrap();
                fs::create_dir(dir.join("Languages")).unwrap();
            }
            let mut manifest = Vec::new();
            for (i, name) in FILES.iter().enumerate() {
                let path = entry(&src, i);
                fs::write(&path, name).unwrap();
                if i != UNINSTALLER {
                    let digest = sha256(&File::open(path).unwrap()).unwrap();
                    manifest.push(
                        digest
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect::<String>(),
                    );
                }
            }
            Self {
                root,
                dest,
                src,
                hashes: manifest.join(";"),
            }
        }

        fn verify(&self) -> Result<String> {
            audit(&self.dest, &self.src, &self.hashes, |_, _| true)
        }

        fn install(&self) -> Result<String> {
            transact(&self.dest, &self.src, &self.hashes, || Ok(()))
        }
    }

    impl Drop for Example {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.root).unwrap();
        }
    }

    #[test]
    fn streaming_hash_and_manifest_format() {
        let f = Example::new();
        let path = f.src.join("large");
        fs::write(&path, vec![0x51; 133337]).unwrap();
        let digest = sha256(&File::open(path).unwrap()).unwrap();
        let word = "ae31a861303e421951990b9d5204ba879b5986fe5aeb1f0dc3205df35bbf213e";
        let list = [word; UNINSTALLER].join(";");
        assert_eq!(
            parse_manifest(&list.to_uppercase()).unwrap(),
            vec![digest; UNINSTALLER]
        );
        assert!(parse_manifest(&list[1..]).is_err());
        assert!(parse_manifest(&format!("{list};{word}")).is_err());
        assert!(parse_manifest(&list.replace("ae", "+e")).is_err());
        assert!(parse_manifest(&list.replace("ae", "é")).is_err());
    }

    #[test]
    fn install_verify_and_selectively_repair_without_touching_personal_files() {
        let f = Example::new();
        let extra = f.dest.join("Languages/extra.axn2");
        fs::write(&extra, b"test dictionary").unwrap();
        fs::create_dir(f.dest.join("Data")).unwrap();
        let data = f.dest.join("Data/personal.axn2");
        fs::write(&data, b"test report").unwrap();
        assert_eq!(f.install().unwrap(), "19|0");
        assert_eq!(f.install().unwrap(), "1|18");
        assert_eq!(f.verify().unwrap(), "19|0|0|0|");
        assert!(complete(&f.verify().unwrap()));
        fs::remove_file(entry(&f.dest, 0)).unwrap();
        fs::write(entry(&f.dest, 6), b"edited").unwrap();
        assert!(!complete(&f.verify().unwrap()));
        fs::write(entry(&f.dest, UNINSTALLER), []).unwrap();
        assert_eq!(
            f.verify().unwrap(),
            "16|1|2|0|spaceclarity.exe, Languages/en.axn2, uninstall.exe"
        );
        assert!(!entry(&f.dest, 0).exists());
        assert_eq!(fs::read(entry(&f.dest, 6)).unwrap(), b"edited");
        assert_eq!(f.install().unwrap(), "3|16");
        assert_eq!(f.verify().unwrap(), "19|0|0|0|");
        assert_eq!(fs::read(extra).unwrap(), b"test dictionary");
        assert_eq!(fs::read(data).unwrap(), b"test report");
        assert!(!f.dest.join(TRANSACTION).exists());
    }

    #[test]
    fn changed_uninstaller_with_the_same_size_still_needs_repair() {
        let f = Example::new();
        f.install().unwrap();
        let path = entry(&f.dest, UNINSTALLER);
        let mut bytes = fs::read(&path).unwrap();
        bytes[0] ^= 1;
        fs::write(&path, &bytes).unwrap();
        assert_eq!(f.verify().unwrap(), "18|0|1|0|uninstall.exe");
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(f.install().unwrap(), "1|18");
        assert_eq!(f.verify().unwrap(), "19|0|0|0|");
        fs::remove_file(entry(&f.src, UNINSTALLER)).unwrap();
        assert!(f.verify().is_err());
        assert!(f.install().is_err());
        assert!(!f.dest.join(TRANSACTION).exists());
    }

    #[test]
    fn a_permission_difference_is_reported_even_when_all_bytes_match() {
        let f = Example::new();
        f.install().unwrap();
        let result = audit(&f.dest, &f.src, &f.hashes, |_, path| {
            !path.ends_with("ThirdParty.txt")
        });
        assert_eq!(result.unwrap(), "18|0|1|0|ThirdParty.txt");
    }

    #[test]
    fn read_only_replacement_is_refused_and_can_be_retried() {
        let f = Example::new();
        f.install().unwrap();
        fs::write(entry(&f.dest, 0), b"previous").unwrap();
        let uninstaller = entry(&f.dest, UNINSTALLER);
        let original = fs::metadata(&uninstaller).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&uninstaller, readonly).unwrap();
        let refused = f.install();
        fs::set_permissions(&uninstaller, original).unwrap();
        assert!(refused.is_err());
        assert_eq!(fs::read(entry(&f.dest, 0)).unwrap(), b"previous");
        assert!(!f.dest.join(TRANSACTION).exists());
        assert_eq!(f.install().unwrap(), "2|17");
        assert_eq!(f.verify().unwrap(), "19|0|0|0|");
    }

    #[test]
    fn reject_damaged_payload_even_when_installed_files_match() {
        let f = Example::new();
        f.install().unwrap();
        fs::write(entry(&f.src, 8), b"wrong").unwrap();
        assert!(f.install().is_err());
        assert_eq!(f.verify().unwrap(), "19|0|0|0|");
        assert!(!f.dest.join(TRANSACTION).exists());
    }

    #[test]
    fn failed_final_protection_restores_old_files_and_removes_new_ones() {
        let f = Example::new();
        for i in [0, 1, 10, UNINSTALLER] {
            fs::write(entry(&f.dest, i), b"old").unwrap();
        }
        let error = transact(&f.dest, &f.src, &f.hashes, || {
            assert_eq!(fs::read(entry(&f.dest, 0)).unwrap(), FILES[0].as_bytes());
            Err(Error::other("simulated failure"))
        })
        .unwrap_err();
        assert_eq!(error.to_string(), "simulated failure");
        for i in 0..FILES.len() {
            let target = entry(&f.dest, i);
            if [0, 1, 10, UNINSTALLER].contains(&i) {
                assert_eq!(fs::read(target).unwrap(), b"old");
            } else {
                assert!(!target.exists());
            }
        }
        assert!(!f.dest.join(TRANSACTION).exists());
        assert_eq!(f.install().unwrap(), "19|0");
    }

    // Wherever a Setup stops, the next one finds a complete version again and
    // can go on. The earlier version had no GPLv3.html.
    #[test]
    fn a_power_cut_at_any_step_never_blocks_the_next_setup() {
        const ADDED: usize = 5;
        for confirmed in [true, false] {
            let (mut kept, mut finished) = (0, 0);
            for steps in 0.. {
                let f = Example::new();
                let old = |i: usize| format!("old {i}").into_bytes();
                for i in (0..FILES.len()).filter(|&i| i != ADDED) {
                    fs::write(entry(&f.dest, i), old(i)).unwrap();
                }
                let done = with_power_for(steps, || {
                    transact(&f.dest, &f.src, &f.hashes, || {
                        confirmed
                            .then_some(())
                            .ok_or_else(|| Error::other("refused"))
                    })
                });
                if let Some(result) = done {
                    assert_eq!(result.is_ok(), confirmed);
                    assert!(steps > 2 * FILES.len());
                    break;
                }
                // A check changes nothing and still says what is missing.
                let before = f.verify().unwrap();
                assert!(leftover(&f.dest).unwrap().is_some());
                assert_eq!(f.verify().unwrap(), before);
                recover(&f.dest).unwrap();
                assert_eq!(leftover(&f.dest).unwrap(), None);
                if f.verify().unwrap() == "19|0|0|0|" {
                    assert!(confirmed);
                    finished += 1;
                } else {
                    for i in (0..FILES.len()).filter(|&i| i != ADDED) {
                        assert_eq!(fs::read(entry(&f.dest, i)).unwrap(), old(i));
                    }
                    kept += 1;
                }
                f.install().unwrap();
                assert_eq!(f.verify().unwrap(), "19|0|0|0|");
            }
            assert!(kept > FILES.len());
            assert_eq!(finished > FILES.len(), confirmed);
        }
    }

    #[test]
    fn a_power_cut_while_undoing_an_update_never_loses_the_earlier_files() {
        for steps in 0.. {
            let f = Example::new();
            for i in 0..FILES.len() {
                fs::write(entry(&f.dest, i), format!("old {i}")).unwrap();
            }
            let cut = with_power_for(2 * FILES.len() - 3, || f.install());
            assert!(cut.is_none());
            let done = with_power_for(steps, || recover(&f.dest));
            if done.is_none() {
                recover(&f.dest).unwrap();
            }
            for i in 0..FILES.len() {
                assert_eq!(
                    fs::read(entry(&f.dest, i)).unwrap(),
                    format!("old {i}").into_bytes()
                );
            }
            assert!(!f.dest.join(TRANSACTION).exists());
            if done.is_some() {
                assert!(steps > FILES.len());
                break;
            }
        }
    }

    #[test]
    fn a_payload_that_was_only_partly_copied_is_cleared() {
        let f = Example::new();
        f.install().unwrap();
        let work = f.dest.join(TRANSACTION);
        fs::create_dir(&work).unwrap();
        recover(&f.dest).unwrap();
        assert!(!work.exists());
        fs::create_dir_all(work.join("new/Languages")).unwrap();
        fs::write(entry(&work.join("new"), 0), b"part").unwrap();
        assert_eq!(leftover(&f.dest).unwrap(), Some(false));
        assert_eq!(f.verify().unwrap(), "19|0|0|0|");
        recover(&f.dest).unwrap();
        assert!(!work.exists());
        assert_eq!(f.verify().unwrap(), "19|0|0|0|");
    }

    // A program that is still running can be moved but not deleted.
    #[test]
    fn an_old_copy_still_in_use_never_fails_or_blocks_an_update() {
        let f = Example::new();
        for i in [0, 3, UNINSTALLER] {
            fs::write(entry(&f.dest, i), b"old").unwrap();
        }
        let old = f.dest.join(TRANSACTION).join("old");
        let busy = entry(&old, 0);
        let report = transact(&f.dest, &f.src, &f.hashes, || {
            // A folder can't be deleted as a file either.
            fs::remove_file(&busy)?;
            fs::create_dir(&busy)
        });
        assert_eq!(report.unwrap(), "19|0");
        assert_eq!(f.verify().unwrap(), "19|0|0|0|");
        assert!(busy.exists() && !entry(&old, 3).exists());
        fs::remove_dir(&busy).unwrap();
        fs::write(&busy, b"old").unwrap();
        assert_eq!(leftover(&f.dest).unwrap(), Some(true));
        // The old copy never comes back.
        recover(&f.dest).unwrap();
        assert!(!f.dest.join(TRANSACTION).exists());
        assert_eq!(f.verify().unwrap(), "19|0|0|0|");
        assert_eq!(f.install().unwrap(), "1|18");
    }

    #[test]
    fn a_file_installed_again_after_an_interruption_is_kept() {
        let f = Example::new();
        fs::write(entry(&f.dest, 0), b"old").unwrap();
        assert!(with_power_for(1, || f.install()).is_none());
        assert!(!entry(&f.dest, 0).exists());
        fs::write(entry(&f.dest, 0), b"another").unwrap();
        recover(&f.dest).unwrap();
        assert_eq!(fs::read(entry(&f.dest, 0)).unwrap(), b"another");
        assert!(!f.dest.join(TRANSACTION).exists());
    }

    #[test]
    fn anything_unknown_in_the_transaction_folder_is_left_alone() {
        for unknown in ["note.txt", "old/note.txt", "new/Languages/note.txt"] {
            let f = Example::new();
            fs::write(entry(&f.dest, 0), b"old").unwrap();
            assert!(with_power_for(1, || f.install()).is_none());
            let work = f.dest.join(TRANSACTION);
            let note = unknown
                .split('/')
                .fold(work.clone(), |p, name| p.join(name));
            fs::write(&note, b"keep").unwrap();
            assert!(leftover(&f.dest).is_err());
            assert!(recover(&f.dest).is_err());
            assert!(discard(&f.dest).is_err());
            assert!(f.install().is_err());
            assert_eq!(fs::read(&note).unwrap(), b"keep");
            assert_eq!(fs::read(entry(&work.join("old"), 0)).unwrap(), b"old");
            fs::remove_file(note).unwrap();
            assert_eq!(f.verify().unwrap()[..5], *"0|19|");
            discard(&f.dest).unwrap();
            assert!(!work.exists() && !entry(&f.dest, 0).exists());
            discard(&f.dest).unwrap();
        }
    }

    #[test]
    fn unexpected_hard_link_stops_a_partial_update_and_rolls_back() {
        let f = Example::new();
        fs::write(entry(&f.dest, 0), b"before").unwrap();
        let other = f.root.join("other");
        fs::write(&other, b"keep").unwrap();
        fs::hard_link(&other, entry(&f.dest, 7)).unwrap();
        assert!(f.install().is_err());
        assert_eq!(fs::read(&other).unwrap(), b"keep");
        assert_eq!(fs::read(entry(&f.dest, 0)).unwrap(), b"before");
        assert!(!entry(&f.dest, 1).exists());
        assert!(f.verify().unwrap().starts_with("0|17|1|1|"));
        assert!(!f.dest.join(TRANSACTION).exists());
    }

    // A moved profile or temporary folder leaves a link in its place.
    #[cfg(unix)]
    #[test]
    fn a_payload_behind_a_link_is_installed_and_checked() {
        let f = Example::new();
        let link = f.root.join("profile");
        std::os::unix::fs::symlink(&f.root, &link).unwrap();
        let source = link.join("incoming");
        assert!(pin_tree(&source, false).is_err());
        let report = transact(&f.dest, &source, &f.hashes, || Ok(()));
        assert_eq!(report.unwrap(), "19|0");
        let report = audit(&f.dest, &source, &f.hashes, |_, _| true);
        assert_eq!(report.unwrap(), "19|0|0|0|");
        // Setup's own folder still can't be anything but a folder.
        fs::remove_dir_all(source.join("Languages")).unwrap();
        std::os::unix::fs::symlink(&f.dest, f.src.join("Languages")).unwrap();
        assert!(transact(&f.dest, &source, &f.hashes, || Ok(())).is_err());
        assert!(audit(&f.dest, &source, &f.hashes, |_, _| true).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn never_follow_a_redirected_transaction_folder() {
        let f = Example::new();
        std::os::unix::fs::symlink(&f.src, f.dest.join(TRANSACTION)).unwrap();
        assert!(leftover(&f.dest).is_err());
        assert!(recover(&f.dest).is_err());
        assert!(discard(&f.dest).is_err());
        assert!(f.install().is_err());
        assert!(entry(&f.src, 0).exists());
    }

    #[cfg(unix)]
    #[test]
    fn never_follow_a_redirected_languages_folder() {
        let f = Example::new();
        let languages = f.dest.join("Languages");
        fs::remove_dir(&languages).unwrap();
        std::os::unix::fs::symlink(&f.src, &languages).unwrap();
        assert!(f.install().is_err());
        assert!(f.verify().is_err());
    }
}
