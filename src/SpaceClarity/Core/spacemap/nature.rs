//! What the attributes of a file or folder say about it. Windows gives them
//! for every entry of a folder, and NTFS keeps them in the drive's own table.
use super::Gap;

pub(super) const DIRECTORY: u32 = 0x10;
pub(super) const DEVICE: u32 = 0x40;
/// The entry has a tag that says what is special about it.
pub(super) const REPARSE_POINT: u32 = 0x400;
pub(super) const OFFLINE: u32 = 0x1000;
pub(super) const RECALL_ON_OPEN: u32 = 0x4_0000;
pub(super) const UNPINNED: u32 = 0x10_0000;
pub(super) const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;

/// Tags with this bit lead to something that has a name of its own, such as
/// junctions, mount points and symbolic links.
const SURROGATE: u32 = 0x2000_0000;
pub(super) const APP_LINK: u32 = 0x8000_001B;
/// Cloud Files has one tag for each kind of provider.
pub(super) const CLOUD: u32 = 0x9000_001A;
pub(super) const CLOUD_MASK: u32 = 0xF000;
/// Tags of older and other providers.
pub(super) const PLACEHOLDER: u32 = 0x8000_0015;
pub(super) const STORAGE_SYNC: u32 = 0x8000_001E;
pub(super) const ONEDRIVE: u32 = 0x8000_0021;
/// Windows' own compression. It unpacks what programs read, and doesn't show
/// them the tag.
pub(super) const PACKED: u32 = 0x8000_0017;

/// How an entry is counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Nature {
    File,
    /// A file whose size is known, but that must never be opened.
    Metadata,
    Folder,
    /// Its target is counted where it is.
    Link,
    Gap(Gap),
}

/// The contents aren't on this computer.
pub(super) fn placeholder(attributes: u32) -> bool {
    attributes & (OFFLINE | RECALL_ON_DATA_ACCESS | RECALL_ON_OPEN) != 0
}

// Only standard Cloud Files tags without offline/recall flags may be
// enumerated. A pin request alone does not establish local availability.
pub(super) fn local_cloud(attributes: u32, tag: u32) -> bool {
    attributes & (DIRECTORY | REPARSE_POINT) == DIRECTORY | REPARSE_POINT
        && attributes & (DEVICE | UNPINNED) == 0
        && !placeholder(attributes)
        && tag & !CLOUD_MASK == CLOUD
}

/// The tag is only looked at when the attributes say that there is one.
pub(super) fn nature(attributes: u32, tag: u32) -> Nature {
    if attributes & DEVICE != 0 {
        return Nature::Gap(Gap::Device);
    }
    let special = attributes & REPARSE_POINT != 0;
    let tag = if special { tag } else { 0 };
    if tag & SURROGATE != 0 || tag == APP_LINK {
        return Nature::Link;
    }
    if attributes & DIRECTORY == 0 {
        return if special || placeholder(attributes) {
            Nature::Metadata
        } else {
            Nature::File
        };
    }
    if local_cloud(attributes, tag) {
        return Nature::Folder;
    }
    if placeholder(attributes)
        || tag & !CLOUD_MASK == CLOUD
        || matches!(tag, PLACEHOLDER | ONEDRIVE | STORAGE_SYNC)
    {
        return Nature::Gap(Gap::Cloud);
    }
    if special {
        return Nature::Gap(Gap::Other);
    }
    Nature::Folder
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_are_told_apart_by_attributes_and_tags() {
        const SYMLINK: u32 = 0xA000_000C;
        const JUNCTION: u32 = 0xA000_0003;
        const ONE_CLOUD: u32 = 0x9000_601A;
        for tag in [SYMLINK, JUNCTION, APP_LINK] {
            for kind in [0, DIRECTORY] {
                assert_eq!(nature(kind | REPARSE_POINT, tag), Nature::Link);
                // Without the attribute the number means something else.
                let plain = if kind == 0 {
                    Nature::File
                } else {
                    Nature::Folder
                };
                assert_eq!(nature(kind, tag), plain);
            }
        }
        for (attributes, tag) in [
            (REPARSE_POINT, ONE_CLOUD),
            (REPARSE_POINT, PACKED),
            (OFFLINE, 0),
            (RECALL_ON_OPEN, 0),
            (RECALL_ON_DATA_ACCESS, 0),
        ] {
            assert_eq!(nature(attributes, tag), Nature::Metadata);
        }
        let cloud = DIRECTORY | REPARSE_POINT;
        assert_eq!(nature(cloud, ONE_CLOUD), Nature::Folder);
        for flag in [RECALL_ON_OPEN, RECALL_ON_DATA_ACCESS, OFFLINE, UNPINNED] {
            assert_eq!(nature(cloud | flag, ONE_CLOUD), Nature::Gap(Gap::Cloud));
        }
        assert_eq!(nature(cloud, ONEDRIVE), Nature::Gap(Gap::Cloud));
        assert_eq!(nature(cloud, 0), Nature::Gap(Gap::Other));
        assert_eq!(nature(DEVICE, 0), Nature::Gap(Gap::Device));
        assert_eq!(nature(DEVICE | DIRECTORY, 0), Nature::Gap(Gap::Device));
    }
}
