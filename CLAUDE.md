# CLAUDE.md

Private, local-first meeting recorder. Tauri 2 desktop app in `desktop/` (Rust core in `src-tauri`, Next.js static-export UI in `src`, the summary models' own program in `model-runner`), iPhone and iPad app in `ios/`, files both share in `shared/`. The app is Chatterleaf; it was called Quire until 2026-12-16. Names people never see keep "quire", because installed copies and saved files depend on them: the vault format (`quire-format.json`, the `quire:` key), `slug` in `brand/brand.json` (settings keys, the program file), the Claude connector's entry, the Windows task, the iOS project and folder, and `QUIRE_*` variables. The GitHub repository was renamed from Quire to Chatterleaf on 2026-12-17. Installed copies still look for updates at the old address, which GitHub forwards, so never make a new repository called Quire. Personal use only.

Read `intent/private-meeting-recorder/` before changing behaviour: `intent.md` (why), `spec.md` (what, with acceptance criteria), `sync-format.md` (shared vault), `plan.md` (how, per phase). No product code without an accepted plan.

## Commands

From the repository root:
- `node scripts/lint/run.mjs` (this repository's own checks), `bun test ./tests` (tests of those checks)
- Website: plain files in `site/`, put online by `.github/workflows/website.yml` when `main` changes. Every claim has to be true in the released app. Take its desktop pictures from the screen tests (`SHOTS_DIR=<folder> bun run test:ui` in `desktop/`, made-up data), saved as WebP in `site/img`.
- Release: every release has its own version number, three numbers. Raise it with `node scripts/lint/versions.mjs set 0.15.0`, commit and push. Then `desktop/scripts/release.sh` prints everything a release would do; with `--publish` it does it, and that needs the owner's yes.

From `desktop/` (details in `desktop/README.md`):
- `bun install`, `bun run typecheck`, `bun run test`, `bun run test:ui` (once: `bunx playwright install chromium`), `bun tauri dev` with `CHATTERLEAF_DATA_DIR` naming a test library
- `cd src-tauri && cargo test --features sample`, and `cd model-runner && cargo test` (always from its own folder, which holds its build settings)

macOS set-up (Apple silicon, 2026-11-02):
- `xcode-select -p` must point at `/Applications/Xcode.app`. `brew install rustup cmake`, then `rustup default stable` and put `$(brew --prefix)/opt/rustup/bin` on `PATH`. `npm install -g bun@1` (the Homebrew bun tap refuses to install while the Command Line Tools are older than Xcode).
- Keep `CARGO_TARGET_DIR` outside the repository. Build folders get large, so reuse one per platform and one Xcode `-derivedDataPath` for iOS; do not make a new one per branch, task or review. Never delete a folder another session may be building in or an app is running from.
- The programs bundled beside the app go in `desktop/src-tauri/binaries/` (not tracked): `desktop/scripts/get-ffmpeg.sh mac` fetches FFmpeg, and `cargo build --release --features metal` in `desktop/model-runner` builds `chatterleaf-model`.

Windows installer built on the Mac (a build made on the PC stays the reference):
- Once: `rustup target add x86_64-pc-windows-msvc`, `brew install llvm lld ninja nsis sevenzip shaderc vulkan-headers`, `cargo install cargo-xwin --locked` (it downloads Microsoft's CRT and Windows SDK, under Microsoft's licence).
- Windows programs need Microsoft's C++ runtime, 14.40 or newer. The installer looks for it and brings it (`desktop/src-tauri/windows/hooks.nsh`). It cannot be linked into the main program, because the ready-made ONNX Runtime asks for the separate files.
- `desktop/scripts/build-windows-on-mac.sh` builds the current commit in its own worktree. The result cannot be run or tested on the Mac.

## Conventions

- **No personal data, ever** (the repository is public). No real meeting notes, transcripts, people, names, emails, accounts, devices, home-folder paths, or details of the owner's work or location, in any file, commit message, screenshot or release. Test data is clearly fictional. Commit as `openedtools <67639231+openedtools@users.noreply.github.com>`. The privacy check in `scripts/lint` checks emails, home folders and the owner's private deny list (`~/.config/quire/privacy-deny.txt`, never committed). When something might come close, stop and ask the owner first.
- Rust: log what happened and where, but never transcript text, names or keys. Register commands in `src/lib.rs`. Use Tauri path APIs, never hard-coded paths.
- Naming: "microphone" and "system" for audio sources.
- No em dashes in code, text or docs (a check enforces it).
- Rust tests are inline `#[cfg(test)]` modules. Interface tests are in `desktop/tests` (`unit` with bun, `ui` with Playwright).
- Branches: `enhance/*` for features, `fix/*` for bugs. One commit per work package.

## Architecture in five lines

- `recording/` mixes the microphone and the computer's sound, cuts speech at pauses and hands it to `speech/` (Parakeet through ort, Whisper through whisper.cpp).
- `who_spoke/` detects speakers after the fact from saved audio. The library is SQLite; `upgrade.rs` lays down `schema/foundation.sql` and then applies `migrations/`.
- `summary/` writes from the transcript through `providers/`: the built-in model (`chatterleaf-model`), any OpenAI-compatible service, or Claude with the person's own key.
- The UI talks to Rust only through Tauri commands and events.
- Recordings are files (audio and `transcripts.json` in a folder per meeting); everything else is in SQLite.

## Things Claude gets wrong

- Never edit an applied migration in `desktop/src-tauri/migrations/` or the list of older ones in `upgrade.rs`: existing libraries record their checksums. Add a new one.
- The UI is a static export: no server routes, pass ids as `?id=`.
- `pkill -f <pattern>` can kill your own shell. Find the pid with `ss -ltnp` (macOS: `lsof -nP -iTCP:3128 -sTCP:LISTEN`) and kill that.
- The first Next.js dev run compiles cold and can time out a UI test. Rerun when warm.
- Do not use em dashes, even in comments.

## Verifying your work

Before reporting any task complete, run these and paste the output:
1. `node scripts/lint/run.mjs && bun test ./tests`, and in `desktop/`: `bun run typecheck && bun run test`
2. When Rust changed: `cargo test --features sample` in `desktop/src-tauri`.
3. When the UI changed: the Playwright screenshots, reviewed.

If a test fails, fix the code, not the test. For a bug: write a failing test first, run it and see it fail for the expected reason, commit it, then fix with `LOCK_TESTS=1` set so the hook blocks edits to existing tests. A phase is not done until an independent reviewer (a subagent or fresh session that did not see the build) has reviewed the diff against `spec.md` and `plan.md`.

## Decisions

Read the entries in `docs/decisions.md` that touch what you are changing. Before you finish, add any choice made or approach that failed: dated, why, and what not to retry.
