//! Build folders of projects on this PC. A project file, the folder that its
//! tool builds in, and files that the tool writes there are all required.
//! `tools` knows them. Settings only add folders to search. A report never
//! says what to remove.
use super::*;
use crate::Core::{
    engine::fs_guard::enumerated_metadata,
    spacemap::{
        DirGuard, Entry, Frame, revalidate_read_directories,
        walk::{self, Begin, Folder, Opened, Parts, Survey},
    },
    threads::{Lanes, Plan},
};
use std::{
    io,
    sync::{Arc, atomic::AtomicUsize},
};
use tools::{Signs, TOOLS};

mod git;
mod tools;

const DEFAULTS: [&str; 4] = ["Projects", "source", "repos", "Dev"];
/// Folders from Settings.
const MAX_EXTRA: usize = 16;
const MAX_ENTRIES: usize = 4_000_000;
const MAX_DEPTH: usize = 8;
const MAX_RULES: usize = 2_000;
/// Days without a change before a build counts as left over.
const DAYS: u64 = 7;

/// Folders that aren't searched for projects.
fn excluded(name: &str) -> bool {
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
                "node_modules",
                "target",
                "out",
                "dist",
                "vendor",
                "bin",
                "obj",
                "build",
                "builddir",
                "_build",
                "dist-newstyle",
                "zig-cache",
                "zig-out",
                "Pods",
                "venv",
                "__pycache__",
                "site-packages",
                "CMakeFiles",
                "SteamApps",
            ],
        )
        || starts_with(name, "cmake-build-")
}

fn starts_with(name: &str, start: &str) -> bool {
    name.get(..start.len())
        .is_some_and(|part| part.eq_ignore_ascii_case(start))
}

/// Only the standard GitHub workspace is an exception to the personal folder
/// exclusion. A second personal folder inside the repository is still protected.
pub(super) fn authorised_project_location(loc: &Locations, path: &Path) -> bool {
    let Some(documents) = loc.documents.as_deref() else {
        return false;
    };
    underneath(path, &documents.join("GitHub"))
        && !loc
            .personal
            .iter()
            .any(|p| !same_path(p, documents) && overlap(p, path))
        && !loc.downloads.as_ref().is_some_and(|p| overlap(p, path))
}

fn permitted(loc: &Locations, path: &Path) -> bool {
    let relative = loc
        .profile
        .as_ref()
        .and_then(|p| path.strip_prefix(p).ok())
        .unwrap_or(path);
    local_volume(path)
        && path.parent().is_some()
        && !relative.components().any(|part| match part {
            Component::Normal(n) => n.to_str().is_none_or(excluded),
            Component::ParentDir | Component::CurDir => true,
            _ => false,
        })
        && !loc
            .profile
            .as_ref()
            .is_some_and(|home| underneath(home, path))
        && (authorised_project_location(loc, path)
            || !loc.personal.iter().any(|p| overlap(path, p)))
        && !loc
            .downloads
            .iter()
            .chain(&loc.programs)
            .chain(loc.low.iter())
            .chain([&loc.local, &loc.roaming, &loc.windows, &loc.common])
            .any(|protected| overlap(path, protected))
}

#[cfg(windows)]
pub(crate) fn standard_project_folder(path: &Path) -> bool {
    system::locations()
        .and_then(|l| l.profile)
        .is_some_and(|home| {
            DEFAULTS
                .iter()
                .any(|name| same_path(path, &home.join(name)))
        })
}

pub(super) fn directory(path: &Path) -> bool {
    trusted(path) && fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !is_system(&m))
}

fn marker(path: &Path) -> bool {
    trusted(path) && fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !is_system(&m))
}

// A saved setting may use the Windows short form even if the folder picker
// originally provided its full name. Reject non-local paths before lookup.
fn saved_root(folder: &str) -> Option<PathBuf> {
    let path = Path::new(folder);
    local_volume(path).then(|| crate::Core::platform::long_path(path))
}

// A custom TEMP could include an entire workspace, or point into one.
// Keep either case out of the broader one-day temporary file rule.
pub(super) fn overlaps_workspace(loc: &Locations, path: &Path, extra: &[String]) -> bool {
    loc.profile
        .as_ref()
        .is_some_and(|home| DEFAULTS.iter().any(|rel| overlap(path, &home.join(rel))))
        || loc
            .documents
            .as_ref()
            .is_some_and(|docs| overlap(path, &docs.join("GitHub")))
        || extra
            .iter()
            .take(MAX_EXTRA)
            .filter_map(|folder| saved_root(folder))
            .any(|root| overlap(path, &root))
}

#[cfg(windows)]
pub(crate) fn valid_project_folder(path: &Path) -> bool {
    system::locations().is_some_and(|loc| permitted(&loc, path) && directory(path))
}

#[cfg(not(windows))]
pub(crate) fn valid_project_folder(_path: &Path) -> bool {
    false
}

/// Projects that include the folders inside them.
#[derive(Clone, Default)]
struct Within {
    python: Option<Arc<Path>>,
    sbt: bool,
    meson: bool,
    /// The project of a program in C or C++ for Visual Studio.
    native: Option<Arc<Path>>,
}

/// What a folder is searched for.
#[derive(Clone)]
enum Place {
    /// Projects.
    Ordinary { depth: usize, within: Within },
    /// The folder that Cargo builds in.
    Target(Arc<Path>),
    /// One of its folders. That of a profile has a lock file. That of a
    /// target, such as x86_64-pc-windows-msvc, has the profiles in it.
    Profile(Arc<Path>, bool),
    /// The cache that CMake writes beside a build, this many folders down.
    Build(Arc<Path>, usize),
}

/// The build folder of one tool in a project.
struct Output {
    project: Arc<Path>,
    tool: &'static str,
    path: PathBuf,
}

/// Looks for projects on several threads. Never reads their code, runs a
/// build script or follows a path that a project file names.
struct Search<'a> {
    roots: &'a [PathBuf],
    /// Folders that Settings leaves out.
    without: &'a LeftOut,
    stop: &'a AtomicBool,
    entries: AtomicUsize,
}

impl Search<'_> {
    fn read(&self, folder: &mut Folder<'_, Self>) -> io::Result<Option<Entry>> {
        folder.go_on()?;
        let entry = folder.next()?;
        // Go on with what was found so far. The caller is told.
        Ok(entry.filter(|_| self.entries.fetch_add(1, Ordering::Relaxed) < MAX_ENTRIES))
    }

    fn projects(
        &self,
        folder: &mut Folder<'_, Self>,
        depth: usize,
        within: &Within,
        found: &mut Vec<Output>,
    ) -> io::Result<()> {
        let mut signs = Signs::default();
        let mut inside = Vec::new();
        while let Some(entry) = self.read(folder)? {
            let (Entry::Directory(path, _) | Entry::File(path, ..)) = &entry else {
                continue;
            };
            let Some(name) = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_lowercase)
            else {
                continue;
            };
            match entry {
                Entry::Directory(path, expected) => inside.push((name, path, expected)),
                _ => {
                    if let Some(sign) = tools::sign(&name) {
                        signs.add(sign, || {
                            enumerated_metadata(&entry).is_ok_and(|m| !is_system(&m))
                        });
                    }
                }
            }
        }
        let here: Arc<Path> = folder.path().into();
        let there = |name: &str| inside.iter().any(|(other, ..)| other == name);
        // The first of these folders was listed. Anything below it has to be
        // looked at.
        let exists = |relative: &str| {
            let (first, below) = relative.split_once('/').unwrap_or((relative, ""));
            there(&first.to_lowercase()) && (below.is_empty() || directory(&here.join(relative)))
        };
        let mut output = |tool, path| {
            found.push(Output {
                project: here.clone(),
                tool,
                path,
            });
        };
        let node = signs.any(&["package.json"]);
        let android = node
            && there("android")
            && tools::GRADLE_SIGNS
                .iter()
                .any(|name| marker(&here.join("android/app").join(name)));
        for tool in &TOOLS {
            if tool.found(&signs) {
                for &name in tool.folders {
                    if exists(name) {
                        output(tool.name, here.join(name));
                    }
                }
            }
        }
        if node && !signs.any(&tools::NODE_LOCKS) && exists("node_modules/.cache") {
            // Otherwise all of the installed packages are on the list.
            output(tools::NODE, here.join("node_modules/.cache"));
        }
        if android {
            for name in tools::REACT_NATIVE_FOLDERS {
                if directory(&here.join(name)) {
                    output(tools::REACT_NATIVE, here.join(name));
                }
            }
        }
        // Other things are called build as well.
        if signs.any(&tools::GRADLE_SIGNS)
            && there("build")
            && tools::GRADLE_FOLDERS
                .iter()
                .any(|made| directory(&here.join("build").join(made)))
        {
            output(tools::GRADLE, here.join("build"));
        }
        if signs.any(&["gemfile"])
            && marker(&here.join("config/application.rb"))
            && exists("tmp/cache")
        {
            output(tools::RAILS, here.join("tmp/cache"));
        }
        let flutter = signs.any(&["pubspec.yaml"])
            && signs.any(&[".metadata", ".flutter-plugins-dependencies"]);
        if flutter {
            for name in tools::FLUTTER_FOLDERS {
                if exists(name) {
                    output(tools::FLUTTER, here.join(name));
                }
            }
        }
        let unity = there("projectsettings")
            && there("assets")
            && marker(&here.join("ProjectSettings/ProjectVersion.txt"));
        if unity && exists("Library") {
            output(tools::UNITY, here.join("Library"));
        }
        let unreal = signs.any(&tools::UNREAL_SIGNS);
        // An sbt project in another one has no file of its own.
        if within.sbt && !signs.any(&["build.sbt"]) && exists("target/streams") {
            output(tools::SBT, here.join("target"));
        }
        let mut inner = within.clone();
        if signs.any(&tools::PYTHON_SIGNS) {
            inner.python = Some(here.clone());
        }
        if signs.any(&[".vcxproj"]) {
            inner.native = Some(here.clone());
        }
        inner.sbt |= signs.any(&["build.sbt"]);
        let meson = signs.any(&["meson.build"]) && !within.meson;
        inner.meson |= meson;
        let caches = |name: &str| known(name, &["__pycache__"]) || tools::python_checker(name);
        if let Some(project) = &inner.python
            && inside.iter().any(|(name, ..)| caches(name))
        {
            found.push(Output {
                project: project.clone(),
                tool: tools::PYTHON,
                path: project.to_path_buf(),
            });
        }
        // Visual Studio writes what it has done into a folder beside the
        // object files. Somebody who builds among the project's own files
        // has more there than that.
        if let Some(project) = &inner.native
            && *project != here
            && inside.iter().any(|(name, ..)| name.ends_with(".tlog"))
        {
            found.push(Output {
                project: project.clone(),
                tool: tools::VISUAL_STUDIO,
                path: here.to_path_buf(),
            });
        }
        for (name, path, expected) in inside {
            let place = if signs.any(&["cargo.toml"]) && name == "target" {
                Place::Target(here.clone())
            } else if signs.any(&["cmakelists.txt"])
                && (name == "build" || name.starts_with("cmake-build-"))
            {
                Place::Build(here.clone(), 0)
            } else if signs.any(&["cmakelists.txt"]) && name == "out" {
                // Visual Studio builds in out\build\x64-Debug.
                Place::Build(here.clone(), 2)
            } else if meson && !name.starts_with('.') && directory(&path.join("meson-private")) {
                // Its folder can have any name.
                found.push(Output {
                    project: here.clone(),
                    tool: tools::MESON,
                    path,
                });
                continue;
            } else if depth == MAX_DEPTH
                || excluded(&name)
                || self.without.is(&path)
                || (android && name == "android")
                || (unity
                    && known(
                        &name,
                        &[
                            "Library",
                            "Assets",
                            "Packages",
                            "ProjectSettings",
                            "Temp",
                            "UserSettings",
                        ],
                    ))
                || (unreal
                    && known(
                        &name,
                        &[
                            "Content",
                            "DerivedDataCache",
                            "Intermediate",
                            "Saved",
                            "Binaries",
                        ],
                    ))
            {
                continue;
            } else {
                Place::Ordinary {
                    depth: depth + 1,
                    within: inner.clone(),
                }
            };
            folder.enter(path, expected, place);
        }
        Ok(())
    }
}

impl Survey for Search<'_> {
    type Tree = Vec<DirGuard>;
    type Place = Place;
    type Found = Vec<Output>;
    /// `None` if the folder could not be opened.
    type Output = Option<Vec<Output>>;

    /// A folder that changed takes only its own projects off the list.
    const WHOLE: bool = false;

    fn begin(&self, tree: usize) -> Begin<Self> {
        let path = &self.roots[tree];
        match (hold(path), Frame::open(path, None)) {
            (Some(parents), Ok(root)) => Begin::Walk {
                tree: parents,
                root,
                place: Place::Ordinary {
                    depth: 0,
                    within: Within::default(),
                },
                found: Vec::new(),
            },
            _ => Begin::Done(None),
        }
    }

    fn open(
        &self,
        _: &Self::Tree,
        path: &Path,
        expected: Option<u64>,
        _: &Place,
    ) -> Opened<Vec<Output>> {
        if !crate::Core::engine::fs_guard::regular_absolute(path) {
            return Opened::Skip(None);
        }
        let entry = Entry::Directory(path.to_owned(), expected);
        match Frame::open(path, expected) {
            Ok(frame) if enumerated_metadata(&entry).is_ok_and(|m| !is_system(&m)) => {
                Opened::Folder(frame, Vec::new())
            }
            _ => Opened::Skip(None),
        }
    }

    fn list(
        &self,
        _: &Self::Tree,
        folder: &mut Folder<'_, Self>,
        place: &Place,
        found: &mut Vec<Output>,
    ) -> io::Result<()> {
        let name = |path: &Path| path.file_name().and_then(|n| n.to_str()).map(str::to_owned);
        match place {
            Place::Ordinary { depth, within } => self.projects(folder, *depth, within, found),
            Place::Target(project) => {
                while let Some(entry) = self.read(folder)? {
                    let Entry::Directory(path, expected) = entry else {
                        continue;
                    };
                    let target = name(&path).is_some_and(|name| name.contains('-'));
                    folder.enter(path, expected, Place::Profile(project.clone(), target));
                }
                Ok(())
            }
            Place::Profile(project, target) => {
                let mut inside = Vec::new();
                while let Some(entry) = self.read(folder)? {
                    let marker = match &entry {
                        Entry::File(path, ..) => name(path).is_some_and(|n| n == ".cargo-lock"),
                        Entry::Directory(path, _) => {
                            name(path).is_some_and(|n| n == ".fingerprint")
                        }
                        Entry::Skipped => false,
                    };
                    if marker {
                        found.push(Output {
                            project: project.clone(),
                            tool: tools::RUST,
                            path: folder.path().to_owned(),
                        });
                        return Ok(());
                    }
                    if *target && let Entry::Directory(path, expected) = entry {
                        inside.push((path, expected));
                    }
                }
                for (path, expected) in inside {
                    folder.enter(path, expected, Place::Profile(project.clone(), false));
                }
                Ok(())
            }
            Place::Build(project, 0) => {
                while let Some(entry) = self.read(folder)? {
                    if let Entry::File(path, ..) = &entry
                        && name(path).is_some_and(|n| n.eq_ignore_ascii_case("CMakeCache.txt"))
                    {
                        found.push(Output {
                            project: project.clone(),
                            tool: tools::CMAKE,
                            path: folder.path().to_owned(),
                        });
                        break;
                    }
                }
                Ok(())
            }
            Place::Build(project, down) => {
                while let Some(entry) = self.read(folder)? {
                    if let Entry::Directory(path, expected) = entry
                        && (*down == 1
                            || name(&path).is_some_and(|n| n.eq_ignore_ascii_case("build")))
                    {
                        folder.enter(path, expected, Place::Build(project.clone(), down - 1));
                    }
                }
                Ok(())
            }
        }
    }

    fn files(&self, _: &Self::Tree, _: Vec<Entry>) -> io::Result<Vec<Output>> {
        Ok(Vec::new())
    }

    fn finish(
        &self,
        _: usize,
        parents: &Self::Tree,
        found: io::Result<Parts<Vec<Output>>>,
    ) -> Option<Vec<Output>> {
        let mut outputs = Vec::new();
        found.ok()?.all(|part| outputs.extend(part));
        revalidate_read_directories(parents).ok()?;
        Some(outputs)
    }
}

impl Catalogue<'_> {
    /// Returns false if part of the folders could not be searched.
    pub(super) fn project_build_files(&mut self, extra: &[String], without: &LeftOut) -> bool {
        let mut roots: Vec<PathBuf> = Vec::new();
        let mut complete = extra.len() <= MAX_EXTRA;
        for folder in extra.iter().take(MAX_EXTRA) {
            // A folder that was deleted or is on a drive that isn't connected
            // has nothing to clean.
            if absent(Path::new(folder)) {
                continue;
            }
            match saved_root(folder) {
                Some(path) if permitted(self.loc, &path) && directory(&path) => {
                    if !roots.iter().any(|root| same_path(root, &path)) {
                        roots.push(path);
                    }
                }
                _ => complete = false,
            }
        }
        let standard = DEFAULTS
            .iter()
            .filter_map(|name| Some(self.loc.profile.as_ref()?.join(name)))
            .chain(self.loc.documents.iter().map(|docs| docs.join("GitHub")));
        for root in standard {
            if permitted(self.loc, &root)
                && directory(&root)
                && !roots.iter().any(|other| same_path(other, &root))
            {
                roots.push(root);
            }
        }
        roots.retain(|root| !without.covers(root));
        let mut lanes = Lanes::default();
        let places: Vec<_> = roots.iter().map(|root| lanes.drive(root)).collect();
        let search = Search {
            roots: &roots,
            without,
            stop: self.stop,
            entries: AtomicUsize::new(0),
        };
        let outputs: Vec<_> = walk::walk(
            &search,
            Plan::new(lanes.media),
            &places,
            search.stop,
            |next| roots.iter().map(|_| next().flatten()).collect(),
        );
        if cancelled(self.stop) {
            return false;
        }
        complete &= search.entries.load(Ordering::Relaxed) <= MAX_ENTRIES;
        let before = self.rules.len();
        let mut full = false;
        'all: for output in outputs {
            let Some(output) = output else {
                complete = false;
                continue;
            };
            for output in output {
                if self.rules.len() - before >= MAX_RULES {
                    full = true;
                    break 'all;
                }
                self.build_output(output);
            }
        }
        // What Git keeps versions of belongs to the project.
        let rows = self.rules.split_off(before);
        let tracked = git::tracked(&rows, self.stop);
        for (row, tracked) in rows.into_iter().zip(tracked) {
            if tracked {
                self.seen.remove(&folded(&row.path));
            } else {
                self.rules.push(row);
            }
        }
        complete && !full && !cancelled(self.stop)
    }

    fn build_output(&mut self, output: Output) {
        let Some(name) = output.project.file_name().and_then(|n| n.to_str()) else {
            return;
        };
        let leaf = output.path.file_name().and_then(|n| n.to_str());
        self.add(
            PROJECTS,
            &format!("{} — {name}", output.tool),
            tools::note(output.tool, leaf.unwrap_or("")),
            output.path,
            Action::Tree,
            false,
            DAYS,
            0,
        );
    }
}

/// The tool that a project's build folder belongs to.
fn tool(rule: &Rule) -> &str {
    if rule.group != PROJECTS {
        return "";
    }
    rule.label.split_once(" — ").map_or("", |(tool, _)| tool)
}

/// The path of a file below its rule's folder, as the folders and the name.
pub(super) fn inside<'a>(rule: &Rule, file: &'a Path) -> Option<(Vec<&'a str>, &'a str)> {
    let mut parts = file
        .strip_prefix(&rule.path)
        .ok()?
        .components()
        .map(|part| match part {
            Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    let name = parts.pop()?;
    Some((parts, name))
}

/// Which files a rule covers. Checked when they are listed, and again for each
/// one before it is removed. What a tool didn't write there stays.
pub(crate) fn accepts_project_file(rule: &Rule, file: &Path) -> bool {
    if rule.group == MODELS {
        return models::accepts_model_file(rule, file);
    }
    if rule.group == DEVELOPERS {
        return developer::accepts_cache_file(rule, file);
    }
    if rule.group != PROJECTS {
        return true;
    }
    if rule.action != Action::Tree || rule.default_selected || rule.min_age_days != DAYS {
        return false;
    }
    let Some((folders, name)) = inside(rule, file) else {
        return false;
    };
    let ext = extension(name);
    tools::covers(tool(rule), leaf(rule), &folders, name, &ext)
        && (tool(rule) != tools::JUPYTER || notebook(rule, name).is_some_and(|path| marker(&path)))
}

/// The notebook that a checkpoint belongs to. Once that is gone, the
/// checkpoint could be the only copy.
fn notebook(rule: &Rule, checkpoint: &str) -> Option<PathBuf> {
    let (name, ext) = checkpoint.rsplit_once('.')?;
    let name = name.strip_suffix("-checkpoint")?;
    Some(rule.path.parent()?.join(format!("{name}.{ext}")))
}

fn extension(name: &str) -> String {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// The name of the row's own folder.
fn leaf(rule: &Rule) -> &str {
    rule.path.file_name().and_then(|n| n.to_str()).unwrap_or("")
}

/// Files that tell a tool that a build or a package is complete. They go
/// first. Without them it starts over, whatever else could not be removed.
pub(crate) fn goes_first(rule: &Rule, file: &Path) -> bool {
    if rule.group == MODELS {
        return models::weights_go_first(rule, file);
    }
    if !matches!(rule.group.as_str(), PROJECTS | DEVELOPERS) {
        return false;
    }
    let Some((folders, name)) = inside(rule, file) else {
        return false;
    };
    if rule.group == PROJECTS {
        return tools::records(tool(rule), leaf(rule), &folders, name, &extension(name));
    }
    match rule.label.as_str() {
        "NuGet" => name == ".nupkg.metadata",
        "Yarn" => matches!(name, ".yarn-metadata.json" | ".yarn-tarball.tgz"),
        "Playwright" => name == "INSTALLATION_COMPLETE",
        _ => false,
    }
}

/// Installed packages that can only be removed together. A package manager
/// takes a package for complete as long as part of it is there.
pub(crate) fn all_or_nothing(rule: &Rule) -> bool {
    tools::together(tool(rule), leaf(rule))
}

/// Whether the tool itself makes its files read-only, so that this says
/// nothing about somebody wanting to keep them.
pub(crate) fn makes_read_only(rule: &Rule) -> bool {
    tools::makes_read_only(tool(rule))
}

/// The folders from the row's own one down to this one.
fn below<'a>(rule: &Rule, folder: &'a Path) -> Option<Vec<&'a str>> {
    let (mut folders, name) = inside(rule, folder)?;
    folders.push(name);
    Some(folders)
}

/// Whether to look for a rule's files in this folder as well.
pub(crate) fn enters_folder(rule: &Rule, folder: &Path) -> bool {
    let left_out = |other: &PathBuf| same_path(other, folder);
    if rule.reach.without.iter().any(left_out) {
        return false;
    }
    (rule.group != CUSTOM || custom::enters(rule, folder))
        && !models::kept_among_temporary_files(rule, folder)
        && (rule.group != PROJECTS
            || below(rule, folder).map_or(tool(rule) != tools::PYTHON, |folders| {
                tools::enters(tool(rule), leaf(rule), &folders)
            }))
}

/// Whether to remove this folder once a cleanup has emptied it.
pub(crate) fn removes_folder(rule: &Rule, folder: &Path) -> bool {
    rule.group != CUSTOM
        && (rule.group != PROJECTS
            || below(rule, folder).map_or(tool(rule) != tools::PYTHON, |folders| {
                tools::removes(tool(rule), leaf(rule), &folders)
            }))
}

#[cfg(test)]
mod tests;
