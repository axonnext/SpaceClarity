// SPDX-License-Identifier: GPL-3.0-only
//! Directory and file policy shared by the native Setup checks and their unit tests.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    WindowsRoot,
    Ancestor,
    /// The installation folder or Languages while it is removed. Only
    /// trusted accounts may change the folder itself.
    Removal,
    /// The installation folder or Languages. Only trusted accounts may change
    /// it or what it passes on to new files and folders. Standard users can
    /// open it and read and run the files it passes this on to.
    Program,
    /// A file Setup installs. Only trusted accounts may change it, and
    /// standard users can read and run it.
    Installed,
    /// Any other file or folder kept in the installation, such as an extra
    /// dictionary. Only trusted accounts may change it or what it passes on.
    Kept,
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
        if matches!(
            self,
            Self::Removal | Self::Program | Self::Installed | Self::Kept
        ) {
            // Only administrators may add files and folders here, or write
            // to and append to a file.
            mask |= 0x6;
        }
        mask
    }

    /// Whether entries that apply only to new files and folders count too.
    /// An ancestor passes these on only to folders that also inherit them,
    /// and each of those is checked in its own right.
    fn checks_inheritance(self) -> bool {
        matches!(self, Self::Program | Self::Installed | Self::Kept)
    }

    /// `Some(true)` for a folder whose new files standard users must also
    /// be able to read and run, `Some(false)` for a file they must be able
    /// to read and run, otherwise `None`.
    pub fn usable(self) -> Option<bool> {
        match self {
            Self::Program => Some(true),
            Self::Installed => Some(false),
            _ => None,
        }
    }
}

/// FILE_GENERIC_READ and FILE_GENERIC_EXECUTE: list or read, traverse or
/// run, and read attributes, extended attributes and permissions.
const READ_RUN: u32 = 0x1200a9;

// Compare the complete SID, never a prefix. The six-byte identifier
// authority is big-endian, and the subauthorities are little-endian.
fn sid_is(sid: &[u8], authority: u8, parts: &[u32]) -> bool {
    sid.len() == 8 + 4 * parts.len()
        && sid[..8] == [1, parts.len() as u8, 0, 0, 0, 0, 0, authority]
        && sid[8..]
            .chunks_exact(4)
            .zip(parts)
            .all(|(s, n)| s == n.to_le_bytes())
}

fn nt_sid(sid: &[u8], parts: &[u32]) -> bool {
    sid_is(sid, 5, parts)
}

pub fn trusted(sid: &[u8]) -> bool {
    nt_sid(sid, &[18]) // Local System
        || nt_sid(sid, &[32, 544]) // Administrators
        || nt_sid(sid, &[80, 956008885, 3418522649, 1831038044, 1853292631, 2271478464]) // TrustedInstaller
}

// CREATOR OWNER never matches an account itself. A new file or folder gets
// it as an entry for its owner, the account that created it, and only a
// trusted account can create anything where these rules apply.
fn creator_owner(sid: &[u8]) -> bool {
    sid_is(sid, 3, &[0])
}

// Every standard account has these groups: Everyone, Authenticated Users
// and Users.
fn every_user(sid: &[u8]) -> bool {
    sid_is(sid, 1, &[0]) || nt_sid(sid, &[11]) || nt_sid(sid, &[32, 545])
}

// A deny for one of these also applies to a signed-in standard user:
// Interactive and Local, as well as the groups above.
fn denies_users(sid: &[u8]) -> bool {
    every_user(sid) || nt_sid(sid, &[4]) || sid_is(sid, 2, &[0])
}

/// Map the generic rights in an entry to the file rights they stand for,
/// keeping the generic bits as well.
fn rights(mask: u32) -> u32 {
    let mut out = mask;
    for (generic, specific) in [
        (0x8000_0000, 0x0012_0089), // GENERIC_READ
        (0x4000_0000, 0x0012_0116), // GENERIC_WRITE
        (0x2000_0000, 0x0012_00a0), // GENERIC_EXECUTE
        (0x1000_0000, 0x001f_01ff), // GENERIC_ALL
    ] {
        if mask & generic != 0 {
            out |= specific;
        }
    }
    out
}

/// Split the next entry off the list: its type, flags and complete bytes.
fn next_entry<'a>(entries: &mut &'a [u8]) -> Option<(u8, u8, &'a [u8])> {
    if entries.len() < 4 {
        return None;
    }
    let len = usize::from(u16::from_le_bytes([entries[2], entries[3]]));
    if !(4..=entries.len()).contains(&len) {
        return None;
    }
    let (entry, rest) = entries.split_at(len);
    *entries = rest;
    Some((entry[0], entry[1], entry))
}

/// An ACCESS_ALLOWED_ACE or ACCESS_DENIED_ACE contains its header, a DWORD
/// access mask and a complete SID.
fn mask_and_sid(entry: &[u8]) -> Option<(u32, &[u8])> {
    if entry.len() < 16 || entry.len() != 16 + usize::from(entry[9]) * 4 {
        return None;
    }
    Some((
        u32::from_le_bytes(entry[4..8].try_into().ok()?),
        &entry[8..],
    ))
}

// Entry flags: OBJECT_INHERIT, CONTAINER_INHERIT and INHERIT_ONLY.
const PASSED_ON: u8 = 0x03;
const INHERIT_ONLY: u8 = 0x08;

pub fn permitted(mut entries: &[u8], count: u16, role: Role, protected: bool) -> bool {
    // Setup protects each installed file from a later change to its parent.
    if role == Role::Installed && !protected {
        return false;
    }
    let data = matches!(role, Role::Data | Role::LockedData);
    // The protected Data ACL has exactly three explicit ACEs, in any order.
    if data && (!protected || count != 3) {
        return false;
    }
    let mut data_rules = 0u8;
    for _ in 0..count {
        let Some((kind, flags, entry)) = next_entry(&mut entries) else {
            return false;
        };
        if !data {
            // A deny only removes rights. An entry that applies only to new
            // files and folders counts where the role checks inheritance,
            // unless it is passed on to nothing at all.
            let itself = flags & INHERIT_ONLY == 0;
            let passed_on = role.checks_inheritance() && flags & PASSED_ON != 0;
            if kind == 1 || !(itself || passed_on) {
                continue;
            }
        }
        // Fail closed on an unrecognised grant.
        let Some((mask, sid)) = (kind == 0).then(|| mask_and_sid(entry)).flatten() else {
            return false;
        };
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
        } else if !trusted(sid) && !creator_owner(sid) && rights(mask) & role.unsafe_rights() != 0 {
            return false;
        }
    }
    !data || data_rules == 7
}

/// Standard users can read and run the object through Everyone,
/// Authenticated Users or Users and, for a folder, also the new files it
/// passes this on to. A deny that takes any of this from them fails.
pub fn usable(mut entries: &[u8], count: u16, folder: bool) -> bool {
    let (mut itself, mut files) = (0u32, 0u32);
    for _ in 0..count {
        let Some((kind, flags, entry)) = next_entry(&mut entries) else {
            return false;
        };
        let applies = flags & INHERIT_ONLY == 0;
        let new_files = folder && flags & 0x01 != 0;
        if !(applies || new_files) {
            continue;
        }
        if kind > 1 {
            return false;
        }
        let Some((mask, sid)) = mask_and_sid(entry) else {
            return false;
        };
        let granted = rights(mask);
        if kind == 1 {
            if denies_users(sid) && granted & READ_RUN != 0 {
                return false;
            }
        } else if every_user(sid) {
            if applies {
                itself |= granted;
            }
            if new_files {
                files |= granted;
            }
        }
    }
    itself & READ_RUN == READ_RUN && (!folder || files & READ_RUN == READ_RUN)
}

/// Whether an OWNER RIGHTS entry applies to the object itself. Windows
/// then gives its owner only what such entries grant, instead of the
/// implicit right to change its permissions.
pub fn owner_limited(mut entries: &[u8], count: u16) -> bool {
    for _ in 0..count {
        let Some((kind, flags, entry)) = next_entry(&mut entries) else {
            return false;
        };
        if kind == 0
            && flags & INHERIT_ONLY == 0
            && mask_and_sid(entry).is_some_and(|(_, sid)| sid_is(sid, 3, &[4]))
        {
            return true;
        }
    }
    false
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

    fn ace(kind: u8, flags: u8, mask: u32, authority: u8, parts: &[u32]) -> Vec<u8> {
        let mut ace = vec![kind, flags, (16 + 4 * parts.len()) as u8, 0];
        ace.extend(mask.to_le_bytes());
        ace.extend([1, parts.len() as u8, 0, 0, 0, 0, 0, authority]);
        for part in parts {
            ace.extend(part.to_le_bytes());
        }
        ace
    }

    fn allow(flags: u8, mask: u32, parts: &[u32]) -> Vec<u8> {
        ace(0, flags, mask, 5, parts)
    }

    fn list(entries: &[Vec<u8>]) -> (Vec<u8>, u16) {
        (entries.concat(), entries.len() as u16)
    }

    // The ACL Setup gives a new program folder.
    fn program() -> Vec<Vec<u8>> {
        vec![
            allow(3, 0x1f01ff, &[18]),
            allow(3, 0x1f01ff, &[32, 544]),
            allow(3, 0x1200a9, &[32, 545]),
            ace(0, 3, 0x20000, 3, &[4]),
        ]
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
    fn installed_files_cannot_rely_on_inherited_permissions() {
        let (acl, count) = list(&[
            allow(0, 0x1f01ff, &[18]),
            allow(0, 0x1f01ff, &[32, 544]),
            allow(0, 0x1200a9, &[32, 545]),
            ace(0, 0, 0x20000, 3, &[4]),
        ]);
        assert!(permitted(&acl, count, Role::Installed, true));
        assert!(!permitted(&acl, count, Role::Installed, false));
        assert!(permitted(&acl, count, Role::Kept, false));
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
        // Inherit-only, but passed on to nothing.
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
    fn program_folders_check_what_new_files_and_folders_inherit() {
        let (base, count) = list(&program());
        for role in [Role::Program, Role::Removal, Role::Kept] {
            assert!(permitted(&base, count, role, true), "{role:?}");
        }
        // Users and Authenticated Users may change only new files or folders.
        for grant in [
            allow(0x0b, 0x1301bf, &[32, 545]),
            allow(0x09, 0x4000_0000, &[11]),
            allow(0x0a, 0x10000, &[11]),
            // CREATOR GROUP is the creator's primary group, not the creator.
            ace(0, 0x0b, 0x1000_0000, 3, &[1]),
        ] {
            let (entries, count) = list(&[program(), vec![grant]].concat());
            assert!(!permitted(&entries, count, Role::Program, true));
            assert!(!permitted(&entries, count, Role::Kept, true));
            // The folder itself stays protected during removal, and an
            // ancestor passes this on only to folders checked in their own right.
            assert!(permitted(&entries, count, Role::Removal, true));
            assert!(permitted(&entries, count, Role::Ancestor, false));
        }
        // CREATOR OWNER resolves to the trusted account that creates a file.
        let (entries, count) =
            list(&[program(), vec![ace(0, 0x0b, 0x1000_0000, 3, &[0])]].concat());
        assert!(permitted(&entries, count, Role::Program, true));
        // Generic rights are checked as the file rights they stand for.
        assert!(permitted(
            &allow(0x0b, 0xa000_0000, &[32, 545]),
            1,
            Role::Program,
            true
        ));
        assert!(!permitted(
            &allow(0x0b, 0x4000_0000, &[32, 545]),
            1,
            Role::Installed,
            true
        ));
    }

    #[test]
    fn standard_users_must_read_and_run_installed_files() {
        let (base, count) = list(&program());
        assert!(usable(&base, count, true));
        assert!(usable(&base, count, false));
        // Administrators only.
        let (admins, count) = list(&program()[..2]);
        assert!(permitted(&admins, count, Role::Program, true));
        assert!(!usable(&admins, count, true));
        assert!(!usable(&admins, count, false));
        // The folder itself, but not its new files.
        let (own, count) = list(
            &[
                program()[..2].to_vec(),
                vec![allow(0, 0x1200a9, &[32, 545])],
            ]
            .concat(),
        );
        assert!(!usable(&own, count, true));
        assert!(usable(&own, count, false));
        // Program Files keeps generic rights for new files in an inherit-only entry.
        let (inherited, count) = list(
            &[
                program()[..2].to_vec(),
                vec![
                    allow(0x10, 0x1200a9, &[32, 545]),
                    allow(0x1b, 0xa000_0000, &[32, 545]),
                ],
            ]
            .concat(),
        );
        assert!(usable(&inherited, count, true));
        for (authority, parts) in [(1, &[0][..]), (5, &[11][..])] {
            let (broad, count) = list(
                &[
                    program()[..2].to_vec(),
                    vec![ace(0, 3, 0x1200a9, authority, parts)],
                ]
                .concat(),
            );
            assert!(usable(&broad, count, true), "{parts:?}");
        }
        // Read without run is not enough.
        let (read, count) = list(
            &[
                program()[..2].to_vec(),
                vec![allow(3, 0x120089, &[32, 545])],
            ]
            .concat(),
        );
        assert!(!usable(&read, count, true));
        // A deny for every signed-in user takes it away. One for a single account does not.
        for (authority, parts, expected) in [
            (1, &[0][..], false),
            (5, &[4][..], false),
            (2, &[0][..], false),
            (5, &[21, 1, 2, 3, 1001][..], true),
        ] {
            let deny = ace(1, 0, 0x20, authority, parts);
            let (entries, count) = list(&[vec![deny], program()].concat());
            assert_eq!(usable(&entries, count, true), expected, "{parts:?}");
            assert!(permitted(&entries, count, Role::Program, true));
        }
        // An unrecognised entry type fails closed.
        let (strange, count) =
            list(&[program(), vec![ace(9, 0, 0x1200a9, 5, &[32, 545])]].concat());
        assert!(!usable(&strange, count, true));
    }

    #[test]
    fn only_owner_rights_on_the_object_itself_limit_its_owner() {
        let (base, count) = list(&program());
        assert!(owner_limited(&base, count));
        let (admins, count) = list(&program()[..3]);
        assert!(!owner_limited(&admins, count));
        let (passed_on, count) = list(
            &[
                program()[..3].to_vec(),
                vec![ace(0, 0x0b, 0x20000, 3, &[4])],
            ]
            .concat(),
        );
        assert!(!owner_limited(&passed_on, count));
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
