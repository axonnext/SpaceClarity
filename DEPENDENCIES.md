# SpaceClarity dependency review

## Current Windows builds

The Windows x64 GNU and MSVC builds use the same locked application dependencies except for the target-specific Windows import library. Both variants appear in the [package index](notices/Dependencies.txt). Since 0.14.9, the MSVC build of the application and setup helper links the C runtime statically and needs no Visual C++ Redistributable. Windows Setup requires NSIS 3.12 or newer. The application has no built-in updater.

Version 0.15.0 updates serde_json from 1.0.154 to 1.0.157, which resolves [RUSTSEC-2026-0649](https://rustsec.org/advisories/RUSTSEC-2026-0649.html), [RUSTSEC-2026-0650](https://rustsec.org/advisories/RUSTSEC-2026-0650.html) and [RUSTSEC-2026-0659](https://rustsec.org/advisories/RUSTSEC-2026-0659.html). Only Slint’s compiler and procedural macros use serde_json, while the application is built. It isn’t part of either Windows executable, and SpaceClarity reads and writes its documents with serde_axon alone. Slint stays at 1.19.1. The lockfile changes only in serde_json’s version and checksum, and the licence texts of the new version match the indexed ones.

Version 0.16.0 uses regex 1.13.2 for regular expressions in the Disk Atlas search. It brings regex-automata 0.4.19 and regex-syntax 0.8.12 into both Windows builds, which now have 264 packages each. All three are written in Rust and offered under MIT or Apache-2.0. The `std`, `perf-backtrack`, `perf-dfa`, `unicode-case` and `unicode-perl` features are on, and an expression that would need more than 2 MiB is refused. The crates were in the lockfile before, for other platforms, so its only new line is SpaceClarity’s own dependency. The same version turns on the `Win32_Storage_Compression` bindings of windows-sys 0.61.2.

## Previous releases

Version 0.3.13 keeps the full set of third-party versions from 0.3.12. The build checks icon dimensions, size and drawing elements using the XML parser already exposed by resvg. Reassess the pinned Slint renderer when a relevant advisory or a version change warrants review.

Version 0.3.12 removes the update client and its direct dependencies on ed25519-dalek, hex and url. Seven third-party packages left the lockfile and the Windows normal dependency index fell from 268 entries to 261. The previously locked resvg 0.49.0 also serves as a direct build dependency for fixed icons. Slint stays at 1.19.1 and serde_axon at 1.2.0. The previous version comparisons below describe their original releases.

Version 0.3.11 preserves the locked third-party versions. Windows access control uses the generated security and system service bindings in windows-sys 0.61.2. The WinInet bindings for update checks now require the optional `signed-update-checks` feature. The default test build leaves it off.

Version 0.3.10 retains all locked dependencies from 0.3.9. Only the SpaceClarity package version changes in the lockfile. The Rewind grid, upright bars and colour legend use the existing Slint components.

Version 0.3.9 retains the locked dependencies from 0.3.8. Rust draws the Space Map ring into a Slint pixel buffer. The file bars and the signed Rewind chart use Slint components. Neither chart requires a new library.

Version 0.3.8 uses the same locked dependencies as 0.3.7.

Version 0.3.7 retains the locked dependencies from 0.3.6. Windows process observation uses the existing windows-sys bindings.

Version 0.3.6 uses the same locked dependencies as 0.3.5.

Version 0.3.5 retains the locked dependencies from 0.3.4.

Version 0.3.4 uses the existing locked chrono 0.4.45 directly for local time conversion. No crate was added, removed or upgraded.

Version 0.3.3 uses the same locked dependencies as 0.3.2, 0.3.1 and 0.3.0. Only the root package version changed.

Version 0.3.0 retains the 0.2.3 dependency set. A byte comparison of both lockfiles found only the change to SpaceClarity’s own version. The Windows x64 GNU and MSVC dependency checks passed again for 0.3.0.

## Changes in 0.2.3

SpaceClarity 0.2.2 had 27 library names with multiple versions in its normal Windows dependency tree. Version 0.2.3 brings that down to five. Excluding procedural macros leaves three, each with two versions. The same totals were verified for Windows x64 GNU and MSVC using the two releases’ locked manifests.

| Dependency scope | Repeated names, 0.2.2 → 0.2.3 | External name/version pairs, 0.2.2 → 0.2.3 |
|---|---:|---:|
| Windows target, excluding procedural macros | 22 → 3 | 211 → 203 |
| Windows normal dependencies, including procedural macros | 27 → 5 | 326 → 268 |
| Windows normal and build dependencies | 30 → 5 | 344 → 276 |
| Entire lockfile across platforms and optional features | 65 → 38 | 623 → 568 |

Each name/version pair is counted once, irrespective of how many libraries use it. Counts exclude SpaceClarity. Cargo’s normal dependency tree includes host-side macros. The lockfile also records dependencies for other systems and optional backends. None of these counts measures how much code the linker retains.

## Executable size

The signed development executable went from 47,068,176 bytes to 43,063,728 bytes, a decrease of 4,004,448 bytes (8.5%). This compares the complete builds, including the UI and application changes. It cannot isolate the contribution of a single library.

## Changes

* Updated Slint and slint-build together from 1.14.1 to 1.19.1. Kept the software renderer, accessibility, winit and the light interface. Updated scroll bindings, snapshot handling and interaction checks.
* Updated the file dialogue library rfd from 0.17.2 to 0.18.0. Unified windows and windows-core on 0.62.2 and adapted COM callbacks, including null shell item handling. SpaceClarity shares windows-sys 0.61.2 with arboard, muda, rfd and softbuffer.
* Disabled winresource’s optional TOML reader. SpaceClarity sets resource metadata in build.rs and uses Cargo’s version variables. This removed six packages, including the older toml_edit, toml_datetime and winnow lines.
* Kept serde_axon pinned to the crates.io release 1.2.0. No local patches or forks were introduced. Cargo’s offline update dry run found no further compatible changes in the available index. Moving the direct windows-sys dependency to 0.101 would add a third version to the Windows tree.

## All duplicate names from the previous Windows build

The first 27 rows cover the normal tree. The last three occurred only when build dependencies were included. The GNU target support crate in the table has an equivalent x86_64_msvc entry on MSVC.

| Crate | 0.2.2 | 0.2.3 | Result |
|---|---|---|---|
| `bitflags` | 1.3.2, 2.13.2 | 2.13.2 | One version |
| `foldhash` | 0.1.5, 0.2.0 | 0.2.0 | One version |
| `font-types` | 0.10.1, 0.12.7 | 0.12.7 | One version |
| `gif` | 0.13.3, 0.14.2 | 0.14.2 | One version |
| `hashbrown` | 0.14.5, 0.15.5, 0.16.1, 0.17.2 | 0.14.5, 0.16.1, 0.17.2 | Two target versions |
| `miniz_oxide` | 0.8.9, 0.9.1 | 0.8.9, 0.9.1 | Two target versions |
| `png` | 0.17.16, 0.18.1 | 0.18.1 | One version |
| `read-fonts` | 0.35.0, 0.41.0 | 0.41.0 | One version |
| `skrifa` | 0.37.0, 0.44.0 | 0.44.0 | One version |
| `smol_str` | 0.2.2, 0.3.7 | 0.2.2, 0.3.7 | Build tools involved |
| `syn` | 2.0.119, 3.0.10 | 2.0.119, 3.0.10 | Build tools involved |
| `windows` | 0.58.0, 0.61.3, 0.62.2 | 0.62.2 | One version |
| `windows-collections` | 0.2.0, 0.3.2 | 0.3.2 | One version |
| `windows-core` | 0.58.0, 0.61.2, 0.62.2 | 0.62.2 | One version |
| `windows-future` | 0.2.1, 0.3.2 | 0.3.2 | One version |
| `windows-implement` | 0.58.0, 0.60.2 | 0.60.2 | One version |
| `windows-interface` | 0.58.0, 0.59.3 | 0.59.3 | One version |
| `windows-link` | 0.1.3, 0.2.1 | 0.2.1 | One version |
| `windows-numerics` | 0.2.0, 0.3.1 | 0.3.1 | One version |
| `windows-result` | 0.2.0, 0.3.4, 0.4.1 | 0.4.1 | One version |
| `windows-strings` | 0.1.0, 0.4.2, 0.5.1 | 0.5.1 | One version |
| `windows-sys` | 0.52.0, 0.60.2, 0.61.2 | 0.52.0, 0.61.2 | Two target versions |
| `windows-targets` | 0.52.6, 0.53.5 | 0.52.6 | One version |
| `windows-threading` | 0.1.0, 0.2.1 | 0.2.1 | One version |
| `windows_x86_64_gnu` | 0.52.6, 0.53.1 | 0.52.6 | One version |
| `zune-core` | 0.4.12, 0.5.4 | 0.5.4 | One version |
| `zune-jpeg` | 0.4.21, 0.5.15 | 0.5.15 | One version |
| `toml_datetime` | 0.6.11, 0.7.5+spec-1.1.0, 1.1.3+spec-1.1.0 | 1.1.3+spec-1.1.0 | One version |
| `toml_edit` | 0.22.27, 0.23.10+spec-1.0.0, 0.25.21+spec-1.1.0 | 0.25.21+spec-1.1.0 | One version |
| `winnow` | 0.7.15, 1.0.5 | 1.0.5 | One version |

## Why the five remaining names have multiple versions

| Crate | Requirements and effects |
|---|---|
| `windows-sys` | winit 0.30.13 requires 0.52. Slint’s winit backend and accesskit_winit require winit 0.30.x. The other consumers use 0.61.2. A 0.31 prerelease of winit falls outside both parent requirements. |
| `hashbrown` | clru 0.6.3 requires 0.16. AccessKit, Fontique and Parley use 0.17. Slint’s compiler also uses rowan 0.17.0, which requires hashbrown 0.14.3 or a compatible 0.14 patch. Only the first two lines occur in the target-only tree. |
| `miniz_oxide` | png 0.18.1 requires 0.8 while flate2 1.1.11 uses 0.9 in its Rust backend. Reverting flate2 to 1.1.9 would lose intervening stream and flush fixes. |
| `smol_str` | winit needs 0.2 on the target. The Slint compiler needs 0.3.1 or a compatible patch. |
| `syn` | The Slint compiler and serde_derive use 3.x. Windows macros, curve25519-dalek-derive and other derives require 2.x. Neither version appears in the target-only graph. |

## How to reproduce the counts

Run the following in each release’s source directory. Substitute x86_64-pc-windows-msvc to repeat on MSVC. Remove --duplicates and use --prefix none for a complete inventory. Count distinct names and versions after ignoring repeated references marked with an asterisk.

```sh
cargo tree --locked --target x86_64-pc-windows-gnu --edges normal --duplicates
cargo tree --locked --target x86_64-pc-windows-gnu --edges normal,no-proc-macro --duplicates
cargo tree --locked --target x86_64-pc-windows-gnu --edges normal,build --duplicates
```

The Windows workflow runs [check-bindings.ps1](.github/workflows/check-bindings.ps1). It rejects a newly duplicated library, an increase beyond the reviewed counts or a direct Windows binding used only by SpaceClarity. The check permits future reductions. It checks both the full Windows build and the target tree without procedural macros. The [regression tests](tests/check-dependencies.ps1) use synthetic Cargo output to exercise both scopes. Use the -Frozen switch with a populated Cargo cache for an offline check.

## Full lockfile review

The following table covers every name with multiple versions in either lockfile. The rightmost column lists the immediate consumers of each current version, including dependencies for other platforms. A separate lockfile entry alone does not imply inclusion in a Windows build.

| Name | 0.2.2 | 0.2.3 | Consumers by version in 0.2.3 |
|---|---|---|---|
| `bitflags` | 1.3.2, 2.13.2 | 1.3.2, 2.13.2 | 1.3.2 — core-graphics, core-graphics-types, redox_syscall<br>2.13.2 — android-activity, bindgen, calloop, dispatch2, drm, glutin, harfrust, i-slint-core, input, keyboard-types, libredox, naga, ndk, nix, objc2-app-kit, objc2-cloud-kit, objc2-core-data, objc2-core-foundation, objc2-core-graphics, objc2-core-text, objc2-foundation, objc2-io-surface, objc2-metal, objc2-quartz-core, objc2-ui-kit, objc2-user-notifications, png, pulldown-cmark, redox_syscall, rustix, skia-safe, smithay-client-toolkit, spirv, wayland-client, wayland-csd-frame, wayland-protocols, wayland-protocols-experimental, wayland-protocols-misc, wayland-protocols-plasma, wayland-protocols-wlr, wgpu, wgpu-core, wgpu-hal, wgpu-types, winit, xkbcommon-dl |
| `block2` | 0.5.1, 0.6.2 | 0.5.1, 0.6.2 | 0.5.1 — objc2-app-kit, objc2-cloud-kit, objc2-contacts, objc2-core-data, objc2-core-image, objc2-core-location, objc2-foundation, objc2-link-presentation, objc2-metal, objc2-quartz-core, objc2-ui-kit, objc2-uniform-type-identifiers, objc2-user-notifications, winit<br>0.6.2 — dispatch2, i-slint-backend-winit, objc2-app-kit, objc2-foundation, objc2-metal, objc2-ui-kit, rfd, wgpu-hal |
| `calloop` | 0.13.0, 0.14.5 | 0.13.0, 0.14.5 | 0.13.0 — calloop-wayland-source, smithay-client-toolkit, winit<br>0.14.5 — calloop-wayland-source, i-slint-backend-linuxkms, smithay-client-toolkit |
| `calloop-wayland-source` | 0.3.0, 0.4.1 | 0.3.0, 0.4.1 | 0.3.0 — smithay-client-toolkit<br>0.4.1 — smithay-client-toolkit |
| `foldhash` | 0.1.5, 0.2.0 | 0.2.0 | 0.2.0 — hashbrown |
| `font-types` | 0.10.1, 0.12.7 | 0.12.7 | 0.12.7 — read-fonts, write-fonts |
| `getrandom` | 0.3.4, 0.4.3 | 0.4.3 | 0.4.3 — ahash, jobserver, tempfile |
| `gif` | 0.13.3, 0.14.2 | 0.14.2 | 0.14.2 — resvg |
| `hashbrown` | 0.14.5, 0.15.5, 0.16.1, 0.17.2 | 0.14.5, 0.16.1, 0.17.2 | 0.14.5 — rowan<br>0.16.1 — clru, gpu-allocator<br>0.17.2 — accesskit_consumer, accesskit_ios, accesskit_macos, accesskit_windows, fontique, indexmap, naga, naga-types, parley, parley_engine, wgpu, wgpu-core, wgpu-hal |
| `hermit-abi` | 0.3.9, 0.5.3 | 0.3.9, 0.5.3 | 0.3.9 — io-lifetimes<br>0.5.3 — polling |
| `itertools` | 0.13.0, 0.14.0 | 0.15.0 | 0.15.0 — i-slint-backend-winit, i-slint-compiler |
| `jni-sys` | 0.3.1, 0.4.1 | 0.3.1, 0.4.1 | 0.3.1 — ndk, ndk-sys<br>0.4.1 — jni, jni-sys |
| `kurbo` | 0.11.3, 0.12.0 | 0.13.1 | 0.13.1 — svgtypes, usvg, write-fonts |
| `linux-raw-sys` | 0.4.15, 0.9.4, 0.12.1 | 0.4.15, 0.9.4, 0.12.1 | 0.4.15 — rustix<br>0.9.4 — drm-sys<br>0.12.1 — rustix |
| `miniz_oxide` | 0.8.9, 0.9.1 | 0.8.9, 0.9.1 | 0.8.9 — png<br>0.9.1 — flate2 |
| `nom` | 7.1.3, 8.0.0 | 7.1.3 | 7.1.3 — cexpr |
| `objc2` | 0.5.3, 0.6.5 | 0.5.3, 0.6.5 | 0.5.3 — accesskit_ios, accesskit_macos, block2, objc2-app-kit, objc2-cloud-kit, objc2-contacts, objc2-core-data, objc2-core-image, objc2-core-location, objc2-foundation, objc2-link-presentation, objc2-metal, objc2-quartz-core, objc2-symbols, objc2-ui-kit, objc2-uniform-type-identifiers, objc2-user-notifications, winit<br>0.6.5 — arboard, block2, dispatch2, fontique, glutin, i-slint-backend-winit, i-slint-common, i-slint-core, i-slint-renderer-skia, muda, objc2-app-kit, objc2-core-foundation, objc2-core-graphics, objc2-foundation, objc2-io-surface, objc2-metal, objc2-quartz-core, objc2-ui-kit, objc2-uniform-type-identifiers, raw-window-metal, rfd, softbuffer, webbrowser, wgpu-hal |
| `objc2-app-kit` | 0.2.2, 0.3.2 | 0.2.2, 0.3.2 | 0.2.2 — accesskit_macos, objc2-link-presentation, winit<br>0.3.2 — arboard, glutin, i-slint-backend-winit, i-slint-core, i-slint-renderer-skia, muda, rfd, webbrowser |
| `objc2-cloud-kit` | 0.2.2, 0.3.2 | 0.2.2 | 0.2.2 — objc2-ui-kit |
| `objc2-core-data` | 0.2.2, 0.3.2 | 0.2.2 | 0.2.2 — objc2-app-kit, objc2-ui-kit |
| `objc2-core-image` | 0.2.2, 0.3.2 | 0.2.2 | 0.2.2 — objc2-app-kit, objc2-ui-kit |
| `objc2-foundation` | 0.2.2, 0.3.2 | 0.2.2, 0.3.2 | 0.2.2 — accesskit_ios, accesskit_macos, objc2-app-kit, objc2-cloud-kit, objc2-contacts, objc2-core-data, objc2-core-image, objc2-core-location, objc2-link-presentation, objc2-metal, objc2-quartz-core, objc2-symbols, objc2-ui-kit, objc2-uniform-type-identifiers, objc2-user-notifications, winit<br>0.3.2 — arboard, fontique, glutin, i-slint-backend-winit, i-slint-core, i-slint-renderer-skia, muda, objc2-app-kit, objc2-metal, objc2-quartz-core, objc2-ui-kit, objc2-uniform-type-identifiers, raw-window-metal, rfd, softbuffer, webbrowser, wgpu-hal |
| `objc2-metal` | 0.2.2, 0.3.2 | 0.2.2, 0.3.2 | 0.2.2 — objc2-core-image, objc2-quartz-core<br>0.3.2 — i-slint-renderer-skia, objc2-quartz-core, wgpu-hal |
| `objc2-quartz-core` | 0.2.2, 0.3.2 | 0.2.2, 0.3.2 | 0.2.2 — objc2-app-kit, objc2-ui-kit<br>0.3.2 — i-slint-backend-winit, i-slint-renderer-skia, objc2-app-kit, objc2-ui-kit, raw-window-metal, softbuffer, wgpu-hal |
| `objc2-ui-kit` | 0.2.2 | 0.2.2, 0.3.2 | 0.2.2 — accesskit_ios, winit<br>0.3.2 — i-slint-backend-winit |
| `objc2-uniform-type-identifiers` | 0.2.2 | 0.2.2, 0.3.2 | 0.2.2 — objc2-ui-kit<br>0.3.2 — objc2-app-kit, rfd |
| `phf` | 0.12.1 | 0.12.1, 0.14.0 | 0.12.1 — chrono-tz<br>0.14.0 — accesskit_atspi_common |
| `phf_shared` | 0.12.1 | 0.12.1, 0.14.0 | 0.12.1 — phf<br>0.14.0 — phf, phf_generator, phf_macros |
| `png` | 0.17.16, 0.18.1 | 0.18.1 | 0.18.1 — image, muda, tiny-skia |
| `r-efi` | 5.3.0, 6.0.0 | 6.0.0 | 6.0.0 — getrandom |
| `read-fonts` | 0.35.0, 0.41.0 | 0.41.0 | 0.41.0 — fontique, harfrust, i-slint-renderer-skia, skrifa, write-fonts |
| `redox_syscall` | 0.4.1, 0.5.18, 0.9.5 | 0.4.1, 0.5.18, 0.9.5 | 0.4.1 — winit<br>0.5.18 — parking_lot_core, softbuffer<br>0.9.5 — libredox |
| `rustc-hash` | 1.1.0, 2.1.4 | 1.1.0, 2.1.4 | 1.1.0 — naga, naga-types, rowan, wgpu-core<br>2.1.4 — bindgen |
| `rustix` | 0.38.44, 1.1.6 | 0.38.44, 1.1.6 | 0.38.44 — calloop, calloop-wayland-source, drm, smithay-client-toolkit, winit<br>1.1.6 — async-io, async-process, async-signal, calloop, calloop-wayland-source, drm-ffi, gethostname, polling, smithay-client-toolkit, softbuffer, tempfile, wayland-backend, wayland-client, wayland-cursor, x11rb, xattr, zbus |
| `serde_spanned` | 0.6.9, 1.1.3 | 1.1.3 | 1.1.3 — toml |
| `shlex` | 1.3.0, 2.0.1 | 2.0.1 | 2.0.1 — bindgen, cc |
| `skrifa` | 0.37.0, 0.44.0 | 0.44.0 | 0.44.0 — i-slint-common, i-slint-compiler, i-slint-core, i-slint-renderer-software, parley_engine, swash, usvg |
| `smithay-client-toolkit` | 0.19.2, 0.20.0 | 0.19.2, 0.20.0 | 0.19.2 — sctk-adwaita, winit<br>0.20.0 — smithay-clipboard |
| `smol_str` | 0.2.2, 0.3.7 | 0.2.2, 0.3.7 | 0.2.2 — winit<br>0.3.7 — i-slint-compiler |
| `syn` | 2.0.119, 3.0.10 | 2.0.119, 3.0.10 | 2.0.119 — curve25519-dalek-derive, derive_more-impl, enumflags2_derive, jni-macros, jni-sys-macros, num_enum_derive, phf_macros, prettyplease, snafu-derive, strum_macros, thiserror-impl, tracing-attributes, windows-implement, windows-interface, zbus-lockstep-macros, zerocopy-derive<br>3.0.10 — async-recursion, async-trait, bindgen, bytemuck_derive, const-field-offset-macro, displaydoc, foreign-types-macros, futures-macro, i-slint-compiler, i-slint-core-macros, pin-project-internal, serde_derive, serde_repr, synstructure, thiserror-impl, vtable-macro, wasm-bindgen-macro-support, yoke-derive, zbus_macros, zerofrom-derive, zerovec-derive, zvariant_derive, zvariant_utils |
| `thiserror` | 1.0.69, 2.0.21 | 1.0.69, 2.0.21 | 1.0.69 — calloop, ndk, smithay-client-toolkit<br>2.0.21 — android-activity, gpu-allocator, jni, lyon_extra, muda, naga, naga-types, smithay-client-toolkit, wgpu-core, wgpu-hal |
| `thiserror-impl` | 1.0.69, 2.0.21 | 1.0.69, 2.0.21 | 1.0.69 — thiserror<br>2.0.21 — thiserror |
| `tiny-skia` | 0.11.4 | 0.11.4, 0.12.0 | 0.11.4 — sctk-adwaita<br>0.12.0 — resvg |
| `tiny-skia-path` | 0.11.4 | 0.11.4, 0.12.0 | 0.11.4 — tiny-skia<br>0.12.0 — tiny-skia, usvg |
| `toml` | 0.8.23, 0.9.12+spec-1.1.0 | 1.2.3+spec-1.1.0 | 1.2.3+spec-1.1.0 — skia-bindings |
| `toml_datetime` | 0.6.11, 0.7.5+spec-1.1.0, 1.1.3+spec-1.1.0 | 1.1.3+spec-1.1.0 | 1.1.3+spec-1.1.0 — toml, toml_edit |
| `toml_edit` | 0.22.27, 0.23.10+spec-1.0.0, 0.25.21+spec-1.1.0 | 0.25.21+spec-1.1.0 | 0.25.21+spec-1.1.0 — proc-macro-crate, slint-build |
| `windows` | 0.58.0, 0.61.3, 0.62.2 | 0.62.2 | 0.62.2 — accesskit_windows, fontique, gpu-allocator, i-slint-backend-winit, i-slint-core, i-slint-renderer-skia, skia-safe, spaceclarity, wgpu-hal |
| `windows-collections` | 0.2.0, 0.3.2 | 0.3.2 | 0.3.2 — windows |
| `windows-core` | 0.58.0, 0.61.2, 0.62.2 | 0.62.2 | 0.62.2 — accesskit_windows, fontique, i-slint-renderer-skia, iana-time-zone, spaceclarity, wgpu-hal, windows, windows-collections, windows-future, windows-numerics |
| `windows-future` | 0.2.1, 0.3.2 | 0.3.2 | 0.3.2 — windows |
| `windows-implement` | 0.58.0, 0.60.2 | 0.60.2 | 0.60.2 — windows-core |
| `windows-interface` | 0.58.0, 0.59.3 | 0.59.3 | 0.59.3 — windows-core |
| `windows-link` | 0.1.3, 0.2.1, 0.101.0 | 0.2.1, 0.101.0 | 0.2.1 — chrono, gethostname, jni, libloading, parking_lot_core, windows-core, windows-future, windows-numerics, windows-result, windows-strings, windows-sys, windows-threading<br>0.101.0 — windows-sys |
| `windows-numerics` | 0.2.0, 0.3.1 | 0.3.1 | 0.3.1 — windows |
| `windows-result` | 0.2.0, 0.3.4, 0.4.1 | 0.4.1 | 0.4.1 — windows-core |
| `windows-strings` | 0.1.0, 0.4.2, 0.5.1 | 0.5.1 | 0.5.1 — windows-core |
| `windows-sys` | 0.48.0, 0.52.0, 0.59.0, 0.60.2, 0.61.2, 0.101.0 | 0.48.0, 0.52.0, 0.59.0, 0.61.2, 0.101.0 | 0.48.0 — io-lifetimes<br>0.52.0 — glutin, glutin_egl_sys, winit<br>0.59.0 — rustix<br>0.61.2 — arboard, async-io, errno, muda, rfd, rustix, softbuffer, spaceclarity, tempfile, uds_windows, winapi-util, zbus<br>0.101.0 — async-signal, polling |
| `windows-targets` | 0.48.5, 0.52.6, 0.53.5 | 0.48.5, 0.52.6 | 0.48.5 — windows-sys<br>0.52.6 — windows-sys |
| `windows-threading` | 0.1.0, 0.2.1 | 0.2.1 | 0.2.1 — windows-future |
| `windows_aarch64_gnullvm` | 0.48.5, 0.52.6, 0.53.1 | 0.48.5, 0.52.6 | 0.48.5 — windows-targets<br>0.52.6 — windows-targets |
| `windows_aarch64_msvc` | 0.48.5, 0.52.6, 0.53.1 | 0.48.5, 0.52.6 | 0.48.5 — windows-targets<br>0.52.6 — windows-targets |
| `windows_i686_gnu` | 0.48.5, 0.52.6, 0.53.1 | 0.48.5, 0.52.6 | 0.48.5 — windows-targets<br>0.52.6 — windows-targets |
| `windows_i686_gnullvm` | 0.52.6, 0.53.1 | 0.52.6 | 0.52.6 — windows-targets |
| `windows_i686_msvc` | 0.48.5, 0.52.6, 0.53.1 | 0.48.5, 0.52.6 | 0.48.5 — windows-targets<br>0.52.6 — windows-targets |
| `windows_x86_64_gnu` | 0.48.5, 0.52.6, 0.53.1 | 0.48.5, 0.52.6 | 0.48.5 — windows-targets<br>0.52.6 — windows-targets |
| `windows_x86_64_gnullvm` | 0.48.5, 0.52.6, 0.53.1 | 0.48.5, 0.52.6 | 0.48.5 — windows-targets<br>0.52.6 — windows-targets |
| `windows_x86_64_msvc` | 0.48.5, 0.52.6, 0.53.1 | 0.48.5, 0.52.6 | 0.48.5 — windows-targets<br>0.52.6 — windows-targets |
| `winnow` | 0.7.15, 1.0.5 | 1.0.5 | 1.0.5 — toml, toml_edit, toml_parser, zbus, zbus_names, zbus_xml, zvariant, zvariant_utils |
| `zune-core` | 0.4.12, 0.5.4 | 0.5.4 | 0.5.4 — image, zune-jpeg |
| `zune-jpeg` | 0.4.21, 0.5.15 | 0.5.15 | 0.5.15 — image, resvg, tiff |
