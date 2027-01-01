use super::*;
use crate::Core::catalog::catalogue_fixtures::{catalogue, fixture};

/// A list as Git writes it, with these names.
fn index(version: u32, checksum: usize, names: &[&str], end: &[u8]) -> Vec<u8> {
    let mut out = b"DIRC".to_vec();
    out.extend(version.to_be_bytes());
    out.extend((names.len() as u32).to_be_bytes());
    let mut before = "";
    for name in names {
        let start = out.len();
        out.extend(vec![7; 40 + checksum]);
        let more = version == 3;
        out.extend([if more { 0x40 } else { 0 }, name.len() as u8]);
        out.extend(more.then_some([0; 2]).into_iter().flatten());
        if version == 4 {
            let same = name.bytes().zip(before.bytes());
            let same = same.take_while(|(a, b)| a == b).count();
            out.push(u8::try_from(before.len() - same).unwrap());
            out.extend(&name.as_bytes()[same..]);
            out.push(0);
            before = name;
        } else {
            out.extend(name.as_bytes());
            let used = out.len() - start;
            out.resize(start + (used + 1).next_multiple_of(8), 0);
        }
    }
    out.extend(end);
    out.extend(vec![0xc3; checksum]);
    out
}

fn names(data: &[u8], checksum: usize) -> io::Result<Vec<String>> {
    let mut out = Vec::new();
    let stop = AtomicBool::new(false);
    read_list(&mut data.take(data.len() as u64), checksum, &stop, |name| {
        out.push(String::from_utf8(name.to_vec()).unwrap());
    })?;
    Ok(out)
}

fn put(path: &Path, data: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

/// A repository in this folder with these files in its list.
fn repository_with(folder: &Path, names: &[&str]) {
    put(&folder.join(".git/HEAD"), b"ref: refs/heads/main\n");
    put(&folder.join(".git/config"), b"[core]\n\tbare = false\n");
    put(&folder.join(".git/index"), &index(2, 20, names, b""));
}

fn rows(loc: &Locations) -> Vec<String> {
    let stop = AtomicBool::new(false);
    let mut c = catalogue(loc, &stop);
    assert!(c.project_build_files(&[], &LeftOut::default()));
    let root = loc.profile.as_ref().unwrap().join("Projects");
    let mut rows: Vec<_> = c
        .rules
        .iter()
        .map(|rule| {
            let path = rule.path.strip_prefix(&root).unwrap();
            path.to_str().unwrap().replace('\\', "/")
        })
        .collect();
    rows.sort();
    rows
}

#[test]
fn every_version_of_the_list_is_read_and_a_damaged_one_never_counts_as_empty() {
    let all = [
        ".gitignore",
        "src/main.php",
        "vendor/autoload.php",
        "vendor/composer/installed.json",
        "vendor/größe.php",
    ];
    for checksum in [20, 32] {
        for version in 2..=4 {
            let more = b"TREE\0\0\0\x03abcEOIE\0\0\0\x01xsdir\0\0\0\0";
            let mut data = index(version, checksum, &all, more);
            assert_eq!(names(&data, checksum).unwrap(), all, "{version}");
            // The other length of checksum doesn't fit.
            assert!(names(&data, 52 - checksum).is_err());
            assert!(names(&data[..data.len() - 1], checksum).is_err());
            data.truncate(data.len() / 2);
            assert!(names(&data, checksum).is_err());
            assert!(
                names(&index(version, checksum, &[], b""), checksum)
                    .unwrap()
                    .is_empty()
            );
            // More names are in another file, or something unknown is there.
            for more in [b"link\0\0\0\x01x", b"abcd\0\0\0\x01x"] {
                assert!(names(&index(version, checksum, &all, more), checksum).is_err());
            }
        }
    }
    for data in [
        &b""[..],
        b"DIRC\0\0\0\x05\0\0\0\0",
        b"DIRC\0\0\0\x02\xff\xff\xff\xff",
        b"PACK\0\0\0\x02\0\0\0\0",
    ] {
        assert!(names(data, 20).is_err());
    }
}

#[test]
fn a_long_shared_start_takes_two_bytes() {
    assert_eq!(shorter(&mut &[0x05][..]).unwrap(), 5);
    assert_eq!(shorter(&mut &[0x80, 0x00][..]).unwrap(), 128);
    assert_eq!(shorter(&mut &[0xff, 0x7f][..]).unwrap(), 16_511);
    assert!(shorter(&mut &[0xff; 20][..]).is_err());
}

#[test]
fn what_git_keeps_versions_of_is_never_offered() {
    let (_guard, loc) = fixture();
    let root = loc.profile.as_ref().unwrap().join("Projects");
    for name in ["Plain", "Kept", "Mixed", "New", "Broken"] {
        for file in [
            "composer.json",
            "composer.lock",
            "vendor/autoload.php",
            "configure.ac",
            "autom4te.cache/requests",
        ] {
            put(&root.join(name).join(file), b"fixture");
        }
    }
    let both = |name: &str| [format!("{name}/autom4te.cache"), format!("{name}/vendor")];
    let all = ["Broken", "Kept", "Mixed", "New", "Plain"].map(both);
    assert_eq!(rows(&loc), all.as_flattened());
    // Its own files are in the list, but nothing from these folders.
    repository_with(&root.join("Plain"), &["composer.json", "vendor.txt"]);
    repository_with(
        &root.join("Kept"),
        &["Autom4te.cache/requests", "vendor/autoload.php"],
    );
    repository_with(&root.join("Mixed"), &["src/a.php", "VENDOR/acme/b.php"]);
    // Nothing was added to it yet.
    repository_with(&root.join("New"), &[]);
    fs::remove_file(root.join("New/.git/index")).unwrap();
    repository_with(&root.join("Broken"), &["composer.json"]);
    fs::write(root.join("Broken/.git/index"), b"DIRC").unwrap();
    let expected = [
        "Mixed/autom4te.cache",
        "New/autom4te.cache",
        "New/vendor",
        "Plain/autom4te.cache",
        "Plain/vendor",
    ];
    assert_eq!(rows(&loc), expected);
    // Git doesn't take it for a repository without this file either.
    fs::remove_file(root.join("Broken/.git/HEAD")).unwrap();
    assert_eq!(rows(&loc)[..2], both("Broken"));
    // A repository around all of them only counts where there is no other.
    repository_with(&root, &["Broken/vendor/x.php", "New/vendor/x.php"]);
    assert_eq!(rows(&loc)[0], "Broken/autom4te.cache");
    assert_eq!(rows(&loc)[1..], expected);
    // Only some folders of it are on this PC.
    repository_with(&root, &["Broken/"]);
    assert_eq!(rows(&loc), expected);
}

#[test]
fn a_submodule_and_an_extra_work_tree_have_their_own_list() {
    let (_guard, loc) = fixture();
    let root = loc.profile.as_ref().unwrap().join("Projects");
    for name in ["App", "App/lib", "Tree"] {
        for file in [
            "composer.json",
            "composer.lock",
            "vendor/acme/tool/index.php",
        ] {
            put(&root.join(name).join(file), b"fixture");
        }
    }
    repository_with(&root.join("App"), &["composer.json", "lib"]);
    assert_eq!(rows(&loc), ["App/lib/vendor", "App/vendor", "Tree/vendor"]);
    let module = root.join("App/.git/modules/lib");
    put(&module.join("config"), b"[core]\n");
    let list = index(4, 20, &["vendor/acme/tool"], b"");
    put(&module.join("index"), &list);
    put(
        &root.join("App/lib/.git"),
        b"gitdir: ../.git/modules/lib\r\n",
    );
    assert_eq!(rows(&loc), ["App/vendor", "Tree/vendor"]);
    // The settings of a work tree are with those of its repository.
    let tree = root.join("App/.git/worktrees/tree");
    let place = format!("gitdir: {}\n", tree.display());
    put(&root.join("Tree/.git"), place.as_bytes());
    assert_eq!(rows(&loc), ["App/vendor"], "that place doesn't exist");
    let long = index(2, 32, &["composer.json", "vendor/acme/tool/index.php"], b"");
    put(&tree.join("index"), &long);
    put(&tree.join("commondir"), b"../..\n");
    let settings = b"[extensions]\n\tobjectFormat = sha256\n";
    put(&root.join("App/.git/config"), settings);
    let own = index(2, 32, &["composer.json"], b"");
    put(&root.join("App/.git/index"), &own);
    assert_eq!(rows(&loc), ["App/vendor"]);
    let other = index(2, 32, &["composer.json", "vendor.php"], b"");
    put(&tree.join("index"), &other);
    assert_eq!(rows(&loc), ["App/vendor", "Tree/vendor"]);
    // It doesn't say where the repository is, or not on this PC.
    for place in ["", "gitdir:", "gitdir: /../..", "gitdir: //server/x"] {
        put(&root.join("Tree/.git"), place.as_bytes());
        assert_eq!(rows(&loc), ["App/vendor"], "{place}");
    }
}

#[test]
fn projects_beside_each_other_are_checked_in_their_own_repositories() {
    let (_guard, loc) = fixture();
    let root = loc.profile.as_ref().unwrap().join("Projects");
    for name in ["Charts", "Points"] {
        put(&root.join(name).join("setup.py"), b"fixture");
        put(
            &root.join(name).join("pkg/__pycache__/a.cpython-315.pyc"),
            b"fixture",
        );
    }
    repository_with(&root.join("Charts"), &["pkg/a.py", "setup.py"]);
    repository_with(
        &root.join("Points"),
        &["pkg/__pycache__/a.cpython-315.pyc", "setup.py"],
    );
    // The row stands for the whole project, but not for its own files.
    assert_eq!(rows(&loc), ["Charts"]);
}

#[test]
fn a_stopped_scan_offers_nothing_unchecked() {
    let stop = AtomicBool::new(true);
    let data = index(2, 20, &["a"], b"");
    let read = read_list(&mut data.take(data.len() as u64), 20, &stop, |_| ());
    assert_eq!(read.unwrap_err().kind(), io::ErrorKind::Interrupted);
}
