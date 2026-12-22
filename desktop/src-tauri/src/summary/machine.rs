//! "Which model suits this computer" (plan PL4): how much memory there is and whether a graphics
//! chip can help, and from those a speech model and a summary model in plain words. Read on this
//! computer and sent nowhere.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Graphics {
    AppleSilicon,
    Nvidia,
    /// Neither, so models run on the processor
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Machine {
    /// Gigabytes, None when it could not be read
    pub memory_gb: Option<u64>,
    pub graphics: Graphics,
}

/// One suggestion: the model and why
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Advice {
    pub id: &'static str,
    pub label: String,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Guide {
    #[serde(flatten)]
    pub machine: Machine,
    /// The computer in a few words: "Apple silicon, 16 GB of memory"
    pub computer: String,
    pub summary: Advice,
    pub speech: Advice,
    /// The speech model for languages Parakeet does not know
    pub other_languages: Advice,
}

pub fn this_machine() -> Machine {
    Machine {
        memory_gb: memory_bytes()
            .map(|b| (b as f64 / (1u64 << 30) as f64).round() as u64)
            .filter(|g| *g > 0),
        graphics: graphics(),
    }
}

/// The built-in summary model for a computer. An unknown amount of memory gets the middle one.
pub fn summary_model(m: &Machine) -> &'static str {
    match (m.memory_gb.unwrap_or(8), m.graphics) {
        (gb, Graphics::AppleSilicon | Graphics::Nvidia) if gb >= 15 => "qwen3.5:4b",
        (gb, _) if gb >= 31 => "qwen3.5:4b",
        (gb, _) if gb >= 7 => "qwen3.5:2b",
        _ => "gemma3:1b",
    }
}

pub fn guide(m: Machine) -> Guide {
    let id = summary_model(&m);
    let memory = m
        .memory_gb
        .map(|g| format!("{g} GB of memory"))
        .unwrap_or_else(|| "memory not known".into());
    let chip = match m.graphics {
        Graphics::AppleSilicon => "Apple silicon",
        Graphics::Nvidia => "NVIDIA graphics",
        Graphics::Other => "no graphics chip that speeds up models",
    };
    let why = match id {
        "qwen3.5:4b" => "There is room for the largest built-in model, which writes the best summaries.",
        "qwen3.5:2b" => "It leaves enough memory for your other apps, and its summaries are good.",
        _ => "It is the smallest, so this computer stays usable while it writes.",
    };
    let quick = m.graphics != Graphics::Other && m.memory_gb.unwrap_or(8) >= 15;
    let (whisper, whisper_why) = if quick {
        (
            "large-v3-turbo-q5_0",
            "Close to the most accurate Whisper, and this computer keeps up with it.",
        )
    } else {
        ("small-q5_1", "Accurate enough, and light enough for this computer to keep up.")
    };
    let speech = crate::speech::catalog::DEFAULT_PARAKEET;
    let speech_label = |id: &str| {
        crate::speech::catalog::find(id)
            .map(|s| s.label.clone())
            .unwrap_or_else(|| id.to_string())
    };
    Guide {
        machine: m,
        computer: format!("{chip}, {memory}"),
        summary: Advice {
            id,
            label: crate::providers::builtin::model(id)
                .map(|b| b.label.to_string())
                .unwrap_or_default(),
            why: why.into(),
        },
        speech: Advice {
            id: speech,
            label: speech_label(speech),
            why: "Fast on any computer, for English and 24 other European languages.".into(),
        },
        other_languages: Advice {
            id: whisper,
            label: speech_label(whisper),
            why: whisper_why.into(),
        },
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn graphics() -> Graphics {
    Graphics::AppleSilicon
}

/// NVIDIA's driver puts its library in the system folder; nothing is started to find out
#[cfg(windows)]
fn graphics() -> Graphics {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    if std::path::Path::new(&root).join("System32").join("nvcuda.dll").is_file() {
        Graphics::Nvidia
    } else {
        Graphics::Other
    }
}

#[cfg(not(any(windows, all(target_os = "macos", target_arch = "aarch64"))))]
fn graphics() -> Graphics {
    if std::path::Path::new("/proc/driver/nvidia/version").exists() {
        Graphics::Nvidia
    } else {
        Graphics::Other
    }
}

#[cfg(target_os = "macos")]
fn memory_bytes() -> Option<u64> {
    let mut bytes = 0u64;
    let mut size = std::mem::size_of::<u64>();
    // SAFETY: the name ends in a zero, and `bytes` and `size` describe the 8 bytes asked for
    let answer = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&mut bytes as *mut u64).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (answer == 0 && bytes > 0).then_some(bytes)
}

#[cfg(windows)]
fn memory_bytes() -> Option<u64> {
    /// Windows' MEMORYSTATUSEX
    #[repr(C)]
    struct Status {
        length: u32,
        load: u32,
        total: u64,
        rest: [u64; 6],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut Status) -> i32;
    }
    let mut status = Status {
        length: std::mem::size_of::<Status>() as u32,
        load: 0,
        total: 0,
        rest: [0; 6],
    };
    // SAFETY: `status` is the structure Windows asks for, with its length filled in
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0 && status.total > 0).then_some(status.total)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn memory_bytes() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find(|l| l.starts_with("MemTotal:"))?;
    line.split_whitespace().nth(1)?.parse::<u64>().ok().map(|kb| kb * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(memory_gb: Option<u64>, graphics: Graphics) -> Machine {
        Machine { memory_gb, graphics }
    }

    #[test]
    fn suggests_a_model_the_computer_has_room_for() {
        assert_eq!(summary_model(&machine(Some(16), Graphics::AppleSilicon)), "qwen3.5:4b");
        assert_eq!(summary_model(&machine(Some(8), Graphics::AppleSilicon)), "qwen3.5:2b");
        assert_eq!(summary_model(&machine(Some(16), Graphics::Nvidia)), "qwen3.5:4b");
        assert_eq!(summary_model(&machine(Some(16), Graphics::Other)), "qwen3.5:2b");
        assert_eq!(summary_model(&machine(Some(32), Graphics::Other)), "qwen3.5:4b");
        assert_eq!(summary_model(&machine(Some(4), Graphics::Other)), "gemma3:1b");
        assert_eq!(summary_model(&machine(None, Graphics::Other)), "qwen3.5:2b");
    }

    #[test]
    fn every_suggestion_is_a_model_the_app_offers() {
        for gb in [None, Some(4), Some(8), Some(16), Some(64)] {
            for graphics in [Graphics::AppleSilicon, Graphics::Nvidia, Graphics::Other] {
                let g = guide(machine(gb, graphics));
                assert!(crate::summary::models::find(g.summary.id).is_ok());
                assert!(!g.summary.label.is_empty());
                for speech in [&g.speech, &g.other_languages] {
                    assert!(crate::speech::catalog::find(speech.id).is_some(), "{}", speech.id);
                }
            }
        }
        assert_eq!(
            guide(machine(Some(16), Graphics::AppleSilicon)).computer,
            "Apple silicon, 16 GB of memory"
        );
    }

    #[test]
    fn reads_this_computers_memory() {
        assert!(this_machine().memory_gb.is_some_and(|g| (1..=4096).contains(&g)));
    }
}
