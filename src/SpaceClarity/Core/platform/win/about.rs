//! What program files say about themselves, and texts that are kept in them.
use super::wide;
use crate::Core::{
    catalog::{local_volume, part_of_windows},
    system::About,
};
use std::{
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Storage::FileSystem::{
        FILE_VER_GET_LOCALISED, GetFileVersionInfoExW, GetFileVersionInfoSizeExW, VerQueryValueW,
    },
    UI::Shell::SHLoadIndirectString,
};

/// Whether a file is a part of Windows itself, going by what it says.
pub(crate) fn of_windows(file: &Path, about: Option<&About>) -> bool {
    let own = about.is_some_and(|about| {
        about.maker.contains("Microsoft")
            && about.product.contains("Microsoft®")
            && about.product.contains("Windows®")
    });
    own || about.is_none() && part_of_windows(file)
}

/// The version details of a program or library. Only files on local drives
/// are asked.
pub(crate) fn about(file: &Path) -> Option<About> {
    if !local_volume(file) {
        return None;
    }
    let path = wide(file);
    let mut unused = 0;
    // SAFETY: the path ends with a zero.
    let size =
        unsafe { GetFileVersionInfoSizeExW(FILE_VER_GET_LOCALISED, path.as_ptr(), &mut unused) };
    if size == 0 || size > 1 << 20 {
        return None;
    }
    // Whole numbers, so that everything in it is in line.
    let mut data = vec![0u64; (size as usize).div_ceil(8)];
    // SAFETY: the buffer has room for the size that was asked for.
    let read = unsafe {
        GetFileVersionInfoExW(
            FILE_VER_GET_LOCALISED,
            path.as_ptr(),
            0,
            size,
            data.as_mut_ptr().cast(),
        )
    };
    if read == 0 {
        return None;
    }
    let find = |name: &str| -> Option<&[u16]> {
        let (mut found, mut length) = (null_mut(), 0);
        // SAFETY: the buffer was filled above, and the name ends with a zero.
        let there = unsafe {
            VerQueryValueW(
                data.as_ptr().cast(),
                wide(name).as_ptr(),
                &mut found,
                &mut length,
            )
        };
        let start = found.cast::<u16>().cast_const();
        let inside = data.as_ptr_range();
        if there == 0
            || start.is_null()
            || !start.is_aligned()
            || start.cast::<u64>() < inside.start
            || start.wrapping_add(length as usize).cast::<u64>() > inside.end
        {
            return None;
        }
        // SAFETY: checked to be in the buffer, which lives as long as this.
        Some(unsafe { std::slice::from_raw_parts(start, length as usize) })
    };
    // A list of pairs: a language and a character set. The length is in bytes
    // here, and in characters for a text.
    let languages: Vec<String> = find(r"\VarFileInfo\Translation")
        .map(|pairs| &pairs[..pairs.len() / 2])
        .unwrap_or_default()
        .as_chunks()
        .0
        .iter()
        .map(|[language, page]| format!("{language:04x}{page:04x}"))
        .chain(["040904b0", "040904e4", "000004b0"].map(String::from))
        .collect();
    let text = |name: &str| {
        languages
            .iter()
            .find_map(|language| {
                let units = find(&format!(r"\StringFileInfo\{language}\{name}"))?;
                let units = units.split(|&unit| unit == 0).next()?;
                let text = String::from_utf16_lossy(units).trim().to_owned();
                (!text.is_empty()).then_some(text)
            })
            .unwrap_or_default()
    };
    Some(About {
        name: text("FileDescription"),
        product: text("ProductName"),
        maker: text("CompanyName"),
    })
}

/// A text that is kept in a library or in an app, such as
/// `@shell32.dll,-8506`. Any other text is what it says.
pub(crate) fn told(text: &str) -> Option<String> {
    let Some(place) = text.strip_prefix('@') else {
        return Some(text.to_owned()).filter(|text| !text.trim().is_empty());
    };
    // Never look for a library on a network share.
    let place = expanded(place);
    if place.trim_start_matches('"').starts_with(['\\', '/']) {
        return None;
    }
    let mut found = [0u16; 512];
    // SAFETY: the text ends with a zero, and the buffer has the size given.
    let result = unsafe {
        SHLoadIndirectString(
            wide(format!("@{place}")).as_ptr(),
            found.as_mut_ptr(),
            found.len() as u32,
            null_mut(),
        )
    };
    let length = found.iter().position(|&unit| unit == 0)?;
    let text = String::from_utf16_lossy(&found[..length]);
    (result >= 0 && !text.trim().is_empty() && !text.starts_with('@')).then_some(text)
}

/// A text with the values of the variables in it, such as `%ProgramFiles%`.
pub(crate) fn expanded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('%') {
        out.push_str(before);
        let value = after.split_once('%').and_then(|(name, next)| {
            let value = (!name.is_empty())
                .then(|| std::env::var(name).ok())
                .flatten()?;
            Some((value, next))
        });
        if let Some((value, next)) = value {
            out.push_str(&value);
            rest = next;
        } else {
            out.push('%');
            rest = after;
        }
    }
    out + rest
}

/// The full path of a file that a command names. Without a folder, Windows
/// looks in its own. The ending `.exe` is often left out.
pub(crate) fn find_program(name: &str) -> Option<PathBuf> {
    let name = expanded(name.trim());
    if name.is_empty() || name.contains(['<', '>', '|', '*', '?', '"']) {
        return None;
    }
    let is_file = |path: &Path| {
        local_volume(path) && std::fs::metadata(path).is_ok_and(|meta| meta.is_file())
    };
    let with_ending = |path: PathBuf| {
        let mut longer = path.clone().into_os_string();
        longer.push(".exe");
        [path, longer.into()].into_iter().find(|path| is_file(path))
    };
    let path = Path::new(&name);
    if path.is_absolute() {
        return with_ending(super::super::native(path));
    }
    if name.contains(['\\', '/', ':']) {
        return None;
    }
    let windows = super::win_dir(false).ok()?;
    [windows.join("System32"), windows]
        .into_iter()
        .find_map(|folder| with_ending(folder.join(&name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variables_in_a_text_get_their_values() {
        let windows = std::env::var("SystemRoot").unwrap();
        assert_eq!(
            expanded(r"%SystemRoot%\System32\a.dll,-1"),
            format!(r"{windows}\System32\a.dll,-1")
        );
        for same in ["100 %", "%no such name here%", "%%", "plain", "50% of 100%"] {
            assert_eq!(expanded(same), same);
        }
    }

    #[test]
    fn a_program_is_found_by_its_short_name() {
        let system = super::super::win_dir(true).unwrap();
        for name in [
            "rundll32",
            "rundll32.exe",
            r"%SystemRoot%\System32\rundll32.exe",
        ] {
            let found = find_program(name).unwrap();
            assert!(
                found
                    .as_os_str()
                    .eq_ignore_ascii_case(system.join("rundll32.exe"))
            );
        }
        for name in [
            "",
            "no such program",
            r"\\server\share\a.exe",
            r"..\a.exe",
            "a*b",
        ] {
            assert_eq!(find_program(name), None, "{name}");
        }
    }

    #[test]
    fn a_plain_text_is_what_it_says() {
        assert_eq!(told("Open with App").as_deref(), Some("Open with App"));
        for nothing in [
            "",
            " ",
            r"@\\server\share\a.dll,-1",
            "@no such library.dll,-1",
        ] {
            assert_eq!(told(nothing), None, "{nothing}");
        }
    }
}
