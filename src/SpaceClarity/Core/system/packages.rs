//! The apps from the Microsoft Store that this account has.
use super::manifest::{self, Manifest};
use crate::Core::{
    platform::{
        about::told,
        registry::{Hive, Key},
    },
    threads::{self, Lanes},
};
use std::{io, path::PathBuf};

pub(super) const MODEL: &str =
    r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel";

pub(super) struct Package {
    /// Its name without the version, which is what its settings go by.
    pub family: String,
    pub name: String,
    pub maker: String,
    pub folder: PathBuf,
    pub manifest: Manifest,
}

/// `Name_1.2.3.4_x64__publisher` without the version. A package that only
/// adds a language or pictures to another one has a word before the publisher.
fn family(full: &str) -> Option<String> {
    let parts: Vec<_> = full.split('_').collect();
    match parts[..] {
        [name, _, _, "", publisher] => Some(format!("{name}_{publisher}")),
        _ => None,
    }
}

/// A name that isn't the address of one in the app's own files.
fn plain(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && !text.starts_with("ms-resource:")).then(|| text.to_owned())
}

pub(super) fn all() -> io::Result<Vec<Package>> {
    let Some(list) = Key::open(Hive::User, &format!(r"{MODEL}\Repository\Packages"))? else {
        return Ok(Vec::new());
    };
    let mut lanes = Lanes::default();
    let mut found = Vec::new();
    for full in list.keys()? {
        let Some(family) = family(&full) else {
            continue;
        };
        let Ok(Some(key)) = list.inside(&full) else {
            continue;
        };
        let Some(folder) = key.text("PackageRootFolder").map(PathBuf::from) else {
            continue;
        };
        let lane = lanes.drive(&folder);
        found.push((family, key.text("DisplayName"), folder, lane));
    }
    let read = |index: usize| {
        let (family, name, folder, _): &(String, Option<String>, PathBuf, usize) = &found[index];
        let file = folder.join("AppxManifest.xml");
        let small = std::fs::metadata(&file).is_ok_and(|meta| meta.len() < 4 << 20);
        let bytes = small.then(|| std::fs::read(&file).ok()).flatten()?;
        let manifest = manifest::read(&bytes);
        let name = name
            .as_deref()
            .and_then(told)
            .and_then(|name| plain(&name))
            .or_else(|| plain(&manifest.name))
            .unwrap_or_else(|| family.split('_').next().unwrap_or_default().to_owned());
        Some(Package {
            family: family.clone(),
            name,
            maker: plain(&manifest.maker).unwrap_or_default(),
            folder: folder.clone(),
            manifest,
        })
    };
    let read = threads::map_lanes(lanes.media, found.len(), |index| found[index].3, read);
    Ok(read.into_iter().flatten().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_has_a_name_without_its_version() {
        assert_eq!(
            family("Example.Pen_11.2410.21.0_x64__8wekyb3d8bbwe").as_deref(),
            Some("Example.Pen_8wekyb3d8bbwe")
        );
        for other in [
            "Example.Pen_11.2410.21.0_neutral_split.language-de_8wekyb3d8bbwe",
            "Example.Pen_11.2410.21.0_neutral_~_8wekyb3d8bbwe",
            "Example.Pen",
            "",
        ] {
            assert_eq!(family(other), None, "{other}");
        }
    }
}
