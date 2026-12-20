//! The speech model and a new recording (owner report 2026-12-19, as on the iPhone, plan PAD10).
//!
//! Loading a local model can take a minute the first time after an update. The microphone used
//! to wait for it. Now a local model loads alongside the recording: the audio is captured and
//! saved at once, the speech waits in the transcription queue, and it is transcribed once the
//! model is ready. Soniox (cloud) is still checked before the start, as before.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};

/// Ready now, or loading alongside the recording.
pub enum ModelReadiness {
    Ready,
    Loading(tokio::task::JoinHandle<Result<(), String>>),
}

/// How long a model may take before the person is told it is getting ready.
const NOTE_AFTER: std::time::Duration = std::time::Duration::from_millis(400);

/// Whether this engine's model loads alongside the recording instead of before it. Only the
/// local engines: Soniox and anything unknown are checked before the start, as before.
pub fn loads_alongside_recording(provider: &str) -> bool {
    matches!(provider, "parakeet" | "localWhisper")
}

/// Whether the model loads alongside this recording: a local engine, and audio is kept. Without
/// audio (Transcript only) a model that fails to load would lose the words spoken meanwhile, so
/// the start waits for the check, as before.
pub fn model_loads_alongside(provider: &str, keeps_audio: bool) -> bool {
    keeps_audio && loads_alongside_recording(provider)
}

/// Readies the model for a recording: first (`alongside` false, an error stops the start), or in
/// the background (`alongside` true, an error comes from `wait_for_model`).
pub async fn prepare_model<F>(alongside: bool, load: F) -> Result<ModelReadiness, String>
where
    F: Future<Output = Result<(), String>> + Send + 'static,
{
    if alongside {
        return Ok(ModelReadiness::Loading(tokio::spawn(load)));
    }
    load.await?;
    Ok(ModelReadiness::Ready)
}

/// Waits until the model is ready. `on_slow` runs once if that takes more than a moment, so the
/// person sees a note only when there is something to wait for.
pub async fn wait_for_model(readiness: ModelReadiness, on_slow: impl FnOnce()) -> Result<(), String> {
    let mut handle = match readiness {
        ModelReadiness::Ready => return Ok(()),
        ModelReadiness::Loading(handle) => handle,
    };
    let joined = match tokio::time::timeout(NOTE_AFTER, &mut handle).await {
        Ok(joined) => joined,
        Err(_) => {
            on_slow();
            handle.await
        }
    };
    joined.map_err(|e| format!("The speech model could not be loaded: {}", e))?
}

/// True while the recording's model is still loading, so a screen opened late can show the note.
static LOADING: AtomicBool = AtomicBool::new(false);

/// Marks the model as loading or not; returns whether it was loading.
pub fn set_loading(on: bool) -> bool {
    LOADING.swap(on, Ordering::SeqCst)
}

/// Whether the recording's speech model is still getting ready.
#[tauri::command]
pub async fn api_speech_model_loading() -> bool {
    LOADING.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn local_models_load_alongside_and_cloud_is_checked_first() {
        assert!(loads_alongside_recording("parakeet"));
        assert!(loads_alongside_recording("localWhisper"));
        assert!(!loads_alongside_recording("soniox"), "cloud start is unchanged");
        assert!(!loads_alongside_recording("somethingElse"), "an unknown engine is refused before the start, as before");
    }

    #[test]
    fn without_audio_kept_the_model_is_checked_before_the_start() {
        assert!(model_loads_alongside("parakeet", true));
        assert!(model_loads_alongside("localWhisper", true));
        // Transcript only keeps no audio: a damaged model would lose the words spoken while it
        // loads, so the start waits for the check, as before
        assert!(!model_loads_alongside("parakeet", false));
        assert!(!model_loads_alongside("localWhisper", false));
        assert!(!model_loads_alongside("soniox", true));
    }

    #[tokio::test]
    async fn the_recording_starts_before_a_slow_model_is_ready_and_keeps_every_word() {
        let (finish, finished) = tokio::sync::oneshot::channel::<()>();
        let slow_model = async move {
            let _ = finished.await;
            Ok(())
        };
        let started = tokio::time::timeout(Duration::from_secs(2), prepare_model(true, slow_model)).await;
        let readiness = started
            .expect("the start waited for the speech model")
            .expect("a model loading alongside does not fail the start");
        let ModelReadiness::Loading(handle) = readiness else {
            panic!("a local model should be loading alongside the recording");
        };
        assert!(!handle.is_finished());

        // Speech captured while the model loads waits in the queue
        let (audio, mut queue) = tokio::sync::mpsc::unbounded_channel::<u32>();
        for piece in 0..3 {
            audio.send(piece).unwrap();
        }
        let shown = Arc::new(AtomicBool::new(false));
        let note = shown.clone();
        let waiting = tokio::spawn(wait_for_model(ModelReadiness::Loading(handle), move || note.store(true, Ordering::SeqCst)));
        tokio::time::sleep(Duration::from_millis(800)).await;
        assert!(shown.load(Ordering::SeqCst), "the note shows while the model loads");
        finish.send(()).unwrap();
        assert_eq!(waiting.await.unwrap(), Ok(()));
        let mut kept = Vec::new();
        while let Ok(piece) = queue.try_recv() {
            kept.push(piece);
        }
        assert_eq!(kept, vec![0, 1, 2], "no speech is lost while the model loads");
    }

    #[tokio::test]
    async fn a_model_already_loaded_shows_no_note() {
        let readiness = prepare_model(true, async { Ok(()) }).await.unwrap();
        let shown = Arc::new(AtomicBool::new(false));
        let note = shown.clone();
        assert_eq!(wait_for_model(readiness, move || note.store(true, Ordering::SeqCst)).await, Ok(()));
        assert!(!shown.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn a_model_that_cannot_load_is_reported_after_the_start() {
        let readiness = prepare_model(true, async { Err("the model file is damaged".to_string()) })
            .await
            .expect("the start goes ahead; the failure comes from the background load");
        assert!(matches!(readiness, ModelReadiness::Loading(_)));
        assert_eq!(wait_for_model(readiness, || {}).await, Err("the model file is damaged".to_string()));
    }

    #[tokio::test]
    async fn the_cloud_start_still_waits_for_its_check() {
        let result = prepare_model(false, async { Err("no Soniox key is saved".to_string()) }).await;
        assert!(matches!(result, Err(e) if e == "no Soniox key is saved"));
    }
}
