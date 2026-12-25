//! The cloud switch for someone who used a cloud service before there was a switch (spec
//! F-MOD-5). Decided once, when the library has no `cloud_settings` row yet: with a cloud service
//! chosen and its key saved, the switch starts on and a notice names the service until it is
//! answered; otherwise it starts off. Either app may have decided, and the notice either wrote is
//! shown here, in the earlier app's column (`cloud_settings.notice`).

use std::sync::Arc;

use anyhow::Result;

use crate::library::Library;
use crate::providers::{self, ProviderInfo};
use crate::summary::commands::Ai;

impl Library {
    /// The cloud service chosen, when nobody has decided the switch yet; None when it is decided or
    /// there is nothing to tell (no row already reads as off, and a service cannot be chosen
    /// while it is off).
    pub async fn cloud_undecided(&self) -> Result<Option<&'static ProviderInfo>> {
        let there: Option<(i64,)> = sqlx::query_as("SELECT id FROM cloud_settings WHERE id = 1")
            .fetch_optional(&self.pool)
            .await?;
        if there.is_some() {
            return Ok(None);
        }
        let chosen = self.ai_choice().await?.provider;
        Ok(chosen.as_deref().and_then(providers::provider).filter(|p| p.cloud))
    }

    /// Decides the switch once: on, with the notice, when the service was in use (its key is saved)
    pub async fn decide_cloud(&self, service: &ProviderInfo, has_key: bool) -> Result<()> {
        sqlx::query("INSERT OR IGNORE INTO cloud_settings (id, allow_cloud, notice) VALUES (1, ?, ?)")
            .bind(has_key as i64)
            .bind(has_key.then_some(service.label))
            .execute(self.writer().await?)
            .await?;
        Ok(())
    }

    /// The service the notice names, until it is answered. None once the switch is off.
    pub async fn cloud_notice(&self) -> Result<Option<String>> {
        let row: Option<(Option<String>,)> = sqlx::query_as("SELECT notice FROM cloud_settings WHERE id = 1 AND allow_cloud = 1")
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.and_then(|(n,)| n).filter(|n| !n.trim().is_empty()))
    }

    /// The notice was answered: never shown again
    pub async fn cloud_notice_seen(&self) -> Result<()> {
        sqlx::query("UPDATE cloud_settings SET notice = NULL WHERE id = 1")
            .execute(self.writer().await?)
            .await?;
        Ok(())
    }
}

fn library<'a>(state: &'a tauri::State<'_, crate::State>) -> Result<&'a Arc<Library>, String> {
    state.0.as_ref().map_err(Clone::clone)
}

#[tauri::command]
pub async fn cloud_notice(state: tauri::State<'_, crate::State>, ai: tauri::State<'_, Arc<Ai>>) -> Result<Option<String>, String> {
    let library = library(&state)?;
    match library.cloud_undecided().await {
        Ok(Some(service)) => match ai.has_key(service.id).await {
            Ok(has_key) => {
                if let Err(e) = library.decide_cloud(service, has_key).await {
                    eprintln!("cloud: the switch was not decided: {e:#}");
                }
            }
            // A credential store that cannot be read now decides nothing; the next start asks again
            Err(e) => eprintln!("cloud: the switch is decided later: {e}"),
        },
        Ok(None) => {}
        Err(e) => eprintln!("cloud: the switch was not read: {e:#}"),
    }
    library.cloud_notice().await.map_err(|e| {
        eprintln!("cloud: the notice was not read: {e:#}");
        "The cloud setting could not be read.".to_string()
    })
}

/// Answers the notice: keep the switch on, or turn it off
#[tauri::command]
pub async fn cloud_notice_answer(state: tauri::State<'_, crate::State>, ai: tauri::State<'_, Arc<Ai>>, keep_on: bool) -> Result<(), String> {
    let library = library(&state)?;
    let answered = async {
        if !keep_on {
            ai.allow_cloud(library, false).await?;
        }
        library.cloud_notice_seen().await
    };
    answered.await.map_err(|e| {
        eprintln!("cloud: the answer was not saved: {e:#}");
        "The choice could not be saved.".to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn undecided(provider: &str) -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("meeting_minutes.sqlite");
        crate::sample::create(&path).await.unwrap();
        let library = Library::open(&path).await.unwrap();
        let pool = library.writer().await.unwrap();
        sqlx::query("DELETE FROM cloud_settings").execute(pool).await.unwrap();
        library.save_ai_choice(provider, "a-model", None, None).await.unwrap();
        (dir, library)
    }

    #[tokio::test]
    async fn someone_who_used_a_cloud_service_is_told_once_and_the_switch_starts_on() {
        let (_dir, library) = undecided("claude").await;
        let service = library.cloud_undecided().await.unwrap().unwrap();
        assert_eq!(service.id, "claude");
        library.decide_cloud(service, true).await.unwrap();
        assert!(library.ai_choice().await.unwrap().allow_cloud);
        assert_eq!(library.cloud_notice().await.unwrap().as_deref(), Some("Claude"));
        library.cloud_notice_seen().await.unwrap();
        assert_eq!(library.cloud_notice().await.unwrap(), None);
        // Decided for good: the next start asks nothing, and a second answer changes nothing
        assert!(library.cloud_undecided().await.unwrap().is_none());
        library.decide_cloud(service, false).await.unwrap();
        assert!(library.ai_choice().await.unwrap().allow_cloud);
        // Turned off with the notice still there: nothing more is said
        library.set_allow_cloud(false).await.unwrap();
        assert_eq!(library.cloud_notice().await.unwrap(), None);
        library.close().await;
    }

    #[tokio::test]
    async fn without_a_key_or_with_a_local_model_the_switch_starts_off_and_nothing_is_said() {
        let (_dir, library) = undecided("claude").await;
        let service = library.cloud_undecided().await.unwrap().unwrap();
        library.decide_cloud(service, false).await.unwrap();
        assert!(!library.ai_choice().await.unwrap().allow_cloud);
        assert_eq!(library.cloud_notice().await.unwrap(), None);
        library.close().await;

        let (_dir, library) = undecided("ollama").await;
        assert!(library.cloud_undecided().await.unwrap().is_none());
        assert!(!library.ai_choice().await.unwrap().allow_cloud);
        library.close().await;
    }
}
