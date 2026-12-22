//! What a release build is (plan AE6). The release adds `tauri.release.conf.json` to the app's
//! configuration: it turns on the `shipped` feature (without it the app acts as a development
//! build: no single-instance plugin, writes fenced inside CHATTERLEAF_DATA_DIR, the stand-in Claude
//! Desktop file), makes the installers with the update files, and bundles FFmpeg and the summary
//! helper beside the app, as the earlier app does.
//!
//! `quire --build-info` prints how the program was built and ends, opening nothing, so the release
//! script can prove the bundle it is about to publish is a shipped build.

use serde::Serialize;

/// The switch the release script starts the bundled program with
pub const BUILD_INFO_FLAG: &str = "--build-info";

/// The same facts as text written into the program, so a release can check a Windows
/// installer's program (on a Mac, without running it): `chatterleaf-build;version=<v>;shipped;`.
/// `--build-info` prints it, which keeps it in the program.
#[cfg(feature = "shipped")]
pub const BUILD_MARK: &str = concat!("chatterleaf-build;version=", env!("CARGO_PKG_VERSION"), ";shipped;");
#[cfg(not(feature = "shipped"))]
pub const BUILD_MARK: &str = concat!("chatterleaf-build;version=", env!("CARGO_PKG_VERSION"), ";development;");

#[derive(Serialize, Debug, PartialEq)]
pub struct BuildInfo {
    pub version: &'static str,
    /// True only in a release build made with `tauri.release.conf.json`
    pub shipped: bool,
    pub mark: &'static str,
}

pub fn build_info() -> BuildInfo {
    BuildInfo {
        version: env!("CARGO_PKG_VERSION"),
        shipped: cfg!(feature = "shipped"),
        mark: BUILD_MARK,
    }
}

/// Prints the build's facts as one line of JSON when the program was started with
/// `--build-info`; true when it did, and the program should end
pub fn print_if_asked() -> bool {
    if !std::env::args().skip(1).any(|a| a == BUILD_INFO_FLAG) {
        return false;
    }
    println!("{}", serde_json::to_string(&build_info()).unwrap_or_default());
    true
}

/// The licence and the third-party notices (with the upstream MIT notice), for About. The files
/// are the repository's own, read when the app is built.
#[derive(Serialize)]
pub struct AboutTexts {
    pub licence: &'static str,
    pub notices: &'static str,
}

#[tauri::command]
pub fn about_texts() -> AboutTexts {
    AboutTexts {
        licence: include_str!("../../../LICENSE.md"),
        notices: include_str!("../../../THIRD_PARTY_NOTICES.md"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn json(text: &str) -> Value {
        serde_json::from_str(text).expect("valid JSON")
    }

    fn base() -> Value {
        json(include_str!("../tauri.conf.json"))
    }

    fn release() -> Value {
        json(include_str!("../tauri.release.conf.json"))
    }

    /// The earlier app's configuration, while it is still in the repository
    fn earlier() -> Option<Value> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend/src-tauri/tauri.conf.json");
        std::fs::read_to_string(path).ok().map(|t| json(&t))
    }

    #[test]
    fn the_release_configuration_turns_the_shipped_feature_on() {
        let features = release()["build"]["features"].as_array().cloned().unwrap_or_default();
        assert!(features.iter().any(|f| f == "shipped"), "tauri.release.conf.json must enable `shipped`");
        assert!(base()["build"]["features"].is_null(), "development builds must stay unshipped");
    }

    #[test]
    fn the_release_makes_signed_update_files_and_bundles_ffmpeg_and_the_helper() {
        let bundle = &release()["bundle"];
        assert_eq!(bundle["active"], true);
        assert_eq!(bundle["createUpdaterArtifacts"], true);
        let bins: Vec<&str> = bundle["externalBin"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert!(bins.contains(&"binaries/ffmpeg") && bins.contains(&"binaries/chatterleaf-model"));
        let targets: Vec<&str> = bundle["targets"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        for t in ["app", "dmg", "nsis"] {
            assert!(targets.contains(&t), "{t} is built");
        }
        assert_eq!(bundle["macOS"]["hardenedRuntime"], true);
        assert!(include_str!("../entitlements.plist").contains("com.apple.security.device.audio-input"));
        assert!(include_str!("../Info.plist").contains("NSMicrophoneUsageDescription"));
    }

    /// Every Windows build merges tauri.windows.conf.json: the installer runs Chatterleaf's own
    /// hooks (removing a copy still registered under the earlier name, its icons and entries) and
    /// every file goes through the signing script, which signs only where a key is set up
    #[test]
    fn the_windows_installer_has_its_hooks_and_signing_step() {
        let windows = json(include_str!("../tauri.windows.conf.json"));
        let conf = &windows["bundle"]["windows"];
        assert_eq!(conf["nsis"]["installerHooks"], "windows/hooks.nsh");
        assert!(conf["signCommand"].as_str().unwrap().contains("scripts/sign-windows.ps1 -FilePath %1"));
        let hooks = include_str!("../windows/hooks.nsh");
        assert!(hooks.contains("!macro NSIS_HOOK_POSTINSTALL"));
        assert!(hooks.contains("Software\\${MANUFACTURER}\\${CL_RENAMED_FROM}"));
        assert!(hooks.contains("/S _?="), "the old copy's uninstaller runs silently, keeping the meetings");
        let sign = include_str!("../scripts/sign-windows.ps1");
        assert!(sign.contains("exit 0"), "an unsigned build goes on where no key is set up");
        // No bundling settings that would need files a development build lacks
        assert!(windows["bundle"]["resources"].is_null() && windows["bundle"]["active"].is_null());
        if let Some(earlier) = earlier_windows() {
            assert!(!earlier["bundle"]["windows"]["nsis"]["installerHooks"].is_null());
        }
    }

    fn earlier_windows() -> Option<Value> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend/src-tauri/tauri.windows.conf.json");
        std::fs::read_to_string(path).ok().map(|t| json(&t))
    }

    /// The program keeps the earlier app's name, so its installed path, the Claude Desktop entry
    /// (`quire --mcp`) and the earlier-app check all name the same program
    #[test]
    fn the_program_has_the_earlier_apps_name_and_identity() {
        let conf = base();
        assert_eq!(conf["mainBinaryName"], "quire");
        assert_eq!(conf["identifier"], "com.openedtools.notes");
        assert_eq!(conf["productName"], "Chatterleaf");
        assert_eq!(conf["bundle"]["macOS"]["minimumSystemVersion"], "14.2");
        assert_eq!(crate::earlier_app::EARLIER_APP.trim_end_matches(".exe"), "quire");
        assert_eq!(crate::connector::claude_desktop::ENTRY, "quire");
        if let Some(earlier) = earlier() {
            for key in ["mainBinaryName", "identifier", "productName"] {
                assert_eq!(conf[key], earlier[key], "{key} differs from the earlier app's");
            }
        }
    }

    /// Installed copies of the earlier app accept an update only from this address, signed with
    /// this key
    #[test]
    fn updates_come_from_the_earlier_apps_channel_and_key() {
        let updater = &base()["plugins"]["updater"];
        assert_eq!(updater["endpoints"][0], "https://github.com/openedtools/Quire/releases/latest/download/latest.json");
        assert_eq!(updater["windows"]["installMode"], "passive");
        if let Some(earlier) = earlier() {
            assert_eq!(updater["pubkey"], earlier["plugins"]["updater"]["pubkey"]);
            assert_eq!(updater["endpoints"], earlier["plugins"]["updater"]["endpoints"]);
        }
    }

    /// The MIT licence's one condition: its notice stays in every copy (spec F-ID-6)
    #[test]
    fn about_carries_the_licence_and_the_upstream_mit_notice() {
        let texts = about_texts();
        assert!(texts.licence.contains("GNU AFFERO GENERAL PUBLIC LICENSE"));
        assert!(texts.notices.contains("The above copyright notice and this permission notice shall be included in all"));
        assert!(texts.notices.contains("Parakeet"));
    }

    #[test]
    fn build_info_says_whether_this_is_a_shipped_build() {
        let info = build_info();
        assert_eq!(info.shipped, cfg!(feature = "shipped"));
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        let line = serde_json::to_string(&info).unwrap();
        assert!(line.contains("\"shipped\":"));
    }

    /// The mark lets a release check a Windows installer's program without running it
    #[test]
    fn the_build_mark_names_the_version_and_the_kind_of_build() {
        let kind = if cfg!(feature = "shipped") { "shipped" } else { "development" };
        assert_eq!(BUILD_MARK, format!("chatterleaf-build;version={};{kind};", env!("CARGO_PKG_VERSION")));
        assert_eq!(build_info().mark, BUILD_MARK);
    }
}
