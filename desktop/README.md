# Chatterleaf desktop (new app)

The new Chatterleaf desktop app, written from scratch (plan Phase AE in `intent/private-meeting-recorder/plan.md`). It will replace the app in `frontend/` once it does everything people use. It has the same name and app identifier (`com.openedtools.notes`) and opens the same library, so the switch can be an ordinary update.

Built so far (AE1): the window, the sidebar with folders and meetings, and a page that shows a saved meeting (summary, notes, transcript, who spoke when, a reading view). It reads and writes the existing library through its own code and never changes the library's schema. No recording yet, and no installers.

Tauri 2 with a Rust core in `src-tauri/`, and a Next.js static export in `src/`, built with bun.

## Safety: development never opens the real library

A development build will not start unless `CHATTERLEAF_DATA_DIR` names a folder holding a test library (`meeting_minutes.sqlite`), and it refuses the app's real data folder. The library is opened as it is: the app refuses a missing file (it never creates one), a database that is not a Chatterleaf library, and a library at a schema version it does not know (a newer or an older app's), with a message saying why.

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

## Windows

Not built or tested on Windows yet. The code uses Tauri's path API and `Path` joins, nothing Mac-only. The schema check compares versions, not checksums, so a Windows library (whose schema files were checked out with CRLF line endings) passes the same way.
