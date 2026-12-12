// SPDX-License-Identifier: GPL-3.0-only
//! Directory policy shared by the native Setup checks and their unit tests.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    WindowsRoot,
    Ancestor,
    Program,
    // A Data folder from 0.14.6 to 0.14.8 lets every signed-in account add a
    // folder. Setup accepts it only to replace that right with LockedData.
    Data,
    LockedData,
}

impl Role {
    fn unsafe_rights(self) -> u32 {
        // DELETE_CHILD, WRITE_DAC, WRITE_OWNER, GENERIC_ALL. Windows permits
        // some additional rights on the non-replaceable system drive root.
        let mut mask = 0x100c_0040;
        if self != Self::WindowsRoot {
            // DELETE, WRITE_ATTRIBUTES, WRITE_EA and GENERIC_WRITE.
            mask |= 0x4001_0110;
        }
        if self == Self::Program {
            // Only administrators may add files and folders here.
            mask |= 0x6;
        }
        mask
    }
}

// NT-authority SIDs have a six-byte big-endian authority followed by
// little-endian subauthorities. Compare the complete SID, never a prefix.
fn nt_sid(sid: &[u8], parts: &[u32]) -> bool {
    sid.len() == 8 + 4 * parts.len()
        && sid[..8] == [1, parts.len() as u8, 0, 0, 0, 0, 0, 5]
        && sid[8..]
            .chunks_exact(4)
            .zip(parts)
            .all(|(s, n)| s == n.to_le_bytes())
}

pub fn trusted(sid: &[u8]) -> bool {
    nt_sid(sid, &[18]) // Local System
        || nt_sid(sid, &[32, 544]) // Administrators
        || nt_sid(sid, &[80, 956008885, 3418522649, 1831038044, 1853292631, 2271478464]) // TrustedInstaller
}

pub fn permitted(mut entries: &[u8], count: u16, role: Role, protected: bool) -> bool {
    let data = matches!(role, Role::Data | Role::LockedData);
    // The protected Data ACL has exactly three explicit ACEs, in any order.
    if data && (!protected || count != 3) {
        return false;
    }
    let mut data_rules = 0u8;
    for _ in 0..count {
        if entries.len() < 4 {
            return false;
        }
        let len = usize::from(u16::from_le_bytes([entries[2], entries[3]]));
        if !(4..=entries.len()).contains(&len) {
            return false;
        }
        let (entry, rest) = entries.split_at(len);
        entries = rest;
        let (kind, flags) = (entry[0], entry[1]);
        if !data && (kind == 1 || flags & 0x08 != 0) {
            continue; // ACCESS_DENIED_ACE or INHERIT_ONLY_ACE
        }
        // Fail closed on an unrecognised grant. An ACCESS_ALLOWED_ACE
        // contains its header, a DWORD access mask and a complete SID.
        if kind != 0 || entry.len() < 16 || entry.len() != 16 + usize::from(entry[9]) * 4 {
            return false;
        }
        let mask = u32::from_le_bytes(entry[4..8].try_into().unwrap());
        let sid = &entry[8..];
        if data {
            data_rules |= match (flags, mask) {
                (3, 0x1f01ff) if nt_sid(sid, &[18]) => 1,
                (3, 0x1f01ff) if nt_sid(sid, &[32, 544]) => 2,
                // Authenticated Users, this folder only: list and traverse.
                (0, 0x1200a9) if nt_sid(sid, &[11]) => 4,
                // The same entry before 0.14.9, which also allowed adding a folder.
                (0, 0x1200ad) if role == Role::Data && nt_sid(sid, &[11]) => 4,
                _ => return false,
            };
        } else if !trusted(sid) && mask & role.unsafe_rights() != 0 {
            return false;
        }
    }
    !data || data_rules == 7
}

pub fn fixed_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    if bytes.len() < 4 || !bytes[0].is_ascii_alphabetic() || &bytes[1..3] != b":\\" {
        return false;
    }
    // Do not let Windows normalise a component to a device or a different
    // directory after it has passed the checks.
    path[3..].split('\\').all(|part| {
        let stem = part
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        !part.is_empty()
            && !part.ends_with([' ', '.'])
            && !part.contains([':', '/', '*', '?', '"', '<', '>', '|'])
            && !part.chars().any(char::is_control)
            && !matches!(
                stem.as_str(),
                "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
            )
            && !stem
                .strip_prefix("COM")
                .or_else(|| stem.strip_prefix("LPT"))
                .is_some_and(|suffix| {
                    matches!(
                        suffix,
                        "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allow(flags: u8, mask: u32, parts: &[u32]) -> Vec<u8> {
        let mut ace = vec![0, flags, (16 + 4 * parts.len()) as u8, 0];
        ace.extend(mask.to_le_bytes());
        ace.extend([1, parts.len() as u8, 0, 0, 0, 0, 0, 5]);
        for part in parts {
            ace.extend(part.to_le_bytes());
        }
        ace
    }

    #[test]
    fn drive_root_and_parent_permissions_differ_from_program_permissions() {
        for (mask, expected) in [
            (0x1200a9, [true, true, true]),
            (2, [true, true, false]),
            (4, [true, true, false]),
            (0x100, [true, false, false]),
            (0x10, [true, false, false]),
            (0x10000, [true, false, false]),
            (0x40, [false, false, false]),
            (0x40000, [false, false, false]),
            (0x80000, [false, false, false]),
            (0x10000000, [false, false, false]),
            (0x40000000, [true, false, false]),
        ] {
            let actual = [Role::WindowsRoot, Role::Ancestor, Role::Program]
                .map(|role| permitted(&allow(0, mask, &[32, 545]), 1, role, false));
            assert_eq!(actual, expected, "mask {mask:x}");
        }
    }

    #[test]
    fn data_requires_exact_protected_permissions() {
        let admin = allow(3, 0x1f01ff, &[32, 544]);
        let system = allow(3, 0x1f01ff, &[18]);
        let users = allow(0, 0x1200ad, &[11]);
        let data = [&users[..], &system, &admin].concat();
        assert!(permitted(&data, 3, Role::Data, true));
        // Locked Data no longer lets signed-in accounts add a folder.
        assert!(!permitted(&data, 3, Role::LockedData, true));
        let locked = [&allow(0, 0x1200a9, &[11])[..], &system, &admin].concat();
        assert!(permitted(&locked, 3, Role::LockedData, true));
        assert!(permitted(&locked, 3, Role::Data, true));
        assert!(!permitted(&locked, 3, Role::LockedData, false));
        assert!(!permitted(&data, 3, Role::Data, false));
        assert!(!permitted(&data[..data.len() - 1], 3, Role::Data, true));
        assert!(!permitted(
            &[&users[..], &users, &system].concat(),
            3,
            Role::Data,
            true
        ));
        let mut inherited = data;
        inherited[1] = 3;
        assert!(!permitted(&inherited, 3, Role::Data, true));
    }

    #[test]
    fn program_permissions_do_not_trust_unknown_grants() {
        let mut ace = allow(0, 0x1f01ff, &[32, 545]);
        assert!(!permitted(&ace, 1, Role::Program, false));
        ace[1] = 8;
        assert!(permitted(&ace, 1, Role::Program, false));
        ace[1] = 0;
        ace[0] = 1;
        assert!(permitted(&ace, 1, Role::Program, false));
        ace[0] = 5;
        assert!(!permitted(&ace, 1, Role::Program, false));
        assert!(permitted(
            &allow(0, 0x1f01ff, &[32, 544]),
            1,
            Role::Program,
            false
        ));
    }

    #[test]
    fn destination_is_a_specific_plain_local_path() {
        assert!(fixed_path(r"C:\Program Files\SpaceClarity"));
        assert!(fixed_path(r"d:\程序\Clarté"));
        for invalid in [
            r"C:\",
            "SpaceClarity",
            r"C:App",
            r"\\share\p",
            r"\\?\C:\App",
            r"C:\Data\..\App",
            r"D:\App. \a",
            r"C:\NUL.txt",
            r"C:\LPT³",
            r"C:\App:extra",
        ] {
            assert!(!fixed_path(invalid), "{invalid}");
        }
    }
}
