//! What each tool leaves in a project, how much of it a cleanup may take and
//! what goes first. The rows on the Cleanup page begin with these names.
use super::*;

pub(super) const RUST: &str = "Rust";
pub(super) const NODE: &str = "Node.js";
pub(super) const PYTHON: &str = "Python";
const DOTNET: &str = ".NET";
pub(super) const CMAKE: &str = "CMake";
const MAVEN: &str = "Maven";
pub(super) const GRADLE: &str = "Gradle";
pub(super) const FLUTTER: &str = "Flutter";
pub(super) const UNITY: &str = "Unity";
pub(super) const UNREAL: &str = "Unreal Engine";
const AUTOTOOLS: &str = "Autotools";
const CLOJURE: &str = "Clojure";
const COMPOSER: &str = "Composer";
const DUNE: &str = "Dune";
const ELIXIR: &str = "Elixir";
const GODOT: &str = "Godot";
const HASKELL: &str = "Haskell";
pub(super) const JUPYTER: &str = "Jupyter";
const LEININGEN: &str = "Leiningen";
pub(super) const MESON: &str = "Meson";
const MILL: &str = "Mill";
const PANTS: &str = "Pants";
const PIXI: &str = "Pixi";
pub(super) const RAILS: &str = "Rails";
pub(super) const REACT_NATIVE: &str = "React Native";
const REBAR: &str = "Rebar3";
pub(super) const SBT: &str = "sbt";
const SWIFT: &str = "Swift";
const TERRAFORM: &str = "Terraform";
pub(super) const VISUAL_STUDIO: &str = "Visual Studio";
const ZIG: &str = "Zig";

/// A tool whose folders always have the same names. The others need a closer
/// look, which `Search::projects` takes.
pub(super) struct Tool {
    pub(super) name: &'static str,
    /// Files that its projects have, as `sign` returns them. One is enough.
    signs: &'static [&'static str],
    /// Its list of exact versions, for a folder with installed packages.
    /// Without one, they could not be installed again as they were.
    lock: &'static [&'static str],
    /// Its folders in the project.
    pub(super) folders: &'static [&'static str],
}

impl Tool {
    pub(super) fn found(&self, signs: &Signs) -> bool {
        signs.any(self.signs) && (self.lock.is_empty() || signs.any(self.lock))
    }
}

const fn tool(
    name: &'static str,
    signs: &'static [&'static str],
    folders: &'static [&'static str],
) -> Tool {
    Tool {
        name,
        signs,
        lock: &[],
        folders,
    }
}

const fn packages(
    name: &'static str,
    signs: &'static [&'static str],
    lock: &'static [&'static str],
    folders: &'static [&'static str],
) -> Tool {
    Tool {
        name,
        signs,
        lock,
        folders,
    }
}

pub(super) const NODE_LOCKS: [&str; 6] = [
    "package-lock.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "npm-shrinkwrap.json",
    "bun.lock",
    "bun.lockb",
];

pub(super) const TOOLS: [Tool; 26] = [
    packages(NODE, &["package.json"], &NODE_LOCKS, &["node_modules"]),
    tool(
        NODE,
        &["package.json"],
        &[
            ".next/cache",
            ".angular/cache",
            ".turbo/cache",
            ".nuxt",
            ".svelte-kit",
            ".parcel-cache",
            ".docusaurus",
        ],
    ),
    tool(PYTHON, &PYTHON_SIGNS, &[".tox", ".nox"]),
    tool(DOTNET, &[".csproj", ".fsproj", ".vbproj"], &["obj"]),
    tool(MAVEN, &["pom.xml"], &["target"]),
    tool(GRADLE, &GRADLE_SIGNS, &[".gradle", ".cxx"]),
    tool(
        AUTOTOOLS,
        &["configure.ac", "configure.in"],
        &["autom4te.cache"],
    ),
    tool(CLOJURE, &["deps.edn"], &[".cpcache"]),
    packages(
        COMPOSER,
        &["composer.json"],
        &["composer.lock"],
        &["vendor"],
    ),
    tool(DUNE, &["dune-project", "dune-workspace"], &["_build"]),
    tool(
        ELIXIR,
        &["mix.exs"],
        &[
            "_build",
            ".elixir_ls",
            ".elixir-tools",
            ".expert",
            ".lexical",
        ],
    ),
    // Godot 3 used the other folder.
    tool(GODOT, &["project.godot"], &[".godot", ".import"]),
    tool(HASKELL, &["stack.yaml"], &[".stack-work"]),
    tool(HASKELL, &["cabal.project", ".cabal"], &["dist-newstyle"]),
    tool(JUPYTER, &[".ipynb"], &[".ipynb_checkpoints"]),
    tool(LEININGEN, &["project.clj"], &["target"]),
    tool(
        MILL,
        &["build.mill", "build.mill.yaml", "build.sc"],
        &["out"],
    ),
    tool(PANTS, &["pants.toml"], &[".pants.d"]),
    packages(
        PIXI,
        &["pixi.toml", "pyproject.toml"],
        &["pixi.lock"],
        &[".pixi/envs", ".pixi/solve-group-envs"],
    ),
    packages(REBAR, &["rebar.config"], &["rebar.lock"], &["_build"]),
    tool(SBT, &["build.sbt"], &["target", "project/target"]),
    tool(SWIFT, &["package.swift"], &[".build"]),
    packages(
        TERRAFORM,
        &[".terraform.lock.hcl"],
        &[".terraform.lock.hcl"],
        &[".terraform/providers"],
    ),
    tool(VISUAL_STUDIO, &[".sln", ".slnx"], &[".vs"]),
    tool(ZIG, &["build.zig"], &[".zig-cache", "zig-cache"]),
    tool(
        UNREAL,
        &UNREAL_SIGNS,
        &["Intermediate/Build", "DerivedDataCache"],
    ),
];

pub(super) const PYTHON_SIGNS: [&str; 5] = [
    "pyproject.toml",
    "setup.py",
    "setup.cfg",
    "requirements.txt",
    "pipfile",
];
pub(super) const GRADLE_SIGNS: [&str; 2] = ["build.gradle", "build.gradle.kts"];
pub(super) const UNREAL_SIGNS: [&str; 2] = [".uproject", ".uplugin"];
/// The last two have copies of Flutter itself, which every build renews.
pub(super) const FLUTTER_FOLDERS: [&str; 4] = [
    ".dart_tool",
    "build",
    "linux/flutter/ephemeral",
    "windows/flutter/ephemeral",
];
/// The project of an Android app inside one for React Native.
pub(super) const REACT_NATIVE_FOLDERS: [&str; 4] = [
    "android/app/build",
    "android/app/.cxx",
    "android/build",
    "android/.gradle",
];

/// The project files in a folder.
#[derive(Default)]
pub(super) struct Signs(Vec<&'static str>);

impl Signs {
    pub(super) fn any(&self, signs: &[&str]) -> bool {
        signs.iter().any(|sign| self.0.contains(sign))
    }

    pub(super) fn add(&mut self, sign: &'static str, valid: impl FnOnce() -> bool) {
        if !self.0.contains(&sign) && valid() {
            self.0.push(sign);
        }
    }
}

/// Whether a file of this name, in small letters, says something about the
/// project. Those that only have an ending in common are known by that.
pub(super) fn sign(name: &str) -> Option<&'static str> {
    macro_rules! whole {
        ($($known:literal)*) => {
            match name { $($known => Some($known),)* _ => None }
        };
    }
    let whole = whole!(
        "cargo.toml" "package.json" "package-lock.json" "yarn.lock" "pnpm-lock.yaml"
        "npm-shrinkwrap.json" "bun.lock" "bun.lockb" "pubspec.yaml" ".metadata"
        ".flutter-plugins-dependencies" "pyproject.toml" "setup.py" "setup.cfg"
        "requirements.txt" "pipfile" "cmakelists.txt" "pom.xml" "build.gradle"
        "build.gradle.kts" "configure.ac" "configure.in" "deps.edn" "composer.json"
        "composer.lock" "dune-project" "dune-workspace" "mix.exs" "project.godot"
        "stack.yaml" "cabal.project" "project.clj" "meson.build" "build.mill"
        "build.mill.yaml" "build.sc" "pants.toml" "pixi.toml" "pixi.lock" "gemfile"
        "rebar.config" "rebar.lock" "build.sbt" "package.swift" ".terraform.lock.hcl"
        "build.zig"
    );
    whole.or_else(|| {
        [
            ".uproject",
            ".uplugin",
            ".csproj",
            ".fsproj",
            ".vbproj",
            ".vcxproj",
            ".sln",
            ".slnx",
            ".cabal",
            ".ipynb",
        ]
        .into_iter()
        .find(|end| name.len() > end.len() && name.ends_with(end))
    })
}

/// Everything that Cargo needs to go on with a build. The finished programs
/// are beside these folders and stay.
const RUST_FOLDERS: [&str; 5] = [".fingerprint", "build", "deps", "examples", "incremental"];
/// What Gradle makes on the way. Its libraries, packages and reports are
/// beside these folders.
pub(super) const GRADLE_FOLDERS: [&str; 7] = [
    "classes",
    "generated",
    "intermediates",
    "kotlin",
    "kspCaches",
    "resources",
    "tmp",
];
const MAVEN_FOLDERS: [&str; 8] = [
    "classes",
    "generated-sources",
    "generated-test-sources",
    "maven-archiver",
    "maven-status",
    "failsafe-reports",
    "surefire-reports",
    "test-classes",
];
/// Unity's own copies of what it has imported. The window's layout and the
/// settings for builds are beside them.
const UNITY_FOLDERS: [&str; 13] = [
    "APIUpdater",
    "Artifacts",
    "Bee",
    "BuildPlayerData",
    "BurstCache",
    "Il2cppBuildCache",
    "PackageCache",
    "PlayerDataCache",
    "ScriptAssemblies",
    "Search",
    "ShaderCache",
    "SplashScreenCache",
    "TempArtifacts",
];
const UNITY_FILES: [&str; 5] = [
    "ArtifactDB",
    "ArtifactDB-lock",
    "ShaderCache.db",
    "SourceAssetDB",
    "SourceAssetDB-lock",
];
/// Caches of checkers that Python projects have beside their own files.
const PYTHON_CACHES: [&str; 3] = [".mypy_cache", ".pytest_cache", ".ruff_cache"];

pub(super) fn python_checker(name: &str) -> bool {
    known(name, &PYTHON_CACHES)
}

/// Finished packages that tools for Java and Scala leave in their folder.
const JAVA_PACKAGES: [&str; 9] = [
    "jar", "war", "ear", "zip", "tgz", "msi", "exe", "deb", "rpm",
];
/// sbt's plugins put finished programs in these.
const SBT_PROGRAMS: [&str; 5] = [
    "dist",
    "graalvm-native-image",
    "native-image",
    "pack",
    "universal",
];

/// What compilers for C and C++ leave in a folder for object files.
fn native_object(ext: &str) -> bool {
    matches!(
        ext,
        "o" | "obj" | "pdb" | "pch" | "gch" | "ilk" | "idb" | "ipch" | "d" | "tlog"
    )
}

/// CMake has these folders below CMakeFiles, or one for each target that
/// Visual Studio builds.
fn cmake_objects(folders: &[&str]) -> bool {
    folders
        .iter()
        .any(|name| name.eq_ignore_ascii_case("CMakeFiles") || ends_with(name, ".dir"))
}

/// Whether the compiler made this one, such as vc143.pdb.
fn compiler_pdb(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.strip_prefix("vc")
        .and_then(|name| name.strip_suffix(".pdb"))
        .is_some_and(|version| !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit()))
}

/// The same for a project of Visual Studio, which can have the program and
/// its own .pdb in that folder too. Models for 3D are called .obj as well,
/// so nothing further down is taken.
fn visual_studio_object(folders: &[&str], name: &str, ext: &str) -> bool {
    match folders {
        [] => {
            (native_object(ext) && ext != "pdb")
                || compiler_pdb(name)
                || matches!(ext, "iobj" | "ipdb" | "recipe" | "sbr")
        }
        [records] => ends_with(records, ".tlog"),
        _ => false,
    }
}

fn ends_with(name: &str, end: &str) -> bool {
    name.len()
        .checked_sub(end.len())
        .and_then(|start| name.get(start..))
        .is_some_and(|part| part.eq_ignore_ascii_case(end))
}

fn is_program(ext: &str) -> bool {
    matches!(ext, "exe" | "dll")
}

fn one_of(folders: &[&str], names: &[&str]) -> bool {
    folders.iter().any(|folder| known(folder, names))
}

/// Whether a cleanup may take this file. `leaf` is the name of the row's
/// folder and `folders` are the ones below it.
pub(super) fn covers(tool: &str, leaf: &str, folders: &[&str], name: &str, ext: &str) -> bool {
    let top = folders.first().copied().unwrap_or("");
    let second = folders.get(1).copied().unwrap_or("");
    let last = folders.last().copied().unwrap_or("");
    let leaf_is = |other: &str| leaf.eq_ignore_ascii_case(other);
    // Somebody works on this copy of a package.
    if one_of(folders, &[".git"]) {
        return false;
    }
    match tool {
        // Installed packages and caches that a tool can do without.
        NODE | AUTOTOOLS | CLOJURE | COMPOSER | PANTS | PIXI | TERRAFORM | ZIG => true,
        // Its releases are finished programs.
        ELIXIR | REBAR => !second.eq_ignore_ascii_case("rel"),
        RUST => known(top, &RUST_FOLDERS),
        DOTNET => {
            let configuration = |name: &str| known(name, &["Debug", "Release"]);
            configuration(top)
                || (known(top, &["x64", "x86", "ARM64", "AnyCPU"]) && configuration(second))
        }
        PYTHON => {
            !whole_project(tool, leaf)
                || (python_cache(last) && matches!(ext, "pyc" | "pyo"))
                || one_of(folders, &PYTHON_CACHES)
        }
        JUPYTER => name.contains("-checkpoint."),
        CMAKE => cmake_objects(folders) && native_object(ext),
        MESON => folders.iter().any(|name| ends_with(name, ".p")) && native_object(ext),
        // The window's layout, breakpoints and settings are in .vs as well.
        VISUAL_STUDIO if leaf_is(".vs") => {
            matches!(ext, "ipch" | "vsidx")
                || starts_with(name, "Browse.VC.db")
                || one_of(folders, &["ipch", "FileContentIndex"])
        }
        VISUAL_STUDIO => visual_studio_object(folders, name, ext),
        MAVEN => known(top, &MAVEN_FOLDERS),
        GRADLE | REACT_NATIVE => {
            // Android Studio keeps its choice of Java in .gradle itself.
            leaf_is(".cxx")
                || (leaf_is(".gradle") && !folders.is_empty())
                || (leaf_is("build") && known(top, &GRADLE_FOLDERS))
        }
        LEININGEN => ext != "jar",
        // A program that Mill starts writes its own files into such a folder.
        MILL => {
            let started = |name: &&str| starts_with(name, "run") && ends_with(name, ".dest");
            ext != "jar" && !is_program(ext) && !folders.iter().any(started)
        }
        SBT => {
            one_of(folders, &["zinc"])
                || (!known(ext, &JAVA_PACKAGES) && !one_of(folders, &SBT_PROGRAMS))
        }
        FLUTTER if leaf_is(".dart_tool") => known(top, &["build", "flutter_build"]),
        FLUTTER if leaf_is("ephemeral") => true,
        FLUTTER => {
            // Flutter's own steps have a folder with a checksum for a name.
            // Those of plugins are laid out like the app for Android.
            let checksum = top.len() == 32 && top.bytes().all(|b| b.is_ascii_hexdigit());
            checksum
                || known(
                    top,
                    &[".cxx", "flutter_assets", "test_cache", "unit_test_assets"],
                )
                || known(second, &GRADLE_FOLDERS)
                || (known(top, &["linux", "windows"])
                    && cmake_objects(folders)
                    && native_object(ext))
        }
        UNITY => known(top, &UNITY_FOLDERS) || (folders.is_empty() && known(name, &UNITY_FILES)),
        // A packed cache is made on purpose, to be handed on.
        UNREAL => !leaf_is("DerivedDataCache") || ext != "ddp",
        GODOT if leaf_is(".godot") => {
            known(top, &["exported", "imported", "shader_cache"])
                || (top.eq_ignore_ascii_case("mono") && second.eq_ignore_ascii_case("temp"))
        }
        GODOT => true,
        // Its folders for generated code have programs of their own, which
        // nobody starts.
        DUNE => ext != "exe" || folders.iter().any(|folder| folder.starts_with('.')),
        HASKELL => !is_program(ext),
        // Sources of other packages stay, and so does the list of them.
        SWIFT => {
            let finished = folders.len() <= 2 && (is_program(ext) || matches!(ext, "lib" | "pdb"));
            let packages = known(top, &["artifacts", "checkouts", "repositories"]);
            !finished
                && !packages
                && (!folders.is_empty() || name.eq_ignore_ascii_case("build.db") || ext == "yaml")
        }
        RAILS => !name.starts_with('.'),
        _ => false,
    }
}

/// Files that tell a tool that a build or a package is complete. They go
/// first. Without them it starts over, whatever else could not be removed.
pub(super) fn records(tool: &str, leaf: &str, folders: &[&str], name: &str, ext: &str) -> bool {
    let top = folders.first().copied().unwrap_or("");
    match tool {
        // Cargo 1.100 and later keep these beside each output.
        RUST => top == ".fingerprint" || (top == "build" && folders.get(3) == Some(&"fingerprint")),
        NODE => name == "package.json" || (folders.is_empty() && name.starts_with('.')),
        PYTHON => matches!(name, ".tox-info.json" | ".tox-config1" | "pyvenv.cfg"),
        COMPOSER => {
            (folders.is_empty() && name == "autoload.php")
                || (folders.len() == 1 && top == "composer" && starts_with(name, "installed."))
        }
        PIXI => folders.contains(&"conda-meta"),
        REBAR => matches!(ext, "app" | "dag") || starts_with(name, "hex_metadata"),
        ELIXIR => folders.contains(&".mix"),
        MAVEN => top == "maven-status",
        LEININGEN => folders.last() == Some(&"stale"),
        SBT => folders
            .iter()
            .any(|f| matches!(*f, "streams" | "sync" | "update" | "zinc")),
        MILL => ext == "json",
        DUNE => folders.is_empty(),
        HASKELL => {
            folders.contains(&"cache")
                || matches!(name, "package.cache" | "setup-config" | "stack.sqlite3")
        }
        ZIG => top == "h",
        SWIFT => folders.is_empty(),
        UNITY => folders.is_empty(),
        GODOT => ext == "md5",
        VISUAL_STUDIO => leaf != ".vs" && matches!(ext, "lastbuildstate" | "tlog"),
        _ => false,
    }
}

/// Installed packages that can only be removed together. A package manager
/// takes a package for complete as long as part of it is there.
pub(super) fn together(tool: &str, leaf: &str) -> bool {
    match tool {
        NODE => leaf == "node_modules",
        COMPOSER | PIXI | REBAR => true,
        _ => false,
    }
}

/// Dune takes the right to write from every file that it has made.
pub(super) fn makes_read_only(tool: &str) -> bool {
    tool == DUNE
}

/// Whether the row stands for the whole project. The caches that Python makes
/// are among the project's own files.
fn whole_project(tool: &str, leaf: &str) -> bool {
    tool == PYTHON && !known(leaf, &[".nox", ".tox"])
}

/// Whether a folder below the row's own one is looked through.
pub(super) fn enters(tool: &str, leaf: &str, folders: &[&str]) -> bool {
    let Some(name) = folders.last() else {
        return true;
    };
    match tool {
        _ if whole_project(tool, leaf) => {
            python_cache(name) || one_of(folders, &PYTHON_CACHES) || !excluded(name)
        }
        ELIXIR | REBAR => !(folders.len() == 2 && name.eq_ignore_ascii_case("rel")),
        _ => true,
    }
}

/// Whether a folder goes once a cleanup has emptied it.
pub(super) fn removes(tool: &str, leaf: &str, folders: &[&str]) -> bool {
    !whole_project(tool, leaf)
        || folders.last().is_some_and(|name| python_cache(name))
        || one_of(folders, &PYTHON_CACHES)
}

fn python_cache(name: &str) -> bool {
    name.eq_ignore_ascii_case("__pycache__")
}

/// What the row says about the files.
pub(super) fn note(tool: &str, leaf: &str) -> &'static str {
    match tool {
        NODE | COMPOSER | PIXI | TERRAFORM if together(tool, leaf) || tool == TERRAFORM => {
            "Installed packages, unchanged for at least 7 days. Install them again before you use the project."
        }
        GODOT | UNITY => {
            "Unchanged for at least 7 days. The project takes longer to open the next time."
        }
        UNREAL if leaf.eq_ignore_ascii_case("DerivedDataCache") => {
            "Unchanged for at least 7 days. The project takes longer to open the next time."
        }
        JUPYTER => "Checkpoints unchanged for at least 7 days. The notebooks stay.",
        _ => "Unchanged for at least 7 days. The next build takes longer.",
    }
}
