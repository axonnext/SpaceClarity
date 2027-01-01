//! Read the installed language directory once at launch. UI labels can change
//! independently of the identifiers used by scans and persisted reports.
use crate::Core::threads;
use serde_axon::Value;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::Path,
    sync::{OnceLock, RwLock},
};

const KEYS: &[(&str, &str)] = include!("language_keys.rs");
const ENGLISH: &str = include_str!("../../../Languages/en.axn2");
type Strings = HashMap<&'static str, String>;

#[derive(Debug)]
struct Problem {
    reason: &'static str,
    context: String,
}
impl Problem {
    fn new(reason: &'static str, context: impl Into<String>) -> Self {
        Self {
            reason,
            context: context.into(),
        }
    }
}

struct Source {
    code: String,
    name: String,
    credit: String,
    unchanged: BTreeSet<String>,
    fields: BTreeMap<String, Value>,
}

fn normalise(code: &str) -> String {
    code.replace('_', "-").to_ascii_lowercase()
}
fn valid_code(code: &str) -> bool {
    let mut parts = code.split(['-', '_']);
    let first = parts.next().unwrap_or_default();
    (2..=8).contains(&first.len())
        && first.bytes().all(|c| c.is_ascii_alphabetic())
        && !matches!(normalise(code).as_str(), "auto" | "system")
        && parts.all(|s| (1..=8).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric()))
}

fn parse(source: &str) -> Result<Source, Problem> {
    const BAD: &str = "Invalid language file";
    if !source.starts_with("axondoc") {
        return Err(Problem::new(BAD, "axondoc"));
    }
    let mut options = serde_axon::Options::default();
    options.allow_header_profiles = false;
    options.limits.max_depth = 16;
    let Value::Node(doc) = serde_axon::from_str_value_with(source, options).map_err(|e| {
        Problem::new(
            BAD,
            format!("{} ({}:{})", e.category.as_str(), e.line, e.column),
        )
    })?
    else {
        return Err(Problem::new(BAD, "axondoc"));
    };
    if doc.name != "axondoc"
        || doc.style != serde_axon::NodeStyle::Brace
        || !doc.children.is_empty()
    {
        return Err(Problem::new(BAD, "axondoc"));
    }
    let mut fields = BTreeMap::new();
    let mut meta = None;
    for (section, value) in doc.attributes {
        if section == "language" {
            meta = Some(value);
            continue;
        }
        let Value::Map(entries) = value else {
            return Err(Problem::new(BAD, section));
        };
        for (key, value) in entries {
            let Value::String(key) = key else {
                return Err(Problem::new(BAD, section));
            };
            if section.contains('.')
                || key.contains('.')
                || fields.insert(format!("{section}.{key}"), value).is_some()
            {
                return Err(Problem::new(BAD, format!("{section}.{key}")));
            }
        }
    }
    let meta = meta.ok_or_else(|| Problem::new(BAD, "language"))?;
    let required = |key| match meta.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() && !s.contains(char::is_control) => {
            Ok(s.trim().to_owned())
        }
        _ => Err(Problem::new(BAD, format!("language.{key}"))),
    };
    let code = required("code")?;
    if !valid_code(&code) {
        return Err(Problem::new(BAD, "language.code"));
    }
    let credit = match meta.get("translator") {
        None => String::new(),
        Some(Value::String(s)) => s.trim().to_owned(),
        _ => return Err(Problem::new(BAD, "language.translator")),
    };
    let mut unchanged = BTreeSet::new();
    match meta.get("same_as_english") {
        None => (),
        Some(Value::List(list)) => {
            for v in list {
                let Value::String(s) = v else {
                    return Err(Problem::new(BAD, "language.same_as_english"));
                };
                unchanged.insert(s.clone());
            }
        }
        _ => return Err(Problem::new(BAD, "language.same_as_english")),
    }
    Ok(Source {
        code,
        name: required("name")?,
        credit,
        unchanged,
        fields,
    })
}

struct Pack {
    code: String,
    name: String,
    credit: String,
    words: Strings,
    problems: Vec<Problem>,
}

fn validate<'a>(
    value: Option<&'a Value>,
    english: &str,
    identical_ok: bool,
) -> Result<&'a str, &'static str> {
    let Some(value) = value else {
        return Err("Missing translation");
    };
    let Value::String(s) = value else {
        return Err("Invalid text");
    };
    if s.trim().is_empty() {
        return Err("Blank translation");
    }
    if s.contains('\0') {
        return Err("Invalid text");
    }
    let count = s.matches("{}").count();
    let expected = english.matches("{}").count();
    if count > expected || s.split("{}").any(|p| p.contains(['{', '}'])) {
        return Err("Invalid placeholder");
    }
    if count < expected {
        return Err("Missing placeholder");
    }
    if !identical_ok && s.trim() == english.trim() {
        return Err("Unchanged English");
    }
    Ok(s)
}

impl Pack {
    fn checked(mut source: Source, english: &Strings) -> Self {
        let mut words = Strings::new();
        let mut problems = Vec::new();
        let is_english = source.code.eq_ignore_ascii_case("en");
        for &(key, id) in KEYS {
            let reference = &english[key];
            let field = source.fields.remove(id);
            let identical_ok = is_english
                || (source.unchanged.contains(id)
                    && matches!(&field,Some(Value::String(s)) if s==reference));
            match validate(field.as_ref(), reference, identical_ok) {
                Ok(s) => {
                    words.insert(key, s.to_owned());
                }
                Err(reason) => problems.push(Problem::new(reason, format!("{id}  ·  {reference}"))),
            }
        }
        problems.extend(
            source
                .fields
                .into_keys()
                .map(|key| Problem::new("Unknown key", key)),
        );
        Self {
            code: source.code,
            name: source.name,
            credit: source.credit,
            words,
            problems,
        }
    }
    fn summary(&self, remaining: &str) -> String {
        let total = KEYS.len();
        let count = self.words.len();
        let number = |n: usize| super::number(n as u128);
        let mut line = format!(
            "{} · {}/{} · {}%",
            self.name,
            number(count),
            number(total),
            count * 100 / total
        );
        if count < total {
            line.push_str(&format!(" · {} {remaining}", number(total - count)));
        }
        line
    }
}

/// The largest language file SpaceClarity reads. Each shipped file is
/// under 120 KiB. A larger file is reported and skipped before it is read in
/// full, so it never slows a launch, and every other language still loads.
const PACK_LIMIT: u64 = 1024 * 1024;
const TOO_LARGE: &str = "Language file too large";

fn read_pack(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let file = fs::File::open(path)?;
    let too_large = || {
        std::io::Error::new(
            std::io::ErrorKind::FileTooLarge,
            format!("{} bytes at most", PACK_LIMIT),
        )
    };
    if file.metadata()?.len() > PACK_LIMIT {
        return Err(too_large());
    }
    let mut text = String::new();
    file.take(PACK_LIMIT + 1).read_to_string(&mut text)?;
    if text.len() as u64 > PACK_LIMIT {
        return Err(too_large());
    }
    Ok(text)
}

#[derive(Default)]
struct Catalogue {
    builtin: Strings,
    packs: Vec<Pack>,
    errors: Vec<Problem>,
}

impl Catalogue {
    fn discover(dir: &Path) -> Self {
        let mut errors = Vec::new();
        let mut files = Vec::new();
        match fs::read_dir(dir) {
            Err(e) => errors.push(Problem::new(
                "Language file unavailable",
                format!("Languages · {e}"),
            )),
            Ok(list) => {
                for entry in list {
                    let entry = match entry {
                        Ok(entry) => entry,
                        Err(e) => {
                            errors.push(Problem::new("Language file unavailable", e.to_string()));
                            continue;
                        }
                    };
                    let path = entry.path();
                    if !path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("axn2"))
                    {
                        continue;
                    }
                    let filename = entry.file_name().to_string_lossy().into_owned();
                    match entry.file_type() {
                        Ok(t) if t.is_file() => files.push((filename, path)),
                        Ok(t) if t.is_dir() => (),
                        _ => errors.push(Problem::new("Language file unavailable", filename)),
                    }
                }
            }
        }
        files.sort();
        let contents = threads::map(files.len(), |i| read_pack(&files[i].1));
        let names = files.into_iter().map(|(name, _)| name);
        let mut result = Self::load(names.zip(contents));
        result.errors.extend(errors);
        result
    }

    fn load(files: impl IntoIterator<Item = (String, std::io::Result<String>)>) -> Self {
        // Only the English source compiled with this binary defines required keys.
        let master = parse(ENGLISH).expect("embedded English catalogue");
        let builtin: Strings = KEYS
            .iter()
            .map(|&(key, id)| {
                let Value::String(s) = &master.fields[id] else {
                    panic!("invalid embedded key {id}")
                };
                (key, s.clone())
            })
            .collect();
        let mut errors = Vec::new();
        let mut groups = BTreeMap::<String, Vec<(String, Source)>>::new();
        let files: Vec<_> = files.into_iter().collect();
        let sources = threads::map(files.len(), |i| {
            let content = files[i].1.as_ref();
            content
                .map_err(|e| {
                    if e.kind() == std::io::ErrorKind::FileTooLarge {
                        Problem::new(TOO_LARGE, e.to_string())
                    } else {
                        Problem::new("Language file unavailable", e.to_string())
                    }
                })
                .and_then(|text| parse(text))
        });
        for ((name, _), source) in files.into_iter().zip(sources) {
            let src = match source {
                Ok(src) => src,
                Err(mut err) => {
                    err.context = format!("{name} · {}", err.context);
                    errors.push(err);
                    continue;
                }
            };
            groups
                .entry(normalise(&src.code))
                .or_default()
                .push((name, src));
        }
        let mut packs = Vec::new();
        let mut english = Pack {
            code: "en".into(),
            name: master.name,
            credit: String::new(),
            words: Strings::new(),
            problems: vec![],
        };
        for (code, mut group) in groups {
            if group.len() > 1 {
                for (name, _) in group {
                    errors.push(Problem::new(
                        "Duplicate language code",
                        format!("{name} · {code}"),
                    ));
                }
                continue;
            }
            let (name, src) = group.pop().unwrap();
            let stem = name.rsplit_once('.').map_or("", |(s, _)| s);
            if normalise(stem) != code {
                errors.push(Problem::new(
                    "Language code mismatch",
                    format!("{name} · {}", src.code),
                ));
                continue;
            }
            let pack = Pack::checked(src, &builtin);
            if code == "en" {
                english = pack;
            } else {
                packs.push(pack);
            }
        }
        if english.words.is_empty() && english.problems.is_empty() {
            errors.push(Problem::new("Language file unavailable", "en.axn2"));
        }
        packs.sort_by_cached_key(|pack| {
            (normalise(&pack.code) != "fr-ca", pack.name.to_lowercase())
        });
        packs.insert(0, english);
        Self {
            builtin,
            packs,
            errors,
        }
    }

    fn find(&self, tag: &str) -> Option<usize> {
        let tag = normalise(tag);
        self.packs.iter().position(|p| normalise(&p.code) == tag)
    }

    fn select(&self, tag: &str, system: impl FnOnce() -> String) -> Selection {
        if !matches!(tag, "" | "auto" | "system") {
            return match self.find(tag) {
                Some(index) => Selection {
                    index,
                    missing: None,
                },
                None => Selection {
                    index: 0,
                    missing: Some(tag.into()),
                },
            };
        }
        let sys = system();
        let locale = normalise(sys.split(['.', '@']).next().unwrap_or_default());
        let base = locale.split('-').next().unwrap_or_default();
        let index = self
            .find(&locale)
            .or_else(|| {
                if locale == "zh-hans" {
                    self.find("zh-CN")
                } else {
                    None
                }
            })
            .or_else(|| self.find(base))
            .unwrap_or(0);
        Selection {
            index,
            missing: None,
        }
    }

    fn lookup(&self, key: &str, index: usize) -> Option<&str> {
        self.packs[index]
            .words
            .get(key)
            .or_else(|| self.packs[0].words.get(key))
            .or_else(|| self.builtin.get(key))
            .map(String::as_str)
    }

    /// The key of a text that one of the languages shows as it is.
    fn key_of(&self, text: &str) -> Option<&'static str> {
        KEYS.iter().map(|&(key, _)| key).find(|key| {
            (0..self.packs.len()).any(|index| self.lookup(key, index) == Some(text))
        })
    }

    // Translate only known application diagnostics. Keep the original technical
    // wording for English and incomplete language packs, and never translate an
    // embedded path or a system-supplied explanation by substring replacement.
    fn diagnostic(&self, message: &str, index: usize) -> String {
        if index == 0 {
            return message.to_owned();
        }
        let words = &self.packs[index].words;
        if let Some(text) = words.get(message) {
            return text.clone();
        }
        for intro in [
            "Could not check Windows Update.",
            "Windows could not verify whether SpaceClarity is running as an administrator. Try again.",
            "Could not open through the standard Windows desktop. Start Explorer or reopen SpaceClarity without administrator privileges.",
        ] {
            if let Some(detail) = message
                .strip_prefix(intro)
                .and_then(|v| v.strip_prefix(' '))
                && let Some(text) = words.get(intro)
            {
                return format!("{text} {detail}");
            }
        }
        if let Some(code) = message.strip_prefix("Windows command exited with code ")
            && code.parse::<u32>().is_ok()
            && let Some(text) = words.get("Windows command exited with code {}")
        {
            return text.replacen("{}", code, 1);
        }
        // Advice that names a folder keeps the folder exactly as written.
        #[cfg(windows)]
        if let Some((before, after)) =
            crate::Core::storage::ACCOUNT_FOLDER_RECOVERY.split_once("{}")
            && let Some(folder) = message
                .strip_prefix(before)
                .and_then(|rest| rest.strip_suffix(after))
            && let Some(text) = words.get(crate::Core::storage::ACCOUNT_FOLDER_RECOVERY)
        {
            return text.replacen("{}", folder, 1);
        }
        let key = match message {
            "The selected item is too large for the Recycle Bin." => {
                "The item was too large for the Recycle Bin."
            }
            "Missing installer folder." | "Installer selection unavailable." => {
                "Choose the installer again."
            }
            "Missing executable folder" => "Missing installation folder.",
            "Expected a local, non-device path"
            | "Expected a local disk"
            | "Expected an absolute local path"
            | "Expected a local SpaceClarity data path"
            | "Expected a local, ordinary data folder." => "Expected a local absolute path",
            "Quote in shell path"
            | "Quote in shell target"
            | "Invalid inventory path"
            | "An ancestor is not a directory" => "Unexpected path component",
            "Expected an ordinary current-user SpaceClarity file or directory"
            | "Cannot identify a regular file or directory"
            | "Missing legacy directory identity"
            | "Opened path does not match the requested location" => {
                "The location could not be verified."
            }
            "Expected a read-only regular cache file"
            | "expected a regular AXON file"
            | "expected a regular output file" => "Expected an ordinary file",
            "Linked or special object" => "Linked or offline file",
            "Directory has no stable file identifier" => {
                "Filesystem did not supply a stable file identifier"
            }
            "Document changed during migration"
            | "The selected item has changed"
            | "Object changed while opening it"
            | "Directory entry changed during discovery"
            | "Directory changed during access" => "The entry changed during the scan.",
            "document changed while opening it" => "Document changed while reading",
            "Oversized SpaceClarity document"
            | "Oversized document"
            | "Report batch exceeds the supported size" => {
                "AXON document exceeds the supported file size"
            }
            "Expected a native AXON date and time for created" => "Invalid scan time",
            "Unexpected report rows"
            | "Missing report list"
            | "Unclosed report list"
            | "Unexpected report list"
            | "Unexpected report header"
            | "Inconsistent Disk Atlas drive measurements" => {
                "The scan report has an invalid structure."
            }
            "Expected an AXON Next document."
            | "Expected an axondoc document."
            | "an AXON Next document must start with axondoc{" => {
                "Expected an AXON Next document beginning with axondoc."
            }
            "Skipped directory entry" => "The entry could not be read.",
            "Invalid directory enumeration record" | "File listing stopped" => {
                "The directory listing could not be completed."
            }
            "Installation history unavailable" => "Could not read installation history.",
            _ => return message.to_owned(),
        };
        words
            .get(key)
            .cloned()
            .unwrap_or_else(|| message.to_owned())
    }

    fn translate(&self, key: &str, index: usize) -> String {
        if let Some(s) = self.lookup(key, index) {
            return s.to_owned();
        }
        // Saved scan descriptions remain language-independent. Reports from
        // 0.14.9 and earlier called an installer's age its download date; it
        // was always the file's age on this PC, and is shown as such.
        for (saved, template) in [
            (
                "Last played {} days ago. Steam will handle the uninstallation.",
                "Last played {} days ago. Steam will handle the uninstallation.",
            ),
            (
                "Added or changed {} days ago.",
                "Added or changed {} days ago.",
            ),
            ("Downloaded {} days ago.", "Added or changed {} days ago."),
            ("Untouched for {} days.", "Untouched for {} days."),
            (
                "Last changed {} days ago. Review for saved data.",
                "Last changed {} days ago. Review for saved data.",
            ),
            (
                "Last changed {} days ago. Inspection only.",
                "Last changed {} days ago. Inspection only.",
            ),
        ] {
            if let Some((start, end)) = saved.split_once("{}")
                && let Some(days) = key.strip_prefix(start).and_then(|s| s.strip_suffix(end))
                && days.parse::<u64>().is_ok()
            {
                let singular;
                let lookup = if days == "1" {
                    singular = template.replace("days", "day");
                    singular.as_str()
                } else {
                    template
                };
                if let Some(text) = self.lookup(lookup, index) {
                    return text.replacen("{}", days, 1);
                }
            }
        }
        key.into()
    }
}

fn catalogue() -> &'static Catalogue {
    static CATALOGUE: OnceLock<Catalogue> = OnceLock::new();
    CATALOGUE.get_or_init(|| {
        #[cfg(test)]
        {
            fixtures()
        }
        #[cfg(not(test))]
        {
            match std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join("Languages")))
            {
                Some(dir) => Catalogue::discover(&dir),
                None => Catalogue::load([]),
            }
        }
    })
}

#[derive(Default)]
struct Selection {
    index: usize,
    missing: Option<String>,
}
static ACTIVE: RwLock<Selection> = RwLock::new(Selection {
    index: 0,
    missing: None,
});

#[cfg(windows)]
fn system_language() -> String {
    use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
    display_language(unsafe { GetUserDefaultUILanguage() })
}
#[cfg(windows)]
fn display_language(id: u16) -> String {
    use windows_sys::Win32::Globalization::LCIDToLocaleName;
    let mut name = [0u16; 85];
    let n = unsafe { LCIDToLocaleName(u32::from(id), name.as_mut_ptr(), name.len() as i32, 0) };
    if n <= 1 {
        String::new()
    } else {
        String::from_utf16_lossy(&name[..n as usize - 1])
    }
}
#[cfg(not(windows))]
fn system_language() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}

pub fn set_language(tag: &str) {
    let selected = catalogue().select(tag, system_language);
    *ACTIVE.write().unwrap() = selected;
}
pub fn t(key: &str) -> String {
    catalogue().translate(key, ACTIVE.read().unwrap().index)
}
/// The code of the language shown, in small letters.
pub(crate) fn language() -> String {
    normalise(&catalogue().packs[ACTIVE.read().unwrap().index].code)
}
/// A text in capital letters, for a heading.
pub(crate) fn capitals(text: &str) -> String {
    capitals_in(text, &language())
}
fn capitals_in(text: &str, language: &str) -> String {
    if language == "tr" {
        // Turkish has two of this letter, one with a dot and one without.
        text.replace('i', "İ").to_uppercase()
    } else {
        text.to_uppercase()
    }
}
/// The font that Windows itself uses for the language shown, if the usual one
/// doesn't have its characters. Japanese and Chinese write many of the same
/// characters differently, so they can't share a substitute.
pub(crate) fn font() -> &'static str {
    match language().as_str() {
        "ja" => "Yu Gothic UI",
        "ko" => "Malgun Gothic",
        "zh-cn" => "Microsoft YaHei UI",
        _ => "",
    }
}
/// A text from the language before, in the one shown now. `None` if it isn't
/// one of SpaceClarity's own texts, or has something else in it.
pub(crate) fn again(text: &str) -> Option<String> {
    catalogue().key_of(text).map(t)
}
pub(crate) fn diagnostic(error: impl std::fmt::Display) -> String {
    let message = error.to_string();
    catalogue().diagnostic(&message, ACTIVE.read().unwrap().index)
}
/// The order of two names in a list, by the rules of the language shown.
pub(crate) fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    let packs = &catalogue().packs;
    let code = packs[ACTIVE.read().unwrap().index].code.replace('_', "-");
    alphabetical(a, b, &code)
}

#[cfg(windows)]
fn alphabetical(a: &str, b: &str, language: &str) -> std::cmp::Ordering {
    use windows_sys::Win32::Globalization::{CompareStringEx, LINGUISTIC_IGNORECASE};
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let (first, second) = (wide(a), wide(b));
    // Windows has no rules for a language it doesn't know. The empty name
    // stands for the ones that apply everywhere.
    [language, ""]
        .into_iter()
        .find_map(|language| {
            // SAFETY: Every string ends with a zero, which a length of -1 asks for.
            let order = unsafe {
                CompareStringEx(
                    wide(language).as_ptr(),
                    LINGUISTIC_IGNORECASE,
                    first.as_ptr(),
                    -1,
                    second.as_ptr(),
                    -1,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                )
            };
            // 1, 2 and 3 are less, equal and greater. 0 is an error.
            (order > 0).then(|| order.cmp(&2))
        })
        .unwrap_or_else(|| a.cmp(b))
}

/// Without Windows' rules, letters come in the order of the plain ones.
#[cfg(not(windows))]
fn alphabetical(a: &str, b: &str, _: &str) -> std::cmp::Ordering {
    let plain = |text: &str| -> String {
        text.to_lowercase()
            .chars()
            .map(|letter| match letter {
                'à'..='å' | 'ā' | 'ă' | 'ą' | 'ạ'..='ặ' => 'a',
                'ç' | 'ć'..='č' => 'c',
                'ď' | 'đ' => 'd',
                'è'..='ë' | 'ē'..='ě' | 'ẹ'..='ệ' => 'e',
                'ì'..='ï' | 'ĩ'..='ı' | 'ỉ'..='ị' => 'i',
                'ñ' | 'ń'..='ň' => 'n',
                'ò'..='ö' | 'ø' | 'ō'..='ő' | 'ơ' | 'ọ'..='ợ' => 'o',
                'ù'..='ü' | 'ũ'..='ų' | 'ư' | 'ụ'..='ự' => 'u',
                'ý' | 'ÿ' | 'ỳ'..='ỹ' => 'y',
                'ё' => 'е',
                other => other,
            })
            .collect()
    };
    plain(a).cmp(&plain(b)).then_with(|| a.cmp(b))
}

/// A number and its noun as one phrase, so each language can word every
/// number correctly: `one` is the whole phrase for exactly one, such as
/// "1 file", and `many` the template for any other number, such as "{} files".
pub fn count(n: u128, one: &str, many: &str) -> String {
    count_shown(n == 1, &super::number(n), one, many)
}
/// As `count`, for a number already written out for display.
pub fn count_shown(one_item: bool, shown: &str, one: &str, many: &str) -> String {
    t(if one_item { one } else { many }).replacen("{}", shown, 1)
}
pub fn file_count(n: u64) -> String {
    count(n.into(), "1 file", "{} files")
}
pub fn confidence(level: &str) -> String {
    match level {
        "High" | "Moderate" | "Low" => t(&format!("{level} confidence")),
        _ => format!("{} {}", t(level), t("confidence")),
    }
}
pub fn menu() -> Vec<(String, String)> {
    std::iter::once(("auto".into(), t("Windows (Auto)")))
        .chain(
            catalogue()
                .packs
                .iter()
                .map(|p| (p.code.clone(), p.name.clone())),
        )
        .collect()
}
pub fn progress() -> String {
    let c = catalogue();
    let active = ACTIVE.read().unwrap();
    let p = &c.packs[active.index];
    let mut summary = p.summary(&c.translate("remaining", active.index));
    if !c.errors.is_empty()
        || active.missing.is_some()
        || p.problems.len() > KEYS.len() - p.words.len()
    {
        summary.push_str(" · !");
    }
    summary
}
pub fn details() -> Vec<String> {
    let c = catalogue();
    let active = ACTIVE.read().unwrap();
    let p = &c.packs[active.index];
    let tr = |key| c.translate(key, active.index);
    let mut rows = Vec::new();
    if let Some(code) = &active.missing {
        rows.push(format!("{} · {code}", tr("Language file unavailable")));
    }
    for error in &c.errors {
        rows.push(format!("{} · {}", tr(error.reason), error.context));
    }
    if !p.credit.is_empty() {
        rows.push(format!("{} · {}", tr("Translation credit"), p.credit));
    }
    for problem in &p.problems {
        rows.push(format!("{} · {}", tr(problem.reason), problem.context));
    }
    if rows.is_empty() {
        rows.push(tr("No issues found"));
    }
    rows
}

/// What a text is in every language, if it is one of SpaceClarity's own.
#[cfg(test)]
pub(crate) fn in_every_language(text: &str) -> Option<Vec<(String, String)>> {
    let c = catalogue();
    let known = KEYS.iter().any(|&(key, _)| key == text);
    let shown = |index: usize| (c.packs[index].code.clone(), c.translate(text, index));
    known.then(|| (0..c.packs.len()).map(shown).collect())
}

/// Every dictionary Setup installs, from its manifest (see build.rs).
#[cfg(test)]
const SHIPPED: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/shipped_languages.rs"));

#[cfg(test)]
fn fixtures() -> Catalogue {
    Catalogue::load(
        SHIPPED
            .iter()
            .map(|&(name, text)| (name.to_owned(), Ok(text.to_owned()))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(name: &str, text: &str) -> (String, std::io::Result<String>) {
        (name.into(), Ok(text.into()))
    }
    fn auto(tag: &str) -> usize {
        catalogue().select("auto", || tag.into()).index
    }
    #[test]
    fn names_are_sorted_by_their_letters_and_not_by_accents_or_case() {
        for (language, sorted) in [
            (
                "fr-CA",
                [
                    "activité",
                    "Applis",
                    "Doublons",
                    "Évolution",
                    "Installations",
                ],
            ),
            (
                "ru",
                [
                    "Активность",
                    "Дубликаты",
                    "История",
                    "Приложения",
                    "Симулятор",
                ],
            ),
            // The rules that apply everywhere stand in for a language that
            // Windows doesn't know.
            ("none", ["a", "B", "c", "É", "f"]),
        ] {
            let mut names = sorted;
            names.reverse();
            names.sort_by(|a, b| alphabetical(a, b, language));
            assert_eq!(names, sorted, "{language}");
        }
    }
    #[test]
    fn a_text_on_the_screen_leads_back_to_its_key() {
        let c = catalogue();
        for key in [
            "Scan cancelled.",
            "Scan again from Home to apply the cache setting.",
        ] {
            for index in 0..c.packs.len() {
                assert_eq!(c.key_of(&c.translate(key, index)), Some(key));
            }
        }
        assert_eq!(c.key_of(r"C:\Demo: Access is denied."), None);
        assert_eq!(c.key_of(""), None);
    }
    #[test]
    fn title_case_is_for_display_only() {
        for (key, label) in [
            ("Make room", "Make Room"),
            ("Choose installer", "Choose Installer"),
            ("Start tracking", "Start Tracking"),
            ("Scan my PC", "Scan My PC"),
            ("Disk Atlas", "Disk Atlas"),
            ("Reports", "Reports"),
            ("View reports", "View Reports"),
            ("Open report", "Open Report"),
            ("Open in File Explorer", "Open in File Explorer"),
            ("What came back?", "What Came Back?"),
            (
                "Keep SpaceClarity in the system tray",
                "Keep SpaceClarity in the System Tray",
            ),
            ("DirectX shader cache", "DirectX Shader Cache"),
            ("System drive free space", "System Drive Free Space"),
            ("Temporary files", "Temporary Files"),
            ("Scan now", "Scan Now"),
            ("Live activity", "Live Activity"),
        ] {
            assert_eq!(catalogue().translate(key, 0), label);
        }
        for text in [
            "free of",
            "days",
            "Files in use are skipped.",
            r"C:\Demo\my video.mov",
            "myFile.txt",
            "iCloud",
        ] {
            assert_eq!(catalogue().translate(text, 0), text);
        }
        assert_eq!(
            catalogue().translate("Make room", catalogue().find("zh-CN").unwrap()),
            "腾出空间"
        );
        assert_eq!(
            catalogue().translate("Make room", catalogue().find("pt-BR").unwrap()),
            "Liberar"
        );
    }

    #[test]
    fn diagnostic_text_preserves_codes_paths_and_unknown_reasons() {
        let c = catalogue();
        let detail = r"C:\Users\Sophie\Invalid file name — Windows error 5";
        let full = format!("Could not check Windows Update. {detail}");
        for (i, pack) in c.packs.iter().enumerate() {
            assert_eq!(c.diagnostic(detail, i), detail);
            let rendered = c.diagnostic(&full, i);
            assert!(rendered.ends_with(detail));
            assert_eq!(rendered == full, i == 0, "{}", pack.code);
            let malformed = "Windows command exited with code C:\\Windows";
            assert_eq!(c.diagnostic(malformed, i), malformed);
            let result = c.diagnostic("Windows command exited with code 123", i);
            assert!(result.contains("123") && !result.contains("{}"));
            for message in [
                "Unexpected report header",
                "The installer changed. Choose it again.",
                "The data folder is not private to your account. Its permissions were left unchanged.",
            ] {
                assert_eq!(c.diagnostic(message, i) == message, i == 0, "{}", pack.code);
            }
            // Advice naming the account's folder keeps the folder as written.
            #[cfg(windows)]
            {
                let folder = r"D:\Profiles\Zoë\AppData\Local\SpaceClarity";
                let advice = crate::Core::storage::ACCOUNT_FOLDER_RECOVERY.replacen("{}", folder, 1);
                let rendered = c.diagnostic(&advice, i);
                assert!(rendered.contains(folder) && !rendered.contains("{}"));
                assert_eq!(rendered == advice, i == 0, "{}", pack.code);
            }
        }
    }

    #[test]
    fn shipped_catalogues_cover_the_same_unique_keys() {
        let c = catalogue();
        assert_eq!(KEYS.len(), c.builtin.len());
        assert_eq!(
            KEYS.len(),
            KEYS.iter().map(|(_, id)| id).collect::<BTreeSet<_>>().len()
        );
        // Every language Setup installs, however many there are.
        assert!(SHIPPED.iter().any(|&(name, _)| name == "en.axn2"));
        assert_eq!(c.packs.len(), SHIPPED.len());
        assert!(c.errors.is_empty(), "{:?}", c.errors);
        for p in &c.packs {
            assert!(p.problems.is_empty(), "{} {:?}", p.code, p.problems.first());
            assert_eq!(p.words.len(), KEYS.len());
            assert!(p.summary("remaining").ends_with("100%"));
            for &(key, _) in KEYS {
                assert_eq!(
                    p.words[key].matches("{}").count(),
                    key.matches("{}").count(),
                    "{} {key}",
                    p.code
                );
            }
        }
        let tags = menu().into_iter().map(|(tag, _)| tag).collect::<Vec<_>>();
        assert_eq!(tags.len(), SHIPPED.len() + 1);
        for &(name, _) in SHIPPED {
            let code = name.trim_end_matches(".axn2");
            assert!(tags.iter().any(|tag| tag == code), "{code} is missing from the menu");
        }
        // Canadian French comes first after English. The rest follow by name.
        assert_eq!(
            tags,
            [
                "auto", "en", "fr-CA", "de", "es", "pt-BR", "vi", "tr", "ru", "ja", "zh-CN", "ko"
            ]
        );
    }

    #[test]
    fn a_count_of_one_takes_its_own_phrase() {
        assert_eq!(file_count(0), "0 files");
        assert_eq!(file_count(1), "1 file");
        assert_eq!(file_count(2), "2 files");
        assert_eq!(file_count(999), "999 files");
        assert_eq!(file_count(36_420), "36,420 files");
        assert_eq!(file_count(1_000_000), "1,000,000 files");
        assert_eq!(count(1, "1 skipped", "{} skipped"), "1 skipped");
        assert_eq!(count_shown(false, "1,024", "1 location", "{} locations"), "1,024 locations");
        let c = catalogue();
        let (fr, ru) = (c.find("fr-CA").unwrap(), c.find("ru").unwrap());
        for (key, french, russian) in [
            ("1 file", "1 fichier", "Файлов: 1"),
            ("{} files", "{} fichiers", "Файлов: {}"),
            ("1 location selected", "1 emplacement sélectionné", "Выбрано расположений: 1"),
            ("1 skipped", "1 ignoré", "Пропущено: 1"),
            ("{} skipped", "{} ignorés", "Пропущено: {}"),
            ("1 added", "1 ajouté", "Добавлено: 1"),
            ("1 edited", "1 modifié", "Изменено: 1"),
            ("{} removed", "{} supprimés", "Удалено: {}"),
        ] {
            assert_eq!(c.translate(key, fr), french);
            assert_eq!(c.translate(key, ru), russian);
        }
        // Every phrase for one names its number, and has places only for the
        // other things that its key names.
        let places = |text: &str| text.matches("{}").count();
        for &(key, _) in KEYS {
            if key.starts_with("1 ") {
                for pack in &c.packs {
                    let text = pack.words.get(key).unwrap();
                    assert!(text.contains('1') && places(text) == places(key), "{key}");
                }
            }
        }
    }
    #[test]
    fn auto_matches_the_canadian_french_display_language() {
        let c = catalogue();
        for system in ["fr-CA", "fr-ca", "FR-CA", "fr_CA.UTF-8"] {
            assert_eq!(auto(system), c.find("fr-CA").unwrap());
            assert_eq!(c.translate("Settings", auto(system)), "Paramètres");
        }
        for system in ["en-CA", "en-US", "fr-FR", "fr", "fr-CAx", ""] {
            assert_eq!(auto(system), 0);
        }
        for (system, code) in [
            ("ru-RU", "ru"),
            ("vi_VN", "vi"),
            ("pt-BR", "pt-BR"),
            ("zh-Hans", "zh-CN"),
            ("de-AT", "de"),
            ("es-MX", "es"),
            ("ja-JP", "ja"),
            ("ko-KR", "ko"),
            ("tr_TR.UTF-8", "tr"),
        ] {
            assert_eq!(auto(system), c.find(code).unwrap());
        }
    }
    #[cfg(windows)]
    #[test]
    fn windows_display_language_ids_select_the_matching_translation() {
        assert_eq!(
            auto(&display_language(0x0c0c)),
            catalogue().find("fr-CA").unwrap()
        );
        assert_eq!(auto(&display_language(0x1009)), 0);
        assert_eq!(auto(&display_language(0x040c)), 0);
    }
    #[test]
    fn manual_choices_override_the_display_language() {
        let c = catalogue();
        assert_eq!(
            c.select("en", || panic!("manual selection queried Windows"))
                .index,
            0
        );
        let fr = c
            .select("FR_ca", || panic!("manual selection queried Windows"))
            .index;
        for (key, expected) in [
            ("1y", "1 an"),
            ("24h", "24 h"),
            ("30d", "30 j"),
            ("Recycle Bin", "Corbeille"),
            ("Reports", "Rapports"),
            ("Home", "Accueil"),
            ("High confidence", "Confiance élevée"),
        ] {
            assert_eq!(c.translate(key, fr), expected);
        }
        assert!(
            c.translate("Added or changed 1 days ago.", fr).contains("1 jour")
        );
        assert!(
            !c.translate("Added or changed 1 days ago.", fr)
                .contains("1 jours")
        );
        assert!(
            c.translate("Added or changed 21 days ago.", fr)
                .contains("21 jours")
        );
        // An earlier report's wording is shown as the file age it measured.
        let english = c.packs.iter().position(|p| p.code == "en").unwrap();
        assert_eq!(
            c.translate("Downloaded 21 days ago.", english),
            "Added or changed 21 days ago."
        );
        assert_eq!(
            c.translate("Downloaded 21 days ago.", fr),
            c.translate("Added or changed 21 days ago.", fr)
        );
    }

    #[test]
    fn partial_pack_validates_each_field_and_preserves_english_overrides() {
        let c = Catalogue::load([
            file(
                "en.axn2",
                r#"axondoc{language:{code:"en" name:"English"} navigation:{about:"About This App" settings:""}}"#,
            ),
            file(
                "de.axn2",
                r#"axondoc{
                language:{code:"de" name:"Deutsch" translator:"Kai" same_as_english:["navigation.reports" "navigation.settings"]}
                navigation:{home:"Startseite" settings:" " about:"About" reports:"Reports" disk_atlas:32 insights:"{bad}" future:"Neu"}
                rewind:{readings:"Keine Zahl"}
            }"#,
            ),
        ]);
        let de = c.select("auto", || "de-AT".into()).index;
        assert_eq!(de, 1);
        let p = &c.packs[de];
        assert_eq!(p.credit, "Kai");
        assert_eq!(p.words.len(), 2);
        assert_eq!(c.translate("Home", de), "Startseite");
        assert_eq!(c.translate("Settings", de), "Settings");
        assert_eq!(c.translate("About", de), "About This App");
        assert_eq!(c.translate("Across {} readings", de), "Across {} readings");
        for (reason, id) in [
            ("Invalid text", "navigation.disk_atlas"),
            ("Invalid placeholder", "navigation.insights"),
            ("Blank translation", "navigation.settings"),
            ("Missing placeholder", "rewind.readings"),
            ("Unchanged English", "navigation.about"),
            ("Unknown key", "navigation.future"),
        ] {
            assert!(
                p.problems
                    .iter()
                    .any(|e| e.reason == reason && e.context.starts_with(id)),
                "{reason} · {id}"
            );
        }
        assert_eq!(
            validate(
                Some(&Value::String("Über {} Messungen".into())),
                "Across {} readings",
                false
            ),
            Ok("Über {} Messungen")
        );
        assert_eq!(
            validate(
                Some(&Value::String("{} {}".into())),
                "Across {} readings",
                false
            ),
            Err("Invalid placeholder")
        );
    }

    #[test]
    fn unedited_template_starts_at_zero_and_a_new_required_entry_prevents_full_credit() {
        let copy = ENGLISH
            .replacen("code: \"en\"", "code: \"de\"", 1)
            .replacen("name: \"English\"", "name: \"Deutsch\"", 1);
        let c = Catalogue::load([file("de.axn2", &copy)]);
        assert_eq!(c.packs[1].words.len(), 0);
        let mut source = parse(include_str!("../../../Languages/fr-CA.axn2")).unwrap();
        source.fields.remove("navigation.home").unwrap();
        let p = Pack::checked(source, &c.builtin);
        assert_eq!(p.words.len() + 1, KEYS.len());
        assert!(p.summary("remaining").ends_with("99% · 1 remaining"));
        assert_eq!(p.problems[0].context, "navigation.home  ·  Home");
    }

    /// A copy of a shipped translation under another language code.
    fn renamed(code: &str, name: &str) -> String {
        let french = include_str!("../../../Languages/fr-CA.axn2");
        let start = french.find("code: \"fr-CA\"").unwrap();
        let line_end = french[start..].find('\n').unwrap() + start;
        let named = french.find("name: \"").unwrap();
        let name_end = french[named..].find('\n').unwrap() + named;
        let mut text = french.to_owned();
        text.replace_range(named..name_end, &format!("name: \"{name}\""));
        text.replace_range(start..line_end, &format!("code: \"{code}\""));
        text
    }

    #[test]
    fn another_language_loads_with_every_check_the_shipped_ones_get() {
        let another = renamed("eo", "Esperanto");
        let c = Catalogue::load(
            SHIPPED
                .iter()
                .map(|&(name, text)| (name.to_owned(), Ok(text.to_owned())))
                .chain([("eo.axn2".to_owned(), Ok(another))]),
        );
        assert!(c.errors.is_empty(), "{:?}", c.errors);
        assert_eq!(c.packs.len(), SHIPPED.len() + 1);
        let pack = &c.packs[c.find("eo").unwrap()];
        assert_eq!(pack.name, "Esperanto");
        assert!(pack.problems.is_empty(), "{:?}", pack.problems.first());
        assert_eq!(pack.words.len(), KEYS.len());
    }

    #[test]
    fn a_language_file_over_the_limit_is_reported_and_skipped() {
        let dir = std::env::temp_dir().join(format!(
            "spaceclarity-language-limit-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        // A valid file padded inside the document to an exact length.
        let padded = |code: &str, name: &str, length: u64| {
            let mut text = renamed(code, name);
            let end = text.rfind('}').unwrap();
            let padding = usize::try_from(length).unwrap() - text.len();
            text.insert_str(end, &" ".repeat(padding));
            assert_eq!(text.len() as u64, length);
            text
        };
        fs::write(dir.join("en.axn2"), ENGLISH).unwrap();
        fs::write(dir.join("eo.axn2"), padded("eo", "Esperanto", PACK_LIMIT)).unwrap();
        fs::write(dir.join("io.axn2"), padded("io", "Ido", PACK_LIMIT + 1)).unwrap();
        let c = Catalogue::discover(&dir);
        fs::remove_dir_all(&dir).unwrap();
        assert!(c.find("eo").is_some(), "{:?}", c.errors);
        assert!(c.find("io").is_none());
        assert_eq!(c.errors.len(), 1, "{:?}", c.errors);
        assert_eq!(c.errors[0].reason, TOO_LARGE);
        assert!(c.errors[0].context.starts_with("io.axn2"));
    }

    #[test]
    fn bad_files_report_names_without_hiding_other_languages() {
        let french = include_str!("../../../Languages/fr-CA.axn2");
        let c = Catalogue::load([
            file("fr-CA.axn2", french),
            file("FR_ca.axn2", french),
            file(
                "ru.axn2",
                r#"axondoc{language:{name:"Italiano" code:"it"}}"#,
            ),
            file("pt.axn2", "axondoc{\n language: ]"),
            file(
                "settings.axn2",
                r#"axondoc{document_type:"spaceclarity/settings" data:{language:"fr-CA"}}"#,
            ),
            file("ja.axn2", r#"axondoc{language:{code:"ja" name:""}}"#),
            file("en.axn2", ENGLISH),
            file("vi.axn2", include_str!("../../../Languages/vi.axn2")),
            (
                "el.axn2".into(),
                Err(std::io::ErrorKind::PermissionDenied.into()),
            ),
        ]);
        assert_eq!(c.packs.len(), 2);
        assert!(c.find("vi").is_some());
        assert_eq!(c.errors.len(), 7);
        for name in ["fr-CA.axn2", "FR_ca.axn2"] {
            assert!(
                c.errors
                    .iter()
                    .any(|e| e.reason == "Duplicate language code" && e.context.contains(name))
            );
        }
        assert!(
            c.errors
                .iter()
                .any(|e| e.reason == "Language code mismatch" && e.context.contains("ru.axn2"))
        );
        assert!(
            c.errors
                .iter()
                .any(|e| e.context.starts_with("pt.axn2") && e.context.contains("(2:"))
        );
        let manual = c.select("fr-CA", || "vi".into());
        assert_eq!(manual.index, 0);
        assert_eq!(manual.missing.as_deref(), Some("fr-CA"));
    }

    #[test]
    fn language_discovery_rereads_edited_files_only_on_restart() {
        let dir = std::env::temp_dir().join(format!(
            "sc-lang-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let empty = Catalogue::discover(&dir);
        assert_eq!(empty.translate("Scan my PC", 0), "Scan My PC");
        assert_eq!(empty.packs.len(), 1);
        fs::create_dir(&dir).unwrap();
        let data = r#"axondoc{language:{code:"de" name:"Deutsch"} navigation:{home:"Start"}}"#;
        fs::write(dir.join("de.AXN2"), data).unwrap();
        fs::write(dir.join("ignored.txt"), data).unwrap();
        fs::create_dir(dir.join("other")).unwrap();
        fs::write(dir.join("other/de.axn2"), data).unwrap();
        let first = Catalogue::discover(&dir);
        assert_eq!(first.translate("Home", 1), "Start");
        fs::write(dir.join("de.AXN2"), data.replace("Start", "Startseite")).unwrap();
        let next = Catalogue::discover(&dir);
        assert_eq!(first.translate("Home", 1), "Start");
        assert_eq!(next.translate("Home", 1), "Startseite");
        fs::remove_dir_all(dir).unwrap();
    }
}
