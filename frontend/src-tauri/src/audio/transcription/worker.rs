// audio/transcription/worker.rs
//
// Parallel transcription worker pool and chunk processing logic.

use super::engine::TranscriptionEngine;
use super::provider::TranscriptionError;
use crate::audio::AudioChunk;
use log::{error, info, warn};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Runtime};

// Sequence counter for transcript updates
static SEQUENCE_COUNTER: AtomicU64 = AtomicU64::new(0);

// Speech detection flag - reset per recording session
static SPEECH_DETECTED_EMITTED: AtomicBool = AtomicBool::new(false);

/// Reset the speech detected flag for a new recording session
pub fn reset_speech_detected_flag() {
    SPEECH_DETECTED_EMITTED.store(false, Ordering::SeqCst);
    info!("🔍 SPEECH_DETECTED_EMITTED reset to: {}", SPEECH_DETECTED_EMITTED.load(Ordering::SeqCst));
}

/// Returns true if the transcript text is non-trivial and should be emitted.
/// Filters empty/whitespace-only text; no confidence gating is applied.
fn should_emit_transcript(text: &str) -> bool {
    !text.trim().is_empty()
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TranscriptUpdate {
    pub text: String,
    pub timestamp: String, // Wall-clock time for reference (e.g., "14:30:05")
    pub source: String,
    pub sequence_id: u64,
    pub chunk_start_time: f64, // Legacy field, kept for compatibility
    pub is_partial: bool,
    pub confidence: f32,
    // NEW: Recording-relative timestamps for playback sync
    pub audio_start_time: f64, // Seconds from recording start (e.g., 125.3)
    pub audio_end_time: f64,   // Seconds from recording start (e.g., 128.6)
    pub duration: f64,          // Segment duration in seconds (e.g., 3.3)
}

// NOTE: get_transcript_history and get_recording_meeting_name functions
// have been moved to recording_commands.rs where they have access to RECORDING_MANAGER

/// Optimized parallel transcription task ensuring ZERO chunk loss
pub fn start_transcription_task<R: Runtime>(
    app: AppHandle<R>,
    transcription_receiver: tokio::sync::mpsc::UnboundedReceiver<AudioChunk>,
    model_readiness: super::model_start::ModelReadiness,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        info!("🚀 Starting optimized parallel transcription task - guaranteeing zero chunk loss");
        super::backlog::reset();
        // "Show words as they are spoken" (PP6), on unless turned off
        super::preview::reset();
        super::soniox::reset_labels();
        super::preview::set_enabled(
            crate::audio::recording_preferences::load_recording_preferences(&app)
                .await
                .map(|p| p.live_preview)
                .unwrap_or(true),
        );

        // A local model may still be loading alongside the recording (owner report 2026-12-19).
        // The audio is already being captured and saved; speech waits in `transcription_receiver`
        // and is transcribed once the model is ready, so no words are lost.
        let note_app = app.clone();
        let ready = super::model_start::wait_for_model(model_readiness, move || {
            info!("Speech model still loading; the recording goes on and speech waits for it");
            super::model_start::set_loading(true);
            let _ = note_app.emit("speech-model-loading", ());
        })
        .await;
        if super::model_start::set_loading(false) {
            let _ = app.emit("speech-model-ready", ());
        }
        if let Err(e) = ready {
            // The model cannot be loaded at all (damaged or removed). Stop, as the check before
            // the start used to refuse, and keep the audio recorded so far with the meeting.
            error!("Speech model could not be loaded for this recording: {}", e);
            let _ = app.emit("transcription-error", serde_json::json!({
                "error": e,
                "userMessage": format!("Recording stopped: {}", e),
                "actionable": false,
                "phase": "startup"
            }));
            crate::audio::recording_commands::stop_after_failed_model(app.clone());
            return;
        }

        // Initialize transcription engine (Whisper or Parakeet based on config)
        let transcription_engine = match super::engine::get_or_init_transcription_engine(&app).await {
            Ok(engine) => engine,
            Err(e) => {
                error!("Failed to initialize transcription engine: {}", e);
                let _ = app.emit("transcription-error", serde_json::json!({
                    "error": e,
                    "userMessage": "Recording failed: Unable to initialize speech recognition. Please check your model settings.",
                    "actionable": true,
                    "phase": "active"
                }));
                return;
            }
        };

        // Create parallel workers for faster processing while preserving ALL chunks
        const NUM_WORKERS: usize = 1; // Serial processing ensures transcripts emit in chronological order
        let (work_sender, work_receiver) = tokio::sync::mpsc::unbounded_channel::<AudioChunk>();
        let work_receiver = Arc::new(tokio::sync::Mutex::new(work_receiver));

        // Track completion: AtomicU64 for chunks queued, AtomicU64 for chunks completed
        let chunks_queued = Arc::new(AtomicU64::new(0));
        let chunks_completed = Arc::new(AtomicU64::new(0));
        let input_finished = Arc::new(AtomicBool::new(false));

        info!("📊 Starting {} transcription worker{} (serial mode for ordered emission)", NUM_WORKERS, if NUM_WORKERS == 1 { "" } else { "s" });

        // Spawn worker tasks
        let mut worker_handles = Vec::new();
        for worker_id in 0..NUM_WORKERS {
            let engine_clone = match &transcription_engine {
                TranscriptionEngine::Whisper(e) => TranscriptionEngine::Whisper(e.clone()),
                TranscriptionEngine::Parakeet(e) => TranscriptionEngine::Parakeet(e.clone()),
                TranscriptionEngine::Provider(p) => TranscriptionEngine::Provider(p.clone()),
                TranscriptionEngine::Soniox(p) => TranscriptionEngine::Soniox(p.clone()),
            };
            let app_clone = app.clone();
            let work_receiver_clone = work_receiver.clone();
            let chunks_completed_clone = chunks_completed.clone();
            let input_finished_clone = input_finished.clone();
            let chunks_queued_clone = chunks_queued.clone();

            let worker_handle = tokio::spawn(async move {
                info!("👷 Worker {} started", worker_id);

                // PRE-VALIDATE model state to avoid repeated async calls per chunk
                let initial_model_loaded = engine_clone.is_model_loaded().await;
                let current_model = engine_clone
                    .get_current_model()
                    .await
                    .unwrap_or_else(|| "unknown".to_string());

                let engine_name = engine_clone.provider_name();

                if initial_model_loaded {
                    info!(
                        "✅ Worker {} pre-validation: {} model '{}' is loaded and ready",
                        worker_id, engine_name, current_model
                    );
                } else {
                    warn!("⚠️ Worker {} pre-validation: {} model not loaded - chunks may be skipped", worker_id, engine_name);
                }

                loop {
                    // Try to get a chunk to process. Final lines always come first; a live
                    // preview (PP6) runs only when none is waiting.
                    let next = {
                        let mut receiver = work_receiver_clone.lock().await;
                        tokio::select! {
                            biased;
                            chunk = receiver.recv() => Some(chunk),
                            _ = super::preview::wait() => None,
                        }
                    };
                    let Some(chunk) = next else {
                        run_preview(&engine_clone, &app_clone, &chunks_queued_clone, &chunks_completed_clone).await;
                        continue;
                    };

                    match chunk {
                        Some(chunk) => {
                            // Leaves the backlog however this chunk's processing ends (F-QA-5)
                            let _backlog = super::backlog::Taken::new(super::backlog::chunk_milliseconds(chunk.data.len(), chunk.sample_rate));
                            // PERFORMANCE OPTIMIZATION: Reduce logging in hot path
                            // Only log every 10th chunk per worker to reduce I/O overhead
                            let should_log_this_chunk = chunk.chunk_id % 10 == 0;

                            if should_log_this_chunk {
                                info!(
                                    "👷 Worker {} processing chunk {} with {} samples",
                                    worker_id,
                                    chunk.chunk_id,
                                    chunk.data.len()
                                );
                            }

                            let chunk_timestamp = chunk.timestamp;
                            let chunk_duration = chunk.data.len() as f64 / chunk.sample_rate as f64;

                            // A model unloaded mid-recording no longer drops the piece silently: it
                            // goes through the same path, so a draft shown for it is kept
                            let result = if engine_clone.is_model_loaded().await {
                                transcribe_chunk_with_provider(&engine_clone, chunk, &app_clone).await
                            } else {
                                warn!("⚠️ Worker {}: model not loaded for chunk {}", worker_id, chunk.chunk_id);
                                Err(TranscriptionError::ModelNotLoaded)
                            };
                            // A line closed: its preview goes, even when the line itself has no
                            // text (a cough, a filtered line, a failure) (PP6)
                            let _ = app_clone.emit("transcript-preview-clear", ());
                            // Words the person saw in the draft are never lost: a piece that comes
                            // back empty, or fails, keeps the draft's words (owner report 2026-12-01)
                            let draft = super::preview::take_shown(chunk_timestamp, chunk_duration);
                            let result = keep_draft_words(result, draft, worker_id);
                            match result
                            {
                                Ok((transcript, confidence_opt, is_partial)) => {
                                    let confidence_str = match confidence_opt {
                                        Some(c) => format!("{:.2}", c),
                                        None => "N/A".to_string(),
                                    };

                                    // The text itself is deliberately not logged: logs are visible in the console and may be shared
                                    // log-ok: character counts only
                                    info!("🔍 Worker {} transcription result: {} characters, confidence={}, partial={}",
                worker_id, transcript.chars().count(), confidence_str, is_partial);

                                    if should_emit_transcript(&transcript) {
                                        // PERFORMANCE: Only log transcription results, not every processing step
                                        // log-ok: character counts only
                                        info!("✅ Worker {} transcribed {} characters (confidence: {}, partial: {})",
                                              worker_id, transcript.chars().count(), confidence_str, is_partial);

                                        // Emit speech-detected event for frontend UX (only on first detection per session)
                                        // This is lightweight and provides better user feedback
                                        let current_flag = SPEECH_DETECTED_EMITTED.load(Ordering::SeqCst);
                                        info!("🔍 Checking speech-detected flag: current={}, will_emit={}", current_flag, !current_flag);

                                        if !current_flag {
                                            SPEECH_DETECTED_EMITTED.store(true, Ordering::SeqCst);
                                            match app_clone.emit("speech-detected", serde_json::json!({
                                                "message": "Speech activity detected"
                                            })) {
                                                Ok(_) => info!("🎤 ✅ First speech detected - successfully emitted speech-detected event"),
                                                Err(e) => error!("🎤 ❌ Failed to emit speech-detected event: {}", e),
                                            }
                                        } else {
                                            info!("🔍 Speech already detected in this session, not re-emitting");
                                        }

                                        // Generate sequence ID and calculate timestamps FIRST
                                        let sequence_id = SEQUENCE_COUNTER.fetch_add(1, Ordering::SeqCst);
                                        let audio_start_time = chunk_timestamp; // Already in seconds from recording start
                                        let audio_end_time = chunk_timestamp + chunk_duration;

                                        // Save structured transcript segment to recording manager (only final results)
                                        // Save ALL segments (partial and final) to ensure complete JSON
                                        // Create structured segment with full timestamp data
                                        // NOTE: This is now handled via the transcript-update event emission below
                                        // The recording_commands module listens to these events and saves them
                                        // This decouples the transcription worker from direct RECORDING_MANAGER access

                                        // Emit transcript update with NEW recording-relative timestamps

                                        let update = TranscriptUpdate {
                                            text: transcript,
                                            timestamp: format_current_timestamp(), // Wall-clock for reference
                                            source: "Audio".to_string(),
                                            sequence_id,
                                            chunk_start_time: chunk_timestamp, // Legacy compatibility
                                            is_partial,
                                            confidence: confidence_opt.unwrap_or(0.85), // Default for providers without confidence
                                            // NEW: Recording-relative timestamps for sync
                                            audio_start_time,
                                            audio_end_time,
                                            duration: chunk_duration,
                                        };

                                        if let Err(e) = app_clone.emit("transcript-update", &update)
                                        {
                                            error!(
                                                "Worker {}: Failed to emit transcript update: {}",
                                                worker_id, e
                                            );
                                        }
                                        // PERFORMANCE: Removed verbose logging of every emission
                                    }
                                }
                                Err(e) => {
                                    // Improved error handling with specific cases
                                    match e {
                                        TranscriptionError::AudioTooShort { .. } => {
                                            // Skip silently, this is expected for very short chunks
                                            info!("Worker {}: {}", worker_id, e);
                                            chunks_completed_clone.fetch_add(1, Ordering::SeqCst);
                                            continue;
                                        }
                                        TranscriptionError::ModelNotLoaded => {
                                            warn!("Worker {}: Model unloaded during transcription", worker_id);
                                            chunks_completed_clone.fetch_add(1, Ordering::SeqCst);
                                            continue;
                                        }
                                        _ => {
                                            warn!("Worker {}: Transcription failed: {}", worker_id, e);
                                            let _ = app_clone.emit("transcription-warning", e.to_string());
                                        }
                                    }
                                }
                            }

                            // Mark chunk as completed
                            let completed =
                                chunks_completed_clone.fetch_add(1, Ordering::SeqCst) + 1;
                            let queued = chunks_queued_clone.load(Ordering::SeqCst);

                            // PERFORMANCE: Only log progress every 5th chunk to reduce I/O overhead
                            if completed % 5 == 0 || should_log_this_chunk {
                                info!(
                                    "Worker {}: Progress {}/{} chunks ({:.1}%)",
                                    worker_id,
                                    completed,
                                    queued,
                                    (completed as f64 / queued.max(1) as f64 * 100.0)
                                );
                            }

                            // Emit progress event for frontend
                            let progress_percentage = if queued > 0 {
                                (completed as f64 / queued as f64 * 100.0) as u32
                            } else {
                                100
                            };

                            let _ = app_clone.emit("transcription-progress", serde_json::json!({
                                "worker_id": worker_id,
                                "chunks_completed": completed,
                                "chunks_queued": queued,
                                "progress_percentage": progress_percentage,
                                "message": format!("Worker {} processing... ({}/{})", worker_id, completed, queued)
                            }));
                        }
                        None => {
                            // No more chunks available
                            if input_finished_clone.load(Ordering::SeqCst) {
                                // Double-check that all queued chunks are actually completed
                                let final_queued = chunks_queued_clone.load(Ordering::SeqCst);
                                let final_completed = chunks_completed_clone.load(Ordering::SeqCst);

                                if final_completed >= final_queued {
                                    info!(
                                        "👷 Worker {} finishing - all {}/{} chunks processed",
                                        worker_id, final_completed, final_queued
                                    );
                                    break;
                                } else {
                                    warn!("👷 Worker {} detected potential chunk loss: {}/{} completed, waiting...", worker_id, final_completed, final_queued);
                                    // AGGRESSIVE POLLING: Reduced from 50ms to 5ms for faster chunk detection during shutdown
                                    tokio::time::sleep(tokio::time::Duration::from_millis(5)).await;
                                }
                            } else {
                                // AGGRESSIVE POLLING: Reduced from 10ms to 1ms for faster response during shutdown
                                tokio::time::sleep(tokio::time::Duration::from_millis(1)).await;
                            }
                        }
                    }
                }

                info!("👷 Worker {} completed", worker_id);
            });

            worker_handles.push(worker_handle);
        }

        // Main dispatcher: receive chunks and distribute to workers
        let mut receiver = transcription_receiver;
        while let Some(chunk) = receiver.recv().await {
            let queued = chunks_queued.fetch_add(1, Ordering::SeqCst) + 1;
            super::backlog::queued(super::backlog::chunk_milliseconds(chunk.data.len(), chunk.sample_rate));
            info!(
                "📥 Dispatching chunk {} to workers (total queued: {})",
                chunk.chunk_id, queued
            );

            if let Err(_) = work_sender.send(chunk) {
                error!("❌ Failed to send chunk to workers - this should not happen!");
                break;
            }
        }

        // Signal that input is finished
        input_finished.store(true, Ordering::SeqCst);
        drop(work_sender); // Close the channel to signal workers

        let total_chunks_queued = chunks_queued.load(Ordering::SeqCst);
        info!("📭 Input finished with {} total chunks queued. Waiting for all {} workers to complete...",
              total_chunks_queued, NUM_WORKERS);

        // Emit final chunk count to frontend
        let _ = app.emit("transcription-queue-complete", serde_json::json!({
            "total_chunks": total_chunks_queued,
            "message": format!("{} chunks queued for processing - waiting for completion", total_chunks_queued)
        }));

        // Wait for all workers to complete
        for (worker_id, handle) in worker_handles.into_iter().enumerate() {
            if let Err(e) = handle.await {
                error!("❌ Worker {} panicked: {:?}", worker_id, e);
            } else {
                info!("✅ Worker {} completed successfully", worker_id);
            }
        }

        // Final verification with retry logic to catch any stragglers
        let mut verification_attempts = 0;
        const MAX_VERIFICATION_ATTEMPTS: u32 = 10;

        loop {
            let final_queued = chunks_queued.load(Ordering::SeqCst);
            let final_completed = chunks_completed.load(Ordering::SeqCst);

            if final_queued == final_completed {
                info!(
                    "🎉 ALL {} chunks processed successfully - ZERO chunks lost!",
                    final_completed
                );
                break;
            } else if verification_attempts < MAX_VERIFICATION_ATTEMPTS {
                verification_attempts += 1;
                warn!("⚠️ Chunk count mismatch (attempt {}): {} queued, {} completed - waiting for stragglers...",
                     verification_attempts, final_queued, final_completed);

                // Wait a bit for any remaining chunks to be processed
                tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
            } else {
                error!(
                    "❌ CRITICAL: After {} attempts, chunk loss detected: {} queued, {} completed",
                    MAX_VERIFICATION_ATTEMPTS, final_queued, final_completed
                );

                // Emit critical error event
                let _ = app.emit(
                    "transcript-chunk-loss-detected",
                    serde_json::json!({
                        "chunks_queued": final_queued,
                        "chunks_completed": final_completed,
                        "chunks_lost": final_queued - final_completed,
                        "message": "Some transcript chunks may have been lost during shutdown"
                    }),
                );
                break;
            }
        }

        // Nothing waits any more, even if a worker stopped early (F-QA-5)
        super::backlog::reset();
        info!("✅ Parallel transcription task completed - all workers finished, ready for model unload");
    })
}

/// Transcribe the newest live preview (PP6) and emit it, unless a final line is waiting or the
/// line closed meanwhile. Failures are quiet: the final line follows anyway.
async fn run_preview<R: Runtime>(
    engine: &TranscriptionEngine,
    app: &AppHandle<R>,
    queued: &AtomicU64,
    completed: &AtomicU64,
) {
    let Some(request) = super::preview::take() else { return };
    if queued.load(Ordering::SeqCst) > completed.load(Ordering::SeqCst) || !super::preview::is_current(request.generation) {
        return;
    }
    if !super::preview::engine_has_room() {
        return;
    }
    // Soniox streams the open line and shows its own words as they arrive (plan Q3)
    if let TranscriptionEngine::Soniox(soniox) = engine {
        soniox.preview(request.start_secs, request.generation, &request.samples);
        if let Some(notice) = soniox.take_notice() {
            let _ = app.emit("transcription-warning", notice);
        }
        return;
    }
    let started = std::time::Instant::now();
    let language = crate::get_language_preference_internal();
    let text = match engine {
        TranscriptionEngine::Whisper(e) => e.transcribe_audio_with_confidence(request.samples, language).await.map(|(t, _, _)| t).map_err(|e| e.to_string()),
        TranscriptionEngine::Parakeet(e) => e.transcribe_audio(request.samples).await.map_err(|e| e.to_string()),
        TranscriptionEngine::Provider(p) => p.transcribe(request.samples, language).await.map(|r| r.text).map_err(|e| e.to_string()),
        TranscriptionEngine::Soniox(_) => return,
    };
    super::preview::took(started.elapsed());
    let text = match text {
        Ok(t) => t.trim().to_string(),
        Err(e) => {
            log::debug!("Live preview skipped: {}", e);
            return;
        }
    };
    if text.is_empty() || !super::preview::is_current(request.generation) {
        return;
    }
    super::preview::shown(request.start_secs, &text);
    let update = super::preview::PreviewUpdate { text, audio_start_time: request.start_secs, generation: request.generation };
    if let Err(e) = app.emit("transcript-preview", &update) {
        warn!("Failed to emit a live preview: {}", e);
    }
}

/// Transcribe audio chunk using the appropriate provider (Whisper, Parakeet, or trait-based)
/// Returns: (text, confidence Option, is_partial)
/// The final result for a piece, or the draft shown for it when the final text is empty or the
/// engine failed: what the person saw stays in the transcript.
fn keep_draft_words(
    result: std::result::Result<(String, Option<f32>, bool), TranscriptionError>,
    draft: Option<String>,
    worker_id: usize,
) -> std::result::Result<(String, Option<f32>, bool), TranscriptionError> {
    let Some(draft) = draft.filter(|d| !d.trim().is_empty()) else { return result };
    match result {
        Ok((text, confidence, partial)) if text.trim().is_empty() => {
            // log-ok: counts only
            warn!("Worker {}: a finished piece came back empty; keeping its draft ({} characters)", worker_id, draft.chars().count());
            Ok((draft, confidence, partial))
        }
        Err(TranscriptionError::AudioTooShort { .. }) | Err(TranscriptionError::ModelNotLoaded) | Err(TranscriptionError::EngineFailed(_)) => {
            // log-ok: counts only
            warn!("Worker {}: a finished piece failed; keeping its draft ({} characters)", worker_id, draft.chars().count());
            Ok((draft, None, false))
        }
        other => other,
    }
}

async fn transcribe_chunk_with_provider<R: Runtime>(
    engine: &TranscriptionEngine,
    chunk: AudioChunk,
    app: &AppHandle<R>,
) -> std::result::Result<(String, Option<f32>, bool), TranscriptionError> {
    // Convert to 16kHz mono for transcription
    let transcription_data = if chunk.sample_rate != 16000 {
        crate::audio::audio_processing::resample_audio(&chunk.data, chunk.sample_rate, 16000)
    } else {
        chunk.data
    };

    // Skip VAD processing here since the pipeline already extracted speech using VAD
    let speech_samples = transcription_data;

    // Check for empty samples - improved error handling
    if speech_samples.is_empty() {
        warn!(
            "Audio chunk {} is empty, skipping transcription",
            chunk.chunk_id
        );
        return Err(TranscriptionError::AudioTooShort {
            samples: 0,
            minimum: 1600, // 100ms at 16kHz
        });
    }

    // Calculate energy for logging/monitoring only
    let energy: f32 =
        speech_samples.iter().map(|&x| x * x).sum::<f32>() / speech_samples.len() as f32;
    info!(
        "Processing speech audio chunk {} with {} samples (energy: {:.6})",
        chunk.chunk_id,
        speech_samples.len(),
        energy
    );

    // Transcribe using the appropriate engine (with improved error handling)
    match engine {
        TranscriptionEngine::Whisper(whisper_engine) => {
            // Get language preference from global state
            let language = crate::get_language_preference_internal();

            match whisper_engine
                .transcribe_audio_with_confidence(speech_samples, language)
                .await
            {
                Ok((text, confidence, is_partial)) => {
                    let cleaned_text = text.trim().to_string();
                    if cleaned_text.is_empty() {
                        return Ok((String::new(), Some(confidence), is_partial));
                    }

                    // log-ok: counts and flags only
                    info!("Whisper transcription complete for chunk {}: {} characters (confidence: {:.2}, partial: {})", chunk.chunk_id, cleaned_text.chars().count(), confidence, is_partial);

                    Ok((cleaned_text, Some(confidence), is_partial))
                }
                Err(e) => {
                    error!(
                        "Whisper transcription failed for chunk {}: {}",
                        chunk.chunk_id, e
                    );

                    let transcription_error = TranscriptionError::EngineFailed(e.to_string());
                    let _ = app.emit(
                        "transcription-error",
                        &serde_json::json!({
                            "error": transcription_error.to_string(),
                            "userMessage": format!("Transcription failed: {}", transcription_error),
                            "actionable": false,
                            "phase": "active"
                        }),
                    );

                    Err(transcription_error)
                }
            }
        }
        TranscriptionEngine::Parakeet(parakeet_engine) => {
            match parakeet_engine.transcribe_audio(speech_samples).await {
                Ok(text) => {
                    let cleaned_text = text.trim().to_string();
                    if cleaned_text.is_empty() {
                        return Ok((String::new(), None, false));
                    }

                    // log-ok: counts and flags only
                    info!("Parakeet transcription complete for chunk {}: {} characters", chunk.chunk_id, cleaned_text.chars().count());

                    // Parakeet doesn't provide confidence or partial results
                    Ok((cleaned_text, None, false))
                }
                Err(e) => {
                    error!(
                        "Parakeet transcription failed for chunk {}: {}",
                        chunk.chunk_id, e
                    );

                    let transcription_error = TranscriptionError::EngineFailed(e.to_string());
                    let _ = app.emit(
                        "transcription-error",
                        &serde_json::json!({
                            "error": transcription_error.to_string(),
                            "userMessage": format!("Transcription failed: {}", transcription_error),
                            "actionable": false,
                            "phase": "active"
                        }),
                    );

                    Err(transcription_error)
                }
            }
        }
        TranscriptionEngine::Soniox(soniox) => {
            // Live cloud transcription (plan Q3); falls back to the local model inside
            let result = super::provider::TranscriptionProvider::transcribe(soniox.as_ref(), speech_samples, crate::get_language_preference_internal()).await;
            if let Some(notice) = soniox.take_notice() {
                let _ = app.emit("transcription-warning", notice);
            }
            match result {
                Ok(result) => {
                    let text = result.text.trim().to_string();
                    if !text.is_empty() {
                        if let Some(speaker) = result.speaker {
                            super::soniox::record_label(chunk.timestamp, speaker);
                        }
                    }
                    // log-ok: counts only
                    info!("Soniox line for chunk {}: {} characters", chunk.chunk_id, text.chars().count());
                    Ok((text, None, false))
                }
                Err(e) => {
                    let _ = app.emit("transcription-warning", e.to_string());
                    Err(e)
                }
            }
        }
        TranscriptionEngine::Provider(provider) => {
            // NEW: Trait-based provider (clean, unified interface)
            let language = crate::get_language_preference_internal();

            match provider.transcribe(speech_samples, language).await {
                Ok(result) => {
                    let cleaned_text = result.text.trim().to_string();
                    if cleaned_text.is_empty() {
                        return Ok((String::new(), result.confidence, result.is_partial));
                    }

                    let confidence_str = match result.confidence {
                        Some(c) => format!("confidence: {:.2}", c),
                        None => "no confidence".to_string(),
                    };

                    // log-ok: counts and flags only
                    info!("{} transcription complete for chunk {}: {} characters ({}, partial: {})", provider.provider_name(), chunk.chunk_id, cleaned_text.chars().count(), confidence_str, result.is_partial);

                    Ok((cleaned_text, result.confidence, result.is_partial))
                }
                Err(e) => {
                    error!(
                        "{} transcription failed for chunk {}: {}",
                        provider.provider_name(),
                        chunk.chunk_id,
                        e
                    );

                    let _ = app.emit(
                        "transcription-error",
                        &serde_json::json!({
                            "error": e.to_string(),
                            "userMessage": format!("Transcription failed: {}", e),
                            "actionable": false,
                            "phase": "active"
                        }),
                    );

                    Err(e)
                }
            }
        }
    }
}

/// Format current timestamp (wall-clock time)
fn format_current_timestamp() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();

    let hours = (now.as_secs() / 3600) % 24;
    let minutes = (now.as_secs() / 60) % 60;
    let seconds = now.as_secs() % 60;

    format!("{:02}:{:02}:{:02}", hours, minutes, seconds)
}

/// Format recording-relative time as [MM:SS]
#[allow(dead_code)]
fn format_recording_time(seconds: f64) -> String {
    let total_seconds = seconds.floor() as u64;
    let minutes = total_seconds / 60;
    let secs = total_seconds % 60;

    format!("[{:02}:{:02}]", minutes, secs)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn keeps_short_acknowledgements() {
            assert!(should_emit_transcript("Yes"));
            assert!(should_emit_transcript("ok"));
        }

        #[test]
        fn a_draft_shown_for_an_empty_or_failed_piece_is_kept() {
            let draft = || Some("we agreed to buy two benches".to_string());
            assert_eq!(keep_draft_words(Ok((String::new(), None, false)), draft(), 0).unwrap().0, "we agreed to buy two benches");
            assert_eq!(keep_draft_words(Ok(("  ".into(), None, false)), draft(), 0).unwrap().0, "we agreed to buy two benches");
            assert_eq!(keep_draft_words(Err(TranscriptionError::EngineFailed("x".into())), draft(), 0).unwrap().0, "we agreed to buy two benches");
            assert_eq!(keep_draft_words(Err(TranscriptionError::ModelNotLoaded), draft(), 0).unwrap().0, "we agreed to buy two benches");
            // The final text wins whenever there is one, and nothing is made up without a draft
            assert_eq!(keep_draft_words(Ok(("We agreed to buy two benches.".into(), None, false)), draft(), 0).unwrap().0, "We agreed to buy two benches.");
            assert!(keep_draft_words(Ok((String::new(), None, false)), None, 0).unwrap().0.is_empty());
        }

        #[test]
        fn a_draft_belongs_to_the_piece_it_started_in() {
            super::super::preview::reset();
            super::super::preview::shown(10.0, "first line words");
            super::super::preview::shown(24.0, "second line words");
            assert_eq!(super::super::preview::take_shown(23.9, 6.0).as_deref(), Some("second line words"));
            assert_eq!(super::super::preview::take_shown(23.9, 6.0), None, "used once");
            assert_eq!(super::super::preview::take_shown(30.0, 5.0), None, "a draft from before the piece is not its own");
            assert_eq!(super::super::preview::take_shown(9.95, 14.0).as_deref(), Some("first line words"));
        }

        #[test]
        fn drops_empty_and_whitespace_only() {
            assert!(!should_emit_transcript(""));
            assert!(!should_emit_transcript("   "));
        }
    }
