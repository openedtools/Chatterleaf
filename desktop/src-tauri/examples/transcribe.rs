//! Development only: transcribes an audio file with a downloaded model and prints the text and
//! the timed pieces. It reads the models folder you name and nothing else.
//!
//! cargo run --release --example transcribe -- <models folder> <model id> <audio file> [language]
//!
//! Model ids are in `speech-models.json` (for example `parakeet-tdt-0.6b-v3-int8` or `small-q5_1`).
//! Long files are cut into 30-second pieces (recording cuts at pauses instead, from AE4).

use std::path::PathBuf;
use std::time::Instant;

use chatterleaf_lib::speech::{self, audio, catalog, store::ModelStore};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [models, id, file, rest @ ..] = &args[..] else {
        anyhow::bail!("usage: transcribe <models folder> <model id> <audio file> [language]");
    };
    let spec = catalog::find(id).ok_or_else(|| anyhow::anyhow!("no model called {id}"))?;
    let store = ModelStore::new(PathBuf::from(models));

    let started = Instant::now();
    let mut engine = speech::load(&store, spec)?;
    eprintln!("loaded {} in {} ms", spec.label, started.elapsed().as_millis());

    let samples = audio::read_file(&PathBuf::from(file))?;
    let piece = 30 * audio::SAMPLE_RATE as usize;
    let started = Instant::now();
    for (i, chunk) in samples.chunks(piece).enumerate() {
        let offset = (i * 30) as f32;
        let transcript = engine.transcribe(chunk, rest.first().map(String::as_str))?;
        println!("{}", transcript.text);
        for p in transcript.pieces {
            eprintln!("  {:7.2} {:7.2}  {}", p.start_s + offset, p.end_s + offset, p.text);
        }
    }
    eprintln!(
        "{:.1} s of audio in {} ms",
        samples.len() as f32 / audio::SAMPLE_RATE as f32,
        started.elapsed().as_millis()
    );
    Ok(())
}
