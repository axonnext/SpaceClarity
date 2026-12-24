// SPDX-License-Identifier: GPL-3.0-only
use std::{env, io};

const UI_DIRS: [&str; 2] = ["src/SpaceClarity/Controls", "src/SpaceClarity/MainWindow"];
const MAIN_WINDOW: &str = "src/SpaceClarity/MainWindow/MainWindow.slint";

fn main() {
    if let Err(error) = build() {
        eprintln!("SpaceClarity build failed — {error}");
        std::process::exit(1);
    }
}

// Setup packaging accepts only an executable that carries the identity of
// the build it packages. installer/build.ps1 reads it from the version
// resource without running the executable.
fn build_id() -> io::Result<String> {
    println!("cargo:rerun-if-env-changed=SPACECLARITY_BUILD_ID");
    let id = env::var("SPACECLARITY_BUILD_ID").unwrap_or_default();
    if id.len() > 100
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(io::Error::other(
            "SPACECLARITY_BUILD_ID may contain only letters, digits, dots, underscores and hyphens, up to 100 characters",
        ));
    }
    Ok(id)
}

// The dictionaries Setup installs, read from its manifest. The tests load
// every one of them, so a language added there is tested without a code
// change.
fn shipped_languages() -> io::Result<()> {
    const MANIFEST: &str = "installer/SpaceClarity.nsi";
    println!("cargo:rerun-if-changed={MANIFEST}");
    let root = std::path::PathBuf::from(
        env::var_os("CARGO_MANIFEST_DIR")
            .ok_or_else(|| io::Error::other("Cargo did not supply CARGO_MANIFEST_DIR"))?,
    );
    let script = std::fs::read_to_string(root.join(MANIFEST))?;
    let mut list = String::from("&[\n");
    for line in script.lines() {
        let Some(name) = line
            .trim()
            .strip_prefix(r#"!insertmacro ${action} "Languages" ""#)
            .and_then(|rest| rest.strip_suffix('"'))
            .filter(|name| name.ends_with(".axn2"))
        else {
            continue;
        };
        let path = root.join("Languages").join(name);
        println!("cargo:rerun-if-changed={}", path.display());
        let path = path
            .to_str()
            .ok_or_else(|| io::Error::other("Expected a Unicode source path"))?;
        list.push_str(&format!("    ({name:?}, include_str!({path:?})),\n"));
    }
    list.push_str("]\n");
    let out = std::path::PathBuf::from(
        env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("Cargo did not supply OUT_DIR"))?,
    );
    std::fs::write(out.join("shipped_languages.rs"), list)
}

fn build() -> Result<(), Box<dyn std::error::Error>> {
    let build_id = build_id()?;
    shipped_languages()?;
    println!("cargo:rerun-if-changed=assets/logo.png");
    println!("cargo:rerun-if-changed=assets/logo.svg");
    println!("cargo:rerun-if-changed=assets/axon-next.png");
    println!("cargo:rerun-if-changed=assets/rust-logo.svg");
    println!("cargo:rerun-if-changed=assets/gpl-v3-logo.svg");
    check_assets()?;
    compile_glyphs()?;
    for dir in UI_DIRS {
        println!("cargo:rerun-if-changed={dir}");
    }
    slint_build::compile_with_config(
        MAIN_WINDOW,
        slint_build::CompilerConfiguration::new().with_style("fluent".into()),
    )
    .map_err(|e| io::Error::other(format!("Compiling {MAIN_WINDOW} failed — {e}")))?;
    println!("cargo:rerun-if-changed=assets/spaceclarity.ico");
    println!("cargo:rerun-if-changed=assets/spaceclarity.manifest");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    let mut res = winresource::WindowsResource::new();
    res.set("ProductName", "SpaceClarity")
        .set("FileDescription", "SpaceClarity Disk Analyser")
        .set("Comments", env!("CARGO_PKG_LICENSE"))
        .set("OriginalFilename", "spaceclarity.exe")
        .set_icon("assets/spaceclarity.ico")
        .set_manifest_file("assets/spaceclarity.manifest");
    if !build_id.is_empty() {
        res.set("SpecialBuild", &build_id);
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") && !cfg!(windows) {
        let arch = env::var("CARGO_CFG_TARGET_ARCH")?;
        let prefix = format!("{arch}-w64-mingw32");
        res.set_ar_path(&format!("{prefix}-ar"))
            .set_windres_path(&format!("{prefix}-windres"));
    }
    res.compile()?;
    Ok(())
}

// Compile only application-owned, fixed-size drawings. No file references or fonts.
fn compile_glyphs() -> io::Result<()> {
    let out = std::path::PathBuf::from(
        env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("Cargo did not supply OUT_DIR"))?,
    );
    let mut atlas = Vec::new();
    let mut raster = |name: &str, side: u32, svg: &str| -> io::Result<()> {
        if !matches!(side, 32 | 48 | 216) {
            return Err(io::Error::other(format!(
                "Unsupported dimensions for glyph {name} ({side} px)"
            )));
        }
        check_icon(name, svg)?;
        let tree = resvg::usvg::Tree::from_str(svg, &Default::default()).map_err(|e| {
            io::Error::other(format!("Invalid embedded SVG for glyph {name} — {e}"))
        })?;
        if tree.size().width() != side as f32 || tree.size().height() != side as f32 {
            return Err(io::Error::other(format!(
                "Glyph {name} must be {side} × {side} pixels"
            )));
        }
        let mut pixels = resvg::tiny_skia::Pixmap::new(side, side).ok_or_else(|| {
            io::Error::other(format!(
                "Could not allocate {side} × {side} pixels for glyph {name}"
            ))
        })?;
        resvg::render(&tree, Default::default(), &mut pixels.as_mut());
        if side == 48 {
            if name.parse::<usize>().ok() != Some(atlas.len() / (48 * 48 * 4)) {
                return Err(io::Error::other(format!(
                    "Unexpected symbol atlas position for glyph {name}"
                )));
            }
            atlas.extend_from_slice(pixels.data());
        } else {
            std::fs::write(out.join(format!("{name}.rgba")), pixels.data()).map_err(|e| {
                io::Error::new(e.kind(), format!("Writing glyph {name} failed — {e}"))
            })?;
        }
        Ok(())
    };
    raster(
        "0",
        48,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M4 12l5 5L20 6"/></svg>"##,
    )?;
    raster(
        "1",
        48,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M5 15l7-7 7 7"/></svg>"##,
    )?;
    raster(
        "2",
        48,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M5 9l7 7 7-7"/></svg>"##,
    )?;
    raster(
        "3",
        48,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M14 4h6v6M20 4L10 14M10 5H4v15h15v-6"/></svg>"##,
    )?;
    raster(
        "4",
        48,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7M14 10v7"/></svg>"##,
    )?;
    raster(
        "5",
        48,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0M3 12h18M12 3c-6 5-6 13 0 18M12 3c6 5 6 13 0 18"/></svg>"##,
    )?;
    raster(
        "6",
        48,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z"/></svg>"##,
    )?;
    raster(
        "7",
        48,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M12 2l9 5-9 5-9-5zM3 12l9 5 9-5M3 17l9 5 9-5"/></svg>"##,
    )?;
    raster(
        "8",
        48,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M12 3l10 17H2zM12 9v4M12 16v.4"/></svg>"##,
    )?;
    raster(
        "9",
        48,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M12 3v12M7 10l5 5 5-5M3 15v5h18v-5"/></svg>"##,
    )?;
    raster(
        "10",
        48,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M20 15A9 9 0 0 1 9 4a9 9 0 1 0 11 11z"/></svg>"##,
    )?;
    raster(
        "11",
        48,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M8 7h8q4 0 5 9t-6 0H9q-7 9-6 0t5-9M6 12h4M8 10v4M15 13v.2M18 11v.2"/></svg>"##,
    )?;
    raster(
        "12",
        48,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0M12 6v6l4 2"/></svg>"##,
    )?;
    raster(
        "13",
        48,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M3 5h7l2 3h9v12H3zM3 10h18"/></svg>"##,
    )?;
    for (name, svg) in [
        (
            "clean",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="216" height="216" viewBox="0 0 108 108" fill="none" stroke="#08776d" stroke-width="6" stroke-linecap="round" stroke-linejoin="round"><circle cx="54" cy="54" r="50" fill="#e7f5f1" stroke="#dbe6e3"/><path stroke-width="3.3" d="M37 43H71M47 43L49 37H59L61 43M41 43L43 69Q43 71 45 71H63Q65 71 65 69L67 43M50 50V64M58 50V64"/></svg>"##,
        ),
        (
            "scan",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="216" height="216" viewBox="0 0 108 108" fill="none" stroke="#08776d" stroke-width="6" stroke-linecap="round" stroke-linejoin="round"><circle cx="54" cy="54" r="50" fill="#e7f5f1" stroke="#dbe6e3"/><path stroke-width="3.3" d="M63 50A13 13 0 1 1 37 50A13 13 0 1 1 63 50M59 59L70 70"/></svg>"##,
        ),
        (
            "pack",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="216" height="216" viewBox="0 0 108 108" fill="none" stroke="#08776d" stroke-width="6" stroke-linecap="round" stroke-linejoin="round"><circle cx="54" cy="54" r="50" fill="#e7f5f1" stroke="#dbe6e3"/><path stroke-width="3.3" d="M39 54H69M54 33V47M48 41L54 47L60 41M54 75V61M48 67L54 61L60 67"/></svg>"##,
        ),
    ] {
        raster(name, 216, svg)?;
        let dark = svg
            .replace("#e7f5f1", "#203f3e")
            .replace("#dbe6e3", "#34484c")
            .replace("#08776d", "#66e1ca");
        raster(&format!("{name}-dark"), 216, &dark)?;
    }
    raster(
        "progress-tick",
        32,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 16 16"><path d="M2 8L6 12L14 4" fill="none" stroke="#08776d" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##,
    )?;
    if atlas.len() != 14 * 48 * 48 * 4 {
        return Err(io::Error::other("The glyph atlas must contain 14 symbols"));
    }
    std::fs::write(out.join("symbols.rgba"), atlas)
        .map_err(|e| io::Error::new(e.kind(), format!("Writing the symbol atlas failed — {e}")))
}

// Validate both inline drawings and every Slint SVG asset before compilation.
// This icon vocabulary has no references, scripting, styles or embedded images.
fn check_icon(name: &str, svg: &str) -> io::Result<()> {
    let invalid = |reason: &str| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Invalid SVG {name} — {reason}"),
        )
    };
    if svg.len() > 16 * 1024 {
        return Err(invalid("icon exceeds 16 KiB"));
    }
    let doc = resvg::usvg::roxmltree::Document::parse(svg).map_err(|e| invalid(&e.to_string()))?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg"
        || ["width", "height"].iter().any(|key| {
            !root
                .attribute(*key)
                .and_then(|s| s.parse::<u32>().ok())
                .is_some_and(|n| (1..=256).contains(&n))
        })
    {
        return Err(invalid(
            "expected an SVG with dimensions from 1 to 256 pixels",
        ));
    }
    for node in doc.descendants().filter(|n| n.is_element()) {
        if node.tag_name().namespace() != Some("http://www.w3.org/2000/svg")
            || !(node == root || matches!(node.tag_name().name(), "path" | "rect" | "circle"))
        {
            return Err(invalid("unsupported drawing element"));
        }
        for attr in node.attributes() {
            if attr.namespace().is_some()
                || !matches!(
                    attr.name(),
                    "width"
                        | "height"
                        | "viewBox"
                        | "d"
                        | "x"
                        | "y"
                        | "cx"
                        | "cy"
                        | "rx"
                        | "r"
                        | "stroke"
                        | "stroke-width"
                        | "stroke-linecap"
                        | "stroke-linejoin"
                        | "fill"
                )
                || attr.value().contains(['(', ')'])
            {
                return Err(invalid("unsupported attribute or resource reference"));
            }
        }
    }
    Ok(())
}

fn check_assets() -> io::Result<()> {
    use std::io::Read;
    use std::path::PathBuf;

    // Check parent directories as well as nested assets before following any path.
    fn asset_metadata(path: &std::path::Path) -> io::Result<std::fs::Metadata> {
        let meta = std::fs::symlink_metadata(path)?;
        #[cfg(windows)]
        let linked = {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
            meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        };
        #[cfg(not(windows))]
        let linked = meta.is_symlink();
        if linked || !(meta.is_file() || meta.is_dir()) {
            return Err(io::Error::other(format!(
                "Unexpected linked or special UI asset at {}",
                path.display()
            )));
        }
        Ok(meta)
    }

    for parent in ["src", "src/SpaceClarity"] {
        asset_metadata(std::path::Path::new(parent))?;
    }
    let mut pending = Vec::from(UI_DIRS.map(PathBuf::from));
    while let Some(path) = pending.pop() {
        let meta = asset_metadata(&path)?;
        if meta.is_dir() {
            for item in std::fs::read_dir(&path)? {
                pending.push(item?.path());
            }
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
        {
            let mut svg = String::new();
            std::fs::File::open(&path)?
                .take(16 * 1024 + 1)
                .read_to_string(&mut svg)?;
            check_icon(&path.display().to_string(), &svg)?;
        }
    }
    Ok(())
}
