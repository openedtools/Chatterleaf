//! Pages on the web the window may ask to open, by name. The window never sends an address: a name
//! that is not in this list opens nothing. Each opens in the person's own browser, and only from
//! a click on the link.

use std::sync::OnceLock;

use serde::Deserialize;

use crate::speech::catalog::{self, ModelSpec};

/// The Reporters Committee's guide to recording laws, state by state (spec F-CON-4)
const RECORDING_GUIDE: &str = "https://www.rcfp.org/reporters-recording-guide/";
/// Where a Soniox key is made
const SONIOX_KEYS: &str = "https://console.soniox.com/";

#[derive(Deserialize)]
struct Price {
    id: String,
    url: String,
}

#[derive(Deserialize)]
struct Prices {
    services: Vec<Price>,
}

fn prices() -> &'static [Price] {
    static PRICES: OnceLock<Prices> = OnceLock::new();
    &PRICES
        .get_or_init(|| serde_json::from_str(include_str!("../../src/lib/speech-prices.json")).expect("speech-prices.json is valid"))
        .services
}

/// The page a model's pinned files come from: the exact revision on Hugging Face, or the release
/// on GitHub
pub fn source_of(spec: &ModelSpec) -> Option<String> {
    let url = &spec.files.first()?.url;
    if url.starts_with("https://huggingface.co/") {
        let (repo, rest) = url.split_once("/resolve/")?;
        let revision = rest.split('/').next()?;
        return Some(format!("{repo}/tree/{revision}"));
    }
    if url.starts_with("https://github.com/") {
        let (repo, rest) = url.split_once("/releases/download/")?;
        let tag = rest.split('/').next()?;
        return Some(format!("{repo}/releases/tag/{tag}"));
    }
    None
}

/// The address behind a name, or None for a name that is not in the list
pub fn address(which: &str) -> Option<String> {
    match which.split_once(':') {
        None => match which {
            "recording-guide" => Some(RECORDING_GUIDE.into()),
            "soniox-keys" => Some(SONIOX_KEYS.into()),
            _ => None,
        },
        Some(("model", id)) => catalog::find(id).or_else(|| crate::who_spoke::models::find(id)).and_then(source_of),
        Some(("price", id)) => prices().iter().find(|p| p.id == id).map(|p| p.url.clone()),
        Some(_) => None,
    }
}

/// Opens one of the listed pages in the browser
#[tauri::command]
pub fn open_link(which: String) -> Result<(), String> {
    let address = address(&which).ok_or("That link is not one this app opens.")?;
    // net: a page the person clicked, from the fixed list above, in their own browser
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("/usr/bin/open");
    #[cfg(target_os = "windows")]
    let mut command = {
        // net: a page the person clicked, from the fixed list above, in their own browser
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    // net: a page the person clicked, from the fixed list above, in their own browser
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = std::process::Command::new("xdg-open");
    command.arg(&address).spawn().map(|_| ()).map_err(|e| {
        eprintln!("links: a page was not opened: {e}");
        "The page could not be opened.".to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_has_a_source_page_at_its_pinned_revision() {
        let speech = catalog::catalog().models.iter();
        for m in speech.chain(crate::who_spoke::models::all()) {
            let page = address(&format!("model:{}", m.id)).unwrap_or_else(|| panic!("{} has no source page", m.id));
            assert!(
                page.starts_with("https://huggingface.co/") || page.starts_with("https://github.com/"),
                "{page}"
            );
            assert!(
                !page.contains("/resolve/") && !page.contains("/download/"),
                "a page, never the file: {page}"
            );
            assert!(!page.ends_with("/main"), "{page}");
        }
    }

    #[test]
    fn only_names_in_the_list_open_and_never_an_address() {
        assert_eq!(address("recording-guide").as_deref(), Some(RECORDING_GUIDE));
        assert!(address("price:soniox").unwrap().starts_with("https://soniox.com/"));
        for other in [
            "",
            "https://example.com",
            "model:",
            "model:gone",
            "price:example",
            "file:///etc/passwd",
            "recording-guide ",
        ] {
            assert_eq!(address(other), None, "{other}");
        }
        assert!(open_link("https://example.com".into()).is_err());
        for p in prices() {
            assert!(p.url.starts_with("https://"), "{}", p.id);
        }
    }
}
