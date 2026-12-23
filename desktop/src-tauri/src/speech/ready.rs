//! Keeps the speech model loaded while the app is open, so a recording transcribes at once
//! (plan PL3, "Keep the speech model ready"). Loading Parakeet takes about five seconds each time,
//! nearly all of it ONNX Runtime ordering the network, so it is loaded once in the background and
//! lent out: whoever borrows it gives it back when done. Only one copy is ever kept.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use anyhow::Result;

use super::{Engine, Transcript};

#[derive(Default)]
struct Slot {
    /// The model to keep (None: keep none)
    wanted: Option<String>,
    held: Option<Box<dyn Engine>>,
    /// The model being loaded in the background
    loading: Option<String>,
    /// The models lent out now
    lent: Vec<String>,
    /// Every load going, in the background or for a borrower
    loads: usize,
}

#[derive(Default)]
struct Shared {
    slot: Mutex<Slot>,
    loaded: Condvar,
}

impl Shared {
    fn slot(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(|p| p.into_inner())
    }
}

#[derive(Default)]
pub struct Ready(Arc<Shared>);

/// A load going. However it ends, its mark goes, so nobody waits for one that is over.
struct Loading<'a> {
    shared: &'a Shared,
    background: bool,
}

impl Drop for Loading<'_> {
    fn drop(&mut self) {
        let mut slot = self.shared.slot();
        slot.loads -= 1;
        if self.background {
            slot.loading = None;
        }
        drop(slot);
        self.shared.loaded.notify_all();
    }
}

impl Ready {
    /// Chooses the model to keep. Another one held is let go.
    pub fn want(&self, id: Option<&str>) {
        let old = {
            let mut slot = self.0.slot();
            slot.wanted = id.map(str::to_string);
            if slot.held.as_ref().is_some_and(|e| Some(e.model_id()) != id) {
                slot.held.take()
            } else {
                None
            }
        };
        // Freed outside the lock: a large model takes a moment
        drop(old);
    }

    /// Loads the wanted model unless it is here, lent out (it comes back) or no longer wanted.
    /// Waits for a load already going, so call it on a thread of its own. True when it loaded one.
    pub fn prepare(&self, id: &str, load: impl FnOnce() -> Result<Box<dyn Engine>>) -> Result<bool> {
        {
            let mut slot = self.0.slot();
            while slot.loading.is_some() {
                slot = self.0.loaded.wait(slot).unwrap_or_else(|p| p.into_inner());
            }
            if slot.wanted.as_deref() != Some(id) || slot.held.is_some() || slot.lent.iter().any(|l| l == id) {
                return Ok(false);
            }
            slot.loading = Some(id.to_string());
            slot.loads += 1;
        }
        let _loading = Loading {
            shared: &self.0,
            background: true,
        };
        let engine = load()?;
        let mut slot = self.0.slot();
        // The choice may have changed meanwhile
        if slot.wanted.as_deref() == Some(id) && slot.held.is_none() {
            slot.held = Some(engine);
        }
        Ok(true)
    }

    /// The kept model when it is the one asked for (waiting for it if it is on its way), else a
    /// newly loaded one. It goes back when dropped, if it is still the one to keep.
    pub fn take(&self, id: &str, load: impl FnOnce() -> Result<Box<dyn Engine>>) -> Result<Box<dyn Engine>> {
        let kept = {
            let mut slot = self.0.slot();
            while slot.loading.as_deref() == Some(id) {
                slot = self.0.loaded.wait(slot).unwrap_or_else(|p| p.into_inner());
            }
            let kept = if slot.held.as_ref().is_some_and(|e| e.model_id() == id) {
                slot.held.take()
            } else {
                None
            };
            slot.lent.push(id.to_string());
            kept
        };
        // Made first, so a load that fails also ends the lending
        let mut lent = Lent {
            id: id.to_string(),
            engine: kept,
            failed: false,
            shared: self.0.clone(),
        };
        if lent.engine.is_none() {
            self.0.slot().loads += 1;
            let _loading = Loading {
                shared: &self.0,
                background: false,
            };
            lent.engine = Some(load()?);
        }
        Ok(Box::new(lent))
    }

    /// Before the app exits: keeps nothing more and waits for a load going to end. Exiting in the
    /// middle of one crashes, as ONNX Runtime's clean-up at exit frees what the load is using.
    pub fn close(&self) {
        self.want(None);
        let mut slot = self.0.slot();
        while slot.loads > 0 {
            slot = self.0.loaded.wait(slot).unwrap_or_else(|p| p.into_inner());
        }
    }

    /// Whether a load is going
    pub fn is_loading(&self) -> bool {
        self.0.slot().loads > 0
    }
}

/// A borrowed model
struct Lent {
    id: String,
    engine: Option<Box<dyn Engine>>,
    /// Its last piece failed: it is not kept, so the next recording starts with a fresh one
    failed: bool,
    shared: Arc<Shared>,
}

impl Engine for Lent {
    fn model_id(&self) -> &str {
        &self.id
    }

    fn transcribe(&mut self, audio: &[f32], language: Option<&str>) -> Result<Transcript> {
        let engine = self.engine.as_mut().expect("lent with a model");
        let result = engine.transcribe(audio, language);
        self.failed = result.is_err();
        result
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        let mut engine = self.engine.take();
        {
            let mut slot = self.shared.slot();
            if let Some(at) = slot.lent.iter().position(|l| *l == self.id) {
                slot.lent.swap_remove(at);
            }
            let sound = !self.failed && !std::thread::panicking();
            if sound && slot.held.is_none() && slot.wanted.as_deref() == Some(self.id.as_str()) {
                slot.held = engine.take();
            }
        }
        drop(engine);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    struct Fake(String, bool);

    impl Engine for Fake {
        fn model_id(&self) -> &str {
            &self.0
        }
        fn transcribe(&mut self, _: &[f32], _: Option<&str>) -> Result<Transcript> {
            if self.1 {
                anyhow::bail!("made up")
            }
            Ok(Transcript::default())
        }
    }

    /// Loads that are counted
    #[derive(Default)]
    struct Loads(AtomicUsize);

    impl Loads {
        fn load(&self, id: &str) -> Result<Box<dyn Engine>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(Fake(id.into(), false)))
        }
        fn count(&self) -> usize {
            self.0.load(Ordering::SeqCst)
        }
    }

    #[test]
    fn a_kept_model_is_loaded_once_for_many_recordings() {
        let (ready, loads) = (Ready::default(), Loads::default());
        ready.want(Some("a"));
        assert!(ready.prepare("a", || loads.load("a")).unwrap());
        for _ in 0..3 {
            let engine = ready.take("a", || loads.load("a")).unwrap();
            assert_eq!(engine.model_id(), "a");
            assert!(!ready.prepare("a", || loads.load("a")).unwrap(), "lent out: it comes back");
        }
        assert_eq!(loads.count(), 1);
    }

    #[test]
    fn a_recording_started_during_the_load_waits_for_it_instead_of_loading_a_second() {
        let (ready, loads) = (Ready::default(), Loads::default());
        ready.want(Some("a"));
        let (started, wait) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            s.spawn(|| {
                ready.prepare("a", || {
                    started.send(()).unwrap();
                    std::thread::sleep(Duration::from_millis(100));
                    loads.load("a")
                })
            });
            wait.recv().unwrap();
            drop(ready.take("a", || loads.load("a")).unwrap());
        });
        assert_eq!(loads.count(), 1);
    }

    #[test]
    fn nothing_is_kept_when_none_is_wanted_or_another_was_chosen() {
        let (ready, loads) = (Ready::default(), Loads::default());
        assert!(!ready.prepare("a", || loads.load("a")).unwrap());
        drop(ready.take("a", || loads.load("a")).unwrap());
        assert!(ready.0.slot().held.is_none());
        ready.want(Some("a"));
        let lent = ready.take("a", || loads.load("a")).unwrap();
        ready.want(Some("b"));
        drop(lent);
        assert!(ready.0.slot().held.is_none(), "no longer the one to keep");
        assert!(ready.prepare("b", || loads.load("b")).unwrap());
        ready.want(None);
        assert!(ready.0.slot().held.is_none(), "turned off: its memory is freed");
    }

    #[test]
    fn a_load_that_fails_or_panics_leaves_the_next_recording_free_to_load() {
        let (ready, loads) = (Ready::default(), Loads::default());
        ready.want(Some("a"));
        assert!(ready.prepare("a", || anyhow::bail!("made up")).is_err());
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ready.prepare("a", || panic!("made up"))));
        assert!(panicked.is_err());
        assert!(ready.take("a", || anyhow::bail!("made up")).is_err());
        assert!(ready.0.slot().lent.is_empty());
        drop(ready.take("a", || loads.load("a")).unwrap());
        assert!(ready.0.slot().held.is_some());
    }

    #[test]
    fn closing_waits_for_a_load_going_and_keeps_nothing() {
        let (ready, loads) = (Ready::default(), Loads::default());
        ready.want(Some("a"));
        let (started, wait) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            s.spawn(|| {
                ready.prepare("a", || {
                    started.send(()).unwrap();
                    std::thread::sleep(Duration::from_millis(100));
                    loads.load("a")
                })
            });
            wait.recv().unwrap();
            assert!(ready.is_loading());
            ready.close();
            assert_eq!(loads.count(), 1, "the load had ended");
            assert!(!ready.is_loading());
        });
        assert!(ready.0.slot().held.is_none());
        ready.close();
    }

    #[test]
    fn a_model_whose_last_piece_failed_is_not_kept() {
        let ready = Ready::default();
        ready.want(Some("a"));
        let mut lent = ready.take("a", || Ok(Box::new(Fake("a".into(), true)))).unwrap();
        assert!(lent.transcribe(&[], None).is_err());
        drop(lent);
        assert!(ready.0.slot().held.is_none());
    }

    /// With the real model: kept ready it is there at once, and transcribes the same again
    #[test]
    fn the_real_model_kept_ready_is_there_at_once_and_hears_the_same_twice() {
        use crate::speech::{audio, catalog, parity};
        let spec = catalog::find(catalog::DEFAULT_PARAKEET).unwrap();
        let models = tempfile::tempdir().unwrap();
        let Some(store) = parity::copy_model(spec, models.path()) else {
            eprintln!("No Parakeet model on this computer: the kept-ready model test is skipped");
            return;
        };
        let samples = audio::read_file(&parity::fixtures().join("garden-club-monologue.m4a")).unwrap();
        let piece = &samples[..samples.len().min(5 * audio::SAMPLE_RATE as usize)];
        let ready = Ready::default();
        ready.want(Some(&spec.id));
        let from = std::time::Instant::now();
        ready.prepare(&spec.id, || crate::speech::load(&store, spec)).unwrap();
        let load = from.elapsed();
        let mut heard = Vec::new();
        for _ in 0..2 {
            let from = std::time::Instant::now();
            let mut engine = ready.take(&spec.id, || panic!("it is kept: no second load")).unwrap();
            let taken = from.elapsed();
            heard.push(engine.transcribe(piece, None).unwrap());
            eprintln!("load {load:?}, taken in {taken:?}, 5 s of speech in {:?}", from.elapsed() - taken);
            assert!(taken < load / 10, "taken in {taken:?}, a load is {load:?}");
        }
        assert!(!heard[0].text.is_empty());
        assert_eq!(heard[0], heard[1]);
    }
}
