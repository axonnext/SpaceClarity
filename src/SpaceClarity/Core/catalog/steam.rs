//! A bounded Valve KeyValues reader for local Steam manifests. Duplicate keys are rejected.
use super::*;
use crate::Core::threads::{self, Lanes};
use std::io::Read;

const MAX_DOC: usize = 4 * 1024 * 1024;

#[derive(Debug)]
pub(crate) enum Value {
    Text(String),
    Object(Vec<(String, Value)>),
}

impl Value {
    pub(crate) fn object(&self) -> Option<&[(String, Value)]> {
        match self {
            Self::Object(items) => Some(items),
            _ => None,
        }
    }
    pub(crate) fn get(&self, name: &str) -> Option<&Value> {
        self.object()?
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v)
    }
    pub(crate) fn string(&self) -> Option<&str> {
        if let Self::Text(v) = self {
            Some(v)
        } else {
            None
        }
    }
    pub(crate) fn field(&self, name: &str) -> Option<&str> {
        self.get(name)?.string()
    }
}

#[derive(PartialEq)]
enum Token {
    Atom(String),
    Open,
    Close,
}
struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn token(&mut self) -> Result<Option<Token>, ()> {
        loop {
            while self
                .bytes
                .get(self.pos)
                .is_some_and(u8::is_ascii_whitespace)
            {
                self.pos += 1;
            }
            if !self.bytes[self.pos..].starts_with(b"//") {
                break;
            }
            self.pos += 2;
            while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
                self.pos += 1;
            }
        }
        let Some(&b) = self.bytes.get(self.pos) else {
            return Ok(None);
        };
        self.pos += 1;
        match b {
            b'{' => Ok(Some(Token::Open)),
            b'}' => Ok(Some(Token::Close)),
            b'"' => {
                let mut v = Vec::new();
                while let Some(&c) = self.bytes.get(self.pos) {
                    self.pos += 1;
                    if c == b'"' {
                        return Ok(Some(Token::Atom(String::from_utf8(v).map_err(|_| ())?)));
                    }
                    if c == b'\\'
                        && self
                            .bytes
                            .get(self.pos)
                            .is_some_and(|b| matches!(b, b'"' | b'\\'))
                    {
                        v.push(self.bytes[self.pos]);
                        self.pos += 1;
                    } else if c == 0 {
                        return Err(());
                    } else {
                        v.push(c);
                    }
                }
                Err(())
            }
            _ => {
                let start = self.pos - 1;
                while let Some(&c) = self.bytes.get(self.pos) {
                    if c.is_ascii_whitespace() || matches!(c, b'{' | b'}' | b'"') {
                        break;
                    }
                    self.pos += 1;
                }
                let raw = &self.bytes[start..self.pos];
                if raw.contains(&0) {
                    return Err(());
                }
                Ok(Some(Token::Atom(
                    std::str::from_utf8(raw).map_err(|_| ())?.into(),
                )))
            }
        }
    }

    fn object(&mut self, depth: u8) -> Result<Value, ()> {
        if depth > 24 {
            return Err(());
        }
        let mut fields = vec![];
        let mut seen = HashSet::new();
        loop {
            let name = match self.token()? {
                Some(Token::Atom(s)) => s,
                None if depth == 0 => break,
                Some(Token::Close) if depth > 0 => break,
                _ => return Err(()),
            };
            if !seen.insert(name.to_ascii_lowercase()) {
                return Err(());
            }
            let val = match self.token()? {
                Some(Token::Atom(s)) => Value::Text(s),
                Some(Token::Open) => self.object(depth + 1)?,
                _ => return Err(()),
            };
            fields.push((name, val));
        }
        Ok(Value::Object(fields))
    }
}

pub(crate) fn parse(bytes: &[u8]) -> Option<Value> {
    if bytes.len() > MAX_DOC {
        return None;
    }
    let mut p = Parser {
        bytes: bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes),
        pos: 0,
    };
    p.object(0).ok()
}

fn read(path: &Path) -> Option<Value> {
    if !trusted(path) {
        return None;
    }
    let parents = hold(path.parent()?)?;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        options
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ);
    }
    let file = options.open(path).ok()?;
    #[cfg(windows)]
    crate::Core::spacemap::verify_read_path(&file, path).ok()?;
    let metadata = file.metadata().ok()?;
    if is_link(&metadata) || !metadata.is_file() || metadata.len() > MAX_DOC as u64 {
        return None;
    }
    let mut bytes = vec![];
    file.take((MAX_DOC + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    crate::Core::spacemap::revalidate_read_directories(&parents).ok()?;
    parse(&bytes)
}

pub(crate) fn safe_name(dir: &str) -> bool {
    if dir.is_empty()
        || dir.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || dir.ends_with([' ', '.'])
        || dir.chars().any(char::is_control)
    {
        return false;
    }
    !crate::Core::engine::fs_guard::is_dos_device(std::ffi::OsStr::new(dir))
}

struct Game {
    id: u32,
    name: String,
    dir: String,
    last_played: Option<u64>,
}

fn game(doc: &Value, expected_id: u32, now: u64) -> Option<Game> {
    let v = doc.get("AppState")?;
    let id = v.field("appid")?.parse::<u32>().ok()?;
    if id == 0 || id == 228980 || id != expected_id {
        return None;
    }
    let dir = v.field("installdir")?;
    if !safe_name(dir) {
        return None;
    }
    let name = v.field("name")?;
    if name.is_empty() || name.chars().any(char::is_control) {
        return None;
    }
    let size = v.field("SizeOnDisk")?.parse::<u64>().ok()?;
    if size < 1024 * MIB {
        return None;
    }
    // Steam does not always record this field. Unknown play dates stay
    // explicitly labelled and require the same manual choice as dated games.
    let last_played = v
        .field("LastPlayed")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|&timestamp| timestamp != 0);
    if last_played.is_some_and(|s| s > now.saturating_sub(60 * DAY)) {
        return None;
    }
    Some(Game {
        id,
        name: name.to_owned(),
        dir: dir.to_owned(),
        last_played,
    })
}

/// Steam's own folder and its other libraries. Some may be listed twice.
fn libraries(root: &Path) -> Vec<PathBuf> {
    let mut libraries = vec![root.to_path_buf()];
    if let Some(doc) = read(&root.join("steamapps/libraryfolders.vdf")) {
        if let Some(values) = doc.get("libraryfolders").and_then(Value::object) {
            for (idx, val) in values {
                if idx.parse::<u32>().is_err() {
                    continue;
                }
                if let Some(p) = val.field("path").or_else(|| val.string()) {
                    let candidate = PathBuf::from(p);
                    if candidate
                        .components()
                        .any(|c| matches!(c, std::path::Component::ParentDir))
                        || !candidate.is_absolute()
                    {
                        continue;
                    }
                    // A local Steam library must have a normal drive-letter prefix, never a device or UNC namespace.
                    #[cfg(windows)]
                    if !matches!(candidate.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
                    {
                        continue;
                    }
                    if trusted(&candidate.join("steamapps")) {
                        libraries.push(candidate);
                    }
                }
            }
        }
    }
    libraries
}

/// Read the manifests in a library's `steamapps` folder. `None` if the folder
/// can't be read.
fn manifests<R: Send>(
    apps: &Path,
    stop: &AtomicBool,
    read_one: impl Fn(&Value, u32) -> Option<R> + Sync,
) -> Option<Vec<R>> {
    let _guard = hold(apps)?;
    let entries = fs::read_dir(apps).ok()?;
    let manifests: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let filename = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let id = filename
                .strip_prefix("appmanifest_")?
                .strip_suffix(".acf")?
                .parse::<u32>()
                .ok()?;
            Some((id, entry.path()))
        })
        .collect();
    let mut lanes = Lanes::default();
    let lane = lanes.drive(apps);
    let found = threads::map_lanes(
        lanes.media,
        manifests.len(),
        |_| lane,
        |i| {
            let (id, path) = &manifests[i];
            if cancelled(stop) {
                return None;
            }
            read_one(&read(path)?, *id)
        },
    );
    Some(found.into_iter().flatten().collect())
}

/// The name and folder of every installed game.
pub(super) fn installed(root: &Path, stop: &AtomicBool) -> Vec<(String, PathBuf)> {
    let mut seen = HashSet::new();
    let mut games = Vec::new();
    for library in libraries(root) {
        let apps = library.join("steamapps");
        if cancelled(stop) || !trusted(&apps) || !seen.insert(folded(&library)) {
            continue;
        }
        let found = manifests(&apps, stop, |doc, expected| {
            let app = doc.get("AppState")?;
            let id = app.field("appid")?.parse::<u32>().ok()?;
            let dir = app.field("installdir").filter(|dir| safe_name(dir))?;
            let name = app.field("name")?;
            let shown = !name.trim().is_empty() && !name.chars().any(char::is_control);
            (id == expected && shown).then(|| (name.to_owned(), apps.join("common").join(dir)))
        });
        games.extend(found.unwrap_or_default());
    }
    games
}

pub(super) fn discover(c: &mut Catalogue<'_>, root: &Path) {
    let now = c
        .now
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut seen_lib = HashSet::new();
    let mut seen_games = HashSet::new();
    for lib in libraries(root) {
        if cancelled(c.stop) {
            return;
        }
        let apps = lib.join("steamapps");
        if !trusted(&apps) || !seen_lib.insert(folded(&lib)) {
            continue;
        }
        c.cache(
            "Shader caches",
            "Steam shader cache",
            apps.join("shadercache"),
        );
        let Some(games) = manifests(&apps, c.stop, |doc, id| game(doc, id, now)) else {
            continue;
        };
        if cancelled(c.stop) {
            return;
        }
        for g in games {
            if !seen_games.insert(g.id) {
                continue;
            }
            let detail = match g.last_played {
                Some(t) => format!(
                    "Last played {} days ago. Steam will handle the uninstallation.",
                    (now - t) / DAY
                ),
                None => "No play date recorded. Steam will handle the uninstallation.".into(),
            };
            c.add(
                "Steam games",
                &g.name,
                &detail,
                apps.join("common").join(g.dir),
                Action::Steam(g.id),
                false,
                0,
                // The 1 GiB criterion applies to Steam's manifest. A measurement
                // of the readable installation files may be smaller.
                0,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn libraries_and_nested_fields() {
        let doc = parse(
            br#"// generated
            "libraryfolders" { "0" { "path" "D:\\Steam Library" "apps" { "123" "0" } } }"#,
        )
        .unwrap();
        assert_eq!(
            doc.get("libraryfolders")
                .unwrap()
                .get("0")
                .unwrap()
                .field("path"),
            Some(r"D:\Steam Library")
        );
        assert!(parse(b"x { a 1 A 2 }").is_none());
        assert!(parse(b"x { nested { }").is_none());
    }
    #[test]
    fn steam_uses_the_manifest_size_and_keeps_unknown_play_dates_distinct() {
        let now = 1_800_000_000;
        let manifest = |size: u64, last: &str| {
            let text = format!(
                r#"AppState {{ appid 70 name "Test game" installdir "Test game" SizeOnDisk {size} {last} }}"#
            );
            game(&parse(text.as_bytes()).unwrap(), 70, now)
        };
        let gib = 1_u64 << 30;
        assert!(manifest(gib - 1, "").is_none());
        for last in ["", "LastPlayed 0", "LastPlayed -1", "LastPlayed invalid"] {
            assert_eq!(manifest(gib, last).unwrap().last_played, None);
        }
        let cutoff = now - 60 * DAY;
        assert_eq!(
            manifest(gib, &format!("LastPlayed {cutoff}"))
                .unwrap()
                .last_played,
            Some(cutoff)
        );
        assert!(manifest(gib, &format!("LastPlayed {}", cutoff + 1)).is_none());
        assert!(manifest(gib, &format!("LastPlayed {}", now + 1)).is_none());
    }

    #[test]
    fn manifest_validates_id_size_age_and_folder() {
        let d = parse(br#"AppState { appid 70 name "Half-Life" installdir "Half-Life" SizeOnDisk 1073741824 LastPlayed 12345 }"#).unwrap();
        assert!(game(&d, 70, 12345 + 60 * DAY).is_some());
        assert!(game(&d, 71, 12345 + 60 * DAY).is_none());
        assert!(game(&d, 70, 12345 + 59 * DAY).is_none());
        for n in [
            ".",
            "..",
            "folder/escape",
            r"C:\folder",
            "com1.txt",
            "LPT0.dat",
            "CoM¹ .bin",
            "NUL .log",
            "a:b",
            "folder.",
        ] {
            assert!(!safe_name(n));
        }
    }
}
