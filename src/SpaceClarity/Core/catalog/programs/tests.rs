use super::*;
use crate::Core::catalog::catalogue_fixtures::{catalogue, fixture};
use std::collections::BTreeSet;

fn put(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"fixture").unwrap();
}

/// What a Chromium profile has, with the parts that must stay.
fn profile(folder: &Path) {
    for file in [
        "Cache/Cache_Data/f_000001",
        "Code Cache/js/index",
        "GPUCache/data_0",
        "DawnWebGPUCache/data_0",
        "Shared Dictionary/cache/index",
        "Shared Dictionary/db",
        "Network/Cookies",
        "Local Storage/leveldb/LOG",
        "IndexedDB/https_a_0.indexeddb.leveldb/LOG",
        "Service Worker/CacheStorage/a/b",
        "Login Data",
        "History",
        "Preferences",
    ] {
        put(&folder.join(file));
    }
}

fn labels(c: &Catalogue<'_>, group: &str) -> BTreeSet<String> {
    let rules = c.rules.iter().filter(|rule| rule.group == group);
    rules.map(|rule| rule.label.clone()).collect()
}

fn paths(c: &Catalogue<'_>, label: &str, root: &Path) -> Vec<String> {
    let mut paths: Vec<_> = c
        .rules
        .iter()
        .filter(|rule| rule.label == label)
        .map(|rule| {
            let path = rule.path.strip_prefix(root).unwrap();
            path.to_str().unwrap().replace('\\', "/")
        })
        .collect();
    paths.sort();
    paths
}

#[test]
fn every_browser_offers_its_caches_and_keeps_what_belongs_to_people() {
    let (_guard, loc) = fixture();
    for (_, relative) in CHROMIUM {
        let root = loc.local.join(relative);
        profile(&root.join("Default"));
        put(&root.join("GPUPersistentCache/data_0"));
        put(&root.join("component_crx_cache/a"));
        put(&root.join("Crashpad/reports/a.dmp"));
        put(&root.join("Crashpad/settings.dat"));
        put(&root.join("Local State"));
    }
    profile(&loc.roaming.join("360se6/User Data/Profile 2"));
    for (_, relative) in GECKO {
        let root = loc.local.join(relative).join("a1b2.default");
        put(&root.join("cache2/entries/A1"));
        put(&root.join("thumbnails/a.png"));
    }
    profile(&loc.local.join("Opera Software/Opera Stable/Default"));
    let side = "Opera Software/Opera GX Stable/_side_profiles/1A2B";
    profile(&loc.roaming.join(side));
    profile(&loc.roaming.join("Opera Software/Backup of Opera"));
    let duck = "Packages/DuckDuckGo.DesktopBrowser_ya2fgkz3nks94/LocalState/EBWebView";
    profile(&loc.local.join(duck).join("Default"));
    profile(
        &loc.local
            .join("Packages/Duck_a/LocalState/EBWebView/Default"),
    );
    let stop = AtomicBool::new(false);
    let mut c = catalogue(&loc, &stop);
    c.browsers();
    c.apps();
    let mut expected: BTreeSet<_> = CHROMIUM.iter().map(|(label, _)| *label).collect();
    expected.extend(GECKO.iter().map(|(label, _)| *label));
    expected.extend(["360 Safe Browser", "Opera", "Opera GX", "DuckDuckGo"]);
    expected.remove("Thunderbird");
    let found = labels(&c, BROWSERS);
    assert_eq!(
        found.iter().map(String::as_str).collect::<BTreeSet<_>>(),
        expected
    );
    assert!(found.len() > 40);
    assert_eq!(
        paths(&c, "Cốc Cốc", &loc.local.join("CocCoc/Browser/User Data")),
        [
            "Default/Cache",
            "Default/Code Cache",
            "Default/DawnWebGPUCache",
            "Default/GPUCache",
            "Default/Shared Dictionary/cache",
            "GPUPersistentCache",
            "component_crx_cache",
        ]
    );
    let gx = paths(&c, "Opera GX", &loc.roaming.join(side));
    assert_eq!(gx.len(), 5);
    assert_eq!(paths(&c, "DuckDuckGo", &loc.local.join(duck)).len(), 5);
    // Nothing that a person has in a browser is in one of these folders.
    let private = [
        "Default/Shared Dictionary/db",
        "Default/Network/Cookies",
        "Default/Local Storage/leveldb/LOG",
        "Default/IndexedDB/https_a_0.indexeddb.leveldb/LOG",
        "Default/Service Worker/CacheStorage/a/b",
        "Default/Login Data",
        "Default/History",
        "Default/Preferences",
        "Crashpad/settings.dat",
        "Local State",
    ];
    for (_, relative) in CHROMIUM {
        for file in private {
            let file = loc.local.join(relative).join(file);
            assert!(!c.rules.iter().any(|rule| underneath(&file, &rule.path)));
        }
    }
    let dumps = c.rules.iter().filter(|rule| rule.group == "Crash reports");
    assert_eq!(dumps.count(), CHROMIUM.len());
}

#[test]
fn every_app_offers_its_caches_and_keeps_what_belongs_to_people() {
    let (_guard, loc) = fixture();
    let place = |place, relative: &str| match place {
        Place::Local => loc.local.join(relative),
        Place::Roaming => loc.roaming.join(relative),
    };
    let mut roots = Vec::new();
    for (_, relative) in WEB_APPS {
        let root = loc.roaming.join(relative);
        profile(&root);
        profile(&root.join("Partitions/one"));
        roots.push(root);
    }
    for (_, package, relative) in STORE_APPS {
        let root = loc.local.join("Packages").join(package.to_owned() + "a1");
        profile(&root.join(relative));
        roots.push(root.join(relative));
    }
    let views = WEB_VIEWS.map(|(_, base, relative)| place(base, relative));
    let store = STORE_VIEWS.map(|(_, package, relative)| {
        let root = loc.local.join("Packages").join(package.to_owned() + "a1");
        root.join(relative)
    });
    for root in views.iter().chain(&store) {
        profile(&root.join("Default"));
        profile(&root.join("WV2Profile_work"));
        roots.extend([root.join("Default"), root.join("WV2Profile_work")]);
    }
    for (_, base, relative) in FOLDERS.iter().chain(&REPORTS) {
        put(&place(*base, relative).join("a"));
    }
    for (base, relative) in ADOBE {
        put(&place(base, relative).join("a"));
    }
    for file in [
        "Telegram Desktop/tdata/user_data/media_cache/0/0A",
        "Telegram Desktop/tdata/user_data#2/cache/0/0A",
        "Telegram Desktop/tdata/D877F783D5D3EF8C/maps",
        "Telegram Desktop/tdata/key_datas",
        "Figma/DesktopProfile/v41/Cache/Cache_Data/a",
        "Tencent/xwechat/radium/web/profiles/a/Code Cache/a",
    ] {
        put(&loc.roaming.join(file));
    }
    put(&loc.local.join("NetEase/CloudMusic/webapp91x64/GPUCache/a"));
    let stop = AtomicBool::new(false);
    let mut c = catalogue(&loc, &stop);
    c.browsers();
    c.apps();
    let found = labels(&c, APPLICATIONS);
    let mut expected: BTreeSet<_> = ["Adobe", "Microsoft Teams"].into();
    for (label, _) in WEB_APPS {
        expected.insert(label);
    }
    let of_store = STORE_APPS.iter().chain(&STORE_VIEWS);
    expected.extend(of_store.map(|(label, ..)| *label));
    let others = WEB_VIEWS.iter().chain(&FOLDERS).chain(&REPORTS);
    expected.extend(others.map(|(label, ..)| *label));
    expected.remove("DuckDuckGo");
    assert_eq!(
        found.iter().map(String::as_str).collect::<BTreeSet<_>>(),
        expected
    );
    assert!(found.len() > 45);
    for root in roots {
        for (file, listed) in [
            ("Cache/Cache_Data/f_000001", true),
            ("Shared Dictionary/cache/index", true),
            ("Network/Cookies", false),
            ("Local Storage/leveldb/LOG", false),
            ("Service Worker/CacheStorage/a/b", false),
            ("Login Data", false),
        ] {
            let file = root.join(file);
            let covered = c.rules.iter().any(|rule| underneath(&file, &rule.path));
            assert_eq!(covered, listed, "{file:?}");
        }
    }
    for (file, listed) in [
        ("tdata/user_data/media_cache/0/0A", true),
        ("tdata/user_data#2/cache/0/0A", true),
        ("tdata/D877F783D5D3EF8C/maps", false),
        ("tdata/key_datas", false),
    ] {
        let file = loc.roaming.join("Telegram Desktop").join(file);
        let covered = c.rules.iter().any(|rule| underneath(&file, &rule.path));
        assert_eq!(covered, listed, "{file:?}");
    }
    for rule in &c.rules {
        let logs = REPORTS
            .iter()
            .any(|(_, base, relative)| rule.path == place(*base, relative));
        assert_eq!(rule.min_age_days, if logs { REPORT_DAYS } else { 0 });
        assert_eq!(rule.default_selected, rule.label != "Adobe");
    }
}

#[test]
fn only_the_folder_of_an_updater_is_taken_for_one() {
    let (_guard, loc) = fixture();
    for file in [
        "notes-updater/installer.exe",
        "notes-updater/current.blockmap",
        "chat-updater/installer.exe",
        "chat-updater/pending/chat Setup 2.0.exe",
        "mine-updater/installer.exe",
        "-updater/installer.exe",
        "-updater/current.blockmap",
        "updater/installer.exe",
        "updater/pending/a.exe",
    ] {
        put(&loc.local.join(file));
    }
    let stop = AtomicBool::new(false);
    let mut c = catalogue(&loc, &stop);
    c.apps();
    assert_eq!(
        paths(&c, "Old app updates", &loc.local),
        ["chat-updater", "notes-updater"]
    );
    assert!(
        c.rules
            .iter()
            .all(|r| !r.default_selected && r.min_age_days == 7)
    );
}

#[test]
fn programs_with_known_names_are_recognised_while_they_run() {
    let labels = CHROMIUM.iter().chain(&GECKO).chain(&WEB_APPS);
    let known = labels.filter(|(label, _)| process(label).is_some()).count();
    assert!(known > 60, "{known}");
    assert_eq!(process("Zen Browser"), Some("zen.exe"));
    assert_eq!(process("Notepad"), None);
}
