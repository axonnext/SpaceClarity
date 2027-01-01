use super::*;
use crate::Core::catalog::catalogue_fixtures::{catalogue, fixture};

fn put(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"fixture").unwrap();
}

fn discover_projects(
    loc: &Locations,
    access: Discovery,
    extras: &[String],
    complete: bool,
) -> Vec<Rule> {
    let stop = AtomicBool::new(false);
    let mut c = catalogue(loc, &stop);
    c.access = access;
    assert_eq!(c.project_build_files(extras, &LeftOut::default()), complete);
    c.rules
}

/// A project of one tool: the files that show whose it is, the row's folder,
/// what a cleanup may take from that, and what has to survive it.
struct Sample {
    project: &'static str,
    signs: &'static [&'static str],
    tool: &'static str,
    folder: &'static str,
    made: &'static [&'static str],
    keep: &'static [&'static str],
}

const fn sample(
    project: &'static str,
    signs: &'static [&'static str],
    tool: &'static str,
    folder: &'static str,
    made: &'static [&'static str],
    keep: &'static [&'static str],
) -> Sample {
    Sample {
        project,
        signs,
        tool,
        folder,
        made,
        keep,
    }
}

const SAMPLES: [Sample; 57] = [
    sample(
        "Projects/Atlas",
        &["Cargo.toml", "target/debug/.cargo-lock"],
        "Rust",
        "target/debug",
        &["incremental/atlas/s-123/query-cache.bin"],
        &["atlas.exe", "atlas.pdb", ".cargo-lock"],
    ),
    sample(
        "Projects/Atlas",
        &["target/release/.fingerprint/a/lib-a"],
        "Rust",
        "target/release",
        &["build/ssl-f1212a1234567890/out/crypto.lib"],
        &["atlas.pdb"],
    ),
    sample(
        "Projects/Atlas",
        &[
            "target/aarch64-pc-windows-msvc/dist/.cargo-lock",
            "target/doc/atlas/build/index.html",
        ],
        "Rust",
        "target/aarch64-pc-windows-msvc/dist",
        &["deps/atlas-f1212a1234567890.exe"],
        &["bundle/atlas.zip"],
    ),
    sample(
        "source/repos/Site",
        &["package.json"],
        "Node.js",
        ".next/cache",
        &["webpack/0.pack.old"],
        &["../../page.js", "../server/app.js"],
    ),
    sample(
        "source/repos/Site",
        &[],
        "Node.js",
        "node_modules/.cache",
        &["ts/build.tsbuildinfo"],
        &["../demo/index.js"],
    ),
    sample(
        "source/repos/Shop",
        &["package.json"],
        "Node.js",
        ".nuxt",
        &["dist/server/server.mjs"],
        &["../.output/server/index.mjs", "../nuxt.config.ts"],
    ),
    sample(
        "source/repos/Shop",
        &[],
        "Node.js",
        ".svelte-kit",
        &["generated/client/app.js"],
        &["../build/index.js"],
    ),
    sample(
        "source/repos/Shop",
        &[],
        "Node.js",
        ".parcel-cache",
        &["data.mdb"],
        &["../dist/index.html"],
    ),
    sample(
        "source/repos/Shop",
        &[],
        "Node.js",
        ".docusaurus",
        &["routes.js"],
        &["../docs/intro.md"],
    ),
    sample(
        "Dev/Charts",
        &["pyproject.toml"],
        "Python",
        "",
        &[
            "src/charts/__pycache__/bars.cpython-315.pyc",
            ".mypy_cache/3.15/charts/bars.data.json",
            ".pytest_cache/v/cache/lastfailed",
            "tools/.ruff_cache/0.14.1/1234",
        ],
        &[
            "src/charts/bars.pyc",
            "src/charts/__pycache__/notes.txt",
            "src/charts/bars.py",
            ".env",
        ],
    ),
    sample(
        "Dev/Charts",
        &[],
        "Python",
        ".tox",
        &["py315/Lib/site-packages/attr/__init__.py", ".pkg/a.txt"],
        &["../tox.ini"],
    ),
    sample(
        "Dev/Charts",
        &[],
        "Python",
        ".nox",
        &["tests/pyvenv.cfg", "tests/Scripts/python.exe"],
        &["../noxfile.py"],
    ),
    sample(
        "repos/Editor",
        &["Editor.csproj"],
        ".NET",
        "obj",
        &["Debug/net10.0/Editor.dll", "x64/Release/apphost.exe"],
        &["project.assets.json"],
    ),
    sample(
        "repos/Solver",
        &["CMakeLists.txt", "build/CMakeCache.txt"],
        "CMake",
        "build",
        &["src/CMakeFiles/solver.dir/main.cpp.obj"],
        &["Release/solver.exe", "teapot.obj"],
    ),
    sample(
        "repos/Solver",
        &["out/build/x64-Debug/CMakeCache.txt"],
        "CMake",
        "out/build/x64-Debug",
        &["solver.dir/Debug/main.obj", "solver.dir/Debug/vc145.pdb"],
        &["Debug/solver.pdb"],
    ),
    sample(
        "Projects/Tables",
        &["pom.xml"],
        "Maven",
        "target",
        &[
            "test-classes/example/CellTest.class",
            "maven-status/maven-compiler-plugin/compile/default-compile/inputFiles.lst",
        ],
        &["tables-1.0.jar", "site/index.html"],
    ),
    sample(
        "Dev/Canvas",
        &["build.gradle.kts"],
        "Gradle",
        "build",
        &["classes/kotlin/main/Pen.class", "tmp/jar/MANIFEST.MF"],
        &["libs/canvas.jar", "reports/index.html"],
    ),
    sample(
        "Dev/Canvas",
        &[],
        "Gradle",
        ".gradle",
        &["9.2/executionHistory/executionHistory.bin"],
        &["config.properties"],
    ),
    sample(
        "Dev/Canvas",
        &[],
        "Gradle",
        ".cxx",
        &["Debug/4z2/arm64-v8a/build.ninja"],
        &["../src/main.cpp"],
    ),
    sample(
        "Projects/Mobile",
        &["pubspec.yaml", ".metadata"],
        "Flutter",
        ".dart_tool",
        &["flutter_build/428/app.dill", "build/1/x.o"],
        &["package_config.json", "source.dart"],
    ),
    sample(
        "Projects/Mobile",
        &[],
        "Flutter",
        "build",
        &[
            "b1e0a7f3c9d24f60a1b2c3d4e5f60718/_composite.stamp",
            "app/intermediates/dex/debug/classes.dex",
            "flutter_assets/AssetManifest.bin",
            "windows/x64/runner/mobile.dir/Debug/main.obj",
        ],
        &[
            "app/outputs/flutter-apk/app-release.apk",
            "windows/x64/runner/Release/mobile.exe",
            "windows/x64/runner/Release/mobile.pdb",
            "web/index.html",
        ],
    ),
    sample(
        "Projects/Mobile",
        &[],
        "Flutter",
        "windows/flutter/ephemeral",
        &["flutter_windows.dll.pdb", "cpp_client_wrapper/core.cc"],
        &["../generated_plugins.cmake", "../../runner/main.cpp"],
    ),
    sample(
        "Projects/Island",
        &[
            "Assets/hut.fbx",
            "Packages/manifest.json",
            "ProjectSettings/ProjectVersion.txt",
        ],
        "Unity",
        "Library",
        &[
            "Bee/artifacts/1900b0a.dag/hut.obj",
            "PackageCache/com.unity.timeline/package.json",
            "Artifacts/0a/0a12",
            "ArtifactDB",
            "SourceAssetDB",
        ],
        &["LastSceneManagerSetup.txt", "EditorUserBuildSettings.asset"],
    ),
    sample(
        "Projects/Town",
        &["Town.uproject"],
        "Unreal Engine",
        "Intermediate/Build",
        &["Win64/x64/Town/module.pch", "Win64/Town/Inc/hut.gen.cpp"],
        &["../../Saved/Autosaves/hut.umap", "../../Content/hut.uasset"],
    ),
    sample(
        "Projects/Town",
        &[],
        "Unreal Engine",
        "DerivedDataCache",
        &["0/1/2/TEXTURE_12.udd"],
        &["Compressed.ddp"],
    ),
    sample(
        "Projects/Town/Plugins/Rain",
        &["Rain.uplugin"],
        "Unreal Engine",
        "Intermediate/Build",
        &["Win64/x64/Rain/drop.obj"],
        &["../../Binaries/Win64/Rain.dll"],
    ),
    sample(
        "Projects/Tools",
        &["configure.ac"],
        "Autotools",
        "autom4te.cache",
        &["requests", "traces.0"],
        &["../configure"],
    ),
    sample(
        "Projects/Rules",
        &["deps.edn"],
        "Clojure",
        ".cpcache",
        &["1234.cp", "1234.basis"],
        &["../src/rules.clj"],
    ),
    sample(
        "Projects/Blog",
        &["composer.json", "composer.lock"],
        "Composer",
        "vendor",
        &["autoload.php", "symfony/console/Application.php"],
        &["../src/Kernel.php", "acme/tool/.git/HEAD"],
    ),
    sample(
        "Projects/Proof",
        &["dune-project"],
        "Dune",
        "_build",
        &["default/bin/.main.eobjs/native/main.o", ".db", "log"],
        &["default/bin/main.exe"],
    ),
    sample(
        "Projects/Chat",
        &["mix.exs"],
        "Elixir",
        "_build",
        &[
            "dev/lib/chat/ebin/chat.beam",
            "dev/lib/chat/.mix/compile.lock",
        ],
        &["prod/rel/chat/bin/chat"],
    ),
    sample(
        "Projects/Chat",
        &[],
        "Elixir",
        ".elixir_ls",
        &["build/test/lib/chat/ebin/Elixir.Chat.beam"],
        &["../deps/jason/mix.exs"],
    ),
    sample(
        "Projects/Maze",
        &["project.godot"],
        "Godot",
        ".godot",
        &[
            "imported/wall.png-0a1b.ctex",
            "shader_cache/a/b.cache",
            "mono/temp/bin/Debug/Maze.dll",
        ],
        &["editor/project_metadata.cfg", "uid_cache.bin"],
    ),
    sample(
        "Projects/Maze",
        &[],
        "Godot",
        ".import",
        &["wall.png-0a1b.stex"],
        &["../wall.png.import"],
    ),
    sample(
        "Projects/Parser",
        &["stack.yaml"],
        "Haskell",
        ".stack-work",
        &["dist/12/build/Main.o", "stack.sqlite3"],
        &["install/12/bin/parser.exe"],
    ),
    sample(
        "Projects/Parser",
        &["parser.cabal"],
        "Haskell",
        "dist-newstyle",
        &["build/x86_64-windows/ghc-9.12.2/parser-1.0/build/Lib.hi"],
        &["build/x86_64-windows/ghc-9.12.2/parser-1.0/x/parser/build/parser/parser.exe"],
    ),
    sample(
        "Projects/Study",
        &["Rain.ipynb"],
        "Jupyter",
        ".ipynb_checkpoints",
        &["Rain-checkpoint.ipynb"],
        &["Snow-checkpoint.ipynb", "Rain.ipynb"],
    ),
    sample(
        "Projects/Report",
        &["project.clj"],
        "Leiningen",
        "target",
        &["uberjar/classes/report/core.class", "uberjar/stale/extract"],
        &["uberjar/report-1.0-standalone.jar"],
    ),
    sample(
        "Projects/Player",
        &["meson.build", "release-x64/meson-private/coredata.dat"],
        "Meson",
        "release-x64",
        &["src/player.exe.p/main.c.obj"],
        &["src/player.exe", "src/player.pdb", "build.ninja"],
    ),
    sample(
        "Projects/Orders",
        &["build.mill"],
        "Mill",
        "out",
        &["app/compile.dest/classes/App.class", "app/compile.json"],
        &["app/assembly.dest/out.jar", "app/run.dest/orders.csv"],
    ),
    sample(
        "Projects/Mono",
        &["pants.toml"],
        "Pants",
        ".pants.d",
        &["workdir/pants.log"],
        &["../dist/tool.pex"],
    ),
    sample(
        "Projects/Lab",
        &["pixi.toml", "pixi.lock"],
        "Pixi",
        ".pixi/envs",
        &["default/python.exe", "default/conda-meta/history"],
        &["../config.toml"],
    ),
    sample(
        "Projects/Lab",
        &[],
        "Pixi",
        ".pixi/solve-group-envs",
        &["all/python.exe"],
        &["../../pixi.lock"],
    ),
    sample(
        "Projects/Store",
        &["Gemfile", "config/application.rb"],
        "Rails",
        "tmp/cache",
        &["bootsnap/load-path-cache", "assets/sprockets/v4/a.cache"],
        &[".keep", "../pids/server.pid"],
    ),
    sample(
        "Projects/Travel",
        &["package.json", "android/app/build.gradle"],
        "React Native",
        "android/app/build",
        &["intermediates/dex/debug/classes.dex"],
        &["outputs/apk/release/app-release.apk"],
    ),
    sample(
        "Projects/Travel",
        &[],
        "React Native",
        "android/app/.cxx",
        &["Debug/1a/arm64-v8a/CMakeCache.txt"],
        &["../src/main/jni/main.cpp"],
    ),
    sample(
        "Projects/Travel",
        &[],
        "React Native",
        "android/build",
        &["generated/autolinking/autolinking.json"],
        &["reports/problems.html"],
    ),
    sample(
        "Projects/Travel",
        &[],
        "React Native",
        "android/.gradle",
        &["9.2/fileHashes/fileHashes.bin"],
        &["config.properties", "../local.properties"],
    ),
    sample(
        "Projects/Queue",
        &["rebar.config", "rebar.lock"],
        "Rebar3",
        "_build",
        &["default/lib/jsx/ebin/jsx.beam", "default/lib/.rebar3/a"],
        &["prod/rel/queue/bin/queue"],
    ),
    sample(
        "Projects/Stream",
        &["build.sbt", "core/target/streams/compile/out"],
        "sbt",
        "target",
        &["scala-3.7.4/classes/Main.class", "scala-3.7.4/zinc/a.zip"],
        &["scala-3.7.4/stream_3-1.0.jar", "universal/stage/bin/stream"],
    ),
    sample(
        "Projects/Stream",
        &[],
        "sbt",
        "project/target",
        &["scala-2.12/sbt-1.0/classes/a.class"],
        &["../build.properties"],
    ),
    sample(
        "Projects/Stream/core",
        &[],
        "sbt",
        "target",
        &["scala-3.7.4/classes/Core.class"],
        &["scala-3.7.4/core_3-1.0.jar"],
    ),
    sample(
        "Projects/Bird",
        &["Package.swift"],
        "Swift",
        ".build",
        &[
            "x86_64-unknown-windows-msvc/debug/Bird.build/main.swift.o",
            "build.db",
            "debug.yaml",
        ],
        &[
            "x86_64-unknown-windows-msvc/debug/Bird.exe",
            "x86_64-unknown-windows-msvc/debug/Bird.pdb",
            "checkouts/swift-log/Package.swift",
            "workspace-state.json",
        ],
    ),
    sample(
        "Projects/Cloud",
        &[".terraform.lock.hcl"],
        "Terraform",
        ".terraform/providers",
        &["registry.terraform.io/hashicorp/random/3.7.2/windows_amd64/p.exe"],
        &[
            "../environment",
            "../terraform.tfstate",
            "../modules/a/main.tf",
        ],
    ),
    sample(
        "source/repos/Paint",
        &["Paint.sln"],
        "Visual Studio",
        ".vs",
        &[
            "Paint/v18/Browse.VC.db",
            "Paint/v18/ipch/AutoPCH/1a/PCH.ipch",
            "Paint/FileContentIndex/1a.vsidx",
        ],
        &["Paint/v18/.suo", "Paint/v18/DocumentLayout.json"],
    ),
    sample(
        "source/repos/Paint/Paint",
        &["Paint.vcxproj"],
        "Visual Studio",
        "x64/Debug",
        &[
            "Paint.tlog/CL.write.1.tlog",
            "Paint.tlog/Paint.lastbuildstate",
            "main.obj",
            "Paint.pch",
            "vc145.pdb",
        ],
        &[
            "Paint.exe",
            "Paint.pdb",
            "models/teapot.obj",
            "vcredist.pdb",
        ],
    ),
    sample(
        "Projects/Engine",
        &["build.zig"],
        "Zig",
        ".zig-cache",
        &["o/1a/engine.obj", "h/1a.txt"],
        &["../zig-out/bin/engine.exe"],
    ),
];

#[test]
fn project_outputs_are_scoped_to_the_tool_and_always_require_review() {
    let (_fixture, loc) = fixture();
    let home = loc.profile.as_ref().unwrap();
    // Each project has generated output beside files that must survive cleanup.
    for sample in &SAMPLES {
        let root = home.join(sample.project);
        for file in sample.signs {
            put(&root.join(file));
        }
        for file in sample.made.iter().chain(sample.keep) {
            put(&root.join(sample.folder).join(file));
        }
    }
    fs::remove_file(home.join("Projects/Study/.ipynb_checkpoints/Rain.ipynb")).unwrap();
    for pass in [Discovery::Scan, Discovery::Recheck] {
        let rules = discover_projects(&loc, pass, &[], true);
        assert_eq!(rules.len(), SAMPLES.len(), "{rules:#?}");
        for sample in &SAMPLES {
            let root = home.join(sample.project);
            let path = if sample.folder.is_empty() {
                root.clone()
            } else {
                root.join(sample.folder)
            };
            let rule = rules
                .iter()
                .find(|r| r.path == path)
                .unwrap_or_else(|| panic!("{path:?}"));
            let name = root.file_name().unwrap().to_str().unwrap();
            assert_eq!(rule.label, format!("{} — {name}", sample.tool));
            assert_eq!(rule.group, PROJECTS);
            assert_eq!(rule.action, Action::Tree);
            assert_eq!(rule.min_age_days, 7);
            assert!(rule.literal_label() && rule.requires_review());
            assert!(!rule.default_selected && !rule.auto_selectable() && !rule.weekly());
            for keep in sample.keep {
                assert!(!accepts_project_file(rule, &path.join(keep)), "{keep}");
            }
            for made in sample.made {
                let file = path.join(made);
                assert!(accepts_project_file(rule, &file), "{file:?}");
                assert!(!accepts_project_file(rule, &home.join(made)));
                assert!(!accepts_project_file(rule, &path.join("..").join(made)));
                let mut stale = rule.clone();
                stale.default_selected = true;
                assert!(!accepts_project_file(&stale, &file));
                stale.default_selected = false;
                stale.min_age_days = 0;
                assert!(!accepts_project_file(&stale, &file));
                stale.min_age_days = 7;
                stale.action = Action::Cache;
                assert!(!accepts_project_file(&stale, &file));
            }
        }
    }
    let tools: HashSet<_> = SAMPLES.iter().map(|sample| sample.tool).collect();
    assert_eq!(tools.len(), 31);
}

#[test]
fn recheck_requires_both_the_manifest_and_the_build_marker() {
    let (_fixture, loc) = fixture();
    let root = loc.profile.as_ref().unwrap().join("Projects");
    for (manifest, marker, file) in [
        (
            "Rust/Cargo.toml",
            "Rust/target/debug/.cargo-lock",
            "Rust/target/debug/deps/libcore-ab12cd34ef567890.rmeta",
        ),
        (
            "Native/CMakeLists.txt",
            "Native/cmake-build-release/CMakeCache.txt",
            "Native/cmake-build-release/CMakeFiles/app.dir/app.o",
        ),
    ] {
        let (manifest, marker, file) = (root.join(manifest), root.join(marker), root.join(file));
        put(&file);
        put(&manifest);
        assert!(discover_projects(&loc, Discovery::Scan, &[], true).is_empty());
        put(&marker);
        let rules = discover_projects(&loc, Discovery::Scan, &[], true);
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].path, marker.parent().unwrap());
        assert!(accepts_project_file(&rules[0], &file));
        fs::remove_file(&marker).unwrap();
        assert!(discover_projects(&loc, Discovery::Recheck, &[], true).is_empty());
        put(&marker);
        fs::remove_file(&manifest).unwrap();
        assert!(discover_projects(&loc, Discovery::Recheck, &[], true).is_empty());
        assert_eq!(fs::read(&file).unwrap(), b"fixture");
    }
}

fn web_project(path: &Path) {
    put(&path.join("package.json"));
    put(&path.join(".next/cache/webpack/0.pack"));
}

#[test]
fn an_excluded_name_above_the_profile_does_not_hide_local_projects() {
    let (_fixture, mut loc) = fixture();
    let profile = loc
        .profile
        .as_ref()
        .unwrap()
        .join("AppData/Local/Temp/Build");
    loc.profile = Some(profile.clone());
    web_project(&profile.join("Projects/Site"));
    web_project(&profile.join("Projects/AppData/Mirror"));
    web_project(&profile.join("Projects/Build/Copy"));
    for pass in [Discovery::Scan, Discovery::Recheck] {
        let rules = discover_projects(&loc, pass, &[], true);
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].path, profile.join("Projects/Site/.next/cache"));
    }
}

#[test]
fn extras_extend_default_discovery_only_once_and_respect_the_limit() {
    let (_fixture, loc) = fixture();
    let home = loc.profile.as_ref().unwrap();
    let default = home.join("Projects");
    let extra = home.join("Workspace");
    web_project(&default.join("Website"));
    web_project(&extra.join("Preview"));
    web_project(&home.join("Elsewhere/Other"));
    let folder = extra.to_str().unwrap().to_owned();
    let roots = [
        folder.clone(),
        folder.clone(),
        default.to_str().unwrap().to_owned(),
        extra.join("Preview").to_str().unwrap().to_owned(),
    ];
    for pass in [Discovery::Scan, Discovery::Recheck] {
        let rules = discover_projects(&loc, pass, &[], true);
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].path, default.join("Website/.next/cache"));
        let rules = discover_projects(&loc, pass, &roots, true);
        assert_eq!(rules.len(), 2);
        assert_eq!(
            rules.into_iter().map(|r| r.path).collect::<HashSet<_>>(),
            HashSet::from([
                default.join("Website/.next/cache"),
                extra.join("Preview/.next/cache")
            ])
        );
        let mut too_many = vec![folder.clone(); 16];
        too_many.push(home.join("Elsewhere").to_str().unwrap().to_owned());
        let limited = discover_projects(&loc, pass, &too_many, false);
        assert_eq!(limited.len(), 2);
        assert!(
            !limited
                .iter()
                .any(|r| r.path.starts_with(home.join("Elsewhere")))
        );
    }
    let stop = AtomicBool::new(true);
    let mut c = catalogue(&loc, &stop);
    assert!(!c.project_build_files(&roots, &LeftOut::default()));
    assert!(c.rules.is_empty());
}

#[test]
fn folders_that_settings_leaves_out_are_not_searched_for_projects() {
    let (_fixture, loc) = fixture();
    let home = loc.profile.as_ref().unwrap();
    for project in ["Projects/Site", "repos/Shop", "Dev/Web/Blog", "Code/Tool"] {
        web_project(&home.join(project));
    }
    let extra = [home.join("Code").display().to_string()];
    let left = |folders: &[&str]| {
        let folders = folders.iter().map(|folder| home.join(folder)).collect();
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        assert!(c.project_build_files(&extra, &LeftOut::of(folders)));
        let site = |rule: &Rule| rule.label.rsplit(' ').next().unwrap().to_owned();
        let mut names: Vec<_> = c.rules.iter().map(site).collect();
        names.sort();
        names
    };
    assert_eq!(left(&[]), ["Blog", "Shop", "Site", "Tool"]);
    // One of the folders that are always searched, a folder from Settings,
    // and one inside another.
    assert_eq!(left(&["Projects"]), ["Blog", "Shop", "Tool"]);
    assert_eq!(left(&["Code", "repos"]), ["Blog", "Site"]);
    assert_eq!(left(&["Dev/Web"]), ["Shop", "Site", "Tool"]);
    assert!(left(&[""]).is_empty());
}

#[test]
fn a_python_project_is_listed_once_with_all_its_caches() {
    let (_fixture, loc) = fixture();
    let root = loc.profile.as_ref().unwrap().join("Projects/Charts");
    let package = root.join("pkg");
    put(&root.join("pyproject.toml"));
    put(&package.join("__pycache__/chart.cpython-315.pyc"));
    put(&package.join("nested/__pycache__/points.cpython-315.pyc"));
    put(&root.join("venv/Lib/__pycache__/site.cpython-315.pyc"));
    let extra = package.to_str().unwrap().to_owned();
    for pass in [Discovery::Scan, Discovery::Recheck] {
        let rules = discover_projects(&loc, pass, std::slice::from_ref(&extra), true);
        assert_eq!(rules.len(), 1);
        let rule = &rules[0];
        assert_eq!(
            (rule.label.as_str(), &rule.path),
            ("Python — Charts", &root)
        );
        // Its own environment isn't looked through, and a folder that only
        // had a cache in it stays.
        assert!(enters_folder(rule, &package) && enters_folder(rule, &package.join("__pycache__")));
        assert!(
            !enters_folder(rule, &root.join("venv")) && !enters_folder(rule, &root.join(".git"))
        );
        assert!(removes_folder(rule, &package.join("__pycache__")));
        assert!(!removes_folder(rule, &package));
    }
    fs::remove_file(root.join("pyproject.toml")).unwrap();
    assert!(discover_projects(&loc, Discovery::Recheck, &[extra], true).is_empty());
}

#[test]
fn protected_and_invalid_roots_do_not_authorise_project_cleanup() {
    let (_fixture, mut loc) = fixture();
    let home = loc.profile.as_ref().unwrap();
    loc.programs.push(home.join("Installed"));
    let protected = [
        &loc.local,
        &loc.roaming,
        loc.low.as_ref().unwrap(),
        &loc.personal[0],
        loc.downloads.as_ref().unwrap(),
        &loc.common,
        &loc.windows,
        &loc.programs[0],
    ];
    for root in protected {
        web_project(&root.join("Tools"));
        assert!(!permitted(&loc, &root.join("Tools")));
    }
    for leaf in [
        ".hidden",
        "Vendor",
        "node_modules",
        "target",
        "venv",
        "OneDrive",
        "dist",
    ] {
        web_project(&home.join("Projects").join(leaf).join("Tools"));
    }
    put(&home.join("File"));
    let extras = [
        home.clone(),
        home.join("File"),
        home.join("Projects/../Projects"),
        home.join("Projects/Vendor/Tools"),
        home.join("Documents/Tools"),
        PathBuf::from("relative"),
    ]
    .map(|p| p.to_str().unwrap().to_owned());
    for pass in [Discovery::Scan, Discovery::Recheck] {
        assert!(discover_projects(&loc, pass, &[], true).is_empty());
        for root in &extras {
            assert!(discover_projects(&loc, pass, std::slice::from_ref(root), false).is_empty());
        }
        // One that isn't there has nothing to clean, and nothing was missed.
        let missing = home.join("Missing/Code").to_str().unwrap().to_owned();
        assert!(discover_projects(&loc, pass, &[missing], true).is_empty());
    }
}

#[test]
fn work_folders_of_onedrive_and_dropbox_are_recognised() {
    for name in [
        "OneDrive",
        "onedrive - Contoso",
        "Dropbox",
        "Dropbox (Team)",
    ] {
        assert!(synced_folder(name) && excluded(name), "{name}");
    }
    for name in ["OneDriver", "Dropboxes", "One", "Drive", "Größe"] {
        assert!(!synced_folder(name), "{name}");
    }
}

#[cfg(unix)]
#[test]
fn discovery_never_follows_linked_roots_manifests_or_build_directories() {
    use std::os::unix::fs::symlink;
    let (_fixture, loc) = fixture();
    let home = loc.profile.as_ref().unwrap();
    let outside = home.join("Other");
    let projects = home.join("Projects");
    web_project(&outside);
    put(&projects.join("Marker/.next/cache/partial.pack"));
    put(&projects.join("Output/package.json"));
    symlink(&outside, projects.join("Alias")).unwrap();
    symlink(
        outside.join("package.json"),
        projects.join("Marker/package.json"),
    )
    .unwrap();
    symlink(outside.join(".next"), projects.join("Output/.next")).unwrap();
    let alias = projects.join("Alias").to_str().unwrap().to_owned();
    for pass in [Discovery::Scan, Discovery::Recheck] {
        assert!(discover_projects(&loc, pass, &[], true).is_empty());
        assert!(discover_projects(&loc, pass, std::slice::from_ref(&alias), false).is_empty());
    }
    assert_eq!(
        fs::read(outside.join(".next/cache/webpack/0.pack")).unwrap(),
        b"fixture"
    );
}

#[test]
fn a_custom_temp_must_not_claim_files_inside_a_workspace() {
    let (_fixture, loc) = fixture();
    let home = loc.profile.as_ref().unwrap();
    let extras = [home.join("Temp/Code").display().to_string()];
    web_project(&home.join("Temp/Code/Site"));
    let stop = AtomicBool::new(false);
    for pass in [Discovery::Scan, Discovery::Recheck] {
        let mut c = catalogue(&loc, &stop);
        c.access = pass;
        for name in ["Temp", "Temp/Code/Tmp", "Projects/Temp", "Temporary/Tmp"] {
            let path = home.join(name);
            put(&path.join("old.tmp"));
            c.configured_temp(path, &extras);
        }
        assert_eq!(c.rules.len(), 1);
        assert_eq!(c.rules[0].path, home.join("Temporary/Tmp"));
        assert!(c.project_build_files(&extras, &LeftOut::default()));
        assert_eq!(c.rules.len(), 2);
        assert_eq!(c.rules[1].group, PROJECTS);
        assert!(!c.rules[1].auto_selectable());
    }
}

#[cfg(windows)]
#[test]
fn short_names_in_saved_roots_cannot_bypass_protected_folders() {
    let (_fixture, loc) = fixture();
    let site = loc.personal[0].join("Code");
    web_project(&site);
    let Some(short) = crate::Core::platform::short_path(&site) else {
        return;
    };
    let extra = [short.display().to_string()];
    assert!(same_path(&saved_root(&extra[0]).unwrap(), &site));
    for pass in [Discovery::Scan, Discovery::Recheck] {
        assert!(discover_projects(&loc, pass, &extra, false).is_empty());
    }
}

#[test]
fn only_the_github_subtree_of_documents_gets_the_workspace_exception() {
    let (_guard, mut loc) = fixture();
    let docs = loc.documents.clone().unwrap();
    let workspace = docs.join("GitHub");
    let site = workspace.join("Repo");
    web_project(&site);
    web_project(&docs.join("OtherRepo"));
    assert!(permitted(&loc, &workspace));
    assert!(permitted(&loc, &site));
    assert!(!permitted(&loc, &docs));
    assert!(!permitted(&loc, &docs.join("GitHub-old")));
    assert!(!permitted(&loc, &docs.join("OtherRepo")));
    let extra = [site.display().to_string()];
    for pass in [Discovery::Scan, Discovery::Recheck] {
        for folders in [&[][..], &extra[..]] {
            let rules = discover_projects(&loc, pass, folders, true);
            assert_eq!(rules.len(), 1);
            assert_eq!(rules[0].path, site.join(".next/cache"));
        }
    }
    loc.personal.push(site.join(".next/cache"));
    assert!(!permitted(&loc, &site));
    assert!(!authorised_project_location(
        &loc,
        &site.join(".next/cache")
    ));
    assert!(discover_projects(&loc, Discovery::Recheck, &[], true).is_empty());
}

#[test]
fn installed_packages_need_a_lockfile_and_go_together() {
    let (_guard, loc) = fixture();
    let site = loc.profile.as_ref().unwrap().join("Projects/Site");
    let modules = site.join("node_modules");
    put(&site.join("package.json"));
    put(&modules.join("demo/package.json"));
    put(&modules.join("demo/src/main.js"));
    assert!(discover_projects(&loc, Discovery::Scan, &[], true).is_empty());
    for lock in [
        "package-lock.json",
        "npm-shrinkwrap.json",
        "yarn.lock",
        "pnpm-lock.yaml",
        "bun.lock",
        "bun.lockb",
    ] {
        put(&site.join(lock));
        for pass in [Discovery::Scan, Discovery::Recheck] {
            let rules = discover_projects(&loc, pass, &[], true);
            assert_eq!(rules.len(), 1);
            let rule = &rules[0];
            assert_eq!(rule.path, modules);
            assert_eq!(rule.min_age_days, 7);
            assert!(rule.requires_review() && !rule.default_selected);
            assert!(all_or_nothing(rule));
            // A package manager takes these for proof that a package is
            // there. The rest may only go once they are gone.
            for (path, first) in [
                (".package-lock.json", true),
                (".yarn-integrity", true),
                ("demo/package.json", true),
                ("@author/module/package.json", true),
                ("demo/src/main.js", false),
                ("demo/.eslintrc", false),
                ("history/index.js", false),
                (".bin/demo.cmd", false),
                (".cache/pkg/out.tsbuildinfo", false),
            ] {
                let file = modules.join(path);
                assert!(accepts_project_file(rule, &file), "{path}");
                assert_eq!(goes_first(rule, &file), first, "{path}");
            }
            assert!(!accepts_project_file(rule, &site.join("index.js")));
            assert!(!accepts_project_file(
                rule,
                &modules.join("demo/../../index.js")
            ));
        }
        fs::remove_file(site.join(lock)).unwrap();
        assert!(discover_projects(&loc, Discovery::Recheck, &[], true).is_empty());
    }
}

#[test]
fn each_cargo_profile_is_listed_once_and_its_fingerprints_go_first() {
    let (_guard, loc) = fixture();
    let app = loc.profile.as_ref().unwrap().join("Projects/App");
    let debug = app.join("target/debug");
    let cross = app.join("target/wasm32-wasip1/release-lto");
    put(&app.join("Cargo.toml"));
    for profile in [&debug, &cross] {
        put(&profile.join(".cargo-lock"));
        put(&profile.join("deps/compiler-f1212a1234567890.exe"));
    }
    // Something else that is kept there isn't Cargo's.
    put(&app.join("target/my-archive/debug/deps/compiler-f1212a1234567890.exe"));
    put(&app.join("target/package/app-1.0.0/build/main.rs"));
    for pass in [Discovery::Scan, Discovery::Recheck] {
        let rules = discover_projects(&loc, pass, &[], true);
        assert_eq!(
            rules.iter().map(|r| &r.path).collect::<Vec<_>>(),
            [&debug, &cross]
        );
        for (file, first) in [
            (".fingerprint/ssl-f1212a1234567890/lib-ssl", true),
            ("build/ssl/f1212a1234567890/fingerprint/lib-ssl", true),
            ("build/ssl/f1212a1234567890/out/ssl.lib", false),
            ("build/ssl/f1212a1234567890/run/stdout", false),
            ("build/ssl-f1212a1234567890/out/crypto.lib", false),
            ("build/ssl-f1212a1234567890/output", false),
            ("deps/compiler_f1212a1234567890.pdb", false),
            ("examples/example-f1212a1234567890.pdb", false),
            ("incremental/app-2kq/s-1/dep-graph.bin", false),
        ] {
            let path = debug.join(file);
            assert!(accepts_project_file(&rules[0], &path), "{file}");
            assert_eq!(goes_first(&rules[0], &path), first, "{file}");
        }
        for keep in [
            "app.exe",
            "app.pdb",
            ".cargo-lock",
            "bundle/msi/app.msi",
            "build",
        ] {
            assert!(
                !accepts_project_file(&rules[0], &debug.join(keep)),
                "{keep}"
            );
        }
        assert!(!all_or_nothing(&rules[0]));
    }
}
