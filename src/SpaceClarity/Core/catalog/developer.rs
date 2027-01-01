//! Developer caches in the desktop account's standard locations. Do not read
//! tool settings or environment overrides to discover more deletion targets.
use super::*;

impl Catalogue<'_> {
    pub(super) fn developer_caches(&mut self) {
        let loc = self.loc;
        if cancelled(self.stop) {
            return;
        }
        // Package archives can be needed for an offline build. Preserve
        // read-only files even when the browser cache override is enabled.
        for (label, relative) in [
            ("npm", "npm-cache/_cacache"),
            ("pip", "pip/Cache"),
            ("Yarn", "Yarn/Cache"),
            ("NuGet", "NuGet/v3-cache"),
            ("Poetry", "pypoetry/Cache/artifacts"),
            ("Composer", "Composer/files"),
            ("Go", "go-build"),
            ("sccache", "Mozilla/sccache/cache"),
            ("pnpm", "pnpm/store"),
            ("uv", "uv/cache"),
            ("vcpkg", "vcpkg/archives"),
            ("Deno", "deno"),
            ("Playwright", "ms-playwright"),
            ("Cypress", "Cypress/Cache"),
        ] {
            self.developer_leaf(label, loc.local.join(relative), Action::Tree);
        }
        for base in [&loc.local, &loc.roaming] {
            self.ccache_buckets(&base.join("ccache"));
        }
        if let Some(home) = &loc.profile {
            for (label, relative) in [
                ("Cargo", ".cargo/registry/cache"),
                ("rustup", ".rustup/downloads"),
                ("Gradle", ".gradle/caches/build-cache-1"),
                ("Maven", ".m2/repository"),
                ("NuGet", ".nuget/packages"),
                ("Bun", ".bun/install/cache"),
                ("pnpm", ".pnpm-store"),
                ("Puppeteer", ".cache/puppeteer"),
                ("Selenium", ".cache/selenium"),
            ] {
                self.developer_leaf(label, home.join(relative), Action::Tree);
            }
            self.ccache_buckets(&home.join(".ccache"));
        }

        for (label, relative) in [
            ("Visual Studio Code", "Code"),
            ("Visual Studio Code Insiders", "Code - Insiders"),
            ("VSCodium", "VSCodium"),
            ("Cursor", "Cursor"),
            ("Windsurf", "Windsurf"),
        ] {
            let editor = loc.roaming.join(relative);
            if cancelled(self.stop) || !trusted(&editor) {
                continue;
            }
            for leaf in CACHE_NAMES
                .into_iter()
                .chain(GRAPHICS_NAMES)
                .chain(["CachedData"])
            {
                self.developer_leaf(label, editor.join(leaf), Action::Cache);
            }
            self.developer_leaf(label, editor.join("CachedExtensionVSIXs"), Action::Tree);
        }

        // SpaceClarity only removes ordinary files from UI rendering caches.
        // The independent Docker build cache action goes through Docker itself.
        #[cfg(windows)]
        if !self.loc.programs.is_empty()
            && !cancelled(self.stop)
            && let Some((path, bytes)) = docker_measure(self.stop)
        {
            self.add(
                DEVELOPERS,
                "Docker",
                DOCKER_DETAIL,
                path,
                Action::DockerCache,
                false,
                0,
                bytes,
            );
        }
        let docker = loc.roaming.join("Docker Desktop");
        if !cancelled(self.stop) && trusted(&docker) {
            for leaf in ["Code Cache", "GPUCache"].into_iter().chain(GRAPHICS_NAMES) {
                self.developer_leaf("Docker Desktop", docker.join(leaf), Action::Cache);
            }
        }

        let vs = loc.local.join("Microsoft/VisualStudio");
        for edition in self.access.directories(&vs, self.stop) {
            let Some(name) = edition.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if let Some((version, instance)) = name.split_once('_')
                && matches!(version, "15.0" | "16.0" | "17.0" | "18.0")
                && instance.len() == 8
                && instance.bytes().all(|b| b.is_ascii_hexdigit())
            {
                self.developer_leaf(
                    "Visual Studio",
                    edition.join("ComponentModelCache"),
                    Action::Tree,
                );
            }
        }

        // LocalHistory, settings and plugins can sit next to the indexes.
        for vendor in ["JetBrains", "Google"] {
            for product in self.access.directories(&loc.local.join(vendor), self.stop) {
                let Some(name) = product.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if let Some(label) = ide_label(vendor, name) {
                    for leaf in ["caches", "index"] {
                        self.developer_leaf(label, product.join(leaf), Action::Tree);
                    }
                }
            }
        }
    }

    fn developer_leaf(&mut self, label: &str, path: PathBuf, action: Action) {
        // A redirected app-data folder can place a cache inside another
        // catalogue entry, or under a shared or system directory.
        if cancelled(self.stop)
            || !trusted(&path)
            || !fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir() && !is_link(&m))
            || self
                .loc
                .programs
                .iter()
                .chain([&self.loc.windows, &self.loc.common])
                .any(|root| overlap(root, &path))
            || self
                .rules
                .iter()
                .any(|r| r.action.directory() && overlap(&r.path, &path))
        {
            return;
        }
        self.add(
            "Developer caches",
            label,
            "Rebuildable cached files. Close the application to release files in use.",
            path,
            action,
            false,
            0,
            0,
        );
    }

    fn ccache_buckets(&mut self, root: &Path) {
        // ccache.conf may live in the cache root. A populated bucket has
        // a single hexadecimal digit as its name and its own cache marker.
        for bucket in self.access.directories(root, self.stop) {
            let Some(name) = bucket.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.len() == 1 && name.as_bytes()[0].is_ascii_hexdigit() {
                let marker = bucket.join("CACHEDIR.TAG");
                if trusted(&marker)
                    && fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && !is_link(&m))
                {
                    self.developer_leaf("ccache", bucket, Action::Tree);
                }
            }
        }
    }
}

/// Match a product and a release such as IdeaIC2024.3 or AndroidStudio2025.1.2.
/// A renamed backup or an unrelated directory under the vendor is excluded.
fn ide_label(vendor: &str, name: &str) -> Option<&'static str> {
    let (product, version) = name.split_at(name.find("20")?);
    let mut parts = version.split('.');
    let year = parts.next()?;
    if year.len() != 4
        || !year.bytes().all(|b| b.is_ascii_digit())
        || !matches!(parts.next(), Some("1" | "2" | "3"))
        || parts
            .next()
            .is_some_and(|p| p.is_empty() || p.len() > 2 || !p.bytes().all(|b| b.is_ascii_digit()))
        || parts.next().is_some()
    {
        return None;
    }
    match (vendor, product) {
        ("Google", "AndroidStudio" | "AndroidStudioPreview") => Some("Android Studio"),
        ("JetBrains", "IntelliJIdea" | "IdeaIC") => Some("IntelliJ IDEA"),
        ("JetBrains", "PyCharm" | "PyCharmCE") => Some("PyCharm"),
        ("JetBrains", "WebStorm") => Some("WebStorm"),
        ("JetBrains", "PhpStorm") => Some("PhpStorm"),
        ("JetBrains", "GoLand") => Some("GoLand"),
        ("JetBrains", "Rider") => Some("Rider"),
        ("JetBrains", "CLion") => Some("CLion"),
        ("JetBrains", "RustRover") => Some("RustRover"),
        ("JetBrains", "DataGrip") => Some("DataGrip"),
        ("JetBrains", "RubyMine") => Some("RubyMine"),
        ("JetBrains", "DataSpell") => Some("DataSpell"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core::catalog::catalogue_fixtures::{catalogue, fixture};

    #[test]
    fn standard_caches_need_review_and_preserve_package_read_only_files() {
        let (_fixture, loc) = fixture();
        let home = loc.profile.as_ref().unwrap();
        let expected = [
            (&loc.local, "npm-cache/_cacache", "npm", Action::Tree),
            (&loc.local, "pip/Cache", "pip", Action::Tree),
            (&loc.local, "Yarn/Cache", "Yarn", Action::Tree),
            (&loc.local, "NuGet/v3-cache", "NuGet", Action::Tree),
            (
                &loc.local,
                "pypoetry/Cache/artifacts",
                "Poetry",
                Action::Tree,
            ),
            (&loc.local, "Composer/files", "Composer", Action::Tree),
            (&loc.local, "go-build", "Go", Action::Tree),
            (&loc.local, "Mozilla/sccache/cache", "sccache", Action::Tree),
            (&loc.local, "pnpm/store", "pnpm", Action::Tree),
            (&loc.local, "uv/cache", "uv", Action::Tree),
            (&loc.local, "vcpkg/archives", "vcpkg", Action::Tree),
            (&loc.local, "deno", "Deno", Action::Tree),
            (&loc.local, "ms-playwright", "Playwright", Action::Tree),
            (&loc.local, "Cypress/Cache", "Cypress", Action::Tree),
            (home, ".m2/repository", "Maven", Action::Tree),
            (home, ".nuget/packages", "NuGet", Action::Tree),
            (home, ".bun/install/cache", "Bun", Action::Tree),
            (home, ".pnpm-store", "pnpm", Action::Tree),
            (home, ".cache/puppeteer", "Puppeteer", Action::Tree),
            (home, ".cache/selenium", "Selenium", Action::Tree),
            (home, ".cargo/registry/cache", "Cargo", Action::Tree),
            (home, ".rustup/downloads", "rustup", Action::Tree),
            (home, ".gradle/caches/build-cache-1", "Gradle", Action::Tree),
            (
                &loc.roaming,
                "Code/CachedData",
                "Visual Studio Code",
                Action::Cache,
            ),
            (
                &loc.roaming,
                "Code - Insiders/CachedExtensionVSIXs",
                "Visual Studio Code Insiders",
                Action::Tree,
            ),
            (&loc.roaming, "VSCodium/Cache", "VSCodium", Action::Cache),
            (&loc.roaming, "Cursor/Code Cache", "Cursor", Action::Cache),
            (&loc.roaming, "Windsurf/GPUCache", "Windsurf", Action::Cache),
            (
                &loc.roaming,
                "Docker Desktop/GPUCache",
                "Docker Desktop",
                Action::Cache,
            ),
            (
                &loc.roaming,
                "Docker Desktop/Code Cache",
                "Docker Desktop",
                Action::Cache,
            ),
        ];
        for (base, leaf, ..) in expected {
            fs::create_dir_all(base.join(leaf)).unwrap();
        }
        for (base, adjacent) in [
            (home, ".cargo/git/checkouts"),
            (home, ".cargo/registry/src"),
            (home, ".cargo/registry/index"),
            (home, ".rustup/toolchains"),
            (home, ".gradle/caches/modules-2"),
            (home, ".m2/settings.xml.d"),
            (home, ".docker/contexts"),
            (&loc.local, "pypoetry/Cache/virtualenvs"),
            (&loc.local, "Composer/vcs"),
            (&loc.local, "Docker/wsl/data"),
            (&loc.roaming, "Docker Desktop/Local Storage"),
            (&loc.roaming, "Docker Desktop/Cache"),
            (&loc.roaming, "Code/User/workspaceStorage"),
            (&loc.roaming, "Cursor/User/History"),
            (&loc.roaming, "VSCodium/Backups"),
        ] {
            fs::create_dir_all(base.join(adjacent)).unwrap();
        }
        let stop = AtomicBool::new(false);
        for access in [Discovery::Scan, Discovery::Recheck] {
            let mut c = catalogue(&loc, &stop);
            c.access = access;
            c.developer_caches();
            c.developer_caches();
            assert_eq!(c.rules.len(), expected.len());
            for (base, leaf, label, action) in expected {
                let path = base.join(leaf);
                let rule = c
                    .rules
                    .iter()
                    .find(|r| r.path == path)
                    .unwrap_or_else(|| panic!("{path:?}"));
                assert_eq!(rule.label, label);
                assert_eq!(rule.group, "Developer caches");
                assert_eq!(rule.action, action);
                assert!(rule.requires_review());
                assert!(!rule.default_selected && !rule.auto_selectable() && !rule.weekly());
            }
        }
    }

    #[test]
    fn ide_folders_need_a_known_product_and_release_and_ccache_needs_a_marker() {
        let (_fixture, loc) = fixture();
        let expected = [
            loc.local.join("JetBrains/IdeaIC2024.3/caches"),
            loc.local.join("JetBrains/RustRover2026.1/index"),
            loc.local.join("Google/AndroidStudio2025.1.2/caches"),
            loc.local
                .join("Microsoft/VisualStudio/17.0_1234abcd/ComponentModelCache"),
            loc.local.join("ccache/f"),
            loc.roaming.join("ccache/0"),
            loc.profile.as_ref().unwrap().join(".ccache/3"),
        ];
        for path in &expected {
            fs::create_dir_all(path).unwrap();
            if path.ends_with("f") || path.ends_with("0") || path.ends_with("3") {
                fs::write(path.join("CACHEDIR.TAG"), b"cache").unwrap();
            }
        }
        for leaf in [
            "JetBrains/IdeaIC2024.3/LocalHistory",
            "JetBrains/IdeaIC2024.3-backup/caches",
            "JetBrains/PyCharm2026.2.1.2/index",
            "JetBrains/Other2026.1/caches",
            "Google/IdeaIC2024.3/caches",
            "Microsoft/VisualStudio/17.0_1234abcd-old/ComponentModelCache",
            "Microsoft/VisualStudio/17.0_1234abcd/Extensions",
            "ccache/a",
            "ccache/other",
        ] {
            fs::create_dir_all(loc.local.join(leaf)).unwrap();
        }
        fs::write(loc.local.join("ccache/ccache.conf"), b"settings").unwrap();
        fs::write(loc.local.join("ccache/other/CACHEDIR.TAG"), b"cache").unwrap();
        let stop = AtomicBool::new(false);
        for access in [Discovery::Scan, Discovery::Recheck] {
            let mut c = catalogue(&loc, &stop);
            c.access = access;
            c.developer_caches();
            assert_eq!(
                c.rules.iter().map(|r| &r.path).collect::<HashSet<_>>(),
                expected.iter().collect()
            );
        }
    }

    #[test]
    fn developer_scans_skip_protected_folders_links_non_directories_and_cancelled_work() {
        let (_fixture, mut loc) = fixture();
        let cache = loc.local.join("pip/Cache");
        fs::create_dir_all(&cache).unwrap();
        loc.personal.push(cache.join("Documents"));
        fs::create_dir_all(loc.local.join("Yarn")).unwrap();
        fs::write(loc.local.join("Yarn/Cache"), b"file").unwrap();
        let editor = loc.roaming.join("Code");
        fs::create_dir_all(editor.join("Cache")).unwrap();
        loc.downloads = Some(editor);
        let home = loc.profile.take().unwrap();
        fs::create_dir_all(home.join(".cargo/registry/cache")).unwrap();
        #[cfg(unix)]
        {
            fs::create_dir_all(home.join("outside/artifacts")).unwrap();
            fs::create_dir_all(loc.local.join("pypoetry")).unwrap();
            std::os::unix::fs::symlink(home.join("outside"), loc.local.join("pypoetry/Cache"))
                .unwrap();
            std::os::unix::fs::symlink(&cache, loc.local.join("go-build")).unwrap();
        }
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.developer_caches();
        assert!(c.rules.is_empty());
        loc.personal.clear();
        stop.store(true, Ordering::Relaxed);
        let mut c = catalogue(&loc, &stop);
        c.developer_caches();
        assert!(c.rules.is_empty());
    }
}

/// The Maven repository may contain locally published artefacts with no
/// downloadable copy. Only consider a file explicitly recorded as remote.
fn maven_download(file: &Path, filename: &str) -> bool {
    use std::io::Read;
    let Some(parent) = file.parent() else {
        return false;
    };
    let record = parent.join("_remote.repositories");
    if !trusted(&record)
        || !fs::symlink_metadata(&record)
            .is_ok_and(|m| m.is_file() && !is_link(&m) && !is_system(&m) && m.len() <= 64 * 1024)
    {
        return false;
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let Ok(input) = options.open(&record) else {
        return false;
    };
    if !input.metadata().is_ok_and(|m| m.is_file() && !is_link(&m)) {
        return false;
    }
    let mut tracking = String::new();
    if input
        .take(64 * 1024 + 1)
        .read_to_string(&mut tracking)
        .is_err()
        || tracking.len() > 64 * 1024
    {
        return false;
    }
    let mut remote = false;
    for line in tracking.lines() {
        if let Some(id) = line
            .strip_prefix(filename)
            .and_then(|s| s.strip_prefix('>'))
        {
            let Some(id) = id.strip_suffix('=') else {
                return false;
            };
            // A local install is tracked with an empty repository identifier.
            if id.is_empty() || id.contains(['=', '>', ' ', '\t']) {
                return false;
            }
            remote = true;
        }
    }
    remote
}

fn numeric(v: &str) -> bool {
    !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())
}

fn revision(v: &str) -> bool {
    let mut parts = v.split('.');
    parts.next().is_some_and(numeric) && parts.next().is_some_and(numeric) && parts.all(numeric)
}

fn test_browser(name: &str, parts: &[&str]) -> bool {
    // Only installed testing runtimes, never real browser user profiles or
    // a test runner's cookies, history, logs, credentials or configuration.
    if parts.iter().any(|part| {
        part.starts_with('.')
            || part.to_ascii_lowercase().starts_with("profile ")
            || private_web_data(part)
            || known(
                part,
                &[
                    "Default",
                    "User Data",
                    "Profiles",
                    "History",
                    "Cookies",
                    "Login Data",
                    "Cookies-journal",
                    "History-journal",
                    "Web Data",
                    "Favicons",
                    "places.sqlite",
                    "cookies.sqlite",
                    "logins.json",
                    "Local State",
                    "Preferences",
                    "Bookmarks",
                    "Crashpad",
                ],
            )
    }) {
        return false;
    }
    match (name, parts) {
        ("Playwright", [version, _, ..]) => {
            version.rsplit_once('-').is_some_and(|(browser, rev)| {
                numeric(rev)
                    && matches!(
                        browser,
                        "chromium"
                            | "chromium_headless_shell"
                            | "chromium-headless-shell"
                            | "firefox"
                            | "webkit"
                            | "ffmpeg"
                            | "winldd"
                    )
            })
        }
        ("Cypress", [version, "Cypress", _, ..]) => revision(version),
        (
            "Puppeteer",
            [
                "chrome" | "chrome-headless-shell" | "chromium" | "firefox",
                platform,
                _,
                ..,
            ],
        ) => platform.split_once('-').is_some_and(|(os, version)| {
            matches!(os, "win64" | "win32") && (revision(version) || numeric(version))
        }),
        (
            "Selenium",
            [
                "chrome" | "chromedriver" | "firefox" | "geckodriver" | "msedgedriver" | "edge",
                "win64" | "win32",
                version,
                _,
                ..,
            ],
        ) => revision(version),
        _ => false,
    }
}

pub(super) fn accepts_cache_file(rule: &Rule, file: &Path) -> bool {
    if rule.group != DEVELOPERS
        || rule.default_selected
        || !matches!(rule.action, Action::Tree | Action::Cache)
    {
        return false;
    }
    let Ok(relative) = file.strip_prefix(&rule.path) else {
        return false;
    };
    let Some(parts) = relative
        .components()
        .map(|c| match c {
            Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    let Some(&name) = parts.last() else {
        return false;
    };
    if parts.iter().any(|p| {
        browser_profile_component(p)
            || known(
                p,
                &[
                    ".git",
                    ".env",
                    ".npmrc",
                    ".yarnrc",
                    ".netrc",
                    "settings.xml",
                    "NuGet.Config",
                    "credentials",
                ],
            )
    }) {
        return false;
    }
    match rule.label.as_str() {
        "Maven" => {
            parts.len() >= 4
                && name
                    .rsplit_once('.')
                    .is_some_and(|(_, ext)| matches!(ext, "jar" | "aar" | "war" | "ear" | "zip"))
                && maven_download(file, name)
        }
        "NuGet" if rule.path.ends_with(".nuget/packages") => {
            let [id, version, _, ..] = parts.as_slice() else {
                return false;
            };
            !id.starts_with('.')
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                && revision(version.split(['-', '+']).next().unwrap_or_default())
        }
        "pnpm" => {
            matches!(parts.as_slice(), [v, "files"|"index", _, ..] if v.strip_prefix('v').is_some_and(numeric))
        }
        "Bun" => {
            (parts.len() >= 2 && parts[0].contains('@'))
                || name.ends_with(".npm")
                || name.ends_with(".tgz")
        }
        "Deno" => {
            parts.len() >= 2
                && matches!(
                    parts[0],
                    "deps" | "gen" | "npm" | "remote" | "dl" | "wasm" | "jsr"
                )
        }
        "uv" => {
            parts.len() >= 2
                && parts[0].rsplit_once("-v").is_some_and(|(prefix, v)| {
                    numeric(v)
                        && matches!(
                            prefix,
                            "archive"
                                | "wheels"
                                | "built-wheels"
                                | "sdists"
                                | "flat-index"
                                | "simple"
                                | "interpreter"
                                | "environments"
                        )
                })
        }
        "vcpkg" => name.strip_suffix(".zip").is_some_and(|hash| {
            matches!(hash.len(), 40 | 64) && hash.bytes().all(|b| b.is_ascii_hexdigit())
        }),
        "Playwright" | "Puppeteer" | "Cypress" | "Selenium" => test_browser(&rule.label, &parts),
        "ccache" => !name.eq_ignore_ascii_case("CACHEDIR.TAG"),
        _ => true,
    }
}

#[cfg(windows)]
const DOCKER_DETAIL: &str = "Estimate only. Docker prunes dangling build cache unused for 7 days.";

#[cfg(any(windows, test))]
fn docker_bytes(output: &str) -> Option<u64> {
    let value = output.lines().find_map(|line| {
        let (kind, amount) = line.split_once('|')?;
        kind.trim()
            .eq_ignore_ascii_case("Build Cache")
            .then_some(amount.trim())
    })?;
    let cut = value.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let amount: f64 = value[..cut].parse().ok()?;
    let scale: f64 = match value[cut..].split_ascii_whitespace().next()? {
        "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        "KiB" => 1024.0,
        "MiB" => 1048576.0,
        "GiB" => 1073741824.0,
        "TiB" => 1099511627776.0,
        _ => return None,
    };
    let bytes = (amount * scale).round();
    (bytes.is_finite() && bytes > 0.0 && bytes < u64::MAX as f64).then_some(bytes as u64)
}

#[cfg(windows)]
fn docker_binary() -> Option<PathBuf> {
    use windows_sys::Win32::UI::Shell::FOLDERID_ProgramFiles;
    // Never execute in an elevated process, including one impersonating
    // the desktop user on a single worker thread.
    if crate::Core::platform::elevation().ok()? {
        return None;
    }
    let exe =
        system::folder(&FOLDERID_ProgramFiles)?.join("Docker/Docker/resources/bin/docker.exe");
    let exe = crate::Core::platform::native(&exe);
    (trusted(&exe) && fs::symlink_metadata(&exe).is_ok_and(|m| m.is_file() && !is_link(&m)))
        .then_some(exe)
}

#[cfg(windows)]
fn docker_run(exe: &Path, prune: bool, stop: &AtomicBool) -> std::io::Result<String> {
    use std::{
        io::{self, Read},
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        time::Instant,
    };
    let denied = || io::Error::from(io::ErrorKind::PermissionDenied);
    let bin = exe.parent().ok_or_else(denied)?;
    let _guard = hold(bin).ok_or_else(denied)?;
    if cancelled(stop) || !docker_binary().is_some_and(|p| same_path(&p, exe)) {
        return Err(denied());
    }
    let loc = system::locations().ok_or_else(denied)?;
    // Use only the installed CLI and the local Docker Desktop endpoint.
    // Ignore PATH, credentials, contexts, config, plug-ins and remote
    // builders inherited from the interactive shell. No shell or console.
    let mut cmd = Command::new(exe);
    cmd.env_clear()
        .env("SystemRoot", &loc.windows)
        .env("PATH", loc.windows.join("System32"))
        .env("DOCKER_CONFIG", bin)
        .env("DOCKER_BUILDKIT", "0")
        .current_dir(bin)
        .creation_flags(0x08000000)
        .args(["--host", "npipe:////./pipe/docker_engine", "--config"])
        .arg(bin)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    if prune {
        // Only the user's separately reviewed build-cache operation can
        // reach this branch. Never system prune, never images or volumes.
        cmd.args(["builder", "prune", "--filter", "until=168h", "--force"])
            .stdout(Stdio::null());
    } else {
        cmd.args(["system", "df", "--format", "{{.Type}}|{{.Reclaimable}}"])
            .stdout(Stdio::piped());
    }
    let mut child = cmd.spawn()?;
    let (send, result) = std::sync::mpsc::sync_channel(1);
    if let Some(stdout) = child.stdout.take()
        && let Err(error) = std::thread::Builder::new()
            .name("Docker cache size".into())
            .spawn(move || {
                let mut output = String::new();
                let read = stdout
                    .take(8192)
                    .read_to_string(&mut output)
                    .map(|_| output);
                let _ = send.send(read);
            })
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    let start = Instant::now();
    let limit = Duration::from_secs(if prune { 60 } else { 6 });
    loop {
        match child.try_wait() {
            Ok(Some(status)) if !status.success() => return Err(io::ErrorKind::Other.into()),
            Ok(Some(_)) if prune => return Ok(String::new()),
            Ok(Some(_)) => {
                return result
                    .recv_timeout(Duration::from_millis(500))
                    .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?;
            }
            Ok(None) if !cancelled(stop) && start.elapsed() < limit => {
                std::thread::sleep(Duration::from_millis(40));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
    }
}

#[cfg(windows)]
fn docker_measure(stop: &AtomicBool) -> Option<(PathBuf, u64)> {
    let exe = docker_binary()?;
    let bytes = docker_bytes(&docker_run(&exe, false, stop).ok()?)?;
    Some((exe, bytes))
}

pub(crate) fn prune_docker_cache(rule: &Rule) -> std::io::Result<()> {
    #[cfg(windows)]
    if rule.group == DEVELOPERS
        && rule.action == Action::DockerCache
        && !rule.default_selected
        && rule.min_bytes > 0
    {
        return docker_run(&rule.path, true, &AtomicBool::new(false)).map(|_| ());
    }
    let _ = rule;
    Err(std::io::ErrorKind::PermissionDenied.into())
}

#[cfg(test)]
mod extended_tests {
    use super::*;
    use crate::Core::catalog::catalogue_fixtures::{catalogue, fixture};

    #[test]
    fn only_tracked_remote_maven_packages_are_rebuildable() {
        let (_guard, loc) = fixture();
        let root = loc.profile.as_ref().unwrap().join(".m2/repository");
        let folder = root.join("org/example/test/2.0");
        fs::create_dir_all(&folder).unwrap();
        let jar = folder.join("test-2.0.jar");
        fs::write(&jar, b"archive").unwrap();
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.developer_caches();
        let rule = c.rules.iter().find(|r| r.label == "Maven").unwrap();
        assert!(!accepts_cache_file(rule, &jar));
        let record = folder.join("_remote.repositories");
        for (data, expected) in [
            ("test-2.0.jar>central=", true),
            ("test-2.0.jar>=", false),
            ("test-2.0.jar>central=\ntest-2.0.jar>=", false),
            ("test-2.0.pom>central=", false),
            ("# comment\ntest-2.0.jar>repo1=", true),
        ] {
            fs::write(&record, data).unwrap();
            assert_eq!(accepts_cache_file(rule, &jar), expected);
            assert!(!accepts_cache_file(rule, &record));
        }
        assert!(!accepts_cache_file(rule, &folder.join("settings.xml")));
    }

    #[test]
    fn named_package_stores_preserve_settings_and_browser_profiles() {
        let (_guard, loc) = fixture();
        let home = loc.profile.as_ref().unwrap();
        let cases = [
            (
                home,
                ".nuget/packages",
                "sample/2.1.0/lib/sdk.dll",
                "settings/keys.txt",
            ),
            (
                home,
                ".bun/install/cache",
                "demo@1.2.0/lib/index.js",
                "config.toml",
            ),
            (&loc.local, "pnpm/store", "v3/files/ff/12345", "store.json"),
            (
                &loc.local,
                "uv/cache",
                "wheels-v3/registry/archive.whl",
                "git-v1/source/main.py",
            ),
            (
                &loc.local,
                "deno",
                "npm/registry/package/mod.ts",
                "location_data/12ab/local_storage",
            ),
            (
                &loc.local,
                "vcpkg/archives",
                "aa/aa1234567890abcdef1234567890abcdef123456.zip",
                "config.zip",
            ),
            (
                &loc.local,
                "ms-playwright",
                "chromium-1234/chrome-win/chrome.exe",
                "chromium-1234/Profile 1/History",
            ),
            (
                &loc.local,
                "Cypress/Cache",
                "14.1.2/Cypress/Cypress.exe",
                "14.1.2/Cypress/Default/History",
            ),
            (
                home,
                ".cache/puppeteer",
                "chrome/win64-123.2.3.1/chrome-win64/chrome.exe",
                "chrome/win64-123.2.3.1/User Data/History",
            ),
            (
                home,
                ".cache/selenium",
                "chromedriver/win64/124.1.1/chromedriver.exe",
                "chromedriver/win64/124.1.1/Cookies",
            ),
        ];
        for (base, root, _, _) in cases {
            fs::create_dir_all(base.join(root)).unwrap();
        }
        let stop = AtomicBool::new(false);
        for pass in [Discovery::Scan, Discovery::Recheck] {
            let mut c = catalogue(&loc, &stop);
            c.access = pass;
            c.developer_caches();
            assert_eq!(c.rules.len(), cases.len());
            for (base, root, yes, no) in cases {
                let rule = c.rules.iter().find(|r| r.path == base.join(root)).unwrap();
                assert!(
                    accepts_cache_file(rule, &rule.path.join(yes)),
                    "{root}/{yes}"
                );
                assert!(!accepts_cache_file(rule, &rule.path.join(no)));
                if root == ".nuget/packages" {
                    for private in [
                        "profile/places.sqlite",
                        "cache/COOKIES.SQLITE-WAL",
                        "User Data/notes.txt",
                        "profile/History-journal",
                        "profile/Login Data",
                    ] {
                        let file = rule.path.join("sample/2.1.0").join(private);
                        assert!(!accepts_cache_file(rule, &file), "{private}");
                    }
                }
                assert!(!accepts_cache_file(rule, &rule.path.join("..").join(yes)));
                assert!(rule.requires_review() && !rule.default_selected && !rule.weekly());
            }
        }
    }

    #[test]
    fn docker_estimate_is_only_from_positive_reclaimable_build_cache() {
        assert_eq!(
            docker_bytes("Images|16GB (20%)\r\nBuild Cache|1.25GB (98%)\r\n"),
            Some(1_250_000_000)
        );
        assert_eq!(
            docker_bytes("Build Cache|512 MiB (100%)"),
            Some(536_870_912)
        );
        for line in [
            "Images|20GB",
            "Build Cache|0B",
            "Build Cache|NaN",
            "Build Cache|-4GB",
            "Build Cache|3e9",
            "Containers|1.2GB",
        ] {
            assert!(docker_bytes(line).is_none(), "{line}");
        }
    }
}
