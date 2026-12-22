# Chatterleaf desktop (new app)

The new Chatterleaf desktop app, written from scratch (plan Phase AE in `intent/private-meeting-recorder/plan.md`). It will replace the app in `frontend/` once it does everything people use. It has the same name and app identifier (`com.openedtools.notes`) and opens the same library, so the switch can be an ordinary update.

Built so far (AE1): the window, the sidebar with folders and meetings, and a page that shows a saved meeting (summary, notes, transcript, who spoke when, a reading view). It reads and writes the existing library through its own code. Later phases added recording, speech, summaries, sync and the release build (AE6, below).

AE2: speech to text behind one interface (`src-tauri/src/speech`), with two engines, both optional downloads: Parakeet (ONNX Runtime through `ort`, the default, 25 European languages) and Whisper (whisper.cpp through `whisper-rs`, Metal on the Mac, about 100 languages). A plain Speech models page lists the models with size and languages, downloads them with progress (resume, cancel), deletes them, and chooses the one that transcribes. Recording, which uses it, comes in AE4.

AE3a: one connection to AI (`src-tauri/src/providers`): the built-in model (the earlier app's helper process), any OpenAI-compatible service (OpenAI, Groq, OpenRouter, Gemini, Ollama, LM Studio or a custom address) and Claude, with streaming, Stop and model lists. Summaries (`src-tauri/src/summary`) are written from the transcript with a template, in parts for long meetings, stream into the meeting page, and are saved so the earlier app shows them; decisions get leaf marks on the who-spoke-when band, and meetings with a default title get a name. The Models page has a plain section to choose the model, enter a key and allow cloud services.

AE3b: Ask about one meeting or across meetings, with cited times that open the right line; the transcript check (likely mistakes, accepted at their own place, changed first, or all of a kind with one Undo); editing a line with Undo; naming speakers and moving a line to another speaker; and a People page. Edits go into the same columns and tables the earlier app uses.

AE4: recording (`src-tauri/src/recording`). The leaf on Home starts it: the microphone (the choice is remembered) and, on macOS 14.6 or later, the computer's sound, mixed at 48 kHz. Speech is cut at pauses against the room's own noise and transcribed one piece at a time while the model loads; lines are written into the library and `transcripts.json` as they are heard. The recording screen and a small floating recorder that stays on top have Pause, Bookmark and Stop.

Parity, People and the sidebar: who meets with whom as a map (drawn by `src/lib/peopleMap.ts`, no graph library) and as a table, topics per meeting (`src-tauri/src/topics.rs`, asked for only by the person), a person's links, words, name and removal (`src-tauri/src/people_links.rs`), and the sidebar's rows (`src/lib/listRow.ts`) and icon bar.

Tauri 2 with a Rust core in `src-tauri/`, and a Next.js static export in `src/`, built with bun.

## Safety: development never opens the real library

A development build will not start unless `CHATTERLEAF_DATA_DIR` names a folder holding a test library (`meeting_minutes.sqlite`), and it refuses the app's real data folder. The app refuses a missing file (a development build never creates one), a database that is not a Chatterleaf library, and a library at a schema version it does not know (a newer app's), with a message saying why. An older library is brought up to date first (AE6): a checked copy goes into `backups/` (the newest three kept), then the earlier app's own schema files in `src-tauri/migrations` are applied, recorded as the earlier app records them. Never while the earlier app has the library open.

## Speech models

The catalogue is `src-tauri/speech-models.json`: every file pinned to a source revision, a size and a SHA-256 (the same pins as the earlier app). A download goes to `<file>.part`, resumes from its own part file, and takes its real name only after its size and hash match (a shorter file under the real name, perhaps the earlier app still downloading, is never touched before then); a lock file per model keeps two running copies of the app from downloading or deleting it at once. Engines take pieces of at most 30 s; a model is checked again before it loads, and a file that fails is set aside as `<file>.unverified`. Passing files are remembered by size and time in `.chatterleaf-verified.json`, so later checks are instant.

Models live where the earlier app keeps them, so its downloads are reused: `models/` in the app's data folder, a Whisper model as one file at the top (`ggml-small-q5_1.bin`), a Parakeet model as a folder (`parakeet/parakeet-tdt-0.6b-v3-int8/`). In development the folder is `models/` inside `CHATTERLEAF_DATA_DIR`, or `CHATTERLEAF_MODELS_DIR` when set; a development build refuses any models folder inside the app's real data folder. The chosen engine and model are saved in `speech-settings.json` in the data folder.

Try a model on an audio file (development only; it reads the folder you name):

```sh
(cd src-tauri && cargo run --release --example transcribe -- <models folder> parakeet-tdt-0.6b-v3-int8 <file.m4a>)
```

The parity test (`speech::parity`) transcribes the repository's fixture recordings with every model already on this computer, from `CHATTERLEAF_TEST_MODELS` or the earlier app's models folder, always through a copy in a temporary folder, and compares the words with the earlier app's (`src-tauri/tests/speech/expected.json`). Without a model it says so and passes. Tests never download: downloads are tested against a small server on localhost.

Speaker models are catalogued the same way in `src-tauri/speaker-models.json` and kept in `models/speaker/`, where the earlier app keeps them. Speaker detection (`src-tauri/src/who_spoke/`) is tested on `src-tauri/tests/speakers/two-voices.m4a` and `three-voices.m4a`, macOS voices made by `make-fixture.py`. The real-model tests need `CHATTERLEAF_TEST_SPEAKER_MODEL_DIR`, a folder holding the speaker model under any name (it is checked against its pinned SHA-256 and copied; nothing is downloaded); without it they say so and pass. Each `<name>.expected.json` is what the earlier app's own code made of the fixture, written by its ignored test `speaker_fixture_expected_for_new_app`.

## Summaries and AI

The library is read through a read-only connection; a second connection that may write is opened only when something is saved (a summary, an automatic name, the AI choice), and only into tables and columns the earlier app already reads. Keys live in the system's credential store, never in the library or a log; a development build uses its own service name (`com.openedtools.notes.development`), so it never sees real keys. Cloud services stay off until switched on.

The built-in model needs its program (`chatterleaf-model`, built with `cargo build --release --features metal` inside `desktop/model-runner`) beside the app or named by `CHATTERLEAF_MODEL_PROGRAM`, and a model file in `models/summary/`. Tests never reach the network: providers are tested against a small server on localhost and a stand-in helper script.

## Recording and never losing audio

Audio goes into WAV checkpoints in the meeting folder (`.checkpoints/chunk_00000.wav`, 30 s each), handed to the system every half second and forced to disk every 5 s. Stop encodes them once into `audio.mp4` with FFmpeg (found through `CHATTERLEAF_FFMPEG`, beside the app, on the PATH or in Homebrew's folders; without it they become `audio.wav`), checks the result holds their length and only then deletes them. At every start, unfinished recordings, this app's and the earlier app's (its `audio_chunk_NNN.mp4` pieces, only while it is not running), are put together and saved by themselves; words the transcription had not reached are transcribed from the saved audio first. Sound lost to a busy computer, a quiet device or a full disk is kept as silence, so line times stay right, and listed in the meeting's notes. A development build records into `recordings/` in its own data folder.

## Run it in development

From `desktop/`, with build output on the external drive:

```sh
bun install
export CARGO_TARGET_DIR=/Volumes/T7/DevBuilds/cargo-target/desktop-new

# A fictional sample library (a garden club and its pond committee), made from the old app's schema files
(cd src-tauri && cargo run --example sample_library --features sample -- /tmp/chatterleaf-sample)

CHATTERLEAF_DATA_DIR=/tmp/chatterleaf-sample bun tauri dev
```

To try a copy of a real library, copy `meeting_minutes.sqlite` to a new folder and point `CHATTERLEAF_DATA_DIR` there. Never point it at the real file.

## Checks

- `bun run typecheck`, `bun run test` (unit tests), `bun run test:ui` (Playwright; the pages run in a browser with the core answered from `tests/fixtures/library.json`). Set `SHOTS_DIR` to save screenshots.
- `cd src-tauri && cargo test`. The fixture is what the core returns for the sample library; when that changes on purpose, write it again with `UPDATE_FIXTURE=1 cargo test`.
- `bun run build` (the static export in `out/`) and `cargo build`.
- `bun run mark` writes `src/lib/mark.generated.ts` from `brand/source/mark.svg`; a unit test fails when it is out of date.
- The repository lint (`cd frontend && pnpm lint`) checks `desktop/` too: no em dashes, no personal data, no trace of the inherited project's name, and no code taken from `frontend/src` or `frontend/src-tauri/src`.
- Where the code comes from: inherited code is never copied. Chatterleaf's own earlier code (in `frontend/`) is rewritten rather than copied, in this app's own structure and words, so the old folder can be deleted cleanly. The old app is read only to learn facts: what the library stores and how a feature behaves.

## Release (AE6)

- A release build merges `src-tauri/tauri.release.conf.json`: the `shipped` feature, installers with signed update files, FFmpeg and the summary helper bundled beside the app (put them in `src-tauri/binaries/` as `ffmpeg-<target>` and `llama-helper-<target>`; the folder is not tracked). The program is named `quire`, as the earlier app's.
- `quire --build-info` prints the version and whether it is shipped; `node scripts/check-bundle.mjs <Chatterleaf.app> <version>` checks a built app with it.
- `scripts/release.sh` prints what a release would do and changes nothing; `--publish` makes the real release and needs the owner's yes, the update signing key in `~/.config/quire`, FFmpeg's sources and a Windows installer built on the PC. Tested in `tests/unit/release.test.ts`.
- The log is `quire.log` in the earlier app's log folder (`<data folder>/logs` for a development build): the version first, never transcript text, names or keys.
- Updates install only with a click (Settings, About, or the notice the optional daily check shows) and never during a recording.
- `quire --build-info` also prints the build mark written into the program; `node scripts/check-bundle.mjs --windows <setup.exe> <version>` finds it in a Windows installer's quire.exe (unpacked with `7zz`), and the release refuses anything but a shipped build of the version.
- On Windows, every build merges `src-tauri/tauri.windows.conf.json`: the installer hooks in `src-tauri/windows/hooks.nsh` and the signing script `src-tauri/scripts/sign-windows.ps1` (signs only with a DigiCert key pair set up on the PC). Build the installer there with `bun tauri build --config src-tauri/tauri.release.conf.json`.
- `quire --retention-sweep` (started by the earlier app's daily Windows task) sweeps audio once with no window while no copy of the app is open, then ends.

## Windows

Not built or tested on Windows yet. The code uses Tauri's path API and `Path` joins, nothing Mac-only. For speech on Windows: `ort` downloads pyke's prebuilt ONNX Runtime and links it statically, so no `onnxruntime.dll` is loaded and none can clash with System32's; the program does import DirectML.dll (ort-sys links it on every Windows build), which is a hand check on the PC (plan AE6). Whisper builds whisper.cpp for the processor there (no GPU yet); the earlier app's Vulkan build is the model if one is wanted. The parity test looks for the earlier app's models in `%APPDATA%\com.openedtools.notes\models`. The schema check compares versions, not checksums, so a Windows library (whose schema files were checked out with CRLF line endings) passes the same way; when it brings one up to date it records CRLF checksums, as the earlier Windows build did.
