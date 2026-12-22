# Contributing to SpaceClarity

[Project overview](README.md) · [Translate the app](docs/TRANSLATING.md) · [Windows checks](docs/WINDOWS-VERIFICATION.md)

## Report a problem

Include the SpaceClarity version shown in **About**, your Windows version and whether you used a standard account, an administrator session or the demo. Describe what you selected, what you expected and what happened. If you can reproduce the problem in a demo session, those steps are especially useful.

Remove account names, file paths and private filenames from screenshots and logs. For a question about space recovered, the [result card](docs/08-share-card.png) shows the totals without the underlying paths. If you suspect an unexpected deletion, stop using cleanup on that drive. Use disposable files to reproduce the problem.

## Find the relevant code

[SpaceClarity’s source](src/SpaceClarity) is organised by responsibility. The four top-level modules are declared in [main.rs](src/SpaceClarity/main.rs). Each folder has its own `mod.rs` file. A test in the cleanup engine has a name such as `Core::engine::tests::oversized_items_need_an_explicit_answer`. When moving a test, check the [Windows verifier](verification/verify.rs) and [workflow](.github/workflows/windows.yml) for any exact name filters. Cargo locates the executable through the binary target in [Cargo.toml](Cargo.toml). The [build script](build.rs) compiles the Slint window and checks its artwork.

| Area | Start here |
| --- | --- |
| Application entry point | [main.rs](src/SpaceClarity/main.rs) |
| Scan locations and Steam libraries | [Catalogue](src/SpaceClarity/Core/catalog/mod.rs), [Steam library reader](src/SpaceClarity/Core/catalog/steam.rs) |
| Cleanup and file checks | [Engine](src/SpaceClarity/Core/engine/mod.rs), [filesystem checks](src/SpaceClarity/Core/engine/fs_guard.rs) |
| Drive mapping and comparisons | [Disk Atlas](src/SpaceClarity/Core/spacemap/mod.rs), [history](src/SpaceClarity/Core/history/mod.rs) |
| Work shared between threads | [Scheduler](src/SpaceClarity/Core/threads.rs), [reading folders](src/SpaceClarity/Core/spacemap/walk.rs) |
| Documents and preferences | [Storage](src/SpaceClarity/Core/storage/mod.rs), [document reader](src/SpaceClarity/Core/document.rs) |
| Language discovery and fallback | [Localisation](src/SpaceClarity/Core/localise.rs), [language files](Languages) |
| Screen state and event handling | [View models](src/SpaceClarity/ViewModels/mod.rs), [scan and cleanup jobs](src/SpaceClarity/ViewModels/jobs.rs) |
| Shared interface elements | [Controls and logo](src/SpaceClarity/Controls/common.slint), [progress bar and ring](src/SpaceClarity/Controls/progress.slint), [spinner rendering](src/SpaceClarity/Controls/spinner.rs) |
| Desktop window and pages | [Main window](src/SpaceClarity/MainWindow/MainWindow.slint), [screen layouts](src/SpaceClarity/MainWindow) |
| Native desktop | [Window lifecycle](src/SpaceClarity/MainWindow/mod.rs), [tray](src/SpaceClarity/MainWindow/tray.rs), [prompts](src/SpaceClarity/MainWindow/prompts.rs) |
| Operating system services | [Platform functions](src/SpaceClarity/Core/platform/mod.rs), [sign-in settings](src/SpaceClarity/Core/platform/startup.rs) |

Keep Slint components and screen state out of the scan and cleanup engine. A new screen can use the shared controls in `Controls/` and keep its Rust event handlers in `ViewModels/`. Place Windows prompts in `MainWindow/prompts.rs`. Where the engine needs a decision from the user, pass a callback from the view model. A missing callback must leave the item untouched.

## Test a change

Start with the [Windows build instructions](README.md#build-from-source). From the repository root, run

```powershell
cargo test --locked --all-targets
```

Use `.\target\release\spaceclarity.exe --demo` for a visual check. For interface changes, check light and dark themes at 880 × 620 and a larger window. Test longer translated labels and keyboard navigation as well as mouse clicks.

The screenshot command writes a set of PNGs with fictional data. Choose a fresh output directory each time.

```powershell
.\target\release\spaceclarity.exe --shots .\target\screenshots
```

Check changes to deletion, recycling and permissions in a disposable Windows environment with test files. Include cases where an item is locked, moved or replaced between the scan and confirmation. The [Windows checklist](docs/WINDOWS-VERIFICATION.md) explains which tests need a native desktop.

## Submit a change

Explain the problem and how to reproduce it. Include the tests you ran and any checks still outstanding. For a visual change, add a screenshot using demo data. Leave personal reports, compiled executables, signing credentials and generated build folders out of your submission.

For language changes, include the edited `.axn2` file and mention any labels that still need review. A new bundled language also needs a packaging update, as described in the [translation guide](docs/TRANSLATING.md#including-a-language-in-a-release).
