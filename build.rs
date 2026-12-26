// SPDX-License-Identifier: GPL-3.0-only
use std::{env, io};

#[path = "src/SpaceClarity/Controls/symbols.rs"]
mod symbols;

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
    for (index, svg) in symbols::DRAWINGS.iter().enumerate() {
        check_icon(&format!("drawing {index}"), svg)?;
    }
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

// Check the app's own drawings and every Slint SVG asset before compilation.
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
