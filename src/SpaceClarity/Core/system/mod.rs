//! What programs have added to Windows: what starts with it, and the entries
//! in the menu that a right-click opens in File Explorer. Everything here can
//! be turned off and on again. Nothing is ever deleted.
#[cfg(any(windows, test))]
mod link;
#[cfg(any(windows, test))]
mod manifest;
pub(crate) mod menus;
#[cfg(windows)]
mod packages;
pub(crate) mod startup;

use std::path::PathBuf;

/// What a program file says about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct About {
    /// Its description, which is the name that Task Manager shows.
    pub name: String,
    pub product: String,
    pub maker: String,
}

/// The ways to read a command. Without quotes, a space can belong to the path
/// or end it, and Windows tries the shortest path first.
#[cfg(any(windows, test))]
fn readings(line: &str) -> Vec<(&str, &str)> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        let (name, args) = rest.split_once('"').unwrap_or((rest, ""));
        return vec![(name.trim(), args.trim())];
    }
    line.match_indices(' ')
        .map(|(end, _)| end)
        .chain([line.len()])
        .map(|end| (&line[..end], line[end..].trim()))
        .collect()
}

/// The name of a file without its folder and ending, in small letters.
#[cfg(any(windows, test))]
fn stem(path: &str) -> String {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    stem.to_ascii_lowercase()
}

/// The file that a command is about. `find` gives the full path of a file that
/// is there. Some programs only run what they are given, such as a script or a
/// function in a library.
#[cfg(any(windows, test))]
fn file_behind(line: &str, find: &dyn Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let (program, args) = readings(line)
        .into_iter()
        .find_map(|(name, args)| Some((find(name)?, args)))?;
    let first = |args: &str| {
        let mut found = readings(args).into_iter();
        found.find_map(|(name, _)| find(name))
    };
    let given = match stem(&program.to_string_lossy()).as_str() {
        // The name of the function comes after a comma.
        "rundll32" => {
            let library = match args.strip_prefix('"') {
                Some(rest) => rest.split('"').next(),
                None => args.split(',').next(),
            };
            library.and_then(first)
        }
        "cmd" => {
            let mut rest = args;
            while let Some(option) = rest.strip_prefix('/') {
                rest = option.split_once(' ').map_or("", |(_, rest)| rest).trim();
            }
            // The command can have quotes around it as a whole.
            let whole = rest
                .strip_prefix('"')
                .and_then(|text| text.strip_suffix('"'));
            whole.and_then(first).or_else(|| first(rest))
        }
        "wscript" | "cscript" | "mshta" | "conhost" | "powershell" | "pwsh" => {
            args.split(' ').enumerate().find_map(|(index, word)| {
                let start = word.as_ptr() as usize - args.as_ptr() as usize;
                let option = word.starts_with(['-', '/']) || word.is_empty();
                (!option || index == 0)
                    .then(|| first(&args[start..]))
                    .flatten()
            })
        }
        _ => None,
    };
    Some(given.unwrap_or(program))
}

/// The path that a command names although no file is there any more.
#[cfg(any(windows, test))]
fn named_file(line: &str) -> Option<&str> {
    let line = line.trim();
    let name = match line.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => {
            let end = line.to_ascii_lowercase().find(".exe")?;
            &line[..end + 4]
        }
    };
    let drive =
        matches!(name.as_bytes(), [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic());
    drive.then_some(name)
}

/// The path of a program that a command names and that isn't there any more.
#[cfg(windows)]
fn gone(line: &str) -> Option<&str> {
    named_file(line).filter(|name| {
        let path = std::path::Path::new(name);
        crate::Core::catalog::local_volume(path)
            && std::fs::symlink_metadata(path)
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    })
}

/// What to call an app that is only known by the path of one of its files:
/// the folder that has a name, or the file.
#[cfg(any(windows, test))]
fn called(file: &str) -> &str {
    const PLAIN: [&str; 14] = [
        "app",
        "application",
        "bin",
        "bin64",
        "current",
        "dist",
        "lib",
        "program",
        "resources",
        "win32",
        "win64",
        "x64",
        "x86",
        "x86_64",
    ];
    // Where apps are, and not the name of one.
    const SHARED: [&str; 12] = [
        "",
        "appdata",
        "common files",
        "local",
        "locallow",
        "program files",
        "program files (x86)",
        "programdata",
        "programs",
        "roaming",
        "system32",
        "windows",
    ];
    let mut parts = file.trim().rsplit(['\\', '/']);
    let name = parts.next().unwrap_or(file);
    let folder = parts.find(|folder| {
        let folder = folder.to_ascii_lowercase();
        let version = folder.trim_start_matches("app-").trim_start_matches('v');
        let number = |letter: char| letter.is_ascii_digit() || letter == '.';
        !PLAIN.contains(&folder.as_str()) && !version.chars().all(number)
    });
    folder
        .filter(|folder| {
            !folder.ends_with(':') && !SHARED.contains(&folder.to_ascii_lowercase().as_str())
        })
        .unwrap_or_else(|| name.rsplit_once('.').map_or(name, |(stem, _)| stem))
}

/// The file with a picture, without the number that says which one it is.
#[cfg(any(windows, test))]
fn picture(place: &str) -> &str {
    let file = match place.rsplit_once(',') {
        Some((file, number)) if number.trim().parse::<i64>().is_ok() => file,
        _ => place,
    };
    file.trim().trim_matches('"')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only these files are there.
    fn find(name: &str) -> Option<PathBuf> {
        let known = [
            r"C:\Program Files\App One\app.exe",
            r"C:\Windows\System32\rundll32.exe",
            r"C:\Windows\System32\cmd.exe",
            r"C:\Windows\System32\wscript.exe",
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
            r"C:\Tools\menu.dll",
            r"C:\My Tools\menu.dll",
            r"C:\Tools\start me.bat",
            r"C:\Tools\sync.ps1",
        ];
        let plain = match name {
            "rundll32" | "rundll32.exe" => known[1],
            "cmd.exe" => known[2],
            "wscript.exe" => known[3],
            "powershell.exe" => known[4],
            _ => name,
        };
        known
            .iter()
            .find(|file| file.eq_ignore_ascii_case(plain))
            .map(PathBuf::from)
    }

    #[test]
    fn a_command_leads_to_the_file_that_it_is_about() {
        for (line, file) in [
            (
                r#""C:\Program Files\App One\app.exe" --hidden"#,
                r"C:\Program Files\App One\app.exe",
            ),
            (
                r"C:\Program Files\App One\app.exe --hidden",
                r"C:\Program Files\App One\app.exe",
            ),
            (
                r"C:\Program Files\App One\app.exe",
                r"C:\Program Files\App One\app.exe",
            ),
            (
                r"rundll32.exe C:\Tools\menu.dll,Start 1",
                r"C:\Tools\menu.dll",
            ),
            (
                r#"rundll32 "C:\My Tools\menu.dll",Start"#,
                r"C:\My Tools\menu.dll",
            ),
            (
                r"rundll32.exe shell32.dll,Control_RunDLL",
                r"C:\Windows\System32\rundll32.exe",
            ),
            (
                r#"cmd.exe /s /k "C:\Tools\start me.bat""#,
                r"C:\Tools\start me.bat",
            ),
            (
                r#"cmd.exe /c ""C:\Tools\start me.bat" x""#,
                r"C:\Tools\start me.bat",
            ),
            (r"cmd.exe /s /k pushd %V", r"C:\Windows\System32\cmd.exe"),
            (
                r"powershell.exe -NoProfile -File C:\Tools\sync.ps1",
                r"C:\Tools\sync.ps1",
            ),
        ] {
            assert_eq!(
                file_behind(line, &find),
                Some(PathBuf::from(file)),
                "{line}"
            );
        }
        assert_eq!(file_behind(r"C:\Gone\app.exe /x", &find), None);
        assert_eq!(file_behind("", &find), None);
    }

    #[test]
    fn a_missing_file_is_known_by_its_path() {
        assert_eq!(
            named_file(r#""C:\Gone\one two.exe" -x"#),
            Some(r"C:\Gone\one two.exe")
        );
        assert_eq!(
            named_file(r"C:\Gone\one two.EXE -x"),
            Some(r"C:\Gone\one two.EXE")
        );
        for line in ["app.exe", r"\\server\share\app.exe", r"C:\Gone\script", ""] {
            assert_eq!(named_file(line), None, "{line}");
        }
    }

    #[test]
    fn an_app_has_the_name_of_its_folder() {
        for (file, name) in [
            (r"C:\Program Files\7-Zip\7zFM.exe", "7-Zip"),
            (r"C:\Program Files\Paint Box\bin\x64\paint.exe", "Paint Box"),
            (
                r"C:\Users\Demo\AppData\Local\Chat\app-1.2.3\chat.exe",
                "Chat",
            ),
            (r"C:\Program Files\Editor\v2.10\editor.exe", "Editor"),
            (r"C:\Program Files\Editor\Application\editor.exe", "Editor"),
            (r"C:\Program Files (x86)\old tool.exe", "old tool"),
            (r"D:\Tools\sync.ps1", "Tools"),
            (r"D:\1.0\sync.ps1", "sync"),
            (r"D:\sync", "sync"),
            ("", ""),
        ] {
            assert_eq!(called(file), name, "{file}");
        }
    }

    #[test]
    fn a_picture_leads_to_its_file() {
        let file = r"C:\App, Two\app.exe";
        for place in [
            r"C:\App, Two\app.exe",
            r"C:\App, Two\app.exe,0",
            r#""C:\App, Two\app.exe",-101"#,
            r#""C:\App, Two\app.exe", 3"#,
            r#""C:\App, Two\app.exe""#,
        ] {
            assert_eq!(picture(place), file, "{place}");
        }
        assert_eq!(picture(""), "");
    }
}
