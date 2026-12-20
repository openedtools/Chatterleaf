//! Asking for the microphone and the computer's sound, in plain words.
//!
//! On the Mac the microphone has a permission the app can read and ask for (AVFoundation). The
//! computer's sound is taken through an audio tap; macOS asks the first time one is made, and a
//! refusal gives silence rather than an error, so the app cannot read it and explains instead.
//! A refusal never stops a recording: whatever was recorded is kept.

use serde::Serialize;

/// Told when the microphone sends nothing but digital silence (what a refused permission sends)
pub const SILENT_MICROPHONE: &str = "No sound is reaching Chatterleaf from the microphone. If you said no when the Mac asked, allow Chatterleaf in System Settings, Privacy & Security, Microphone. The recording goes on and keeps the computer's sound.";

/// Where macOS lets the person change each permission
pub const MICROPHONE_SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone";
pub const SYSTEM_AUDIO_SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_AudioCapture";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Allowed
    Granted,
    /// The person said no (or a policy did)
    Denied,
    /// Never asked yet
    NotAsked,
    /// This system has no such permission, or it cannot be read
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
pub struct Permissions {
    pub microphone: Access,
    /// The computer's sound cannot be read ahead of time on the Mac
    pub system_audio: Access,
    pub microphone_settings: Option<String>,
    pub system_audio_settings: Option<String>,
    /// The computer's sound can be recorded here at all (macOS 14.6 or later, or Windows)
    pub system_audio_supported: bool,
}

pub fn current() -> Permissions {
    Permissions {
        microphone: microphone(),
        system_audio: Access::Unknown,
        microphone_settings: cfg!(target_os = "macos").then(|| MICROPHONE_SETTINGS.to_string()),
        system_audio_settings: cfg!(target_os = "macos").then(|| SYSTEM_AUDIO_SETTINGS.to_string()),
        system_audio_supported: system_audio_supported(),
    }
}

#[cfg(target_os = "macos")]
pub fn microphone() -> Access {
    use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
    let Some(media) = (unsafe { AVMediaTypeAudio }) else {
        return Access::Unknown;
    };
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(media) };
    match status {
        AVAuthorizationStatus::Authorized => Access::Granted,
        AVAuthorizationStatus::Denied | AVAuthorizationStatus::Restricted => Access::Denied,
        AVAuthorizationStatus::NotDetermined => Access::NotAsked,
        _ => Access::Unknown,
    }
}

#[cfg(not(target_os = "macos"))]
pub fn microphone() -> Access {
    Access::Unknown
}

/// Asks for the microphone when it was never asked; returns the answer (waits for the person)
#[cfg(target_os = "macos")]
pub fn ask_microphone() -> Access {
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_av_foundation::{AVCaptureDevice, AVMediaTypeAudio};
    if microphone() != Access::NotAsked {
        return microphone();
    }
    let Some(media) = (unsafe { AVMediaTypeAudio }) else {
        return Access::Unknown;
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let block = RcBlock::new(move |granted: Bool| {
        let _ = tx.send(granted.as_bool());
    });
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(media, &block) };
    match rx.recv_timeout(std::time::Duration::from_secs(300)) {
        Ok(true) => Access::Granted,
        Ok(false) => Access::Denied,
        Err(_) => microphone(),
    }
}

#[cfg(not(target_os = "macos"))]
pub fn ask_microphone() -> Access {
    Access::Unknown
}

/// The Mac's audio tap needs macOS 14.6 or later (what the capture library supports); Windows
/// records what it plays through loopback
pub fn system_audio_supported() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_version().is_some_and(|(major, minor)| (major, minor) >= (14, 6))
    }
    #[cfg(target_os = "windows")]
    {
        true
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

#[cfg(target_os = "macos")]
fn macos_version() -> Option<(u32, u32)> {
    let out = std::process::Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .ok()?;
    parse_version(&String::from_utf8_lossy(&out.stdout))
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse_version(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.trim().split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().map_or(Some(0), |m| m.parse().ok())?;
    Some((major, minor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_with_or_without_a_minor_number() {
        assert_eq!(parse_version("14.6.1\n"), Some((14, 6)));
        assert_eq!(parse_version("26"), Some((26, 0)));
        assert_eq!(parse_version("x"), None);
    }

    #[test]
    fn reading_the_permissions_never_asks() {
        let p = current();
        assert_eq!(p.system_audio, Access::Unknown);
    }
}
