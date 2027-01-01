//! Where a shortcut leads. The format is described in [MS-SHLLINK].
use std::ops::Range;

/// The file that a shortcut opens, and what it is given.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Link {
    pub file: String,
    pub args: String,
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn part(&self, range: Range<usize>) -> Option<&'a [u8]> {
        self.bytes.get(range)
    }

    fn short(&self, at: usize) -> Option<usize> {
        let bytes = self.part(at..at.checked_add(2)?)?;
        Some(u16::from_le_bytes(bytes.try_into().ok()?).into())
    }

    fn long(&self, at: usize) -> Option<usize> {
        let bytes = self.part(at..at.checked_add(4)?)?;
        usize::try_from(u32::from_le_bytes(bytes.try_into().ok()?)).ok()
    }

    /// A text with its length in front.
    fn counted(&mut self, wide: bool) -> Option<String> {
        let count = self.short(self.at)?;
        let start = self.at + 2;
        let end = start + if wide { count * 2 } else { count };
        let bytes = self.part(start..end)?;
        self.at = end;
        Some(if wide { utf16(bytes) } else { plain(bytes) })
    }
}

/// Up to the zero at the end.
fn utf16(bytes: &[u8]) -> String {
    let units = bytes.as_chunks().0.iter().copied().map(u16::from_le_bytes);
    let units = units.take_while(|&unit| unit != 0);
    String::from_utf16_lossy(&units.collect::<Vec<_>>())
}

/// Text from before Unicode. Shortcuts have the other kind as well whenever
/// the two differ.
fn plain(bytes: &[u8]) -> String {
    let text = bytes.split(|&byte| byte == 0).next().unwrap_or_default();
    text.iter().map(|&byte| char::from(byte)).collect()
}

/// Read a shortcut. `None` if it isn't one.
pub(super) fn read(bytes: &[u8]) -> Option<Link> {
    const HEADER: usize = 0x4C;
    const HAS_TARGETS: usize = 1;
    const HAS_INFO: usize = 1 << 1;
    const HAS_NAME: usize = 1 << 2;
    const HAS_RELATIVE: usize = 1 << 3;
    const HAS_FOLDER: usize = 1 << 4;
    const HAS_ARGS: usize = 1 << 5;
    const HAS_ICON: usize = 1 << 6;
    const UNICODE: usize = 1 << 7;
    const VARIABLES: usize = 0xA000_0001;
    let mut reader = Reader { bytes, at: HEADER };
    if reader.long(0)? != HEADER {
        return None;
    }
    let flags = reader.long(20)?;
    if flags & HAS_TARGETS != 0 {
        reader.at += 2 + reader.short(reader.at)?;
    }
    let mut link = Link::default();
    if flags & HAS_INFO != 0 {
        let start = reader.at;
        let size = reader.long(start)?;
        let header = reader.long(start + 4)?;
        let local = reader.long(start + 8)? & 1 != 0;
        let info = reader.part(start..start.checked_add(size)?)?;
        if local {
            // A path in two parts, each up to the zero at its end.
            let text = |offset: usize, wide: bool| {
                let bytes = info.get(reader.long(start + offset)?..)?;
                Some(if wide { utf16(bytes) } else { plain(bytes) })
            };
            let wide = header >= 0x24;
            let (base, rest) = if wide { (28, 32) } else { (16, 24) };
            link.file = text(base, wide)? + &text(rest, wide)?;
        }
        reader.at = start + size;
    }
    for flag in [HAS_NAME, HAS_RELATIVE, HAS_FOLDER, HAS_ARGS, HAS_ICON] {
        if flags & flag != 0 {
            let text = reader.counted(flags & UNICODE != 0)?;
            if flag == HAS_ARGS {
                link.args = text;
            }
        }
    }
    // The same path with the names of variables in it, for another computer.
    while link.file.is_empty()
        && let Some(size) = reader.long(reader.at)
        && size >= 8
    {
        if reader.long(reader.at + 4) == Some(VARIABLES) {
            let start = reader.at + 8 + 260;
            link.file = utf16(reader.part(start..start + 520)?);
        }
        reader.at += size;
    }
    Some(link)
}

/// A shortcut like those that Windows makes.
#[cfg(test)]
pub(super) fn sample(file: &str, args: &str) -> Vec<u8> {
    let long = |value: usize| (value as u32).to_le_bytes();
    let wide = |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let mut bytes = vec![0; 0x4C];
    bytes[..4].copy_from_slice(&long(0x4C));
    let flags = 1 | 1 << 1 | 1 << 2 | 1 << 5 | 1 << 7;
    bytes[20..24].copy_from_slice(&long(flags));
    // A list of targets that isn't needed here.
    bytes.extend([5, 0, 3, 0, 9, 0, 0]);
    let (base, rest) = (wide(&format!("{file}\0")), wide("\0"));
    let mut info = Vec::new();
    for value in [0, 0x24, 1, 0, 0, 0, 0, 0x24, 0x24 + base.len()] {
        info.extend(long(value));
    }
    info.extend(base);
    info.extend(rest);
    let size = info.len();
    info[..4].copy_from_slice(&long(size));
    bytes.extend(info);
    for text in ["A comment", args] {
        bytes.extend((text.encode_utf16().count() as u16).to_le_bytes());
        bytes.extend(wide(text));
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_tells_what_it_opens() {
        let bytes = sample(r"C:\Program Files\Näher\app.exe", "--tray -x");
        let link = read(&bytes).unwrap();
        assert_eq!(link.file, r"C:\Program Files\Näher\app.exe");
        assert_eq!(link.args, "--tray -x");
        // One that was cut off never leads to a crash.
        for end in 0..bytes.len() {
            let _ = read(&bytes[..end]);
        }
        assert_eq!(
            read(b"[InternetShortcut]\r\nURL=https://example.org\r\n"),
            None
        );
    }

    #[test]
    fn a_shortcut_can_have_only_a_path_with_variables() {
        let mut bytes = vec![0; 0x4C];
        bytes[0] = 0x4C;
        bytes[21] = 2; // It has the block with variables.
        let mut block = vec![0; 8 + 260 + 520];
        block[..4].copy_from_slice(&(788u32).to_le_bytes());
        block[4..8].copy_from_slice(&0xA000_0001u32.to_le_bytes());
        let path = r"%windir%\explorer.exe";
        for (index, unit) in path.encode_utf16().enumerate() {
            block[268 + index * 2..270 + index * 2].copy_from_slice(&unit.to_le_bytes());
        }
        // Something else can come before it.
        bytes.extend([12, 0, 0, 0, 5, 0, 0, 0xA0, 1, 2, 3, 4]);
        bytes.extend(block);
        bytes.extend([0; 4]);
        assert_eq!(read(&bytes).unwrap().file, path);
    }
}
