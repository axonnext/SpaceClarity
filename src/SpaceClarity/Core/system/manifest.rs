//! What the manifest of a Store app says about startup and the right-click
//! menu. It is an XML file named AppxManifest.xml.

/// An entry that an app adds to the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Verb {
    /// What the app calls it, such as `EditWithPhotos`.
    pub id: String,
    /// The class that draws it, such as `{9F156763-…}`, in capital letters.
    pub class: String,
    /// What the menu has to be opened on: `*`, `.jpg`, `Directory` …
    pub kind: String,
}

/// A program that an app starts with Windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Task {
    pub id: String,
    pub name: String,
    /// Its place in the app's folder.
    pub file: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Manifest {
    pub name: String,
    pub maker: String,
    pub verbs: Vec<Verb>,
    pub tasks: Vec<Task>,
    /// The library with each class, in the app's folder.
    pub classes: Vec<(String, String)>,
}

/// One tag. Prefixes such as `desktop4:` are left out.
struct Tag<'a> {
    name: &'a str,
    inside: &'a str,
    closing: bool,
    /// It has no end tag of its own.
    single: bool,
}

struct Tags<'a>(&'a str);

impl<'a> Iterator for Tags<'a> {
    /// The tag, and the text in front of it.
    type Item = (Tag<'a>, &'a str);

    fn next(&mut self) -> Option<Self::Item> {
        let mut text = "";
        loop {
            let (before, rest) = self.0.split_once('<')?;
            if text.is_empty() {
                text = before;
            }
            let skipped = [("!--", "-->"), ("![CDATA[", "]]>"), ("?", "?>"), ("!", ">")];
            if let Some((start, end)) = skipped.iter().find(|(start, _)| rest.starts_with(start)) {
                self.0 = rest[start.len()..].split_once(end)?.1;
                continue;
            }
            let end = end_of(rest)?;
            self.0 = &rest[end + 1..];
            let whole = &rest[..end];
            let closing = whole.starts_with('/');
            let single = whole.ends_with('/');
            let whole = whole.trim_matches('/');
            let (name, inside) = whole.split_once(char::is_whitespace).unwrap_or((whole, ""));
            let name = name.rsplit(':').next().unwrap_or(name);
            let tag = Tag {
                name,
                inside,
                closing,
                single,
            };
            return Some((tag, text));
        }
    }
}

/// Where a tag ends. A value in quotes can have the same character in it.
fn end_of(tag: &str) -> Option<usize> {
    let mut quote = None;
    tag.char_indices().find_map(|(index, letter)| {
        match (quote, letter) {
            (None, '>') => return Some(index),
            (None, '"' | '\'') => quote = Some(letter),
            (Some(open), _) if open == letter => quote = None,
            _ => (),
        }
        None
    })
}

impl Tag<'_> {
    fn value(&self, name: &str) -> Option<String> {
        let mut rest = self.inside;
        while let Some((key, after)) = rest.split_once('=') {
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let (value, next) = after[1..].split_once(quote)?;
            if key.trim() == name {
                return Some(unescaped(value));
            }
            rest = next;
        }
        None
    }
}

fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let Some((name, next)) = after.split_once(';').filter(|(name, _)| name.len() < 10) else {
            out.push('&');
            rest = after;
            continue;
        };
        let number = name.strip_prefix('#').and_then(|number| {
            let hex = number.strip_prefix('x');
            hex.map_or(number.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok())
        });
        match name {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => out.extend(number.and_then(char::from_u32)),
        }
        rest = next;
    }
    out + rest
}

/// `9f156763-…` with or without braces, the way the registry writes it.
pub(super) fn class(id: &str) -> Option<String> {
    let id = id.trim().trim_matches(['{', '}']);
    let right = id.len() == 36
        && id.bytes().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        });
    right.then(|| format!("{{{}}}", id.to_ascii_uppercase()))
}

pub(super) fn read(bytes: &[u8]) -> Manifest {
    let text = match bytes {
        [0xFF, 0xFE, rest @ ..] => {
            let units = rest.as_chunks().0.iter().copied().map(u16::from_le_bytes);
            String::from_utf16_lossy(&units.collect::<Vec<_>>())
        }
        _ => String::from_utf8_lossy(bytes).into_owned(),
    };
    let mut found = Manifest::default();
    // The tags that are open, and what the nearest one of a kind said.
    let mut open: Vec<&str> = Vec::new();
    let (mut kind, mut file) = (String::new(), String::new());
    for (tag, before) in Tags(&text) {
        if tag.closing {
            let value = || unescaped(before.trim());
            if open.iter().rev().nth(1) == Some(&"Properties") {
                match tag.name {
                    "DisplayName" => found.name = value(),
                    "PublisherDisplayName" => found.maker = value(),
                    _ => (),
                }
            }
            if let Some(at) = open.iter().rposition(|name| *name == tag.name) {
                open.truncate(at);
            }
            continue;
        }
        let attribute = |name| tag.value(name).unwrap_or_default();
        let within = |name: &str| open.contains(&name);
        match tag.name {
            "ItemType" if within("FileExplorerContextMenus") => kind = attribute("Type"),
            "Verb" if within("ItemType") => {
                found
                    .verbs
                    .extend(class(&attribute("Clsid")).map(|class| Verb {
                        id: attribute("Id"),
                        class,
                        kind: kind.clone(),
                    }));
            }
            "ExtensionHandler" if within("FileExplorerClassicContextMenuHandler") => {
                found
                    .verbs
                    .extend(class(&attribute("Clsid")).map(|class| Verb {
                        id: String::new(),
                        class,
                        kind: attribute("Type"),
                    }));
            }
            "Extension" => file = attribute("Executable"),
            "StartupTask" => found.tasks.push(Task {
                id: attribute("TaskId"),
                name: attribute("DisplayName"),
                file: file.clone(),
            }),
            "Class" => {
                let library = attribute("Path");
                if let Some(id) = class(&attribute("Id")).filter(|_| !library.is_empty()) {
                    found.classes.push((id, library));
                }
            }
            _ => (),
        }
        if !tag.single {
            open.push(tag.name);
        }
    }
    found
}

#[cfg(test)]
pub(super) const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<!-- A comment with <tags> in it -->
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
    xmlns:desktop4="http://schemas.microsoft.com/appx/manifest/desktop/windows10/4">
  <Properties>
    <DisplayName>Pen &amp; Paper</DisplayName>
    <PublisherDisplayName>Example Ltd.</PublisherDisplayName>
  </Properties>
  <Applications>
    <Application Id="App" Executable="Pen\Pen.exe">
      <uap:VisualElements DisplayName="Not this one" />
      <Extensions>
        <desktop:Extension Category="windows.startupTask" Executable="Pen\Tray.exe" EntryPoint="Windows.FullTrustApplication">
          <desktop:StartupTask TaskId="PenTray" Enabled="true" DisplayName="Pen &gt; Tray" />
        </desktop:Extension>
        <desktop4:Extension Category="windows.fileExplorerContextMenus">
          <desktop4:FileExplorerContextMenus>
            <desktop4:ItemType Type="*">
              <desktop4:Verb Id="Edit" Clsid="ca6cc9f1-867a-481e-951e-a28c5e4f01ea" />
            </desktop4:ItemType>
            <desktop5:ItemType Type="Directory\Background">
              <desktop5:Verb Id="Open" Clsid='{9F156763-7844-4DC4-B2B1-901F640F5155}'></desktop5:Verb>
            </desktop5:ItemType>
          </desktop4:FileExplorerContextMenus>
        </desktop4:Extension>
        <desktop9:Extension Category="windows.fileExplorerClassicContextMenuHandler">
          <desktop9:FileExplorerClassicContextMenuHandler>
            <desktop9:ExtensionHandler Type="Directory" Clsid="11111111-2222-3333-4444-555555555555" />
          </desktop9:FileExplorerClassicContextMenuHandler>
        </desktop9:Extension>
        <com:Extension Category="windows.comServer">
          <com:ComServer>
            <com:SurrogateServer DisplayName="Pen Shell">
              <com:Class Id="CA6CC9F1-867A-481E-951E-A28C5E4F01EA" Path="Pen\Menu.dll" ThreadingModel="STA" />
            </com:SurrogateServer>
          </com:ComServer>
        </com:Extension>
      </Extensions>
    </Application>
  </Applications>
</Package>"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_names_the_app_its_menu_entries_and_its_startup_programs() {
        let found = read(SAMPLE.as_bytes());
        assert_eq!(
            (found.name.as_str(), found.maker.as_str()),
            ("Pen & Paper", "Example Ltd.")
        );
        let verbs: Vec<_> = found
            .verbs
            .iter()
            .map(|verb| (verb.class.as_str(), verb.kind.as_str()))
            .collect();
        assert_eq!(found.verbs[0].id, "Edit");
        assert_eq!(
            verbs,
            [
                ("{CA6CC9F1-867A-481E-951E-A28C5E4F01EA}", "*"),
                (
                    "{9F156763-7844-4DC4-B2B1-901F640F5155}",
                    r"Directory\Background"
                ),
                ("{11111111-2222-3333-4444-555555555555}", "Directory"),
            ]
        );
        assert_eq!(
            found.tasks,
            [Task {
                id: "PenTray".into(),
                name: "Pen > Tray".into(),
                file: r"Pen\Tray.exe".into(),
            }]
        );
        assert_eq!(
            found.classes,
            [(verbs[0].0.to_owned(), r"Pen\Menu.dll".to_owned())]
        );
        // Windows also takes a manifest in UTF-16.
        let wide = SAMPLE.encode_utf16().flat_map(u16::to_le_bytes);
        let wide: Vec<u8> = [0xFF, 0xFE].into_iter().chain(wide).collect();
        assert_eq!(read(&wide), found);
        // One that was cut off never leads to a crash.
        for end in 0..SAMPLE.len() {
            let _ = read(&SAMPLE.as_bytes()[..end]);
        }
    }

    #[test]
    fn a_class_is_written_like_in_the_registry() {
        let right = "{9F156763-7844-4DC4-B2B1-901F640F5155}";
        for id in [right, "9f156763-7844-4dc4-b2b1-901f640f5155"] {
            assert_eq!(class(id).as_deref(), Some(right));
        }
        for id in [
            "",
            "{}",
            "9f156763784444dcb2b1901f640f5155",
            "{9F156763-7844-4DC4-B2B1-901F640F515G}",
        ] {
            assert_eq!(class(id), None, "{id}");
        }
    }
}
