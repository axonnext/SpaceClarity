//! What people choose in Settings for scans: folders with projects, folders to
//! leave out, and rules of their own for files in one folder, by name, size
//! and age. Only the live catalogue turns a rule into something that can be
//! cleaned.
use super::*;
use serde::{Deserialize, Serialize};

const MAX_RULES: usize = 32;
pub(crate) const MAX_LEFT_OUT: usize = 50;

#[derive(Clone, Default, PartialEq)]
pub struct ScanScope {
    pub projects: Vec<String>,
    pub rules: Vec<CleanupRule>,
    pub excluded: Vec<String>,
}

impl ScanScope {
    pub(crate) fn left_out(&self) -> LeftOut {
        LeftOut::new(&self.excluded)
    }
}

/// The folders on this PC that Settings leaves out of scans.
#[derive(Clone, Debug, Default)]
pub(crate) struct LeftOut {
    folders: Vec<PathBuf>,
    /// Their names, to tell quickly that another folder isn't one of them.
    names: Vec<String>,
}

impl LeftOut {
    pub(crate) fn new(folders: &[String]) -> Self {
        let folders: Vec<_> = folders
            .iter()
            .take(MAX_LEFT_OUT)
            .map(Path::new)
            .filter(|path| local_volume(path))
            .map(crate::Core::platform::long_path)
            .collect();
        Self::of(folders)
    }

    pub(crate) fn of(folders: Vec<PathBuf>) -> Self {
        let name = |path: &PathBuf| match path.file_name() {
            Some(name) => name.to_string_lossy().to_lowercase(),
            None => String::new(),
        };
        let names = folders.iter().map(name).collect();
        Self { folders, names }
    }

    pub(crate) fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    /// Whether this folder is one of them or is inside one.
    pub(crate) fn covers(&self, path: &Path) -> bool {
        self.folders.iter().any(|folder| underneath(path, folder))
    }

    /// Whether this folder is one of them. The folders above it aren't checked.
    pub(crate) fn is(&self, path: &Path) -> bool {
        if self.folders.is_empty() {
            return false;
        }
        let Some(name) = path.file_name() else {
            return false;
        };
        let name = name.to_string_lossy().to_lowercase();
        let mut known = self.names.iter().zip(&self.folders);
        known.any(|(other, folder)| *other == name && same_path(folder, path))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CleanupRule {
    pub folder: String,
    pub pattern: String,
    pub minimum_mib: u64,
    pub days: u64,
    #[serde(default)]
    pub subfolders: bool,
}

impl CleanupRule {
    pub fn valid(&self) -> bool {
        let p = &self.pattern;
        (1..=36500).contains(&self.days)
            && self.minimum_mib <= 1_048_576
            && !self.folder.trim().is_empty()
            && self.folder.len() <= 32767
            && p.len() <= 128
            && p.trim() == p
            && p.chars().any(char::is_alphanumeric)
            && !p
                .chars()
                .any(|c| c.is_control() || r#"\/:<>"|"#.contains(c))
            && !p.starts_with('.')
            && !p.ends_with('.')
    }
    fn root(&self) -> Option<PathBuf> {
        let p = Path::new(&self.folder);
        (self.valid() && local_volume(p)).then(|| crate::Core::platform::long_path(p))
    }
}

/// Folders where a rule could break a program, or reach the person's files on
/// other devices. This holds for everything inside them as well.
fn blocked(name: &str) -> bool {
    name.starts_with('.')
        || windows_folder(name)
        || synced_folder(name)
        || known(
            name,
            &[
                "AppData",
                "Program Files",
                "Program Files (x86)",
                "ProgramData",
                "WindowsApps",
                // What browsers keep in a profile, also in a portable one.
                "User Data",
                "Session Storage",
                "Local Storage",
                "IndexedDB",
            ],
        )
}

fn allowed(loc: &Locations, folder: &Path, subfolders: bool) -> bool {
    if !local_volume(folder)
        || !trusted(folder)
        || folder.parent().is_none()
        || !fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir() && !is_system(&m))
    {
        return false;
    }
    let relative = loc
        .profile
        .as_ref()
        .and_then(|home| folder.strip_prefix(home).ok())
        .unwrap_or(folder);
    if relative
        .components()
        .any(|part| matches!(part, Component::Normal(name) if name.to_str().is_none_or(blocked)))
    {
        return false;
    }
    // The profile itself has the files that Windows signs in with.
    if loc
        .profile
        .as_ref()
        .is_some_and(|home| underneath(home, folder))
    {
        return false;
    }
    let mut kept = loc
        .personal
        .iter()
        .chain(&loc.programs)
        .chain(loc.low.iter())
        .chain([&loc.windows, &loc.local, &loc.roaming, &loc.common])
        .filter(|place| !loc.own_folder(place));
    if subfolders {
        return !kept.any(|place| overlap(folder, place));
    }
    loc.own_folder(folder) || !kept.any(|place| underneath(folder, place))
}

/// Whether a rule goes on into this folder below its own one.
pub(super) fn enters(rule: &Rule, folder: &Path) -> bool {
    rule.reach.subfolders
        && folder.strip_prefix(&rule.path).is_ok_and(|below| {
            below.components().all(
            |part| matches!(part, Component::Normal(name) if !name.to_str().is_none_or(blocked)),
        )
        })
}

#[cfg(windows)]
pub(crate) fn valid_rule_folder(folder: &Path) -> bool {
    system::locations().is_some_and(|loc| allowed(&loc, folder, false))
}

#[cfg(not(windows))]
pub(crate) fn valid_rule_folder(_: &Path) -> bool {
    false
}

pub(super) fn overlaps_rule(temp: &Path, rules: &[CleanupRule]) -> bool {
    rules
        .iter()
        .take(MAX_RULES)
        .filter_map(CleanupRule::root)
        .any(|p| overlap(temp, &p))
}

// Linear space wildcard matching. Neither wildcards nor a rule may cross folders.
fn matches_name(pattern: &str, name: &str) -> bool {
    let p = pattern.to_lowercase().chars().collect::<Vec<_>>();
    let n = name.to_lowercase().chars().collect::<Vec<_>>();
    let (mut i, mut j, mut star, mut last) = (0, 0, None, 0);
    while j < n.len() {
        if p.get(i) == Some(&'*') {
            star = Some(i);
            i += 1;
            last = j;
        } else if p.get(i) == Some(&'?') || p.get(i) == Some(&n[j]) {
            i += 1;
            j += 1;
        } else if let Some(k) = star {
            last += 1;
            j = last;
            i = k + 1;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// Programs, shortcuts, databases and keys. A pattern such as backup* leaves
/// them alone. It has to name the type, as in *.exe.
fn sensitive(extension: &str) -> bool {
    known(
        extension,
        &[
            "exe", "dll", "sys", "lnk", "url", "reg", "cmd", "bat", "ps1", "msi", "axn2", "sqlite",
            "db", "key", "pem", "pfx",
        ],
    )
}

fn extension(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(_, extension)| extension)
}

pub(crate) fn accepts_custom(rule: &Rule, path: &Path) -> bool {
    if rule.group != CUSTOM {
        return true;
    }
    if rule.default_selected
        || !matches!(rule.action, Action::Tree | Action::OwnFiles)
        || rule.min_age_days == 0
        || !path
            .parent()
            .is_some_and(|folder| folder == rule.path || enters(rule, folder))
    {
        return false;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let kind = extension(name);
    !name.starts_with('.')
        && !browser_profile_component(name)
        && (!sensitive(kind) || extension(&rule.label).eq_ignore_ascii_case(kind))
        && matches_name(&rule.label, name)
}

impl Catalogue<'_> {
    /// Returns false if a rule's folder can't be looked in.
    pub(super) fn custom_rules(&mut self, rules: &[CleanupRule]) -> bool {
        let mut complete = rules.len() <= MAX_RULES;
        for item in rules.iter().take(MAX_RULES) {
            if cancelled(self.stop) {
                return false;
            }
            // A folder that was deleted or is on a drive that isn't connected
            // has nothing to clean.
            if absent(Path::new(&item.folder)) {
                continue;
            }
            let root = item.root();
            let Some(root) = root.filter(|p| allowed(self.loc, p, item.subfolders)) else {
                complete = false;
                continue;
            };
            // Keep two patterns in the same directory independent. File identities
            // are de-duplicated by the inventory engine in rule order.
            let path = crate::Core::platform::native(&root);
            let mut id = format!(
                "{CUSTOM}/{}/{}/{}/{}",
                path.to_string_lossy().to_lowercase(),
                item.pattern,
                item.minimum_mib,
                item.days
            );
            if item.subfolders {
                id += "/subfolders";
            }
            if self.rules.iter().any(|r| r.id == id) {
                continue;
            }
            // People keep things here that they can't get back otherwise.
            let own = self.loc.own_folder(&path)
                || (item.subfolders && self.loc.own.iter().any(|own| underneath(own, &path)));
            self.rules.push(Rule {
                id,
                label: item.pattern.clone(),
                path,
                action: if own { Action::OwnFiles } else { Action::Tree },
                group: CUSTOM.into(),
                running: false,
                default_selected: false,
                min_bytes: item.minimum_mib * MIB,
                min_age_days: item.days,
                detail: match (own, item.subfolders) {
                    (true, false) => {
                        "Matching files in this folder only. They go to the Recycle Bin."
                    }
                    (false, false) => "Matching files in this folder only. Removal is permanent.",
                    (true, true) => {
                        "Matching files in this folder and its subfolders. They go to the Recycle Bin."
                    }
                    (false, true) => {
                        "Matching files in this folder and its subfolders. Removal is permanent."
                    }
                }
                .into(),
                reach: Reach {
                    subfolders: item.subfolders,
                    ..Default::default()
                },
            });
        }
        complete
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core::catalog::catalogue_fixtures::{catalogue, fixture};

    fn item(folder: &Path, pattern: &str) -> CleanupRule {
        CleanupRule {
            folder: folder.display().to_string(),
            pattern: pattern.into(),
            minimum_mib: 0,
            days: 30,
            subfolders: false,
        }
    }

    #[test]
    fn subfolders_are_included_if_a_rule_says_so() {
        let (_tmp, mut loc) = fixture();
        let home = loc.profile.clone().unwrap();
        let root = home.join("Exports");
        for folder in [
            "2025/Reports",
            ".git/logs",
            "OneDrive/a",
            "Portable/User Data/a",
        ] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let mut deep = item(&root, "*.log");
        deep.subfolders = true;
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        assert!(c.custom_rules(&[item(&root, "*.log"), deep.clone()]));
        let [flat, deep_rule] = &c.rules[..] else {
            panic!("{:?}", c.rules)
        };
        assert_ne!(flat.id, deep_rule.id);
        assert_eq!(deep_rule.action, Action::Tree);
        for (file, flat_takes, deep_takes) in [
            ("a.log", true, true),
            ("2025/Reports/a.log", false, true),
            ("2025/Reports/a.txt", false, false),
            ("2025/Reports/.a.log", false, false),
            (".git/logs/a.log", false, false),
            ("OneDrive/a/a.log", false, false),
            ("Portable/User Data/a/a.log", false, false),
            ("../a.log", false, false),
        ] {
            let file = root.join(file);
            assert_eq!(accepts_custom(flat, &file), flat_takes, "{file:?}");
            assert_eq!(accepts_custom(deep_rule, &file), deep_takes, "{file:?}");
            let folder = file.parent().unwrap();
            if folder != root {
                assert!(!enters_folder(flat, folder));
                assert_eq!(
                    enters_folder(deep_rule, folder),
                    deep_takes
                        || file.ends_with("2025/Reports/a.txt")
                        || file.ends_with("2025/Reports/.a.log")
                );
                assert!(!removes_folder(deep_rule, folder));
            }
        }
        // Somebody's own files are inside, so nothing is deleted for good.
        loc.own.push(root.join("2025"));
        let mut c = catalogue(&loc, &stop);
        assert!(c.custom_rules(&[deep.clone()]));
        assert_eq!(c.rules[0].action, Action::OwnFiles);
        assert!(c.rules[0].detail.contains("Recycle"));
        // The files of programs are inside.
        loc.programs.push(root.join("Portable"));
        let mut c = catalogue(&loc, &stop);
        assert!(!c.custom_rules(&[deep]));
        assert!(c.rules.is_empty());
    }

    #[test]
    fn folders_that_settings_leaves_out_are_not_entered_or_offered() {
        let (_tmp, loc) = fixture();
        let home = loc.profile.clone().unwrap();
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        for (group, label, path, action) in [
            (CUSTOM, "*.log", "Exports", Action::Tree),
            ("Browsers", "Vivaldi", "Exports/Old/Cache", Action::Cache),
            ("Applications", "Steam", "Games", Action::LauncherProfile),
            (PROJECTS, "Node.js — a", "Site/node_modules", Action::Tree),
            (PROJECTS, "Rust — a", "App/target/debug", Action::Tree),
            ("Recycle Bin", "Recycle Bin", "", Action::RecycleBin),
        ] {
            let path = if path.is_empty() {
                PathBuf::new()
            } else {
                home.join(path)
            };
            c.rules.push(Rule {
                id: label.into(),
                label: label.into(),
                detail: String::new(),
                running: false,
                path,
                action,
                group: group.into(),
                default_selected: false,
                min_age_days: 7,
                min_bytes: 0,
                reach: Default::default(),
            });
        }
        let scope = ScanScope {
            excluded: [
                "Exports/OLD",
                "Games/Part",
                "Site/node_modules/a",
                "App/target/debug/deps",
            ]
            .map(|folder| home.join(folder).display().to_string())
            .into(),
            ..Default::default()
        };
        leave_out(&mut c.rules, scope.left_out().folders());
        let left: Vec<_> = c.rules.iter().map(|rule| rule.label.as_str()).collect();
        assert_eq!(left, ["*.log", "Rust — a", "Recycle Bin"]);
        c.rules[0].reach.subfolders = true;
        assert!(enters_folder(&c.rules[0], &home.join("Exports/New")));
        assert!(!enters_folder(&c.rules[0], &home.join("Exports/Old")));
        assert!(enters_folder(&c.rules[1], &c.rules[1].path.join("build")));
        assert!(!enters_folder(&c.rules[1], &c.rules[1].path.join("deps")));
        // It isn't a place on this PC.
        let none = LeftOut::new(&["relative".into(), String::new()]);
        assert!(none.folders().is_empty() && !none.is(&home));
        let out = scope.left_out();
        assert!(out.is(&home.join("exports/Old")) && !out.is(&home.join("Exports")));
        assert!(!out.is(&home.join("Exports/Old/More")) && !out.is(&home.join("Old")));
        assert!(out.covers(&home.join("Exports/Old/More")) && !out.covers(&home.join("Exports")));
    }

    #[test]
    fn filename_size_age_and_live_scope_are_bound_to_the_rule() {
        let (_tmp, loc) = fixture();
        let root = loc.profile.as_ref().unwrap().join("Exports");
        fs::create_dir_all(&root).unwrap();
        let mut item = item(&root, "report-??.*.bak");
        item.minimum_mib = 5;
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        assert!(c.custom_rules(&[item.clone()]));
        let r = &c.rules[0];
        assert!(accepts_custom(r, &root.join("Report-07.été.BAK")));
        for name in ["report-7.a.bak", "report-77.bak", "foo/report-12.a.bak"] {
            assert!(!accepts_custom(r, &root.join(name)));
        }
        assert_eq!((r.min_bytes, r.min_age_days), (5 * MIB, 30));
        assert!(r.requires_review() && !r.weekly() && !r.auto_selectable());
        assert_eq!(r.action, Action::Tree);
        item.days = 31;
        assert!(c.custom_rules(&[item.clone()]));
        assert_ne!(c.rules[0].id, c.rules[1].id);
        for pat in ["*.*", "*", "../*.exe", "..", "*.txt:ads", ""] {
            item.pattern = pat.into();
            assert!(!item.valid());
        }
        item.pattern = "*.bak".into();
        item.days = 0;
        assert!(!item.valid());
        item.days = 7;
        item.folder = loc.local.display().to_string();
        fs::create_dir_all(&loc.local).unwrap();
        assert!(!c.custom_rules(&[item]));
        assert_eq!(c.rules.len(), 2);
    }

    #[test]
    fn rules_in_a_personal_folder_only_ever_use_the_recycle_bin() {
        let (_tmp, mut loc) = fixture();
        let home = loc.profile.clone().unwrap();
        let saves = home.join("Saved Games");
        loc.personal.push(saves.clone());
        let own = [
            home.join("Downloads"),
            home.join("Documents"),
            home.join("Documents/Scans/2025"),
        ];
        let others = [home.join("History"), home.join("Network/Default")];
        let refused = [
            home.clone(),
            home.join("AppData/Local/App"),
            home.join("OneDrive/Documents"),
            home.join("OneDrive - Contoso/Exports"),
            home.join("Dropbox"),
            home.join(".ssh"),
            home.join("Browser/User Data"),
            saves,
        ];
        for folder in own.iter().chain(&others).chain(&refused) {
            fs::create_dir_all(folder).unwrap();
        }
        let stop = AtomicBool::new(false);
        for (folders, action) in [
            (&own[..], Action::OwnFiles),
            (&others[..], Action::Tree),
            (&refused[..], Action::InspectOnly),
        ] {
            for folder in folders {
                let mut c = catalogue(&loc, &stop);
                let found = c.custom_rules(&[item(folder, "*.zip")]);
                assert_eq!(found, action != Action::InspectOnly, "{folder:?}");
                assert_eq!(c.rules.len(), usize::from(found));
                if let Some(rule) = c.rules.first() {
                    assert_eq!(rule.action, action, "{folder:?}");
                    assert_eq!(action == Action::OwnFiles, rule.detail.contains("Recycle"));
                    assert!(rule.requires_review() && !rule.default_selected);
                }
            }
        }
        // A folder that isn't there has nothing to clean.
        let mut c = catalogue(&loc, &stop);
        assert!(c.custom_rules(&[item(&home.join("Gone/Exports"), "*.zip")]));
        assert!(c.rules.is_empty());
    }

    #[test]
    fn programs_databases_and_keys_need_a_pattern_that_names_their_type() {
        let (_tmp, loc) = fixture();
        let root = loc.profile.as_ref().unwrap().join("Downloads");
        fs::create_dir_all(&root).unwrap();
        let stop = AtomicBool::new(false);
        for (pattern, yes, no) in [
            (
                "*.exe",
                vec!["Setup.EXE", "a.b.exe"],
                vec!["exe", "setup.msi"],
            ),
            (
                "setup*",
                vec!["setup.zip", "Setup"],
                vec!["setup.exe", "setup.db"],
            ),
            ("*.db", vec!["photos.db"], vec![".db", "photos.db-journal"]),
            (
                "*history*",
                vec!["chat_history.log"],
                vec!["History", "History-journal"],
            ),
            (
                "*o*",
                vec!["notes.txt"],
                vec!["Cookies", "Login Data", "logins.json"],
            ),
        ] {
            let mut c = catalogue(&loc, &stop);
            assert!(c.custom_rules(&[item(&root, pattern)]));
            for name in yes {
                assert!(
                    accepts_custom(&c.rules[0], &root.join(name)),
                    "{pattern} {name}"
                );
            }
            for name in no {
                assert!(
                    !accepts_custom(&c.rules[0], &root.join(name)),
                    "{pattern} {name}"
                );
            }
        }
    }
}
