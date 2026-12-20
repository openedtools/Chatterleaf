// audio/transcription/engine.rs
//
// TranscriptionEngine enum and model initialization/validation logic.

use super::provider::TranscriptionProvider;
use log::{info, warn};
use std::sync::Arc;
use tauri::{AppHandle, Manager, Runtime};

// ============================================================================
// TRANSCRIPTION ENGINE ENUM
// ============================================================================

// Transcription engine abstraction to support multiple providers
pub enum TranscriptionEngine {
    Whisper(Arc<crate::whisper_engine::WhisperEngine>),  // Direct access (backward compat)
    Parakeet(Arc<crate::parakeet_engine::ParakeetEngine>), // Direct access (backward compat)
    Provider(Arc<dyn TranscriptionProvider>),  // Trait-based (preferred for new code)
    /// Live cloud transcription with the local model as fallback (plan Q3)
    Soniox(Arc<super::soniox::SonioxProvider>),
}

impl TranscriptionEngine {
    /// Check if the engine has a model loaded
    pub async fn is_model_loaded(&self) -> bool {
        match self {
            Self::Whisper(engine) => engine.is_model_loaded().await,
            Self::Parakeet(engine) => engine.is_model_loaded().await,
            Self::Provider(provider) => provider.is_model_loaded().await,
            Self::Soniox(provider) => provider.is_model_loaded().await,
        }
    }

    /// Get the current model name
    pub async fn get_current_model(&self) -> Option<String> {
        match self {
            Self::Whisper(engine) => engine.get_current_model().await,
            Self::Parakeet(engine) => engine.get_current_model().await,
            Self::Provider(provider) => provider.get_current_model().await,
            Self::Soniox(provider) => provider.get_current_model().await,
        }
    }

    /// Get the provider name for logging
    pub fn provider_name(&self) -> &str {
        match self {
            Self::Whisper(_) => "Whisper (direct)",
            Self::Parakeet(_) => "Parakeet (direct)",
            Self::Provider(provider) => provider.provider_name(),
            Self::Soniox(provider) => provider.provider_name(),
        }
    }
}

// ============================================================================
// MODEL VALIDATION AND INITIALIZATION
// ============================================================================

/// Validate that transcription models (Whisper or Parakeet) are ready before starting recording
pub async fn validate_transcription_model_ready<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    // Check transcript configuration to determine which engine to validate
    let config = match crate::api::api::api_get_transcript_config(
        app.clone(),
        app.clone().state(),
        None,
    )
    .await
    {
        Ok(Some(config)) => {
            info!(
                "📝 Found transcript config - provider: {}, model: {}",
                config.provider, config.model
            );
            config
        }
        Ok(None) => {
            info!("📝 No transcript config found, defaulting to parakeet");
            crate::api::api::TranscriptConfig {
                provider: "parakeet".to_string(),
                model: crate::config::DEFAULT_PARAKEET_MODEL.to_string(),
                api_key: None,
            }
        }
        Err(e) => {
            warn!("⚠️ Failed to get transcript config: {}, defaulting to parakeet", e);
            crate::api::api::TranscriptConfig {
                provider: "parakeet".to_string(),
                model: crate::config::DEFAULT_PARAKEET_MODEL.to_string(),
                api_key: None,
            }
        }
    };

    // Validate based on provider
    match config.provider.as_str() {
        "localWhisper" => {
            info!("🔍 Validating Whisper model...");
            // Ensure whisper engine is initialized first
            if let Err(init_error) = crate::whisper_engine::commands::whisper_init().await {
                warn!("❌ Failed to initialize Whisper engine: {}", init_error);
                return Err(format!(
                    "Failed to initialize speech recognition: {}",
                    init_error
                ));
            }

            // Call the whisper validation command with config support
            match crate::whisper_engine::commands::whisper_validate_model_ready_with_config(app).await {
                Ok(model_name) => {
                    info!("✅ Whisper model validation successful: {} is ready", model_name);
                    Ok(())
                }
                Err(e) => {
                    warn!("❌ Whisper model validation failed: {}", e);
                    Err(e)
                }
            }
        }
        "parakeet" => {
            info!("🔍 Validating Parakeet model...");
            // Ensure parakeet engine is initialized first
            if let Err(init_error) = crate::parakeet_engine::commands::parakeet_init().await {
                warn!("❌ Failed to initialize Parakeet engine: {}", init_error);
                return Err(format!(
                    "Failed to initialize Parakeet speech recognition: {}",
                    init_error
                ));
            }

            // Use the validation command that includes auto-discovery and loading
            // This matches the Whisper behavior for consistency
            match crate::parakeet_engine::commands::parakeet_validate_model_ready_with_config(app).await {
                Ok(model_name) => {
                    info!("✅ Parakeet model validation successful: {} is ready", model_name);
                    Ok(())
                }
                Err(e) => {
                    warn!("❌ Parakeet model validation failed: {}", e);
                    Err(e)
                }
            }
        }
        "soniox" => {
            // Live cloud transcription (plan Q3). The local model is loaded too: it is the
            // fallback for a line Soniox cannot finish, and the engine for the whole recording
            // when the cloud switch is off or no key is saved.
            let local = async {
                crate::parakeet_engine::commands::parakeet_init().await?;
                crate::parakeet_engine::commands::parakeet_validate_model_ready_with_config(app).await
            }
            .await;
            match (soniox_usable().await, local) {
                (Ok(()), Ok(_)) => Ok(()),
                (Ok(()), Err(e)) => {
                    warn!("Soniox: the local fallback model is not ready ({}); a line Soniox cannot finish will be lost", e);
                    Ok(())
                }
                (Err(_), Ok(_)) => Ok(()),
                (Err(why), Err(e)) => Err(format!("{why}, and the local speech model is not ready: {e}")),
            }
        }
        other => {
            warn!("❌ Unsupported transcription provider for local recording: {}", other);
            Err(format!(
                "Provider '{}' is not supported for local transcription. Please select 'localWhisper' or 'parakeet'.",
                other
            ))
        }
    }
}

/// Readies the speech model for a new recording. A local model loads alongside the recording when
/// audio is kept, so the microphone starts at once (owner report 2026-12-19); Transcript only,
/// Soniox and anything else are checked before the start, as before. See `model_start`.
pub async fn ready_model_for_recording<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<super::model_start::ModelReadiness, String> {
    let provider = crate::api::api::api_get_transcript_config(app.clone(), app.clone().state(), None)
        .await
        .ok()
        .flatten()
        .map(|c| c.provider)
        .unwrap_or_else(|| "parakeet".to_string());
    // Fail closed like the start paths: without the preferences no audio is kept
    let keeps_audio = crate::audio::recording_preferences::will_save_audio(
        crate::audio::recording_preferences::load_recording_preferences(app).await.ok().as_ref(),
    );
    let alongside = super::model_start::model_loads_alongside(&provider, keeps_audio);
    info!("Speech model for this recording: {} ({})", provider, if alongside { "loads alongside" } else { "checked first" });
    let app = app.clone();
    super::model_start::prepare_model(alongside, async move { validate_transcription_model_ready(&app).await }).await
}

/// Get or initialize the appropriate transcription engine based on provider configuration
pub async fn get_or_init_transcription_engine<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<TranscriptionEngine, String> {
    // Get provider configuration from API
    let config = match crate::api::api::api_get_transcript_config(
        app.clone(),
        app.clone().state(),
        None,
    )
    .await
    {
        Ok(Some(config)) => {
            info!(
                "📝 Transcript config - provider: {}, model: {}",
                config.provider, config.model
            );
            config
        }
        Ok(None) => {
            info!("📝 No transcript config found, defaulting to parakeet");
            crate::api::api::TranscriptConfig {
                provider: "parakeet".to_string(),
                model: crate::config::DEFAULT_PARAKEET_MODEL.to_string(),
                api_key: None,
            }
        }
        Err(e) => {
            warn!("⚠️ Failed to get transcript config: {}, defaulting to parakeet", e);
            crate::api::api::TranscriptConfig {
                provider: "parakeet".to_string(),
                model: crate::config::DEFAULT_PARAKEET_MODEL.to_string(),
                api_key: None,
            }
        }
    };

    // Initialize the appropriate engine based on provider
    match config.provider.as_str() {
        "parakeet" => {
            info!("🦜 Initializing Parakeet transcription engine");

            // Get Parakeet engine
            let engine = {
                let guard = crate::parakeet_engine::commands::PARAKEET_ENGINE
                    .lock()
                    .unwrap();
                guard.as_ref().cloned()
            };

            match engine {
                Some(engine) => {
                    // Check if model is loaded
                    if engine.is_model_loaded().await {
                        let model_name = engine.get_current_model().await
                            .unwrap_or_else(|| "unknown".to_string());
                        info!("✅ Parakeet model '{}' already loaded", model_name);
                        Ok(TranscriptionEngine::Parakeet(engine))
                    } else {
                        Err("Parakeet engine initialized but no model loaded. This should not happen after validation.".to_string())
                    }
                }
                None => {
                    Err("Parakeet engine not initialized. This should not happen after validation.".to_string())
                }
            }
        }
        "soniox" => match soniox_usable().await {
            Ok(()) => Ok(TranscriptionEngine::Soniox(soniox_engine(app).await)),
            Err(why) => {
                use tauri::Emitter;
                let _ = app.emit("transcription-warning", format!("{why}, so this recording is transcribed on this computer."));
                loaded_parakeet().await.map(TranscriptionEngine::Parakeet)
            }
        },
        "localWhisper" | _ => {
            info!("🎤 Initializing Whisper transcription engine");
            let whisper_engine = get_or_init_whisper(app).await?;
            Ok(TranscriptionEngine::Whisper(whisper_engine))
        }
    }
}

/// Get or initialize transcription engine using API configuration
/// Returns Whisper engine if provider is localWhisper, otherwise returns error for non-Whisper providers
pub async fn get_or_init_whisper<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Arc<crate::whisper_engine::WhisperEngine>, String> {
    // Check if engine already exists and has a model loaded
    let existing_engine = {
        let engine_guard = crate::whisper_engine::commands::WHISPER_ENGINE
            .lock()
            .unwrap();
        engine_guard.as_ref().cloned()
    };

    if let Some(engine) = existing_engine {
        // Check if a model is already loaded
        if engine.is_model_loaded().await {
            let current_model = engine
                .get_current_model()
                .await
                .unwrap_or_else(|| "unknown".to_string());

            // NEW: Check if loaded model matches saved config
            let configured_model = match crate::api::api::api_get_transcript_config(
                app.clone(),
                app.clone().state(),
                None,
            )
            .await
            {
                Ok(Some(config)) => {
                    info!(
                        "📝 Saved transcript config - provider: {}, model: {}",
                        config.provider, config.model
                    );
                    if config.provider == "localWhisper" && !config.model.is_empty() {
                        Some(config.model)
                    } else {
                        None
                    }
                }
                Ok(None) => {
                    info!("📝 No transcript config found in database");
                    None
                }
                Err(e) => {
                    warn!("⚠️ Failed to get transcript config: {}", e);
                    None
                }
            };

            // If loaded model matches config, reuse it
            if let Some(ref expected_model) = configured_model {
                if current_model == *expected_model {
                    info!(
                        "✅ Loaded model '{}' matches saved config, reusing",
                        current_model
                    );
                    return Ok(engine);
                } else {
                    info!(
                        "🔄 Loaded model '{}' doesn't match saved config '{}', reloading correct model...",
                        current_model, expected_model
                    );
                    // Unload the incorrect model
                    engine.unload_model().await;
                    info!("📉 Unloaded incorrect model '{}'", current_model);
                    // Continue to model loading logic below
                }
            } else {
                // No specific config saved, accept currently loaded model
                info!(
                    "✅ No specific model configured, using currently loaded model: '{}'",
                    current_model
                );
                return Ok(engine);
            }
        } else {
            info!("🔄 Whisper engine exists but no model loaded, will load model from config");
        }
    }

    // Initialize new engine if needed
    info!("Initializing Whisper engine");

    // First ensure the engine is initialized
    if let Err(e) = crate::whisper_engine::commands::whisper_init().await {
        return Err(format!("Failed to initialize Whisper engine: {}", e));
    }

    // Get the engine reference
    let engine = {
        let engine_guard = crate::whisper_engine::commands::WHISPER_ENGINE
            .lock()
            .unwrap();
        engine_guard
            .as_ref()
            .cloned()
            .ok_or("Failed to get initialized engine")?
    };

    // Get model configuration from API
    let model_to_load =
        match crate::api::api::api_get_transcript_config(app.clone(), app.clone().state(), None)
            .await
        {
            Ok(Some(config)) => {
                info!(
                    "Got transcript config from API - provider: {}, model: {}",
                    config.provider, config.model
                );
                if config.provider == "localWhisper" {
                    info!("Using model from API config: {}", config.model);
                    config.model
                } else {
                    // Non-Whisper provider (e.g., parakeet) - this function shouldn't be called
                    return Err(format!(
                        "Cannot initialize Whisper engine: Config uses '{}' provider. This is a bug in the transcription task initialization.",
                        config.provider
                    ));
                }
            }
            Ok(None) => {
                info!("No transcript config found in API, falling back to 'small'");
                "small".to_string()
            }
            Err(e) => {
                warn!(
                    "Failed to get transcript config from API: {}, falling back to 'small'",
                    e
                );
                "small".to_string()
            }
        };

    info!("Selected model to load: {}", model_to_load);

    // Discover available models to check if the desired model is downloaded
    let models = engine
        .discover_models()
        .await
        .map_err(|e| format!("Failed to discover models: {}", e))?;

    info!("Discovered {} models", models.len());
    for model in &models {
        // log-ok: an app data, model or tool path; no meeting data
        info!(
            "Model: {} - Status: {:?} - Path: {}",
            model.name,
            model.status,
            model.path.display()
        );
    }

    // Check if the desired model is available
    let model_info = models.iter().find(|model| model.name == model_to_load);

    if model_info.is_none() {
        info!(
            "Model '{}' not found in discovered models. Available models: {:?}",
            model_to_load,
            models.iter().map(|m| &m.name).collect::<Vec<_>>()
        );
    }

    match model_info {
        Some(model) => {
            match model.status {
                crate::whisper_engine::ModelStatus::Available => {
                    info!("Loading model: {}", model_to_load);
                    engine
                        .load_model(&model_to_load)
                        .await
                        .map_err(|e| format!("Failed to load model '{}': {}", model_to_load, e))?;
                    info!("✅ Model '{}' loaded successfully", model_to_load);
                }
                crate::whisper_engine::ModelStatus::Missing => {
                    return Err(format!(
                        "Model '{}' is not downloaded. Please download it first from the settings.",
                        model_to_load
                    ));
                }
                crate::whisper_engine::ModelStatus::Downloading { progress } => {
                    return Err(format!("Model '{}' is currently downloading ({}%). Please wait for it to complete.", model_to_load, progress));
                }
                crate::whisper_engine::ModelStatus::Error(ref err) => {
                    return Err(format!("Model '{}' has an error: {}. Please check the model or try downloading it again.", model_to_load, err));
                }
                crate::whisper_engine::ModelStatus::Corrupted { .. } => {
                    return Err(format!("Model '{}' is corrupted. Please delete it and download again from the settings.", model_to_load));
                }
            }
        }
        None => {
            // Check if we have any available models and try to load the first one
            let available_models: Vec<_> = models
                .iter()
                .filter(|m| matches!(m.status, crate::whisper_engine::ModelStatus::Available))
                .collect();

            if let Some(fallback_model) = available_models.first() {
                warn!(
                    "Model '{}' not found, falling back to available model: '{}'",
                    model_to_load, fallback_model.name
                );
                engine.load_model(&fallback_model.name).await.map_err(|e| {
                    format!(
                        "Failed to load fallback model '{}': {}",
                        fallback_model.name, e
                    )
                })?;
                info!(
                    "✅ Fallback model '{}' loaded successfully",
                    fallback_model.name
                );
            } else {
                return Err(format!("Model '{}' is not supported and no other models are available. Please download a model from the settings.", model_to_load));
            }
        }
    }

    Ok(engine)
}

/// When the app opens: load Parakeet in the background, so the first recording does not wait
/// for it (plan PL3). Only when it is the chosen engine and "Keep the speech model ready" is on.
pub fn preload_speech_model<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    use tauri::Manager;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // The database opens during start-up; wait for it
        for _ in 0..60 {
            if app.try_state::<crate::state::AppState>().is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        if app.try_state::<crate::state::AppState>().is_none() {
            return;
        }
        let keep = crate::audio::recording_preferences::load_recording_preferences(&app).await.map(|p| p.keep_speech_model_ready).unwrap_or(true);
        let provider = crate::api::api::api_get_transcript_config(app.clone(), app.state(), None).await.ok().flatten().map(|c| c.provider);
        if !keep || provider.as_deref() != Some("parakeet") {
            return;
        }
        if crate::parakeet_engine::commands::parakeet_init().await.is_err() {
            return;
        }
        match crate::parakeet_engine::commands::parakeet_validate_model_ready_with_config(&app).await {
            Ok(model) => log::info!("Speech model {} loaded in the background", model),
            Err(e) => log::info!("Speech model not loaded in the background: {}", e),
        }
    });
}

/// Soniox for this recording (plan Q3): connected now, with the loaded Parakeet model as the
/// fallback. If Soniox cannot be reached the recording is transcribed locally and the person is
/// told once.
async fn soniox_engine<R: Runtime>(app: &AppHandle<R>) -> Arc<super::soniox::SonioxProvider> {
    use super::soniox::{LocalFallback, PreviewSink, SonioxProvider, SonioxSession};
    use tauri::Emitter;
    let local: LocalFallback = Arc::new(|samples: Vec<f32>| {
        Box::pin(async move {
            let engine = crate::parakeet_engine::commands::PARAKEET_ENGINE.lock().ok().and_then(|g| g.as_ref().cloned());
            match engine {
                Some(engine) if engine.is_model_loaded().await => {
                    engine.transcribe_audio(samples).await.map(|t| t.trim().to_string()).map_err(|e| e.to_string())
                }
                _ => Err("No local speech model is loaded, so this line could not be transcribed".to_string()),
            }
        })
    });
    let preview_app = app.clone();
    let on_preview: PreviewSink = Arc::new(move |text: String| {
        if !super::preview::enabled() {
            return;
        }
        let (audio_start_time, generation) = super::soniox::open_line();
        let update = super::preview::PreviewUpdate { text, audio_start_time, generation };
        let _ = preview_app.emit("transcript-preview", &update);
    });
    let key = crate::secrets::get_async(crate::secrets::account(super::soniox::KEY_SCOPE, super::soniox::KEY_PROVIDER))
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    let language = crate::get_language_preference_internal();
    // Without the local model a line Soniox cannot finish would be lost: say so now
    if loaded_parakeet().await.is_err() {
        let _ = app.emit(
            "transcription-warning",
            "The local speech model is not loaded, so if Soniox stops during this recording the rest will not be transcribed. Download Parakeet under Transcription to have a fallback.",
        );
    }
    match SonioxSession::connect(&key, language.as_deref(), on_preview).await {
        Ok(session) => {
            info!("Soniox: connected for live transcription");
            Arc::new(SonioxProvider::new(session, local))
        }
        Err(why) => {
            warn!("Soniox: {}", why);
            Arc::new(SonioxProvider::local_only(why, local))
        }
    }
}

/// Whether Soniox can be used now: the cloud switch is on and a key is saved.
async fn soniox_usable() -> Result<(), String> {
    if !crate::cloud::cloud_allowed() {
        return Err("Soniox is chosen but sending data to cloud services is off".to_string());
    }
    let key = crate::secrets::get_async(crate::secrets::account(super::soniox::KEY_SCOPE, super::soniox::KEY_PROVIDER)).await.ok().flatten();
    if key.map_or(true, |k| k.trim().is_empty()) {
        return Err("Soniox is chosen but no Soniox key is saved".to_string());
    }
    Ok(())
}

async fn loaded_parakeet() -> Result<Arc<crate::parakeet_engine::ParakeetEngine>, String> {
    let engine = crate::parakeet_engine::commands::PARAKEET_ENGINE.lock().ok().and_then(|g| g.as_ref().cloned());
    match engine {
        Some(engine) if engine.is_model_loaded().await => Ok(engine),
        _ => Err("The local speech model is not loaded".to_string()),
    }
}
