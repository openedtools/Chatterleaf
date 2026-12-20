//! The library's schema versions this app understands. Opening checks that a library is at a
//! version it knows; an older library is first brought up to date by `upgrade` (AE6), after a
//! copy, with the earlier app's own schema files. A newer or unfinished one is never touched.

/// Every schema change the library can carry, oldest first: the version sqlx records in
/// `_sqlx_migrations` and its description. A library with a version not in this list was changed
/// by a newer app and is refused.
pub const KNOWN: &[(i64, &str)] = &[
    (20250916100000, "initial_schema"),
    (20250920155811, "add_openrouter_api_key"),
    (20251006000000, "add_audio_sync_fields"),
    (20251010153942, "add_ollama_endpoint"),
    (20251101000000, "add_summary_backup"),
    (20251105120000, "add_pro_license_custom_openai"),
    (20251110000000, "add_grace_period_to_licensing"),
    (20251110000001, "add_speaker_field"),
    (20251223000000, "add_meeting_notes"),
    (20251229000000, "add_gemini_api_key"),
    (20261027000000, "add_speakers_and_people"),
    (20261028000000, "add_folders"),
    (20261031000000, "add_person_notes"),
    (20261101000000, "add_voiceprints"),
    (20261102000000, "drop_unused_tables"),
    (20261103000000, "add_meeting_user_notes"),
    (20261104000000, "add_markdown_export"),
    (20261105000000, "add_audio_retention"),
    (20261106000000, "add_retention_settings"),
    (20261107000000, "add_cloud_switch"),
    (20261108000000, "add_vault"),
    (20261109000000, "add_meeting_names"),
    (20261110000000, "add_transcript_edits"),
    (20261111000000, "add_meeting_kind"),
    (20261130000000, "add_person_is_me"),
    (20261130000001, "add_meeting_topics"),
    (20261201000000, "add_meeting_parts"),
    (20261215000000, "add_synced_meetings"),
    (20261217000000, "add_speaker_by_hand"),
    (20261218000000, "shorter_meeting_names"),
];

/// Why a library cannot be opened, in words for the person
#[derive(Debug, PartialEq, Eq)]
pub enum SchemaProblem {
    /// No record of schema versions: not a Chatterleaf library
    NotALibrary,
    /// A version this app does not know: a newer app changed it
    Newer(i64),
    /// A schema change that started and did not finish
    Unfinished(i64),
    /// Versions this app needs are missing: an older app made it
    Older(i64),
}

impl std::fmt::Display for SchemaProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SchemaProblem::NotALibrary => write!(f, "This file is not a Chatterleaf library."),
            SchemaProblem::Newer(v) => write!(
                f,
                "This library was changed by a newer version of Chatterleaf (schema change {v}), which this version does not know. It was left untouched. Update the app to open it."
            ),
            SchemaProblem::Unfinished(v) => write!(
                f,
                "A change to this library (schema change {v}) did not finish. It was left untouched."
            ),
            SchemaProblem::Older(v) => write!(
                f,
                "This library is from an older version of Chatterleaf (it lacks schema change {v}). It was left untouched. Open it once in the current Chatterleaf to bring it up to date."
            ),
        }
    }
}

/// Checks the versions a library records, as (version, finished) pairs in any order
pub fn check(applied: &[(i64, bool)]) -> Result<(), SchemaProblem> {
    let mut applied = applied.to_vec();
    applied.sort();
    // A newer app's change is the most important thing to report, so look for the newest unknown
    if let Some((v, _)) = applied.iter().rev().find(|(v, _)| !KNOWN.iter().any(|(k, _)| k == v)) {
        return Err(SchemaProblem::Newer(*v));
    }
    if let Some((v, _)) = applied.iter().find(|(_, done)| !done) {
        return Err(SchemaProblem::Unfinished(*v));
    }
    if let Some((v, _)) = KNOWN.iter().find(|(k, _)| !applied.iter().any(|(v, _)| v == k)) {
        return Err(SchemaProblem::Older(*v));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<(i64, bool)> {
        KNOWN.iter().map(|(v, _)| (*v, true)).collect()
    }

    #[test]
    fn every_known_version_passes() {
        assert_eq!(check(&all()), Ok(()));
    }

    #[test]
    fn an_unknown_newest_version_is_refused() {
        let mut applied = all();
        applied.push((20991231000000, true));
        assert_eq!(check(&applied), Err(SchemaProblem::Newer(20991231000000)));
        assert!(SchemaProblem::Newer(1).to_string().contains("newer version"));
    }

    #[test]
    fn an_unfinished_change_is_refused() {
        let mut applied = all();
        applied.last_mut().unwrap().1 = false;
        assert_eq!(check(&applied), Err(SchemaProblem::Unfinished(KNOWN.last().unwrap().0)));
    }

    #[test]
    fn an_older_library_is_refused() {
        let mut applied = all();
        applied.pop();
        assert_eq!(check(&applied), Err(SchemaProblem::Older(KNOWN.last().unwrap().0)));
    }

    /// When the earlier app adds a schema change, this list has to learn it too
    #[test]
    fn the_list_matches_the_earlier_apps_schema_files() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend/src-tauri/migrations");
        let Ok(entries) = std::fs::read_dir(&dir) else {
            // The earlier app is deleted in the last phase; then this list is the only record
            return;
        };
        let mut found: Vec<(i64, String)> = entries
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter_map(|name| {
                let stem = name.strip_suffix(".sql")?;
                let (v, desc) = stem.split_once('_')?;
                Some((v.parse().ok()?, desc.to_string()))
            })
            .collect();
        found.sort();
        let known: Vec<(i64, String)> = KNOWN.iter().map(|(v, d)| (*v, d.to_string())).collect();
        assert_eq!(found, known);
    }
}
