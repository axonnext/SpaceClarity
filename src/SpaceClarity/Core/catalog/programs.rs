//! Browsers and apps that keep caches, and where they do. Only folders with
//! these exact names are listed. Sign-ins, messages, settings and what
//! people saved are beside them.
use super::*;

const BROWSERS: &str = "Browsers";
const APPLICATIONS: &str = "Applications";

/// Browsers that are made from Chromium, with the folder for their profiles
/// in the local app data.
const CHROMIUM: [(&str, &str); 44] = [
    ("Google Chrome", "Google/Chrome/User Data"),
    ("Google Chrome", "Google/Chrome Beta/User Data"),
    ("Google Chrome", "Google/Chrome Dev/User Data"),
    ("Google Chrome", "Google/Chrome SxS/User Data"),
    ("Google Chrome", "Google/Chrome for Testing/User Data"),
    ("Microsoft Edge", "Microsoft/Edge/User Data"),
    ("Microsoft Edge", "Microsoft/Edge Beta/User Data"),
    ("Microsoft Edge", "Microsoft/Edge Dev/User Data"),
    ("Microsoft Edge", "Microsoft/Edge SxS/User Data"),
    ("Brave", "BraveSoftware/Brave-Browser/User Data"),
    ("Brave", "BraveSoftware/Brave-Browser-Beta/User Data"),
    ("Brave", "BraveSoftware/Brave-Browser-Nightly/User Data"),
    ("Brave Origin", "BraveSoftware/Brave-Origin/User Data"),
    ("Vivaldi", "Vivaldi/User Data"),
    ("Chromium", "Chromium/User Data"),
    (
        "Arc",
        "Packages/TheBrowserCompany.Arc_ttt1ap7aakyb4/LocalCache/Local/Arc/User Data",
    ),
    ("Yandex Browser", "Yandex/YandexBrowser/User Data"),
    ("Cốc Cốc", "CocCoc/Browser/User Data"),
    ("Naver Whale", "Naver/Naver Whale/User Data"),
    ("Comet", "Perplexity/Comet/User Data"),
    ("Helium", "imput/Helium/User Data"),
    ("Thorium", "Thorium/User Data"),
    ("Supermium", "Supermium/User Data"),
    ("Cent Browser", "CentBrowser/User Data"),
    ("Slimjet", "Slimjet/User Data"),
    ("Iridium", "Iridium/User Data"),
    ("Epic Privacy Browser", "Epic Privacy Browser/User Data"),
    ("Comodo Dragon", "Comodo/Dragon/User Data"),
    ("Maxthon", "Maxthon/User Data"),
    ("Samsung Internet", "Samsung/Internet/User Data"),
    ("Ecosia Browser", "EcosiaBrowser/User Data"),
    ("Ulaa", "Zoho/Ulaa/User Data"),
    ("Wavebox", "Waveboxapp/User Data"),
    ("Avast Secure Browser", "Avast Software/Browser/User Data"),
    ("AVG Secure Browser", "AVG/Browser/User Data"),
    ("Avira Secure Browser", "Avira/Browser/User Data"),
    ("Norton Secure Browser", "Norton/Browser/User Data"),
    ("CCleaner Browser", "CCleaner Browser/User Data"),
    ("QQ Browser", "Tencent/QQBrowser/User Data"),
    ("360 Extreme Browser", "360ChromeX/Chrome/User Data"),
    ("360 Extreme Browser", "360Chrome/Chrome/User Data"),
    ("Sogou Explorer", "Sogou/SogouExplorer/User Data"),
    ("2345 Explorer", "2345Explorer/User Data"),
    ("UC Browser", "UC/User Data"),
];

/// Browsers that are made from Firefox, in the same way.
const GECKO: [(&str, &str); 14] = [
    ("Mozilla Firefox", "Mozilla/Firefox/Profiles"),
    (
        "Mozilla Firefox",
        "Packages/Mozilla.Firefox_n80bbvh6b1yt2/LocalCache/Local/Mozilla/Firefox/Profiles",
    ),
    ("LibreWolf", "librewolf/Profiles"),
    (
        "LibreWolf",
        "Packages/31856maltejur.LibreWolf_ssmwz6s360tct/LocalCache/Local/librewolf/Profiles",
    ),
    ("Floorp", "Floorp/Profiles"),
    ("Waterfox", "Waterfox/Profiles"),
    ("Zen Browser", "zen/Profiles"),
    ("Mullvad Browser", "Mullvad/MullvadBrowser/Profiles"),
    ("Pale Moon", "Moonchild Productions/Pale Moon/Profiles"),
    ("Basilisk", "Basilisk-Dev/Basilisk/Profiles"),
    ("SeaMonkey", "Mozilla/SeaMonkey/Profiles"),
    ("Midori", "Midori/Profiles"),
    ("Mercury", "mercury/Profiles"),
    ("Thunderbird", "Thunderbird/Profiles"),
];

/// Apps with the caches of a browser right in their folder for roaming data.
const WEB_APPS: [(&str, &str); 32] = [
    ("Discord", "discord"),
    ("Discord PTB", "discordptb"),
    ("Discord Canary", "discordcanary"),
    ("Vesktop", "vesktop/sessionData"),
    ("Slack", "Slack"),
    ("Microsoft Teams Classic", "Microsoft/Teams"),
    ("Signal", "Signal"),
    ("WhatsApp", "WhatsApp"),
    ("QQ", "QQ"),
    ("Notion", "Notion"),
    ("Obsidian", "obsidian"),
    ("Figma", "Figma"),
    ("Claude", "Claude"),
    ("GitHub Desktop", "GitHub Desktop"),
    ("Postman", "Postman"),
    ("Insomnia", "Insomnia"),
    ("Unity Hub", "UnityHub"),
    ("Dropbox", "Dropbox"),
    ("Bitwarden", "Bitwarden"),
    ("Proton Mail", "Proton Mail"),
    ("TIDAL", "TIDAL"),
    ("Deezer", "Deezer"),
    ("Deezer", "deezer-desktop"),
    ("Heroic Games Launcher", "heroic"),
    ("CurseForge", "CurseForge"),
    ("Vortex", "Vortex"),
    ("Streamlabs Desktop", "slobs-client"),
    ("Logitech G HUB", "G HUB"),
    ("Logi Options+", "logioptionsplus"),
    ("NVIDIA Broadcast", "nvidia-broadcast"),
    ("GitMind", "GitMind"),
    ("Youku", "youku-app-arm"),
];

/// Apps from the Microsoft Store, by the start of their package's name, and
/// their folder with the caches of a browser.
const STORE_APPS: [(&str, &str, &str); 6] = [
    ("Claude", "Claude_", "LocalCache/Roaming/Claude"),
    (
        "ChatGPT",
        "OpenAI.ChatGPT-Desktop_",
        "LocalCache/Roaming/ChatGPT",
    ),
    ("Slack", "91750D7E.Slack_", "LocalCache/Roaming/Slack"),
    (
        "WhatsApp",
        "5319275A.WhatsAppDesktop_",
        "LocalCache/Roaming/WhatsApp",
    ),
    (
        "Bitwarden",
        "8bitSolutionsLLC.bitwardendesktop_",
        "LocalCache/Roaming/Bitwarden",
    ),
    (
        "Dropbox",
        "DropboxInc.Dropbox_",
        "LocalCache/Roaming/Dropbox",
    ),
];

/// Apps that show their pages with a browser that is part of Windows or of
/// themselves. It has a folder with profiles, like Chrome has, or with one.
const WEB_VIEWS: [(&str, Place, &str); 11] = [
    (
        "OBS Studio",
        Place::Roaming,
        "obs-studio/plugin_config/obs-browser",
    ),
    ("Minecraft Launcher", Place::Roaming, ".minecraft/webcache2"),
    ("Amazon Music", Place::Local, "Amazon Music/data/App Cache"),
    (
        "NVIDIA App",
        Place::Local,
        "NVIDIA Corporation/NVIDIA App/CefCache",
    ),
    (
        "Grammarly",
        Place::Roaming,
        "Grammarly/DesktopIntegrations/WebViewUserDataFolder/EBWebView",
    ),
    ("GitMind", Place::Roaming, "GitMind/webview/EBWebView"),
    (
        "iQIYI",
        Place::Roaming,
        "IQIYI Video/EdgeWebView/UserData/EBWebView",
    ),
    (
        "Tencent Video",
        Place::Roaming,
        "Tencent/QQLive/Webkit3/Cache/EBWebView",
    ),
    (
        "Tencent Video",
        Place::Roaming,
        "Tencent/QQLive/Webkit3/Cache_pac/EBWebView",
    ),
    ("FlashVoice", Place::Local, "com.flashvoices/EBWebView"),
    ("Zenaion", Place::Local, "bot.zenai/EBWebView"),
];

/// The same for apps from the Microsoft Store.
const STORE_VIEWS: [(&str, &str, &str); 4] = [
    (
        "Microsoft Teams",
        "MSTeams_",
        "LocalCache/Microsoft/MSTeams/EBWebView",
    ),
    (
        "WhatsApp",
        "5319275A.WhatsAppDesktop_",
        "LocalCache/EBWebView",
    ),
    (
        "ChatGPT",
        "OpenAI.Codex_",
        "LocalCache/Roaming/Codex/web/Codex",
    ),
    (
        "DuckDuckGo",
        "DuckDuckGo.DesktopBrowser_",
        "LocalState/EBWebView",
    ),
];

/// Folders that only have copies of something the app gets again.
const FOLDERS: [(&str, Place, &str); 17] = [
    ("Telegram", Place::Roaming, "Telegram Desktop/tdata/temp"),
    ("Telegram", Place::Roaming, "Telegram Desktop/tdata/dumps"),
    ("VLC media player", Place::Roaming, "vlc/art"),
    ("VLC media player", Place::Roaming, "vlc/crashdump"),
    (
        "Battle.net",
        Place::Local,
        "Blizzard Entertainment/Battle.net/Cache",
    ),
    ("EA app", Place::Local, "EADesktop/cache/qmlcache"),
    ("LINE", Place::Local, "LINE/Cache"),
    ("Plex", Place::Local, "Plex/cache"),
    (
        "Amazon Music",
        Place::Local,
        "Amazon Music/data/Artwork Cache",
    ),
    ("WPS Office", Place::Roaming, "Kingsoft/office6/cache"),
    (
        "NetEase Cloud Music",
        Place::Local,
        "NetEase/CloudMusic/Cache/Cache",
    ),
    ("iQIYI", Place::Roaming, "IQIYI Video/LStyle/cache"),
    ("Tencent Video", Place::Roaming, "Tencent/QQLive/image_vn"),
    ("Youku", Place::Roaming, "youku-app-arm/local_caches/image"),
    (
        "Tencent Meeting",
        Place::Roaming,
        "Tencent/WeMeet/Global/Data/WebkitCacheData",
    ),
    ("WeChat", Place::Roaming, "Tencent/WeChat/radium/WmpfCache"),
    ("WeChat", Place::Roaming, "Tencent/xwechat/radium/WmpfCache"),
];

/// Adobe's video programs take a while to make these again.
const ADOBE: [(Place, &str); 4] = [
    (Place::Roaming, "Adobe/Common/Media Cache Files"),
    (Place::Roaming, "Adobe/Common/Media Cache"),
    (Place::Roaming, "Adobe/Common/Peak Files"),
    (Place::Local, "Adobe/Common/Media Cache Files"),
];

/// Reports that apps write for their makers. The newest ones can still help
/// with a problem.
const REPORTS: [(&str, Place, &str); 8] = [
    ("OBS Studio", Place::Roaming, "obs-studio/logs"),
    ("OBS Studio", Place::Roaming, "obs-studio/profiler_data"),
    ("OBS Studio", Place::Roaming, "obs-studio/crashes"),
    ("Zoom", Place::Roaming, "Zoom/logs"),
    ("Slack", Place::Roaming, "Slack/logs"),
    ("WeCom", Place::Roaming, "Tencent/WXWork/Log"),
    (
        "Tencent Meeting",
        Place::Roaming,
        "Tencent/WeMeet/Global/Logs",
    ),
    ("WPS Office", Place::Roaming, "Kingsoft/office6/log"),
];
const REPORT_DAYS: u64 = 14;

/// Which of the two folders for the data of apps.
#[derive(Clone, Copy)]
enum Place {
    Local,
    Roaming,
}

/// The program that has the files of an entry open while it runs.
pub(super) fn process(label: &str) -> Option<&'static str> {
    Some(match label {
        "Google Chrome" | "Chromium" | "Helium" | "Cent Browser" => "chrome.exe",
        "Microsoft Edge" => "msedge.exe",
        "Brave" | "Brave Origin" => "brave.exe",
        "Vivaldi" => "vivaldi.exe",
        "Arc" => "arc.exe",
        "Yandex Browser" | "Cốc Cốc" => "browser.exe",
        "Naver Whale" => "whale.exe",
        "Comet" => "comet.exe",
        "Thorium" => "thorium.exe",
        "Slimjet" => "slimjet.exe",
        "Iridium" => "iridium.exe",
        "Epic Privacy Browser" => "epic.exe",
        "Comodo Dragon" => "dragon.exe",
        "Maxthon" => "maxthon.exe",
        "Avast Secure Browser" => "avastbrowser.exe",
        "AVG Secure Browser" => "avgbrowser.exe",
        "CCleaner Browser" => "ccleanerbrowser.exe",
        "QQ Browser" => "qqbrowser.exe",
        "360 Safe Browser" => "360se.exe",
        "360 Extreme Browser" => "360chromex.exe",
        "Sogou Explorer" => "sogouexplorer.exe",
        "2345 Explorer" => "2345explorer.exe",
        "UC Browser" => "uc.exe",
        "DuckDuckGo" => "duckduckgo.exe",
        "Opera" | "Opera GX" => "opera.exe",
        "Mozilla Firefox" => "firefox.exe",
        "LibreWolf" => "librewolf.exe",
        "Floorp" => "floorp.exe",
        "Waterfox" => "waterfox.exe",
        "Zen Browser" => "zen.exe",
        "Mullvad Browser" => "mullvadbrowser.exe",
        "Pale Moon" => "palemoon.exe",
        "SeaMonkey" => "seamonkey.exe",
        "Thunderbird" => "thunderbird.exe",
        "Discord" => "discord.exe",
        "Discord PTB" => "discordptb.exe",
        "Discord Canary" => "discordcanary.exe",
        "Vesktop" => "vesktop.exe",
        "Slack" => "slack.exe",
        "Microsoft Teams" => "ms-teams.exe",
        "Microsoft Teams Classic" => "teams.exe",
        "Signal" => "signal.exe",
        "WhatsApp" => "whatsapp.root.exe",
        "Telegram" => "telegram.exe",
        "LINE" => "line.exe",
        "Zoom" => "zoom.exe",
        "QQ" => "qq.exe",
        "WeChat" => "weixin.exe",
        "WeCom" => "wxwork.exe",
        "Tencent Meeting" => "wemeetapp.exe",
        "Tencent Video" => "qqlive.exe",
        "iQIYI" => "qyclient.exe",
        "Youku" => "youku.exe",
        "NetEase Cloud Music" => "cloudmusic.exe",
        "WPS Office" => "wps.exe",
        "Notion" => "notion.exe",
        "Obsidian" => "obsidian.exe",
        "Figma" => "figma.exe",
        "Claude" => "claude.exe",
        "ChatGPT" => "chatgpt.exe",
        "GitHub Desktop" => "githubdesktop.exe",
        "Postman" => "postman.exe",
        "Insomnia" => "insomnia.exe",
        "Unity Hub" => "unity hub.exe",
        "Dropbox" => "dropbox.exe",
        "Bitwarden" => "bitwarden.exe",
        "Proton Mail" => "proton mail.exe",
        "TIDAL" => "tidal.exe",
        "Deezer" => "deezer.exe",
        "Spotify" | "Spotify streaming cache" => "spotify.exe",
        "Amazon Music" => "amazon music.exe",
        "Plex" => "plex.exe",
        "VLC media player" => "vlc.exe",
        "OBS Studio" => "obs64.exe",
        "Streamlabs Desktop" => "streamlabs obs.exe",
        "NVIDIA App" => "nvidia app.exe",
        "Heroic Games Launcher" => "heroic.exe",
        "CurseForge" => "curseforge.exe",
        "Vortex" => "vortex.exe",
        "Minecraft Launcher" => "minecraftlauncher.exe",
        "Epic Games Launcher" => "epicgameslauncher.exe",
        "Steam browser cache" => "steam.exe",
        "Battle.net" => "battle.net.exe",
        "EA app" => "eadesktop.exe",
        "Ubisoft Connect" => "upc.exe",
        "Riot Client" => "riotclientservices.exe",
        "GOG Galaxy" => "galaxyclient.exe",
        _ => return None,
    })
}

impl Catalogue<'_> {
    // Only Steam and Epic have explicit whole-profile rules. Other launchers
    // are searched for individual browser cache leaves below.
    fn launcher_profile(&mut self, label: &str, path: PathBuf) {
        if fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir() && !is_link(&m)) {
            self.add(
                "Applications",
                label,
                LAUNCHER_DETAIL,
                path,
                Action::LauncherProfile,
                false,
                0,
                0,
            );
        }
    }

    fn launcher_web_cache(&mut self, label: &str, base: &Path) {
        let mut stack = vec![(base.to_owned(), 0)];
        while let Some((root, depth)) = stack.pop() {
            if cancelled(self.stop) {
                return;
            }
            let Some(_guard) = hold(&root) else { continue };
            let children = self.access.directories(&root, self.stop);
            // A lone Code Cache or GPUCache is a Chromium signature. A plain
            // Cache on its own is ambiguous unless it contains Cache_Data.
            let chromium = children.iter().any(|dir| {
                let n = dir.file_name().unwrap_or_default();
                n.eq_ignore_ascii_case("Code Cache")
                    || n.eq_ignore_ascii_case("GPUCache")
                    || (n.eq_ignore_ascii_case("Cache") && hold(&dir.join("Cache_Data")).is_some())
            });
            let known_graphics = root
                == self
                    .loc
                    .local
                    .join("Electronic Arts/EA Desktop/CEF/BrowserCache/EADesktop")
                || (root.parent()
                    == Some(self.loc.local.join("Battle.net/BrowserCaches").as_path())
                    && root.file_name().and_then(|s| s.to_str()).is_some_and(|id| {
                        !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
                    }));
            for dir in children {
                let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if web_leaf(name)
                    && (chromium || (known_graphics && !name.eq_ignore_ascii_case("Cache")))
                {
                    // Inferred locations never get a read-only override.
                    self.ordinary_app_cache(label, dir);
                } else if depth < 6
                    && !private_web_data(name)
                    && !name.eq_ignore_ascii_case("Cache_Data")
                {
                    stack.push((dir, depth + 1));
                }
            }
        }
    }

    /// A folder that a browser keeps its profiles in, with what they share.
    fn browser_data(&mut self, group: &str, label: &str, root: &Path) {
        for profile in self.access.directories(root, self.stop) {
            let name = profile.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if chromium_profile(&profile) || name.starts_with("WV2Profile") {
                self.web_cache(group, label, &profile);
            } else if name.strip_prefix("Profile ").is_some_and(|suffix| {
                !suffix.trim().is_empty()
                    && !suffix.split(|c: char| !c.is_alphanumeric()).any(|word| {
                        ["backup", "backups", "archive", "archives", "copy", "old"]
                            .iter()
                            .any(|w| word.eq_ignore_ascii_case(w))
                    })
            }) {
                // Chromium also accepts named profile directories. A prefix
                // alone could identify a backup or unrelated user folder.
                // Check the profile marker without reading any preferences.
                let recognised = self.access.observe(&profile, |_| {
                    let m = fs::symlink_metadata(profile.join("Preferences"))?;
                    Ok(m.is_file() && !is_link(&m))
                });
                if matches!(recognised, Ok(true)) {
                    for leaf in CACHE_NAMES.into_iter().chain(GRAPHICS_NAMES) {
                        self.cache_rule(group, label, profile.join(leaf), Action::Tree);
                    }
                }
            } else if known(name, &GRAPHICS_NAMES)
                || known(name, &["component_crx_cache", "extensions_crx_cache"])
            {
                // Only what all profiles share belongs at this level.
                self.cache(group, label, profile);
            } else if name == "Crashpad" {
                self.crash_reports(&profile);
            }
        }
    }

    fn crash_reports(&mut self, crashpad: &Path) {
        self.add(
            "Crash reports",
            "Application crash dumps",
            "Diagnostic files saved after a crash.",
            crashpad.join("reports"),
            Action::Tree,
            true,
            0,
            0,
        );
    }

    pub(super) fn browsers(&mut self) {
        let loc = self.loc;
        for (label, relative) in CHROMIUM {
            self.browser_data(BROWSERS, label, &loc.local.join(relative));
        }
        self.browser_data(
            BROWSERS,
            "360 Safe Browser",
            &loc.roaming.join("360se6/User Data"),
        );
        for (label, relative) in GECKO {
            let group = if label == "Thunderbird" {
                APPLICATIONS
            } else {
                BROWSERS
            };
            for profile in self
                .access
                .directories(&loc.local.join(relative), self.stop)
            {
                self.cache(group, label, profile.join("cache2"));
            }
        }
        for base in [&loc.local, &loc.roaming] {
            for root in self
                .access
                .directories(&base.join("Opera Software"), self.stop)
            {
                let name = root.file_name().and_then(|s| s.to_str()).unwrap_or("");
                let label = match name {
                    "Opera Stable" | "Opera Next" | "Opera Developer" => "Opera",
                    "Opera GX Stable" => "Opera GX",
                    _ => continue,
                };
                self.web_cache(BROWSERS, label, &root);
                self.browser_data(BROWSERS, label, &root);
                // Opera GX has one more profile for each separate window.
                for side in self
                    .access
                    .directories(&root.join("_side_profiles"), self.stop)
                {
                    self.web_cache(BROWSERS, label, &side);
                    self.browser_data(BROWSERS, label, &side);
                }
            }
        }
    }

    fn spotify(&mut self, root: &Path) {
        let browser = root.join("Browser");
        self.web_cache("Applications", "Spotify", &browser);
        // Spotify can keep a separate web view per account. Do not treat
        // Browser, an account directory, Storage or an offline library as cache.
        for profile in self.access.directories(&browser, self.stop) {
            let name = profile.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if web_leaf(name) || private_web_data(name) {
                continue;
            }
            if chromium_profile(&profile) {
                self.web_cache("Applications", "Spotify", &profile);
            } else {
                // The account name is variable, so require a Chromium disk cache
                // signature. Never give an inferred profile read-only override.
                let marker = profile.join("Cache/Cache_Data");
                if trusted(&marker) && marker.is_dir() {
                    for leaf in CACHE_NAMES.into_iter().chain(GRAPHICS_NAMES) {
                        self.ordinary_app_cache("Spotify", profile.join(leaf));
                    }
                }
            }
        }
        self.ordinary_app_cache("Spotify streaming cache", root.join("Data"));
        // Newer versions have the caches of all accounts in one place.
        self.browser_data(APPLICATIONS, "Spotify", root);
    }

    /// An app that was made with Electron. Each of its partitions has caches.
    fn web_app(&mut self, label: &str, root: &Path) {
        if cancelled(self.stop) || !trusted(root) {
            return;
        }
        self.web_cache(APPLICATIONS, label, root);
        for partition in self.access.directories(&root.join("Partitions"), self.stop) {
            self.web_cache(APPLICATIONS, label, &partition);
        }
        self.crash_reports(&root.join("Crashpad"));
    }

    pub(super) fn apps(&mut self) {
        let loc = self.loc;
        let place = |place, relative: &str| match place {
            Place::Local => loc.local.join(relative),
            Place::Roaming => loc.roaming.join(relative),
        };
        for (label, relative) in WEB_APPS {
            self.web_app(label, &loc.roaming.join(relative));
        }
        // Figma has a folder for each version of its profile.
        for profile in self
            .access
            .directories(&loc.roaming.join("Figma/DesktopProfile"), self.stop)
        {
            self.web_app("Figma", &profile);
        }
        let packages = self
            .access
            .directories(&loc.local.join("Packages"), self.stop);
        let of_store = |start: &str, relative: &str| -> Vec<PathBuf> {
            packages
                .iter()
                .filter(|package| {
                    let name = package.file_name().and_then(|name| name.to_str());
                    name.is_some_and(|name| starts_with(name, start))
                })
                .map(|package| package.join(relative))
                .collect()
        };
        for (label, package, relative) in STORE_APPS {
            for root in of_store(package, relative) {
                self.web_app(label, &root);
            }
        }
        for (label, base, relative) in WEB_VIEWS {
            let root = place(base, relative);
            self.web_cache(APPLICATIONS, label, &root);
            self.browser_data(APPLICATIONS, label, &root);
        }
        for (label, package, relative) in STORE_VIEWS {
            let group = if label == "DuckDuckGo" {
                BROWSERS
            } else {
                APPLICATIONS
            };
            for root in of_store(package, relative) {
                self.browser_data(group, label, &root);
            }
        }
        for (label, base, relative) in FOLDERS {
            self.ordinary_app_cache(label, place(base, relative));
        }
        for (base, relative) in ADOBE {
            self.add(
                APPLICATIONS,
                "Adobe",
                "Copies of video and sound. Projects take longer to open the next time.",
                place(base, relative),
                Action::Tree,
                false,
                0,
                0,
            );
        }
        for (label, base, relative) in REPORTS {
            self.add(
                APPLICATIONS,
                label,
                "Logs from more than 14 days ago.",
                place(base, relative),
                Action::Tree,
                true,
                REPORT_DAYS,
                0,
            );
        }
        // Telegram has one for each account.
        for account in self
            .access
            .directories(&loc.roaming.join("Telegram Desktop/tdata"), self.stop)
        {
            let name = account.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if starts_with(name, "user_data") {
                for leaf in ["cache", "media_cache"] {
                    self.ordinary_app_cache("Telegram", account.join(leaf));
                }
            }
        }
        for web in self
            .access
            .directories(&loc.local.join("NetEase/CloudMusic"), self.stop)
        {
            let name = web.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if starts_with(name, "webapp") {
                self.web_cache(APPLICATIONS, "NetEase Cloud Music", &web);
            }
        }
        for radium in ["Tencent/xwechat/radium", "Tencent/WeChat/radium"] {
            let profiles = loc.roaming.join(radium).join("web/profiles");
            for profile in self.access.directories(&profiles, self.stop) {
                self.web_cache(APPLICATIONS, "WeChat", &profile);
            }
        }
        self.app_updates();
        for rel in [
            "Spotify",
            "Packages/SpotifyAB.SpotifyMusic_zpdnekdrzrea0/LocalCache/Spotify",
        ] {
            self.spotify(&loc.local.join(rel));
        }
        self.launcher_profile("Steam browser cache", loc.local.join("Steam/htmlcache"));
        for p in self
            .access
            .directories(&loc.local.join("EpicGamesLauncher/Saved"), self.stop)
        {
            let name = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            if name.starts_with("webcache") {
                self.launcher_profile("Epic Games Launcher", p);
            }
        }
        for (label, rel) in [
            ("Battle.net", "Battle.net"),
            ("EA app", "Electronic Arts/EA Desktop"),
            ("Ubisoft Connect", "Ubisoft Game Launcher"),
            ("Riot Client", "Riot Games/Riot Client"),
            ("GOG Galaxy", "GOG.com/Galaxy"),
        ] {
            self.launcher_web_cache(label, &loc.local.join(rel));
        }
    }

    /// Apps that were made with Electron keep the Setup of their last update,
    /// so that they only have to download what is different in the next one.
    fn app_updates(&mut self) {
        for folder in self.access.directories(&self.loc.local, self.stop) {
            let name = folder.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let updater = name.len() > 8 && name.to_ascii_lowercase().ends_with("-updater");
            if updater
                && ["installer.exe", "current.blockmap", "pending"]
                    .iter()
                    .filter(|part| fs::symlink_metadata(folder.join(part)).is_ok())
                    .count()
                    >= 2
            {
                self.add(
                    APPLICATIONS,
                    "Old app updates",
                    "Setup files of updates that were installed. The next update is downloaded in full.",
                    folder,
                    Action::Tree,
                    false,
                    7,
                    0,
                );
            }
        }
    }
}

fn starts_with(name: &str, start: &str) -> bool {
    name.get(..start.len())
        .is_some_and(|part| part.eq_ignore_ascii_case(start))
}

#[cfg(test)]
mod tests;
