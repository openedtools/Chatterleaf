# Plan: Quire desktop, Phase A (from spec.md, accepted 2026-11-01)

> The earlier app (0.14 and before) was removed from this repository when the new one replaced it, so paths under `frontend/` below name files that are no longer here.
Status: approved by the owner on 2026-11-01 at the plan gate. P1 (identifier `com.openedtools.notes`), P2 (branch `enhance/quire-phase-a`) and P3 (classify the failing tests, fix causes, delete only tests of removed code) accepted as recommended. The spec amendments below are applied to `spec.md` section 11.


## Context

The Stage 2 spec was accepted on 2026-11-01. This plan starts Stage 3 (Build). The spec has six phases (A to F). This plan details **Phase A: identity, safety, clean-up and re-skin**. Phases B to F get their own plan sections, written and approved when each starts, so that each phase stays a separate gate (spec section 9).

Phase A is the largest phase and the one that changes the most files, but it adds no new user feature. It makes the app a separate product (own name, own data folder, no upstream scaffolding) and gives it the paper look. Everything later builds on it.

Plan-mode exploration found facts that change the spec's assumptions. They are listed under "Spec amendments" and will be applied to `spec.md` in the same commit as `plan.md`.

## Decisions for you at this gate

* **P1 Bundle identifier: `com.openedtools.notes`.** It is deliberately not derived from the app name. The identifier names the data folder, so if Quire later becomes Marginalia, a name-derived identifier would force a second data move. With this one, a rename only changes display names.
* **P2 Branch:** work on `enhance/quire-phase-a`, created from the current `feature/speakers-folders-people` head, so the speaker features stay a clean base. One commit per work package. No pull request unless you ask.
* **P3 Pre-existing failing tests.** 19 of 45 frontend tests already fail on the current branch (details below). Recommended: classify them in WP1, delete only tests of code we remove, and bring every other failing test to green by fixing the cause. You see the list at checkpoint A1.

## Baseline recorded during planning

| Check | Result now |
|---|---|
| `npx tsc --noEmit` (frontend) | Clean, 7.5 s |
| `bun test` (frontend) | 26 pass, **19 fail**, 45 total. Failing files: `tests/lib/analytics.test.ts`, `tests/hooks/summary-generation.test.tsx`, `tests/hooks/meeting-details-refresh.test.tsx`, `tests/lib/summary-language-preferences.test.js` (a "Consumer failed" error and mock failures). Whether they also fail on the upstream base commit is unknown. |
| `pnpm lint` | Does not work. `eslint` and `eslint-config-next` are not installed. |
| Rust tests | About 330 inline tests (245 `#[test]`, 85 `#[tokio::test]`). WP1 records the passing count with the known environment recipe (system ONNX Runtime, stub `llama-helper`). |
| CI | None runs tests. All 8 workflows are manual builds. |
| Rust dialog plugin | `tauri-plugin-dialog 2.3.0` already in `Cargo.toml`. |

## WP1 baseline results (recorded 2026-11-01)

| Check | Result |
|---|---|
| `cargo test --lib` (frontend/src-tauri) | **322 passed, 0 failed, 4 ignored**, exit 0. Two ignored tests need the speaker model and recordings, two need audio hardware or files. |
| `bun test` (plain) | 26 pass, 19 fail. The same 19 fail at upstream's release commit `a2cb62e`, so they predate this fork. |
| Cause of the 19 | Not code defects. `mock.module` leaks between test files in one bun process. Every file passes alone (45 of 45). |
| Fix | `pnpm test` runs `bun test --isolate` (fresh global per file) plus `node --test` for the one node test file. No test was edited or removed. 45 + 1 pass. |
| `tsc --noEmit` | Clean. |

P3 therefore needed no test deletions. The two tests in `tests/lib/analytics.test.ts` go away in WP4 together with the module they test.

## Spec amendments found while planning

1. **F-HK-6:** `docs/ARCHITECTURE.md` would collide with the existing `docs/architecture.md` on case-insensitive Windows. Upstream's long CLAUDE.md moves to `docs/UPSTREAM_NOTES.md` instead. Its link to the missing `AUDIO_MODULARIZATION_PLAN.md` is dropped.
2. **AC-HK-6 hook:** the hook locks existing tests when `LOCK_TESTS=1` is set (for bug-fix tasks), not when `ALLOW_TEST_EDITS` is unset. The spec's wording would block writing new tests during feature work.
3. **F-UI-4 fonts:** bundled through pinned `@fontsource-variable/source-serif-4` and `@fontsource-variable/source-sans-3` packages (both OFL). The files ship in the build and no network is needed at build or run time after install. BlockNote's own Inter font import is overridden.
4. **Token name:** the spec token `muted` is `ink-muted` in CSS and Tailwind, because shadcn already uses `muted` for a background.
5. **F-ID-4 adoption** is more than a data-folder copy. A new identifier looks like a first launch, so onboarding would run and the models (several GB) would be re-downloaded. Adoption therefore also copies the stores (`onboarding-status.json`, `recording_preferences.json`), copies model files (hard links would let one app truncate a file the other uses), reads the old database through `VACUUM INTO` (consistent even if the old app is open), and runs **before** any app state exists. Three data locations are hard-coded and do not follow the identifier: `<earlier name>/templates`, `<earlier name>/notifications.json`, and `<earlier recordings folder>`. All move into the app data folder (existing recordings keep their saved absolute path).
6. **F-HK-1:** also remove `test_backend_connection`, `debug_backend_connection`, `get_server_address`, the `localhost:5167` CSP entry and the sidebar's `serverAddress`, which only served the archived backend.
7. **F-HK-3:** the dead list is longer: `audio/stt.rs`, `audio/system_audio_stream.rs`, `audio/system_audio_types.ts`, `whisper_engine/_stderr_suppressor.rs`, `audio_v2/`, `CLEANUP_PLAN.md`, `build_backup.bat`, `app/metadata.ts` and `.tsx`, the empty `AudioPlayer.tsx`. Each is deleted only after `cargo check` and `tsc` confirm nothing references it. The new migration drops both `licensing` and `meeting_notes`. Old migrations are never edited (sqlx checks their checksums).
8. **About screen:** the upstream marketing block ("Chat with the team") and the analytics switch are removed, not restyled.
9. **Acceptance criteria by phase:** AC-HK-3 (network inventory) moves to Phase C and AC-HK-4 (logs) to Phase B. AC-NF-1 is split by phase. The mapping is at the end of this plan.
10. **Parakeet v3 download host:** the model comes from an upstream-hosted address (`the upstream project's model host`). If that host disappears, onboarding breaks. This is recorded for Phase C (F-MOD-8), not acted on here.

## Order of work

Four checkpoints. After each one you can build the installer (`frontend\build_installer_windows.bat`) and try it. Every step leaves `cargo check --lib` and `tsc` green.

The order is chosen so that **no new build touches the data of the upstream app you use today**: the identifier switch and the database backup come first.

### A1. Safety and isolation

**WP1. Baseline and process** (no behaviour change)
* Record Rust and frontend baselines. Classify the 19 failing frontend tests by running them in a temporary worktree at the upstream base commit.
* Replace `CLAUDE.md` with a one-page version: build, test and lint commands, the Rust environment recipe, conventions, the audio-pipeline map, things Claude gets wrong, and a verify-before-done block. Move upstream's to `docs/UPSTREAM_NOTES.md`.
* Add `.claude/settings.json` and `.claude/hooks/protect-tests.sh` (blocks edits to existing test files when `LOCK_TESTS=1`, exits 2 with a reason, `onFailure: block`), and deny reads of `.env*`.
* Add scripts: `typecheck` (`tsc --noEmit`), and a `lint` runner that executes the custom checks as they land (dashes, brand, colours, contrast, brand drift). `lint:dashes` lands now with an allowlist that shrinks to empty in WP4.
* Files: `CLAUDE.md`, `docs/UPSTREAM_NOTES.md`, `.claude/*`, `frontend/package.json`, `frontend/scripts/lint/*`.

**WP2. Database backup before migrations** (F-HK-9). Tests first.
* In `DatabaseManager::new` (`src-tauri/src/database/manager.rs`), after the legacy copy or create step and before `sqlx::migrate!(...).run`: if `meeting_minutes.sqlite` exists and `_sqlx_migrations` is behind the newest embedded migration, copy the database (with its `-wal` and `-shm` files, before the pool opens) to `backups/meeting_minutes.<target version>.<utc>.bak`, then keep the newest 3.
* Idempotent: `new()` can run twice through the existing retry path, so a backup for the same target version is not repeated and never rotates out a good one. Do the backup before the retry code that deletes WAL files.
* Tests: none for a fresh database; none when up to date; created when behind; WAL included; second call no-op; rotation keeps 3.

**WP3. Brand config, identifier, data adoption** (F-ID-1 to F-ID-4, F-ID-9)
* `brand/brand.json`: `name`, `slug`, `bundleId` (P1), `windowTitle`, `tagline`, `vaultDirName`, `upstreamCredit`, and a `legacy` block (old identifier `<earlier identifier>`, old template and notification directories, old recordings folder name, old temp prefix).
* `frontend/scripts/brand-apply.mjs` writes `productName`, `mainBinaryName`, `identifier` and the window title into `tauri.conf.json` by targeted key edits (no reformatting), `frontend/src/lib/brand.generated.ts`, and `src-tauri/src/brand_generated.rs`. `brand:check` fails on drift. Tests with `bun:test`.
* Replace every user-visible upstream name (about 39 strings: `Logo.tsx`, `Info.tsx`, `LegacyDatabaseImport.tsx`, `notifications/types.rs`, `notifications/commands.rs`, `tray.rs`, two network `User-Agent` strings and the test that asserts one) with brand constants. The macOS `log stream --process <earlier name>` commands use the brand slug.
* Legacy constants move into `legacy.rs` and `legacy.ts`. The `.<earlier name>_decode_` prefix is created with a new prefix, and the deletion allowlist in `api/recording_files.rs` matches both. The IndexedDB name and the two storage keys are renamed (the new identifier has a fresh WebView profile, so the old ones are unreachable anyway).
* Path module: templates (`summary/templates/loader.rs`), notification settings (`notifications/settings.rs`) and the engine fallback paths move under `app_data_dir`.
* **Adoption** (`src-tauri/src/adopt.rs`), called at the top of `run()` before the Tauri builder, using `rfd` (already a transitive dependency of the dialog plugin) for one Copy or Start fresh prompt:
  1. Conditions: the old folder has `meeting_minutes.sqlite`, the new folder has none, and no marker file exists.
  2. Copy into a temporary sibling folder, then rename into place, so an interrupted copy leaves nothing half-made.
  3. Database through read-only `VACUUM INTO`, refused if it comes from a newer version than this build understands. Model files, stores and the legacy template and notification folders by copy (recordings are not copied; both apps keep using the same audio files, and the offer says so).
  4. Write an `.adopted` or `.declined` marker. The old folder is never modified or deleted.
* Tests first, in a temporary tree: copy correctness, source byte-identical afterwards, interrupted copy leaves no partial target, second run is a no-op, declined is remembered, pure decision function covers each condition.
* Not testable here (manual Windows checklist below): the real dialog, the old app running while adoption happens, and the WebView profile (not copied; the dialog says unsaved recovery data does not carry over).
* Files: `brand/*`, `frontend/scripts/brand-apply.mjs`, `tauri.conf.json`, `src-tauri/src/{adopt,legacy,brand_generated,lib,paths}.rs`, the string sites above.

**Checkpoint A1.** The owner builds and runs the Windows checklist. Success: the new app starts beside the old one, offers to bring the data over, shows the meetings, people and folders, skips onboarding, and the old app still works unchanged.

### A2. Clean-up (no visible change)

**WP4. Removals**, in this order, each its own commit:
1. Dead files (list in amendment 7). Delete, then `cargo check` and `tsc` decide.
2. Updater: `lib.rs` plugin lines for `updater` and `process`, both Cargo dependencies, the tray item `check_updates` and its handler, `tauri.conf.json` (`updater:default`, `process:default`, the plugin block), `UpdateDialog`, `UpdateNotification`, `updateService`, `useUpdateCheck`, `UpdateCheckProvider` (and its layout wiring), the About button, and both npm packages.
3. Pro and backend leftovers: the three profile commands with their structs and registration, `make_api_request`, the two backend-connection commands, `APP_SERVER_URL`, the CSP entry, and the sidebar `serverAddress`. Check `ModelSettingsModal.tsx` before removing the prop.
4. Telemetry in three stages so `tsc` guards each one: (a) replace `lib/analytics.ts` with a no-op stub; (b) remove the 94 call sites in 26 files, plus `AnalyticsProvider`, `AnalyticsConsentSwitch`, `AnalyticsDataModal` and the meeting-count helpers in `useRecordingStop.ts`; (c) delete the stub, the `analytics/` Rust module, its 25 registered commands, the `posthog-rs` dependency, the analytics block in `recording_commands.rs` (about lines 902 to 1002, with `classify_device_type`), and rewrite `PRIVACY_POLICY.md` to what the app actually does. Delete the analytics test file and fix the two tests that import it.
5. Migration `20261102000000_drop_unused_tables.sql`: `DROP TABLE IF EXISTS licensing; DROP TABLE IF EXISTS meeting_notes;`. The WP2 backup runs before it. Test that it applies after all earlier migrations (four existing tests already run the full chain in memory).
6. Em dashes (119 in 21 files): comments and log strings become ` - ` mechanically. The 6 user-visible strings, the 3 error strings and the 3 LLM prompt lines in `summary/processor.rs` are edited by hand, and the processor tests (30) must stay green. Then `lint:dashes` has an empty allowlist.
* Proof: `cargo test --lib` count equals baseline minus the 3 analytics tests plus new tests; `tsc` clean; frontend tests as classified in WP1.

**Checkpoint A2.** Build, behaviour unchanged. Settings, recording and summaries still work.

### A3. Look and feel

**WP5. Tokens, fonts, theme**
* `frontend/src/styles/tokens.css` (CSS variables for light and dark, the spec 3.2 values plus `sage`, `sage-tint`, `scrim`, `disabled`, hover and pressed variants) and `tokens.contrast.json` (each pair with its role). `globals.css` aliases the shadcn variables to the tokens. `tailwind.config.js` adds semantic colours (`paper`, `surface`, `line`, `line-strong`, `ink`, `ink-muted`, `accent`, `accent-strong`, `on-accent`, `sage`, `sage-tint`, `danger`, `success`, `warning`) and a serif family. Retoken the `.bn-*`, `.ProseMirror` and scrollbar rules in `globals.css`.
* Fonts via the two fontsource packages. Heading serif is a base style on `h1` to `h5` (74 headings), not per-component edits.
* **Theme provider (new, there is none today):** a small provider sets `.dark` on `<html>`, follows `prefers-color-scheme`, stores the override, and calls the Tauri window `setTheme` (adds `core:window:allow-set-theme`). Remove the forced `"theme": "Light"`. A Light, Dark, System control goes in the General settings tab. Wire BlockNote's `theme` prop (hard-coded `light` in `BlockNoteEditor/Editor.tsx` and `AISummary/BlockNoteSummaryView.tsx`) and the sonner toaster.
* `scripts/lint/contrast.mjs` reads the two token files and fails below role thresholds. `bun:test` unit tests pin known ratios (ink on paper 13.89, `accent-strong` on paper 5.11, and so on).

**WP6. Re-skin.** `scripts/codemod/palette.mjs` rewrites raw classes using a mapping table and prints a report of anything it could not map. The mapping, in principle:

| Raw class family | Becomes |
|---|---|
| `gray-50`, `gray-100` backgrounds | `surface` |
| `white` backgrounds | `paper` (cards) |
| `gray-200` borders and dividers | `line` |
| `gray-300` control borders | `line-strong` |
| `gray-600` to `gray-900` text | `ink` or `ink-muted` by shade |
| `blue-600` fills with white text | `accent-strong` with `on-accent` |
| `blue-50` to `blue-100` fills | `sage-tint` (info) or an accent tint |
| red, green, amber, yellow, orange | `danger`, `success`, `warning` |
| `bg-black/80` overlays (dialog, sheet) | `scrim` |

* Hand work the codemod cannot do: the 8 speaker colours in `lib/speakers.ts` (a designed set of speaker tokens with 4.5 text contrast), about 70 state-dependent colour ternaries, 10 gradients, 2 SVG strokes in `ModelDownloadProgress.tsx`, and the 5 `button.tsx` variants.
* One directory per commit, in this order: Sidebar and Logo (98), settings (`app/_components` 86, `app/settings`, preference components), People and Speakers (171), MeetingDetails and AISummary and the BlockNote views (98), onboarding (94), model managers and dialogs (the large top-level group, 714), `components/ui`. Then `lint:colors` turns on with an empty allowlist.
* Screens are verified with a repo-owned Playwright harness (`frontend/tests/ui/`, a mocked Tauri `invoke` like the one used for the earlier browser checks). It captures record, meeting, sidebar, people, five settings tabs, onboarding steps and the main dialogs, in light and dark at 1280 by 800. I review them against the spec tokens and the aesthetic reference, and the screenshots are attached to the pull request.
* Keyboard and target-size checks run in the same harness.

**WP7. Identity surfaces**
* About rewritten: wordmark, version from `getVersion()`, "Based on the upstream project, MIT licence", the full MIT text (bundled `LICENSE.md`), and a third-party notices page (`THIRD_PARTY_NOTICES.md`: Parakeet CC BY 4.0 attribution, WeSpeaker, Whisper, ONNX Runtime, llama.cpp, Qwen, Gemma terms, ffmpeg).
* `Logo.tsx` becomes a serif wordmark. Delete `public/logo.png` and `logo-collapsed.png` if unreferenced. Metadata and window title come from brand.
* Icons: render `icon-concept.svg` to 1024 px with Playwright, then `pnpm tauri icon` produces the full set (`.ico`, `.icns`, Store logos). Add `bundle.windows.nsis` with `installerIcon`, `sidebarImage` and `headerImage`, using plain on-brand BMPs generated from the SVG until you supply your own generated images (sizes are in spec section 3.9).
* Optional (F-UI-10, could): sidebar illustration if you provide it.

**Checkpoint A3.** Build and look. Review light and dark by eye.

### A4. Remaining Phase A items and close-out

**WP8. Recordings folder setting** (F-HK-7, should). Tests first.
* `recording_saver.rs` (`initialize_meeting_folder`) and `audio/import.rs` load the saved preference instead of calling `get_default_recordings_folder()`.
* Settings gets a folder picker (`select_recording_folder` is a stub today; use `tauri-plugin-dialog`). The picker warns when the path is inside OneDrive, iCloud Drive or Dropbox (detected from the known folder names under the user profile).
* New installs default to `<app data>/recordings`. Adopted or older installs keep their saved absolute path, because adoption copies `recording_preferences.json`.
* Deleting a meeting removes its audio. Recordings from an adopted install live in the earlier app's folder and are shared with it, so the new app must not delete files outside its own recordings folder without asking. Until then the adoption offer warns about it.
* Add the folder to the asset and fs scopes only if a later phase needs the frontend to read it (none today).

**WP9. Close-out**
* `scripts/check-traceability.mjs` (spec section 4), wired into `lint`.
* Full verification (below), independent review by a subagent that did not see the build, review findings fixed or accepted, and the manual Windows checklist handed to you.
* Ask you to run `ffmpeg -version` on the bundled binary for AC-HK-8 (the build environment cannot reach the download host).

## Files that change (patterns)

* Rust: `lib.rs`, `database/manager.rs`, `api/api.rs`, `audio/{recording_saver,import,decoder,recording_commands,recording_preferences}.rs`, `tray.rs`, `notifications/*`, `summary/templates/loader.rs`, new `adopt.rs`, `legacy.rs`, `paths.rs`, `brand_generated.rs`; deletions listed in WP4.
* Frontend: about 84 files for colours (one pattern, described once above); 26 files for analytics call sites; `layout.tsx`, `globals.css`, `tailwind.config.js`, `About.tsx`, `Logo.tsx`, `Sidebar/*`, settings components; new `styles/`, `scripts/`, `tests/ui/`, `brand/`.
* Config: `tauri.conf.json`, `package.json`, `Cargo.toml`, `.claude/*`, `docs/*`.

## Reuse (do not rebuild)

* The allowlist and marker logic in `api/recording_files.rs`, the SHA-256 pinning pattern in `diarization/model.rs` and `build/ffmpeg.rs`, the `Busy` guard pattern in `diarization/commands.rs`, `tauri-plugin-dialog` for the picker, the existing in-memory migration test pool in `database/repositories/*`, `lucide-react` for icons.

## Risks

1. **Identifier and adoption (riskiest).** Hard to prove on Linux. Mitigations: copy-only, markers, temporary folder then rename, old data never touched, tests on a temporary tree, a Windows checklist at A1. Tripwire: if the checklist fails and the cause is not quickly fixable, fall back to D2's alternative (keep the old identifier, change only visible names), which is a one-line change in `brand.json`.
2. **Re-skin regression.** 1,441 class uses in 84 files. Mitigations: codemod with an unmapped report, one directory per commit, screenshots in both themes, no logic edits in these commits.
3. **Telemetry removal.** 94 call sites. The stub stage lets `tsc` guard each removal. The three direct `invoke` calls in the consent switch go away with it.
4. **Migration ordering.** The backup precedes the drop migration. Older builds cannot open a database migrated by newer ones, which is why the identifier switch (separate data folder) comes first.
5. **LLM prompt text.** Dash edits in `summary/processor.rs` change model input. Hand edited, with the 30 processor tests as a guard.
6. **Dependencies.** Two fontsource packages and `rfd` as a direct dependency, all pinned. `posthog-rs`, the updater and process plugins, and two npm packages are removed. Lockfiles reviewed in the diff.
7. **Not testable here:** Windows dialog, WebView profile behaviour, NSIS visuals, the installer. Covered by the checklist.
8. **Existing red tests.** The 19 failures are unexplained. If the base commit is also red, they are fixed in WP1 or reported to you, never skipped silently.

## Options rejected

* Keep `<earlier identifier>` internally (D2's alternative): simpler, but leaves the upstream name in the data path and tray process. Kept only as the tripwire fallback.
* Edit or delete the old licensing and notes migrations: breaks sqlx checksum checks for every existing database.
* A TypeScript-AST codemod (ts-morph): heavy for class strings; a regex mapping with a report and screenshots is enough.
* Hand-placing font files with `next/font/local`: more steps than the pinned fontsource packages for the same result.
* Doing adoption last: the isolation it gives is worth more than deferring risk.
* A native modal dialog from inside `.setup`: blocking dialogs on the main thread can deadlock, so adoption runs before the builder.

## Proof (what runs before anything is called done)

Commands, from the repository root unless noted. The Rust recipe (system ONNX Runtime, stub `llama-helper`) goes into the new `CLAUDE.md`.

* `cargo check --lib` and `cargo test --lib` in `frontend/src-tauri`. Report passes against the WP1 baseline, with analytics tests removed and new tests added.
* In `frontend`: `pnpm typecheck`, `pnpm lint` (dashes, brand, colours, contrast, brand drift, traceability), `bun test`, and the Playwright UI suite.
* `pnpm brand:apply` with the name changed to "Marginalia", then `pnpm brand:check`: only `brand.json` and generated files differ (AC-ID-1).
* Independent review of the diff against `spec.md` and this plan, in a fresh subagent.

Windows checklist for you at each checkpoint:
* A1: install beside the old app; the adoption prompt appears; choose Copy; meetings, people, folders and models are present; no onboarding; the old app still opens its own data.
* A3: light, dark and system themes switch (including the title bar); the About screen shows the credit; the icon is the new one in the taskbar, tray and installer.
* A4: choose a recordings folder; a recording lands there; run `ffmpeg -version` on the bundled binary and send me the `configuration:` line.

## Acceptance criteria covered by Phase A

AC-ID-1 to AC-ID-6, AC-UI-1 to AC-UI-8 (AC-UI-9 only if the illustration is supplied), AC-HK-1, 2, 5, 6, 7, 8, 9, AC-NF-3, AC-PROC-1, AC-PROC-2, and the startup-time part of AC-NF-1.

## Later phases (each gets its own plan section and gate)

Order from 2026-11-01: A, then D (Live Q&A and My notes), then B, C, E, F (spec section 12).

| Phase | Content | Acceptance criteria |
|---|---|---|
| B. Privacy core | Retention, sweep, finalizer, transcript-only, consent reminder, first-run notice | AC-RET-1 to 15, AC-TO-1 to 4, AC-CON-1 to 3, AC-HK-4, sweep and reminder parts of AC-NF-1 and AC-NF-2 |
| C. Models | Models screen, cloud switch, Credential Manager, download manifest (and the Parakeet host question) | AC-MOD-1 to 6, AC-QA-5, AC-HK-3 |
| D. Live Q&A and My notes (next after A) | My notes pane and storage, notes in the summary prompt, benchmark in two profiles (CPU and CUDA for the NVIDIA GPU), context builder, Ask box | AC-QA-1 to 4, AC-QA-6, AC-QA-7, AC-NOTE-1 to 5 |
| E. Vault export | Format library and fixtures, one-way export, Sync screen, disclosure | AC-SYNC-1, 2, 5, 6, 8, 9, export part of AC-NF-1 and AC-NF-2 |
| F. Two-way sync | Import, conflicts, deletion propagation, after the device checks | AC-SYNC-3, 4, 7 |
| WP5 | Tokens from spec 3.2 plus hover and pressed variants | Also `surface-hover`, `accent-tint`, `danger-tint`, `success-tint`, `warning-tint`, eight speaker pairs and HSL copies of eleven tokens for BlockNote. All text pairs are in `tokens.contrast.json` (89 checks) | The codemod needed tints for alerts and badges; BlockNote's precompiled CSS reads `hsl(var(--x))` |
| WP5 | Theme stored as an override | Stored in WebView local storage, applied before first paint by an inline script | No flash of the wrong theme; nothing to migrate |
| WP5 | shadcn `accent` | shadcn's own `accent` (a grey hover) is now `surface-hover` in the five ui components, so `accent` means terracotta as the spec says | Name clash |
| WP6 | One directory per commit with before and after screenshots | Seven codemod commits, then hand work, reviewed with one full screenshot pass in light and dark (before shots taken once, light only). The first codemod commit also carried the speaker tokens and the codemod script | A full capture per directory would have tripled the run time without changing the review |
| WP6 | Not in the plan | Tailwind now scans `src/lib`, `src/hooks` and `src/contexts`; BlockNote overrides moved outside `@layer base` | Speaker colours had never been generated, and Tailwind silently dropped layered rules for classes it never saw |
| WP6 | Not in the plan | Keyboard fixes: focus ring on the summary editor, 24 px speaker chips, switches and resize handle, hover-only buttons visible on focus, an accessible name on the sidebar toggle | Found by the keyboard check (AC-UI-4) |
| WP7 | Installer images until the owner supplies generated art | Plain on-brand BMPs rendered from the icon SVG by `scripts/brand-assets.mjs` with Playwright's Chromium | No image library on the build machine |
| A3 review | Icon redrawn as an SVG master (spec 3.2, F-UI-9) | the owner supplied the final artwork on 2026-11-01: a transparent mark (`brand/source/mark.webp`) for the app and installer images, and a tiled version (`brand/source/app-icon.webp`) for the .exe, taskbar and tray. Used as given; `scripts/brand-assets.mjs` only resizes and converts | the owner's choice. The SVG concept is retired |
| A3 review | Serif for all headings, 10 px cards, 8 px controls | Serif for page titles (h1, h2) only, sans for section headings; 8 px cards, 6 px controls; no pill-shaped buttons or badges; sidebar with a header collapse button, one primary New recording button and compact navigation rows | the owner asked for a more modern look, not anchored to the upstream layout |
| WP8 | New installs default to `<app data>/recordings`; adopted or older installs keep their saved path | Also: an adopted install with no saved folder keeps the earlier default (where its recordings are); a recording whose folder cannot be written falls back to app data with a warning; a folder is checked before it is saved | Phase A review findings 1, 2 and 10 |
| WP9 | Independent review | Done by a subagent that did not see the build. Fixed: the recordings folder findings, the Settings label, sidebar keyboard access and names, an Escape exit from the editors (WCAG 2.1.2), the startup theme flash, the drop overlay, the three dead files still tracked (`core-old.rs`, `recording_saver_old.rs`, `recording_commands.rs.backup`), the hard-coded version and the upstream issues link. AC-ID-5 now excludes the test that proves the table is dropped | Review report, 2026-11-01 |

Feedback from the A1 and A2 Windows tests, to place when those phases are planned:

* **Phase C:** a summary through a local OpenAI-compatible server (LM Studio) failed because Quire sends the whole transcript to a custom address in one request (`summary/service.rs`, threshold 100000). It needs the model's context size, from a setting or from the server, and chunking like Ollama. Also: let the built-in engine use a GGUF from a folder the person picks (for example LM Studio's), so models are not downloaded twice.
* **Speakers (phase to be decided):** speaker detection separated a male and a female voice but mixed up two female voices.
* **Build (decide before Linux builds):** there is no `.gitattributes`, so migration files have CRLF on Windows and LF on Linux, and sqlx checksums differ between the two. Databases made by Windows builds would be refused by a Linux build.

## Phase D. Live Q&A and My notes

Status: approved by the owner on 2026-11-01 at the plan gate, with PD1 to PD4 as recommended. Branch `enhance/quire-phase-d`, started from the end of Phase A.

Covers F-NOTE-1 to F-NOTE-7, F-QA-1 to F-QA-8, AC-NOTE-1 to AC-NOTE-5 and AC-QA-1 to AC-QA-7. Same rules as Phase A: tests first, one commit per work package, a Windows installer and checklist at each checkpoint, an independent review before close-out.

### What the code research found (shapes the plan)

* Summaries: the UI builds the transcript text (with speaker names) and calls `api_process_transcript`; Rust runs chunk, combine and final-report steps in `summary/processor.rs`. The final user prompt is built inline (lines 498 to 504), so it needs a small pure builder before notes can be added and tested. The summary cache key must include the notes, or a regeneration after editing notes would reuse the old result.
* Nothing streams today: every provider returns one whole response, and the UI polls for summary status.
* The built-in model is not safe with two requests at once. An Ask arriving during a summary could swap responses, or time out and kill the summary (a timeout or a cancel shuts the whole sidecar down).
* Only Ollama and the built-in model are ever chunked. Cloud and custom servers (LM Studio) get the whole transcript in one request, which is why your LM Studio summary failed, and Ask would fail the same way.
* During a recording the meeting row does not exist yet; it is created a few seconds after Stop. Live lines are available from Rust (`get_transcript_history`) but carry no speaker. Crash recovery keeps live data in IndexedDB keyed by a frontend session id.
* The meeting page shows transcript and summary side by side; the live screen has no right-hand pane at all.

### Decisions for you at this gate

* **PD1. Where notes live during a recording.** Recommended: in the same IndexedDB recovery store as the live transcript (a new `notes` store keyed by the session id), moved into SQLite when the meeting is saved or recovered. One recovery path for both. Alternative: a `notes.json` in the meeting folder (on disk, but in a folder that may be shared with the upstream app).
* **PD2. Streaming.** Recommended: stream Ask answers word by word for Ollama, LM Studio and other OpenAI-compatible servers, and the cloud providers; the built-in model shows a progress indicator and the full answer at the end (streaming it needs a change to the bundled helper, which can follow later). Summaries stay as they are.
* **PD3. Context size for custom servers (pulled forward from Phase C).** Recommended: a "Context size" field for Custom OpenAI (default 8,192, which matches LM Studio's default), used to chunk summaries and to budget Ask. This also fixes the LM Studio summary failure. Without it Ask cannot work reliably with LM Studio.
* **PD4. CUDA benchmark profile.** The spec asks for a benchmark on CPU and on a CUDA build for your NVIDIA GPU. A CUDA build needs the NVIDIA CUDA Toolkit (a large download). Recommended: benchmark the normal CPU build in D4, and add the CUDA profile only if you want to install the toolkit.

### Order of work: four checkpoints

**D1. My notes** (F-NOTE-1 to 4, F-NOTE-6, F-NOTE-7; AC-NOTE-1 to 4)
* Migration `meeting_user_notes` (`meeting_id` primary key, cascade on delete, `body_blocks`, `body_markdown`, `updated_at`); repository with tests; `api_get_user_notes` and `api_save_user_notes`; explicit delete step added to the meeting delete transaction.
* Live notes: IndexedDB `notes` store (PD1), saved 1 second after the last keystroke, moved to SQLite when the meeting is saved (`useRecordingStop`) or recovered (`useTranscriptRecovery`), and deleted with the recovery record.
* UI: the meeting page's right pane gets My notes and Summary tabs; the live screen gets a right-hand My notes pane beside the transcript. Notes reuse the BlockNote editor (with the Escape exit from Phase A).
* Summary: notes go into the final report step as an `<attendee_notes>` block with the F-NOTE-3 rules; a pure prompt builder makes "no notes means a byte-identical prompt" testable (AC-NOTE-2); notes join the summary cache key.
* F-NOTE-6: after generation, summary lines that closely match a note line are shown in full ink and the model's additions in a softer tone. Done by a tested matching function, not by asking the model to mark them.

**D2. AI plumbing** (prerequisite for Ask; no visible change except PD3)
* A request queue for the built-in model: one request at a time, a queued request waits without timing out, and cancelling one request never kills another.
* Streaming client for HTTP providers (PD2) with an idle timeout instead of a whole-request timeout, a per-request cancel registry, and a Tauri event for streamed text.
* Custom OpenAI context size (PD3), used for summary chunking and the Ask budget.

**D3. Ask** (F-QA-1 to 8, F-NOTE-5; AC-QA-1, 2, 4 to 7, AC-NOTE-5)
* Pure, tested context builder (spec 3.4): notes first, labelled `[your notes]`; the newest lines up to the recent budget (8,000 tokens to start); BM25 matches from earlier lines up to the retrieval budget (3,000); every line labelled with speaker (saved meetings) and `mm:ss`.
* `api_ask_transcript(meeting_id or live, question)` reads live lines from `get_transcript_history` or saved lines from SQLite, plus notes; streams the answer; keeps only citations inside supplied segments; clicking a citation scrolls to the line.
* Ask box under the right pane on the live screen and on saved meetings, collapsed by default; session-only history; "Add to note" appends a labelled AI answer to My notes; "Sends the transcript to <provider>" shown when the provider is not on this computer (the cloud switch itself arrives with Phase C); "Download a model in Settings" when none is installed.
* Transcription first (F-QA-5): Ask runs at lower priority and is refused with a clear message when the transcription backlog is over a limit.

**D4. Benchmark and close-out** (AC-QA-3)
* Benchmark script on your PC: first-token time and transcription backlog with Parakeet running, over 30, 60 and 120 minute transcripts, for each installed model; record the numbers and set the budgets and the backlog limit here.
* Full verification, independent review, fixes, Windows checklist.

**D5. Notes-first meetings** (F-NM-1 to F-NM-6; AC-NM-1 to AC-NM-4; added 2026-11-02, needs your accept)
* Rust: `api_create_meeting(title)` inserts a meeting with no folder and returns its id. `save_transcript` takes an optional existing meeting id and, when given, sets `folder_path` and adds the transcripts to that row in one transaction instead of inserting a new meeting. The recording start command carries the optional meeting id through to the saver. `api_discard_empty_meeting(id)` deletes the row only when it has no transcripts, no notes, no folder and its default title (database only, never `delete_recording_files`). Tests first for each.
* Recovery: the IndexedDB recovery record stores the target meeting id, so a recovered recording attaches to that meeting (AC-NM-4).
* UI: "New meeting" button in the sidebar (above the Record button) and on the home screen; it creates the meeting and opens `/meeting-details?id=...` with My notes focused. The meeting page gets a Record button in its header while it has no recording; while recording it shows the live transcript beside My notes in the same page, using the existing live components. Leaving an untouched new meeting calls the discard command. The sidebar Record button behaves as today (F-NM-6).
* Notes during a meeting-first recording save straight to SQLite, since the row exists.
* Out of scope for D5: F-NM-7 (summary from notes alone) and more than one recording per meeting.

Decisions for you at this gate:
* **PD5. Default title.** Recommended: "Meeting, 2 Nov 2026 14:05", editable in place like today. Alternative: "Untitled meeting".
* **PD6. Second recording.** Recommended: one recording per meeting for now (F-NM-4). Adding a second recording to the same meeting means merging audio files and transcript timelines, which belongs with the retention work in Phase B.

### Windows checklist per checkpoint (for you)
* D1: type notes during a recording and after; close the app mid-recording and recover; notes are back and the summary uses them; regenerating keeps them.
* D2: run a summary with LM Studio (context size set) on a long meeting; it completes.
* D3: during a recording ask "what did I miss?"; answers cite times you can click; "Add to note" works; a question during a summary does not break the summary.
* D4: review the benchmark numbers and the chosen limits.
* D5: click New meeting and type at once; record from that meeting and stop; one meeting holds notes and transcript; open New meeting and leave without typing; it is gone from the list.

### Risks
* Built-in model concurrency is the riskiest change (it touches the summary path). Mitigation: the queue lands with tests in D2 before Ask uses it.
* Small local models may answer poorly over long meetings. Mitigation: the budgets and the "answered from" line make the limits visible; tuning in D4.
* Live speaker names are not available during a recording; live answers cite times only.

### Handoff, 2026-11-02 (Windows PC to Mac)

* Branch `enhance/quire-phase-d`. D1 to D5 are built, reviewed and fixed; the latest Windows installer was built from commit 91d66f3.
* Waiting on the owner: the Windows checklist above (D2, D3, D5), and the decision on Obsidian export (below).
* Open items: the token estimate for Chinese, Japanese and Korean text; Ask does not check that Ollama is running; built-in cancel within 2 s is untested; AC-NM-1 (notes focused in under 500 ms) is to be measured in an installed build; AC-NM-4 needs a real crash test.
* Obsidian request (2026-11-02, not yet in the spec): choose a folder; each meeting is a readable `.md` file there (title as file name, notes, summary and transcript in the body), so an Obsidian vault can show and organise it. The vault format in `sync-format.md` does not fit as written (ID file names, transcript in a JSON sidecar). Recommended: a one-way Markdown export ahead of Phase E. Needs a spec amendment and the owner's accept before code.
* Mac: CLAUDE.md lists Windows and Linux setup only. The first Mac session should work out the macOS build (Xcode command line tools, Rust, pnpm, CMake, ONNX Runtime, the sidecar binaries), record it in CLAUDE.md, and run the full verify. Meeting data and models stay on each computer; they are not in git.
* Mac result (2026-11-02, Mac, Apple silicon, macOS 26.6): setup recorded in CLAUDE.md. `pnpm verify` green (lint 6 of 6, 131 bun tests and 1 node test); Playwright 64 of 64; `cargo check --lib` clean; `cargo test --lib` 447 passed, 0 failed, 6 ignored. No macOS-only fixes were needed. `pnpm tauri:build` makes `Quire.app` and a `.dmg` (Metal and CoreML), ad-hoc signed; the app launches and creates its database. Open: the macOS ffmpeg download is not hash-pinned (Windows is), and it is a GPL build (concern 17); the Command Line Tools on the Mac are 14.3 and should be updated.

## Phase M. Markdown export for Obsidian

Status: approved by the owner on 2026-11-02 at the plan gate, with PM1 to PM5 as recommended. Covers F-MD-1 to F-MD-9 and AC-MD-1 to AC-MD-7 (spec section 2.13). Branch `enhance/quire-phase-m`, started from the end of Phase D. Same rules: tests first, one commit per work package, independent review before close-out.

### Decisions for you at this gate

* **PM1. When it exports.** Recommended: automatically (after save, after a summary, 5 s after notes stop changing) plus "Export all now". Alternative: only when you press Export.
* **PM2. File name.** Recommended: `2026-11-02 1405 Weekly planning.md` (sorts by date, rarely clashes). Alternative: the title only (`Weekly planning.md`), which clashes for recurring meetings.
* **PM3. Edits made in Obsidian.** Recommended: never overwrite them; list the file and offer "Replace with Quire's version" (F-MD-6). Alternative: Quire always overwrites its own files, and Obsidian edits are lost on the next export.
* **PM4. Deleting a meeting.** Recommended: delete its file only if unchanged since export. Alternative: always leave the file.
* **PM5. Order.** Recommended: build Phase M next, before B, after you finish the D checklist. It touches no recording or deletion code, so it does not hold up Phase B.

### Order of work

**M1. Renderer** (pure, no file access). `markdown_export/render.rs`: meeting, notes, summary markdown and named transcript segments in, file name and bytes out. Uses the strict front matter writer (sync-format section 4) and the name-cleaning rules (section 15). Neutralises image embeds, raw HTML and `javascript:` links. Fixture tests for AC-MD-2, AC-MD-3 naming and AC-MD-6.

**M2. Writer and state.** Migration `markdown_exports` (`meeting_id` primary key, cascade on delete, `rel_path`, `sha256`, `exported_at`); export folder and on or off in settings. Writer: path derived from cleaned names inside the chosen root, no symbolic links, temporary file then rename, outside-edit check by hash before any overwrite, rename or delete. Hooks after meeting save, summary completion, title or folder change, notes save (debounced) and meeting delete. Speaker names come from the same lookup Ask uses for saved meetings. Filesystem tests in a temporary tree for AC-MD-3 to AC-MD-5.

**M3. Settings.** A "Markdown export" card in Settings, General: folder picker (`tauri-plugin-dialog`), confirmation with the synced-folder sentence, on or off, "Export all now", last export time and the "edited in another app" list with Replace. UI test and screenshots in both themes (AC-MD-1, AC-MD-5).

**M4. Close-out.** Full verify on the Mac (and Windows when you are back), independent review, and the manual Obsidian check (AC-MD-7): point a real vault at the folder, check properties and folders, and watch for network requests.

### Risks
* Renames are the riskiest part: a title edit must move one file, never leave two or delete one you edited. The hash check guards it, with tests for each path.
* Obsidian may index a half-written file. Atomic rename avoids it.
* An export folder inside iCloud or Obsidian Sync puts transcripts on those services. The confirmation says so; the app cannot detect every sync tool.

## Phase B. Privacy core: retention, transcript-only, consent

Status: approved by the owner on 2026-11-02 at the plan gate, with PB1 to PB7 as recommended. Covers F-RET-1 to F-RET-14, F-TO-1 to F-TO-5, F-CON-1 to F-CON-6, AC-RET-1 to AC-RET-15, AC-TO-1 to AC-TO-4, AC-CON-1 to AC-CON-3 and AC-HK-4 (logs). Branch `enhance/quire-phase-b`, from the end of Phase M. Same rules: failing tests first for every deletion rule, one commit per work package, independent review, a release with both installers at the end.

### What the code research found (shapes the plan)

* The meeting row is saved by the window, not by Rust: Stop writes the files, then the window calls `api_save_transcript` and attaches notes. Rust never learns that the save succeeded, and Rust save errors are swallowed. A finalizer therefore has to be a Rust command the window calls after the save, and again after a crash recovery.
* Recording folders are named `<title>_<YYYY-MM-DD_HH-MM>` with `create_dir_all`, so two recordings with the same title in the same minute share one folder. Deleting one meeting's audio could remove the other's.
* Recordings live under several roots: the current setting, the app data fallback, the earlier `Music/<earlier recordings folder>` for adopted installs, and older meetings keep the folder they were made in.
* `delete_recording_files` removes transcripts and metadata too, stops at the first error and does not check a root. Meeting delete removes the database row first, so a failed file delete orphans the folder with no retry, and the sidebar still says everything was removed.
* The deletion allowlist misses `audio.aac` and upper-case extensions (`audio.MP3` from import), while speaker detection finds any audio extension, so deletion could miss a file that detection uses.
* `auto_save = false` still creates a folder with `metadata.json` and `transcripts.json`, never finalizes it, and sends no saved event (spec section 1 still holds).
* There is no audio playback in the interface today, so F-TO-3's "playback disabled" has nothing to disable.
* A consent toast with "Don't show this again" already exists (`lib/recordingNotification.tsx`, stored as `show_recording_notification`); the old `ComplianceNotification` with "US compliance required" is no longer shown. Every start goes through `useRecordingStart`.
* The external-link opener checks the scheme (http, https, mailto) but has no host allowlist, which AC-CON-2 assumes.
* Logs at Info include transcript text in the Whisper engine, and titles or folder paths (which hold titles) in about a dozen places; Debug logs include whole segments.
* On a first launch the database is opened only after onboarding, so a launch sweep must wait for it. No window focus event is handled today.

### Decisions for you at this gate

* **PB1. Where finalization runs.** Recommended: a Rust command `api_finalize_recording(meeting_id)` that the window calls after the save and notes attach (and after a recovery). It runs detection if that setting is on, stamps `finalized_at` and the deadline, and for Off deletes the audio. Alternative: move the whole meeting save into Rust at Stop, which is cleaner but rewrites the save and notes-first attach paths tested in D5.
* **PB2. Shared folders.** Recommended: from now on every recording gets its own folder (seconds plus a short random suffix). A folder that more than one meeting points at is never deleted automatically; it is listed as shared, with a manual choice.
* **PB3. Where deletion may happen.** Recommended: only inside a known recordings root (the current setting, the app data folder, the earlier default) or the exact folder the meeting row names when it carries the app's marker files. Anything else is listed as "outside the recordings folders" and kept.
* **PB4. Transcript-only folders.** Recommended: keep writing `transcripts.json` and `metadata.json` (text only), because crash recovery reads them; never any audio, checkpoint or temp audio file. Alternative: no folder at all, which loses crash recovery for transcript-only recordings.
* **PB5. The consent reminder.** Recommended: replace the current toast with the spec card (F-CON-1 to 4) and keep its stored "never show again" choice, so your earlier answer carries over. The guidance link opens only a short host allowlist (one reference site), checked live during the build.
* **PB6. Scheduled task (F-RET-11, should).** Recommended: defer. It needs a `--retention-sweep` mode that runs before the single-instance plugin, and a Task Scheduler entry; worth its own small checkpoint after B.
* **PB7. Defaults.** As accepted in the spec (D3a, D7): new installs 7 days; your existing installs start at Keep, so upgrading deletes nothing. Detect-on-save starts off.

### Order of work

**B1. Safe deletion and logs** (F-RET-5, 6, 7, 12; AC-RET-2, 3, 5, 10; AC-HK-4). Tests first.
* `retention/files.rs`: list and delete one meeting's audio artefacts (final audio in any case and extension including aac, checkpoints, `.quire_decode_` and legacy temp files, the vault `_audio` copy when sync exists), file by file, verifying each is gone, returning a result per file. Refuses links and junctions, folders without markers, shared folders (PB2) and folders outside known roots (PB3).
* Unique folder names for new recordings (PB2).
* Two-phase meeting delete (F-RET-12): mark deleting, remove files, then the row; a locked file keeps the meeting listed as "deleting" for the sweep to retry. The sidebar reports what actually happened.
* Log clean-up: no transcript text, question text, titles, names or keys at any level; folder paths logged without the title part. A test runs a scripted session and searches the captured logs.

**B2. Retention** (F-RET-1 to 4, 8 to 10, 13, 14; AC-RET-1, 4, 6 to 9, 11 to 13, 15).
* Migration: `audio_retention`, `audio_expires_at`, `audio_state`, `audio_deleted_at`, `finalized_at`, `mode` on `meetings`, existing rows set to Keep and `present` or `none`; a small `retention_state` table for the last run time (clock guard). The Phase A backup runs first.
* Pure `due(meeting, now)` with an injected clock; the finalizer command (PB1) with detect-on-save; stamping on save, recovery and import.
* Sweep: after the database is ready at launch, every 60 minutes, and when the window regains focus; one at a time behind a busy guard shared with detection and retranscription; mass-expiry guard (more than 20, or a quarter) and backwards-clock pause.
* Interface: a Retention section in Settings, Recordings (six choices, plain descriptions, the limits from F-RET-10, "Apply to existing" with counts and confirmation); per meeting "Audio kept / Audio deleted on 8 Nov / No audio saved / Deletion pending", "Keep this one" and "Delete audio now"; unmanaged and shared folders listed under Storage.

**B3. Transcript-only** (F-TO-1 to 5; AC-TO-1 to 4).
* A remembered "Transcript only: do not save audio" switch next to Record, carried per recording to the recorder, which then never builds the incremental saver; a finalization path that completes `metadata.json`, sends the saved event and stores `mode`.
* Detect speakers and Enhance disabled with a reason; the F-TO-4 wording and the one-sentence difference from Off.
* AC-TO-1 with a file watcher (the `notify` crate if already present, otherwise added and pinned) on the folder and the temp folder during a synthetic recording.

**B4. Consent and first run** (F-CON-1 to 6; AC-CON-1 to 3).
* The reminder card near the record controls, non-blocking (measured under 100 ms), with Got it, Never show this again and Read more; the Read more page with the spec 3.5 copy; the external reference verified live and opened through a host allowlist.
* The personal-use first-run notice: a step in onboarding for new installs, a one-time card for existing ones, readable again in a new Settings, Privacy section that also resets the reminder.

**B5. Close-out.** Full verify on the Mac, independent review, fixes, a release with both installers, and the Windows checklist.

### Windows checklist (for you)
* B1: delete a meeting while its audio is open in another program; it shows "deleting" and goes when the program closes. Logs from a recording contain no transcript text or titles.
* B2: set Off, record, stop: the transcript stays, the audio goes; set 24 hours and change the clock forward a day: the sweep deletes, and a 21-meeting batch asks first; the upgrade from your current install deletes nothing.
* B3: record in transcript-only; no audio file appears; detection is disabled with a reason.
* B4: the reminder shows on every start until you tick Never; the first-run notice shows once.

### Risks
* Deletion cannot be undone. Mitigations: tests first for every rule, Keep for existing installs, the mass-expiry and clock guards, shared and outside folders never touched, and a dry-run count before "Apply to existing".
* The finalizer depends on a window round trip; if the window closes between save and finalize, the next launch finds meetings with no `finalized_at` and finalizes them (never deleting before the save is confirmed).
* Windows file locks (antivirus, sync clients) make retry the normal path; the state stays "deletion pending", never a false "deleted".
* Phase B touches the recording stop path; the D5 notes-first tests guard it.

### Spec amendments proposed with this plan
* F-TO-3: there is no audio playback today, so only detection and Enhance are disabled.
* F-RET-7 and AC-RET-5: "never leaves the recordings root" becomes the known-roots rule (PB3), and shared folders are never deleted automatically (PB2).
* AC-CON-2: the guidance link uses a host allowlist added in B4; the general opener keeps its scheme check.
* F-RET-11: deferred to a checkpoint after B (PB6).

## Phase R. Remove the upstream association

Status: approved by the owner on 2026-11-02 at the plan gate, with PR1 to PR7 as recommended. The owner asked to drop the association with the upstream app now that Quire has moved beyond it. Branch `enhance/quire-phase-r`, from the end of Phase B.

### What must stay
* The MIT licence's one condition: the upstream copyright and permission notice stays in `LICENSE.md` (and in copies of the app). Nothing else about the upstream app is required.

### What the inventory found (2026-11-02)
* Upstream leftovers with no use in Quire: the archived Python `backend/` (with a git submodule pointing at the upstream whisper.cpp fork), 9 upstream CI workflows built around upstream signing secrets (none runs tests), upstream build scripts in `frontend/` (`build.bat`, `build.ps1`, `build-gpu.*`, `dev-gpu.*`), upstream docs and images (`docs/`, 33 MB, including the old README and demo GIFs), `CONTRIBUTING.md`, `frontend/README.md` and `frontend/API.md`.
* Functional ties: the Parakeet model downloads from a server the upstream project runs; data adoption from `<earlier identifier>` and the legacy database import screens; installs that adopted the old data and never chose a folder still default to the old `<earlier recordings folder>` folder; the Rust crate and the npm package are still named `<earlier name>`.
* Text: the About credit, the README credit, the `upstreamCredit` brand value, `PRIVACY_POLICY.md`, `THIRD_PARTY_NOTICES.md`, CLAUDE.md and the planning docs.
* Unchangeable: one comment in an applied migration (sqlx checksums every byte), and the upstream commits in the git history.

### Decisions for you at this gate
* **PR1. Credit.** Recommended: remove the About credit, the README credit and the brand credit value; keep the upstream notice in `LICENSE.md` (required) and one line in `THIRD_PARTY_NOTICES.md` pointing at it, which is where licences belong. Alternative: `LICENSE.md` only.
* **PR2. Data adoption and legacy import.** Recommended: remove them (`adopt.rs`, the database import screens, the Homebrew detector, the legacy names in `brand.json`). Your installs already adopted their data in Phase A, and new installs start fresh. After this, an old upstream install on another computer is no longer offered a copy.
* **PR3. The old recordings folder.** Recommended: on the first launch of this build, an install with no saved recordings folder gets its current folder written into its settings, so nothing moves and recordings keep landing where they are; then the legacy default goes. Folders already on disk keep their names (renaming them would break the paths stored with each meeting). Leftover `.<earlier name>_decode_` temp files stop being cleaned.
* **PR4. Parakeet download source.** Recommended: download from the public Hugging Face repository the model comes from, checked live during the build, with each file pinned by SHA-256 (part of F-MOD-8 pulled forward from Phase C). Existing downloaded models are kept and not downloaded again. Alternative: leave it until Phase C.
* **PR5. Internal names.** Recommended: rename the Rust crate and the npm package to `quire` (log filters and build scripts updated with them). The app identifier and data folder do not change.
* **PR6. Upstream leftovers.** Recommended: delete them (list above). Useful content is already in CLAUDE.md and the release scripts. The Mac and Windows release scripts and `build_installer_windows.bat` stay.
* **PR7. History.** Recommended: keep the git history as it is. The upstream commits are an honest record, the MIT licence allows them, and rewriting them away would also rewrite all of Quire's history again. Alternative: start the repository again from a single commit (loses all history).

### Order of work
* **R1. Settings safety first** (PR3), tests first: pin the current recordings folder for installs that rely on the legacy default, then remove adoption and the legacy import (PR2). A test proves an adopted install keeps recording to the same folder.
* **R2. Model source** (PR4): new pinned source, a test that a mismatched file is deleted and refused, existing models untouched.
* **R3. Names and credit** (PR1, PR5): crate and package rename, brand values, About, README, notices; the brand lint widens to every tracked file except `LICENSE.md`, `THIRD_PARTY_NOTICES.md` and applied migrations.
* **R4. Clean-up and close-out** (PR6): delete the leftovers, reword the planning docs to "the upstream project" where a name is not needed, full verify, independent review, release, Windows checklist.

### Windows checklist (for you)
* After installing: meetings, people and folders are all there; a new recording lands in the same recordings folder as before; transcription still works with the model you already downloaded; About no longer mentions the upstream app.

### Risks
* PR3 touches where recordings go; the pin runs before anything else reads the setting, and is tested on a copy of an adopted settings file.
* PR4 changes where a large model comes from; a wrong file is refused by its hash, never loaded.
* PR5 renames touch build scripts and the Windows cross-build; both installers are rebuilt and checked before release.

## Phase C. Models, keys and the cloud switch

Status: approved by the owner on 2026-11-02 at the plan gate, with PC1 to PC8 as recommended. Covers F-MOD-1 to F-MOD-8, AC-MOD-1 to AC-MOD-6, AC-QA-5 and AC-HK-3 (network inventory), with the spec amendment in section 17. Branch `enhance/quire-phase-c`, from the end of Phase R. Same rules: failing tests first, one commit per work package, independent review, a release with both installers at the end.

### What the code research found (shapes the plan)
* Keys: nine plaintext key columns across `settings` and `transcript_settings`, plus the key inside the `customOpenAIConfig` JSON. Five commands return keys to the window in plaintext, the window passes keys back to the model-list commands, and the config (key included) is broadcast as an event and printed to the window's console in six places. `geminiApiKey` is a column nothing reads. No credential store crate is a dependency.
* Cloud providers: `openai`, `claude`, `groq`, `openrouter` are cloud; `ollama` and `custom-openai` are local only when their address is on this computer (`ask/policy.rs`, `is_on_this_computer`, already tested). There is no switch today; a provider is used as soon as it is selected.
* Endpoints: the Ollama address defaults to localhost; the custom server address has no default; neither asks before a remote host is saved.
* API transcription (D8): Deepgram, ElevenLabs, Groq and OpenAI exist only as commented-out options and key fields. No code sends audio anywhere, so there is nothing to verify.
* Downloads: Parakeet and the speaker model are pinned by SHA-256. Whisper models (Hugging Face `main`) are checked by header and a size within 10 percent; the built-in summary models (Hugging Face `main`) by size within 10 percent and header. Catalogues are duplicated in the window (`lib/parakeet.ts` still lists a `v3-fp32` model the core does not have).
* **An upstream tie Phase R missed:** the build downloads ffmpeg from the upstream company's GitHub releases (`build/ffmpeg.rs`). Only the Windows archive is pinned; the Mac and Linux archives are not checked at all. The name lint only looks for the old product name, so it did not catch the company name.
* Network: 18 runtime call sites in Rust (6 downloads, 4 cloud model lists, 4 Ollama, 4 generation or test) plus 2 browser openers; the window makes no requests of its own. No inventory test exists.
* The Windows feedback about LM Studio summaries is already addressed: Phase D added a context size for custom servers and summaries are split to fit it (D2). Still to confirm on the PC.
* The built-in engine can only load models from its own catalogue (prompt templates are per model).

### Decisions for you at this gate
* **PC1. Key storage.** Recommended: the operating system's credential store through the `keyring` crate: Credential Manager on Windows, Keychain on the Mac (the spec named Windows only). Keys become write-only for the window: it can save, replace or remove a key and learns only "a key is saved", and every request that needs a key reads it in the core. On first launch each key is moved, read back, and only then cleared from the database; if the store is unavailable, saving a key is refused and an existing key stays where it is with a warning, never copied anywhere else. Alternative: keep showing keys in the window (show/hide), which keeps them flowing through the window and its console.
* **PC2. The cloud switch.** Recommended: one stored setting read by `cloud_allowed()`, off for fresh installs, with the one confirmation and the upgrade rule from F-MOD-5. A custom server or Ollama on another computer also counts as sending data off this computer, so it needs the switch as well as the F-MOD-7 confirmation. Alternative: only the four cloud providers need the switch; remote addresses get the confirmation only.
* **PC3. API transcription (D8).** Recommended: remove the dead options and their key fields; their keys (if any) are cleared by the PC1 migration. Bringing a provider back later is its own plan.
* **PC4. The manifest.** Recommended: one `models.json` in the repository with name, size, languages, source pinned to a revision, and SHA-256 for every Whisper, built-in summary, Parakeet and speaker file, checked live during the build. The core reads it at build time and the window gets it through one command, so the two copies of each catalogue go. Models already downloaded are hashed once in the background; a mismatch marks the model "needs downloading again" and it is not loaded.
* **PC5. ffmpeg's source.** Recommended: put the exact ffmpeg archives in use today on a release in your own Quire repository, pin all of them by SHA-256 and size, and point the build there; the GPL source and notice already attached to each release stay. Alternative: download from each platform's original builder, which means new binaries and new checks.
* **PC6. Network inventory.** Recommended: a lint like the log check: every outbound call site in Rust carries a `// net: <what enables it>` tag, and the lint fails on an untagged one (AC-HK-3).
* **PC7. The Models screen.** Recommended: one Models page in Settings with Transcription (Parakeet first, then Whisper) and Summaries and Q&A (built-in, Ollama, then cloud behind the switch), reusing the existing model managers. The transcription language list lives in the manifest, and a language outside Parakeet's 25 gives the Whisper recommendation.
* **PC8. A model from another folder (Windows feedback).** Recommended: defer. The built-in engine needs a prompt template per model, and LM Studio already works as a custom server.

### Order of work
* **C1. Manifest and pins** (PC4, PC5), tests first: a corrupted Whisper or summary download is deleted and refused; existing models are checked once; the ffmpeg build checks all platforms.
* **C2. Network inventory** (PC6): tag the 20 sites, then the lint.
* **C3. Keys** (PC1, PC3), tests first: seeded plaintext keys end in the store with the columns empty; an unavailable store refuses to save and writes no plaintext; no command returns a key; the window's console prints no key.
* **C4. Cloud switch and endpoints** (PC2), tests first: a fresh install has no cloud provider selectable and every cloud path stops before a request; an upgrade with a configured cloud provider starts on with a notice; a remote address needs confirmation.
* **C5. Models screen** (PC7) with UI tests.
* **C6. Close-out:** full verify, independent review, release, Windows checklist.

### Windows checklist (for you)
* After installing: your summary provider still works; if you used a cloud provider, the switch is on with a notice; your keys are in Credential Manager (Windows Credentials, entries ending in com.openedtools.notes) and Settings shows them only as saved; the Models screen lists the models you have as installed without downloading them again; a summary through LM Studio works on a long meeting.

### Risks
* C3 moves secrets: the database column is cleared only after the stored key reads back the same.
* On the Mac, an unsigned build may ask for Keychain access again after each update.
* C1 hashes several GB of existing models once; it runs in the background and never blocks a recording.

## Phase E. Vault export (one way)

Status: approved by the owner on 2026-11-02 at the plan gate, with PE1 to PE6 as recommended. Covers F-SYNC-1 to F-SYNC-4, F-SYNC-9, F-SYNC-10 and AC-SYNC-1, AC-SYNC-2 (export side), AC-SYNC-6, AC-SYNC-8, AC-SYNC-9, with the format in `sync-format.md`. Branch `enhance/quire-phase-e`, from the end of Phase C. Same rules: tests first, one commit per work package, independent review, a release with both installers at the end. Two-way sync (Phase F) stays out: it waits for the device checks in `sync-format.md` section 15.

### What the research found (shapes the plan)
* The vault is the contract with the future iPhone app: stable ID-based file names, titles in front matter, sidecar transcripts, `_people`, `_folder.json`, a version marker. It is not the same thing as the Phase M Obsidian export, which writes readable date-and-title file names for a person to browse.
* Phase M already has the safe parts the vault needs: the strict front matter writer (`markdown_export/render.rs`), name cleaning for Windows, atomic writes that stay inside the chosen folder and never follow links (`writer.rs`), and "never overwrite a file edited elsewhere". Phase E reuses them rather than copying them.
* The vault will hold real meeting content in an iCloud folder. Nothing about it touches the repository: every test and fixture uses generated, clearly fictional meetings (AC-SYNC-1 asks for 50).
* Audio in the vault depends on retention across devices (`sync-format.md` section 10), which only makes sense once something reads the vault back.

### Decisions for you at this gate
* **PE1. What comes next.** Recommended: Phase E now, export only, because the iPhone app needs a vault to read and this is the safe half (nothing is ever read back). Alternatives: start the iPhone app first and come back to E, or a short clean-up phase first (the two-female-voices speaker mix-up, `.gitattributes` line endings, the deferred scheduled sweep PB6).
* **PE2. Vault and Obsidian export side by side.** Recommended: keep both, in separate folders: the vault (machine format, for the phone) and the Obsidian export (readable, for you), each with its own on/off. Alternative: one folder for both, which makes Obsidian show ID-named files and sidecars.
* **PE3. Where the truth lives.** Recommended: the database stays the desktop's working store and the vault is the exchange (`sync-format.md` 16.8, option one). The only database changes are the new `sync_id` columns and a `sync_state` table.
* **PE4. Audio in Phase E.** Recommended: no audio in the vault yet; the audio switch appears in Phase F with the retention rules that need both directions. Alternative: offer the switch now, off by default, write-only.
* **PE5. The vault folder.** Recommended: on Windows, offer the iCloud Drive folder when it exists (`iCloudDrive\Quire`), refuse a root path over 120 characters and warn over 100 (AC-SYNC-6), and show the iCloud disclosure before the first write (F-SYNC-2). Turning it off leaves the files; a separate confirmed action removes the app's files.
* **PE6. Fixtures.** Recommended: build the shared conformance fixtures for the export side now (`docs/vault-fixtures/`, generated content only), so the iPhone app can test against the same files later.

### Order of work
* **E1. Format library**, tests first: the note, sidecar, person, folder and marker writers, byte-stable, with the fixtures (PE6) and the Windows name rules.
* **E2. Database**: `sync_id` columns (ULID, from `created_at`), `sync_state`, filled on first export, never changed after.
* **E3. Exporter**: atomic writes, sidecar before note, skip unchanged rows, then the verification re-read (`sync-format.md` 16.5); a mismatch marks nothing as synced. Round trip test over 50 generated meetings (AC-SYNC-1), and "never synced" over the exported vault (AC-SYNC-9).
* **E4. Sync screen**: choose folder, disclosure, on/off, "Export now", status, remove the app's files (AC-SYNC-8), with UI tests.
* **E5. Close-out**: full verify, independent review, release, Windows checklist.

### Windows checklist (for you)
* Turn on the vault, choose the iCloud Drive folder, read the disclosure, export. Check in File Explorer that `Quire` holds `quire-format.json`, one `.md` and one `.transcript.json` per meeting, `_people` and your folders, and nothing else (no audio, no keys). Check the files reach iCloud on the web. The Obsidian export keeps working as before.

### Risks
* iCloud for Windows is only partly documented; Phase E writes only, so the worst case is a slow or duplicated upload, never lost meetings.
* A large first export (hundreds of meetings) runs in the background and never blocks a recording.

## Phase K. Desktop clean-up

Status: approved by the owner on 2026-11-02 at the plan gate, with PK1 to PK5 as recommended. Small items found in testing and in earlier reviews, before the iPhone app's next step. Branch `enhance/quire-phase-k`. Same rules: tests first, one commit per item, independent review, a release with both installers.

### What the research found (shapes the plan)
* Speakers: detection embeds each line with the WeSpeaker ResNet34 model and estimates the number of speakers from the biggest gap in the clustering tree. Two similar voices sit close together, so "Auto" can merge them; the code says so, and the Detect dialog already lets you give the number of speakers, and each line can be reassigned by hand. The fix is a better voice model, chosen by measurement, not a guess at thresholds.
* Line endings: the repository stores migrations with LF; the Windows build converts them to CRLF on purpose, because your Windows database was created from CRLF files and sqlx checks every byte. A `.gitattributes` rule would only make that explicit; changing line endings for real would make the Windows app refuse its own database.
* The scheduled sweep (PB6, deferred from Phase B): audio is deleted on time only while the app runs.
* Accepted but unfixed in earlier reviews: confirming many deletions passes a count, not the list; the sweep checks for detection and retranscription only when it starts; recordings kept because their folder is shared or outside the recordings folders are not listed; credential store calls and vault file work run on async worker threads (turning the vault off waits for a long first export); three audio import tests read a sample from the deleted backend and so never run; a few compiler warnings.

### Decisions for you at this gate
* **PK1. Speaker model.** Recommended: measure the current model against the 3D-Speaker CAM++ model (Apache-2.0, about 28 MB, also used by sherpa-onnx) on a public meeting recording with labelled speakers (for example from the AMI corpus, CC BY 4.0), downloaded to this Mac and never committed, with the existing opt-in accuracy check; switch only if it is clearly better, pinned by SHA-256 in `models.json`. Alternative: keep the model and only make the Detect dialog suggest setting the number of speakers.
* **PK2. Line endings.** Recommended: a `.gitattributes` that marks migrations as never converted, plus a test that the Windows build script converts every migration, so the current, working arrangement cannot drift. Nothing changes for your databases.
* **PK3. Scheduled sweep.** Recommended: on Windows, a `--retention-sweep` mode that runs before the single-instance check, does one sweep and exits, and a daily Task Scheduler entry the app adds while retention is not Keep and removes when it is (shown in Settings). The Mac waits. Alternative: leave it; deletion happens the next time the app runs.
* **PK4. Review leftovers.** Recommended: fix them all: confirm by the list of meetings, check for detection and retranscription before each deletion, list shared and outside recordings in Settings with a manual choice, move credential store and vault file work off the async threads, and fix the warnings.
* **PK5. The three dead import tests.** Recommended: replace them with tests that read a short generated WAV, so they run again (an edit to existing tests, so it needs your yes).

### Order of work
* **K1** line endings (PK2), **K2** review leftovers (PK4, PK5), **K3** scheduled sweep (PK3), **K4** speaker model measurement and switch (PK1), **K5** close-out: verify, review, release, Windows checklist.

### Windows checklist (for you)
* Settings shows the daily audio check while retention is not Keep; Task Scheduler lists it; after a day with the app closed, an expired recording's audio is gone. Speaker detection on a meeting with two similar voices separates them (if PK1 switched the model).

### Risks
* A new speaker model changes the voices remembered for people: voiceprints from the old model cannot be compared with the new one, so remembered voices are kept per model and re-learned as you confirm speakers.
* A scheduled task runs the app without a window; it must never record, never show anything, and exit when the app is already open.

## Phase L. Local model polish: names, faster first text, a model guide, transcript check, the iPhone look

Status: approved by the owner on 2026-11-03 at the plan gate, with PL1 to PL6 as recommended. Asked for that day after trying the desktop build. Covers the desktop (Windows and Mac share the same frontend) and, where marked, the iPhone app. Branch `enhance/quire-phase-l`. Same rules: tests first, one commit per item, independent review, made-up fixtures only.

### What the research found (shapes the plan)
* Names: the desktop already takes a title from the summary. The template asks for `# [AI-Generated Title]`, and when a summary finishes the first heading replaces `meetings.title` (`summary/service.rs`). So a meeting is named only when a summary runs, the name has no fixed shape, and it overwrites a name you typed. The iPhone never names a meeting.
* Models: the built-in list is Qwen 3.5 2B and 4B and Gemma 3 4B and 1B ("Fast", about 1 GB), all with a 32k window. `llm_client::generate_summary` already sends one prompt to whichever provider is chosen, so a title call needs no new connection code.
* Slow first text, from the code (not yet measured): the live path cuts audio only when the speaker pauses for 0.5 s, with no maximum length, so the first line appears only after the first full sentence (about 4 to 7 s), and continuous speech can show nothing at all (the upstream code notes this as issue 756). Audio also reaches the voice detector in 0.6 s steps. Parakeet is loaded when recording starts and unloaded when it stops, so every recording pays the load time again. The iPhone already cuts at 14 s and after a 0.6 s pause.
* Transcript editing: there is no way to change a line's text today, by hand or otherwise. Only speakers can be changed. Retranscribing replaces every line.
* Look: the desktop uses the same colours and fonts as the iPhone (`tokens.css`) but has no illustrations: the home screen shows "Welcome to Quire!" and a button, and recording shows a pulsing dot.

### Decisions for you at this gate
* **PL1. Automatic names.** Recommended: a separate, short title call when the transcript is final (desktop and iPhone), whether or not a summary is made. It reads the start of the transcript and your notes and returns a topic of at most six words. The summary stops renaming meetings. A meeting is named only while it still has its default name, so a name you typed is never replaced. "Suggest a name" on the meeting does it again on request. Off when no local model is set up; a cloud model is used only if you have already turned the cloud switch on (Phase C).
* **PL2. Name format.** Recommended: a setting with a pattern built from `{date}`, `{time}`, `{topic}` and `{folder}`, a live preview and a default of `{date} {topic}` (for example "2026-11-03 Budget review"). Dates are year-month-day so names sort in order; characters that are not allowed in file names are removed, since the vault file is named from the title. The same setting exists on the iPhone.
* **PL3. Faster first text.** Recommended: measure first, then fix. A test plays a made-up recording through the live path and records the time to the first line, before and after. Then: keep Parakeet loaded while the app is open (loaded in the background at start, so the first recording does not wait), cut a line after at most 14 s of continuous speech as the iPhone does, and feed the voice detector in smaller steps if the measurement shows it helps. Goal: the first line within 2 s of the first pause. Cost: about 1 GB more memory while the app is open; a setting turns this off on smaller machines.
* **PL4. Model guide.** Recommended: a "Which model suits this computer" panel in Settings, Models. It reads the memory and graphics (Apple Silicon, NVIDIA or neither), recommends a model in plain words (for example: "8 GB and no graphics card: Gemma 3 1B (Fast). Summaries take about a minute for an hour's meeting."), and has a "Test speed" button that summarizes a made-up sample transcript and reports how long it took. Nothing is sent anywhere.
* **PL5. Transcript check.** Recommended: yes, as a suggestion list you review, never automatic. "Check transcript" asks the local model for likely mistakes: misheard words, a name spelled differently from People or your notes, the same term spelled two ways. Each suggestion shows the line, the original words, the fix and the reason, with Accept, Edit and Skip, plus "Accept all of this kind" for a repeated name. Lines can also be edited by hand. The original text of every changed line is kept so a change can be undone, and retranscribing warns that it would replace your fixes. Desktop in this phase; the iPhone later, after you have tried it on the desktop (its smaller model makes more false suggestions). Alternative: hand editing only, no model check.
* **PL6. Desktop look.** Recommended: bring the iPhone's style across, sized for a window: sage hills with a small terracotta sun behind the home header, terracotta hills along the bottom of the recording view, the record button with its soft ring, the mirrored waveform, the pill tabs for Transcript, Summary and Notes, folder cards and a one-click Copy on each tab and each answer. Drawn as SVG from the tokens in light and dark, and checked by the existing contrast and screenshot passes. Your ChatGPT art can replace the hills later in both apps. A Mac build is not part of this phase; the same code will look the same there.

### Order of work
* **L1** name pattern and title prompt, shared rules tested on both apps (PL1, PL2); **L2** desktop naming, the setting and "Suggest a name"; **L3** iPhone naming with Apple's model; **L4** first text: the timing test, then the changes (PL3); **L5** model guide and speed test (PL4); **L6** desktop look (PL6); **L7** line editing and the transcript check (PL5); **L8** close-out: verify, review, a desktop release and a TestFlight build.

### Your checklist after Phase L
* Desktop with Gemma 3 1B: record a short made-up conversation and check that the first line appears quickly and the meeting is named in your format; rename one by hand and check that it stays; run "Check transcript" and accept, edit and undo one suggestion; open the model guide and run the speed test. iPhone: a recording is named in the same format.

### Risks
* A 1B model writes weaker names and more false suggestions. The prompt limits it to words that occur in the transcript or notes, and nothing changes without your yes.
* Keeping Parakeet loaded uses memory all the time; the setting and the guide say so.
* Cutting a line mid-sentence at 14 s can split a sentence over two lines. The iPhone already does this, and the desktop's batch paths are unaffected.
* Edited lines no longer match the audio exactly; the original text is kept for that reason.

## Phase N. Thought mode, one-tap record, the phone's meeting list, shorter Settings, a clean history

Status: approved by the owner on 2026-11-03 at the plan gate, with PN1 to PN6 as recommended (PN6 asked again before it runs). Asked for that day after trying the iPhone screens. Covers the desktop and the iPhone where marked. Branch `enhance/quire-phase-n`. Same rules: tests first, one commit per item, independent review, made-up fixtures only.

### What the research found (shapes the plan)
* The iPhone's tabs do not match the spec (F-IOS-UI-2 names Meetings with folders, Record, People): "Transcripts" is a flat list and "Library" opens People. The phone shows the vault's folders but cannot make one.
* Record always opens a sheet first (transcript only, folder, model), on every tap.
* Long dictation is already safe line by line on the iPhone (each line is written to the note as it arrives, I2) and on the desktop (lines go to the browser store as they arrive, audio checkpoints every 30 s, and the recovery dialog offers them after a crash). What is missing is a mode for it: no consent reminder, no speaker detection, and a way to turn the ramble into a prompt.
* GitHub's contributor list comes from the authors in the commit history: 854 commits, most by the upstream project's authors. The repository is not a GitHub fork, so only a new history removes them. `LICENSE.md` keeps the upstream copyright notice, which the MIT licence requires; that stays.
* Several Settings sections open with a paragraph of explanation (retention, vault, models, privacy) before the control.

### Decisions for you at this gate
* **PN1. The phone's tabs.** Recommended: Home, Meetings and People. Meetings shows folders first (with their meeting counts), then unfiled meetings, newest first, with search. People stays as it is under its own name.
* **PN2. Folders on the phone.** Recommended: make, rename and move meetings into folders for the phone's own meetings, written to the vault in the existing folder format (sync-format section 9). Until two-way sync (Phase F) the desktop does not read them back, so a folder made on the phone shows on the phone and in the vault folder only; the screen says so. Alternative: wait for Phase F and keep folders read-only on the phone.
* **PN3. One-tap record.** Recommended: on both apps, tapping record starts at once with the choices you used last (transcript only, folder). The options sheet appears only the first time, when the speech model is missing, or when you ask for it (a long press on the iPhone, the small menu next to the button on the desktop). The consent reminder keeps its own "Never show this again".
* **PN4. Thought mode.** Recommended: a second way to start, "Record my thoughts", on both apps. It is a normal meeting, so it is saved line by line, synced and kept the same way, but: no consent reminder, no speaker detection, named "Thoughts" in your name format, and filed in a folder named Thoughts. When it ends, instead of a meeting summary it offers "Make it a prompt": the local model turns the transcript into one clear, well-ordered prompt (your words and intent kept, filler and repeats removed, nothing added), shown under the transcript with Copy; "Copy transcript" is beside it for pasting into any model you choose. No length limit beyond the device's storage.
* **PN5. Shorter Settings.** Recommended: on both apps, each section keeps one plain sentence and the control; the longer explanation moves behind "More about this", closed by default, never hiding a warning that needs action.
* **PN6. A clean history on GitHub.** Recommended: replace the repository's history with one starting commit of today's code, authored by openedtools with Claude as co-author, then force-push main and delete the older releases and tags so no old commit stays reachable; republish the latest installers as a new release. A full copy of the old history is kept on this Mac outside the repository (a git bundle), in case you ever need it. Upstream credit stays in `LICENSE.md` as the licence requires. GitHub can take a while to refresh its contributor count. This cannot be undone on GitHub once pushed, so it is the last step, after you have seen the new release work. Alternative: keep the history.

### Order of work
* **N1** phone tabs and the Meetings list (PN1); **N2** phone folders (PN2); **N3** one-tap record on both apps (PN3); **N4** thought mode on both apps (PN4); **N5** shorter Settings (PN5); **N6** close-out: verify, review, desktop release, TestFlight build; **N7** the clean history (PN6), only with your yes at that moment.

### Your checklist after Phase N
* iPhone: tap record once and it starts; long press shows the options; record your thoughts for several minutes with the screen locked, then "Make it a prompt" and Copy; make a folder and move a meeting into it. Desktop: the same one-tap start and thought mode; Settings sections are short. GitHub: the contributors page lists only you and Claude (after GitHub refreshes).

### Risks
* One-tap record skips the moment where you see the folder choice; the recording screen shows where it is being saved, and the folder can be changed after.
* A prompt from a 1B model may drop a point; the transcript is always beside it, and the prompt is labelled AI generated.
* Rewriting history breaks any clone or link to an old commit; the only clone is yours on this Mac and your PC (the PC needs a fresh clone afterwards, which the checklist will say).

## Phase P. Free-form notes, a resizable meeting window, copy for another AI, better speaker detection

Status: approved by the owner on 2026-11-30 at the plan gate: PP1 to PP4 as recommended, PP5 item 1 only (PP5.2 and the model measurement deferred, so P6 is dropped). Asked for after using the desktop meeting window. Desktop only. Branch `enhance/quire-phase-p`. Same rules: tests first, one commit per item, independent review, made-up fixtures only.

### What the research found (shapes the plan)
* Live recording screen (`app/page.tsx`): the transcript fills the screen and My notes is a fixed 380 px column (`LiveNotesPanel`). Nothing can be dragged and the transcript cannot be hidden.
* Saved meeting (`MeetingDetailsSplitView`): already has a draggable divider, but it only moves between 30 % and 50 % for the transcript, so the notes can never take most of the window, and the transcript cannot be hidden.
* My notes is a BlockNote editor. It shows block handles (the drag dots and "+" at the left of every line) and a "type / for commands" placeholder, which is what makes it feel like a block tool rather than a page you write on.
* The notes already shape the summary (F-NOTE-3, `<attendee_notes>` in `summary/processor.rs`) and Ask (F-NOTE-5). Nothing new is needed there except making it visible.
* Copy exists for the transcript alone (`useCopyOperations.ts`, with speaker names and `[mm:ss]`) and for the notes alone. Nothing copies both with a prompt.
* Speaker detection (`diarization/`) gives each transcript line one voice embedding and groups them by average-linkage clustering. Transcription runs on the mixed microphone and system audio, so a line does not know which source it came from, and a long line that holds two voices gets one blended embedding. The opt-in accuracy check (`accuracy_check.rs`) runs on six AMI meeting clips kept outside the repository; its numbers before and after go in the deviations log.

### Decisions for you at this gate
* **PP1. Layout.** Recommended: the live screen and saved meetings share one layout, transcript on the left and notes (and summary) on the right, with a divider you drag anywhere from 20 % to 80 %; double-click puts it back; the position is remembered. A "Hide transcript" button folds the transcript away so the notes fill the window, and a slim "Show transcript" tab at the left edge brings it back. Hiding never stops the transcript being recorded. Remembered between meetings.
* **PP2. Free-form notes.** Recommended: keep the same editor (stored notes unchanged, no migration) but strip it to a page: no block handles, no slash-command placeholder, a plain "Write your notes..." prompt, calmer type, a small formatting bar only when text is selected, and the usual shortcuts (`-` list, `#` heading, `[]` checkbox, Cmd+B/I). Alternative: a plain text box (simplest, loses bold, lists and checkboxes).
* **PP3. Notes in the summary.** Already done. Recommended: say so where it matters: the Generate summary button reads "Generate summary (uses your notes)" when notes exist.
* **PP4. Copy notes and transcript.** Recommended: a "Copy notes + transcript" button beside the notes (live and saved). It copies, as plain Markdown: a short prompt asking for a summary that follows the same rules as the built-in one (your notes first and in your words, the transcript fills in detail, decisions, action items with owners, open questions, disagreements flagged), then the title, date and speakers, then your notes, then the transcript with `[mm:ss] Name:` lines. Built by one tested function. Copying is your action and nothing is sent anywhere. Alternative: use the selected summary template's sections in the prompt.
* **PP5. Speaker detection.** Recommended, in this order, each measured with the accuracy check before it is kept:
  1. Smarter grouping that works on every existing recording: long lines are measured in short overlapping windows so one line holding two voices no longer blurs them, the grouping gets a refinement pass (each line moves to its nearest voice until nothing changes), and the speaker-count guess is tuned on the clips. Kept only if accuracy goes up and no clip gets worse by more than 2 points.
  2. Microphone and system for new recordings: during recording, note for each transcript line whether the microphone or the system audio was louder, and store it with the line (the `speaker` column was made for this and is unused). Detection then puts microphone lines under you and groups only the other voices. Large gain on calls with headphones, none for one laptop in a room. Touches the audio pipeline, so it gets its own commit and a recording test on both platforms.
  3. Not now: swapping the speaker model (a second model, CAM++, is already in the private test folder). It would make remembered voices unusable until meetings are detected again. Measured only, and brought back to you with numbers if it wins clearly.

### Order of work
* **P1** shared resizable layout and Hide transcript on both screens (PP1); **P2** free-form notes (PP2); **P3** the notes hint on Generate (PP3); **P4** Copy notes + transcript with the prompt builder and its tests (PP4); **P5** grouping improvements with before and after accuracy (PP5.1); **P6** live words as they are spoken (PP6, added 2026-11-30); **P7** close-out: verify, independent review, Playwright screenshots, desktop release.

### Added on 2026-11-30: live words as they are spoken (PP6)
Asked for mid-phase: show text while a person is still speaking and correct it as more is heard, instead of waiting for them to finish.
* What the code does today: the live path (`audio/pipeline.rs`) sends a line to the engine only when the VAD closes it, after 500 ms of silence or 14 s of continuous speech, so text appears up to 14 s late. The VAD already holds the open line's audio (`ContinuousVadProcessor::current_speech`), and the transcript events already carry an unused `is_partial` flag.
* **PP6. Approved by the owner on 2026-11-30 as recommended (on by default):** about once a second while someone is speaking, the open line's audio so far is transcribed again and shown as a preview at the end of the live transcript, in muted text that changes as more is heard. When the line closes, the normal final line replaces the preview. Previews are never saved, never reach Ask, the summary or the vault, and are skipped when the engine is still busy, so final lines are never delayed. A setting "Show words as they are spoken", on by default, turns it off for slow machines. Works with Parakeet and Whisper; the cost is extra engine work during speech (Parakeet handles it easily; a large Whisper model on a slow CPU may preview less often).
* **P6** in the order of work, before the close-out (now P7). Tests: the VAD snapshot (unit), the preview scheduler (only the newest snapshot, none while busy, none after the line closes; unit), the UI preview replaced by the final line (Playwright with mocked events).

### Your checklist after Phase P
* Record a short call: drag the divider, hide and show the transcript, type notes with a list and a checkbox. Stop, open the meeting, Copy notes + transcript, paste into Claude and check the summary. Run Detect speakers on an older meeting and on the new call and see whether the grouping is right.

### Risks
* Windowed measuring makes detection slower (about 2 to 3 times the embedding work on long lines); the progress bar already covers it.
* The microphone hint is wrong when your voice also comes through the speakers into the microphone (no headphones); then it falls back to grouping by voice alone.
* The copied prompt holds the whole transcript; very long meetings can exceed a chat window. The button says how long the copy is.

## Phase S. Drag meetings into folders, a resizable sidebar

Status: approved by the owner on 2026-11-30 at the plan gate, PS1 and PS2 as recommended. Asked for after using the Phase P build. Desktop only. Branch `enhance/quire-sidebar`. Same rules: tests first, one commit per item, independent review, made-up fixtures only.

### What the research found (shapes the plan)
* Meetings move between folders only through the "Move to folder" menu on each meeting (`Sidebar/MoveToFolderMenu.tsx`), which calls `moveMeetingToFolder` in `SidebarProvider.tsx`. The move itself, the database write and the vault update already exist; nothing in Rust changes.
* The sidebar is a fixed 16rem (`w-64`), 4rem when collapsed. The same 16rem is written separately in `MainContent`, the live screen's hills (`app/page.tsx`) and the status overlays (`StatusOverlays.tsx`), so the width has to come from one place.

### Decisions for you at this gate
* **PS1. Drag and drop.** Recommended: drag a meeting onto a folder to move it there; drop it on the "Meeting notes" heading to take it out of every folder. The folder under the pointer is highlighted, and a closed folder opens after you hold the meeting over it for about half a second. The folder that receives the meeting opens so you can see it land. Dropping on the folder it is already in does nothing. "Move to folder" stays for the keyboard and for anyone who prefers a menu. Not in this phase: moving several meetings at once, and reordering folders.
* **PS2. Sidebar width.** Recommended: drag the sidebar's right edge anywhere from 12rem to 30rem (about 190 to 480 px); double-click the edge to go back to 16rem; the width is remembered. Collapsing still gives the narrow icon bar, and expanding returns to your width. Everything beside the sidebar follows it.

### Order of work
* **S1** one shared sidebar width and the draggable edge (PS2); **S2** drag and drop into folders and out of them (PS1); **S3** close-out: verify, independent review, Playwright screenshots, desktop release when you ask.

### Your checklist after Phase S
* Drag a meeting into a closed folder (it should open), into another folder, and onto "Meetings" to unfile it. Widen and narrow the sidebar, collapse and expand it, restart the app and check the width stayed.

### Risks
* The native drag preview looks slightly different on Mac and Windows; it is the system's own and is not styled.
* Very long folder or meeting names still cut off with an ellipsis at narrow widths; widening the sidebar shows more.

### Phase S deviations (2026-11-30)
* **Pointer events instead of HTML5 drag and drop.** The independent review found that Tauri's native file drop, which audio import relies on, blocks HTML5 drag and drop in the Windows webview, and WebKit's dragleave makes the highlight flicker. Meetings are now dragged with pointer events and the folder under the pointer is found by hit-testing, so it works the same in every webview and leaves file import untouched. Behaviour is as approved, plus Escape cancels a drag and a small preview with the meeting's name follows the pointer.
* **Review fixes.** Grabbing the sidebar edge no longer makes it jump, a lost pointer still saves the width, the sidebar never takes more than half the window, and the sidebar and everything beside it now change width together without a 300 ms animation on only some of them.
* **Not verified in the installed app yet.** The UI tests run in Chromium with a mocked core; dragging needs a check in the real app on the Mac and on Windows.

## Phase Q. Faster options: Gemini and a cost guide, live cloud transcription with Soniox, the graphics card on Windows

Status: approved by the owner on 2026-11-30 at the plan gate, PQ1 to PQ3 as recommended. Asked for after using the Phase S build: the local model is too slow for summaries and questions. The owner chose Gemini plus a cost guide, live transcription with Soniox, and the graphics card on Windows. Desktop only. Branch `enhance/quire-cloud`. Same rules: tests first, one commit per item, independent review, made-up fixtures only. Every cloud path stays behind the cloud switch (F-MOD-5), which stays off by default, so with it off the app is as local as before (NF-1).

### What the research found (shapes the plan)
* Cloud summaries and Ask already work for OpenAI, Claude, Groq, OpenRouter and a custom server, behind the cloud switch, with keys in the system credential store (Phase C). Gemini is not a provider. Google offers an OpenAI-compatible endpoint, so Gemini can reuse the existing OpenAI client with a fixed address instead of a new client.
* Prices seen on 2026-11-30 for one hour-long meeting (about 12,000 tokens in, 1,000 out): OpenAI gpt-5-nano about $0.001, Claude Haiku 5.5 about $0.002, Gemini 2.5 Flash-Lite about $0.002, Groq gpt-oss-20b about $0.001 (price not confirmed on Groq's own page). Gemini has a free tier, but Google's pricing page says free-tier content is used to improve Google products; paid-tier content is not. Groq's free tier allows 8,000 tokens a minute, too few for a full transcript in one request.
* No cloud transcription exists: Phase C removed the dead Deepgram, ElevenLabs, Groq and OpenAI options (PC3), and said bringing one back is its own plan. This is that plan.
* Soniox: $0.12 an hour live, $0.10 an hour from a file, speaker labels included, live audio is not stored, and audio is never used for training. It streams over a WebSocket and returns words as they are recognised, marked final or not, which fits the live words added in Phase P (PP6): unfinished words go to the preview line, final words to the transcript.
* Other speech services cost more (Deepgram about $0.29, AssemblyAI about $0.30 an hour live, both charge extra for speakers) or train on audio by default. Groq Whisper is the cheapest from a file ($0.04 an hour) but has no live mode and no speakers.
* Granola's free plan is paid for by venture funding (about $190M raised); it uses Deepgram and AssemblyAI for speech and OpenAI and Anthropic for summaries under no-training agreements, and limits history to 30 days rather than limiting meetings.
* The Windows build runs the summary model (`llama-helper`) on the processor only; the Mac build already uses Metal. llama.cpp has a Vulkan backend that runs on NVIDIA, AMD and Intel graphics. The Windows build is cross-built on the Mac with `cargo xwin`, so Vulkan needs its shader compiler and headers on the Mac and the Vulkan import library for Windows. A Vulkan build fails to start where no Vulkan driver is installed, so the processor build has to stay as a fallback.

### Decisions for you at this gate
* **PQ1. Gemini and the cost guide.** Recommended: add Gemini to the summary and Ask providers, with a key field like the others. Beside each cloud provider and model, show the rough cost of one hour-long meeting, mark the cheapest sensible choice, and give the date the prices were checked with a link to the provider's price page. Prices live in a config file in the repository, not in code, so they can be updated without touching logic. Gemini shows one extra line: "On Google's free tier, Google may use what you send to improve its products." The app cannot tell a free key from a paid one, so the line is always shown.
* **PQ2. Live transcription with Soniox.** Recommended: a Soniox choice under Transcription, labelled "Sends audio to Soniox" and unavailable while the cloud switch is off. When chosen, the recording's audio streams to Soniox during the meeting; unfinished words show as the live preview and final words as transcript lines with Soniox's speaker labels (Speaker 1, Speaker 2 and so on, renamed as now). The audio is still recorded on this computer as before. If the connection drops or the key is rejected, the app says so once and carries on with the local model for the rest of the meeting, so a meeting is never lost. Local Parakeet stays the default. Not in this phase: sending an old recording to Soniox, and matching Soniox's speakers to voices remembered in People (that matching uses the local speaker model).
* **PQ3. The graphics card on Windows.** Recommended: build the Windows summary engine twice, with Vulkan and for the processor only, and use the Vulkan one when it starts and loads a model, falling back to the processor one otherwise. The model guide (Phase L, L5) stops telling NVIDIA owners to go to Ollama or LM Studio. If Vulkan cannot be cross-built on the Mac, this item stops and comes back to you with the options (build on the PC, or drop it) rather than changing the release process silently.

### Order of work
* **Q1** Gemini provider and its key (PQ1); **Q2** the price file and the cost guide in the model settings (PQ1); **Q3** Soniox live transcription with fallback to local (PQ2); **Q4** Vulkan summary engine on Windows with the processor fallback (PQ3); **Q5** close-out: spec updates (F-MOD-3 brought back for Soniox, F-MOD-4 adds Gemini, the network inventory gains the Gemini and Soniox call sites with `// net:` tags), verify, independent review, Playwright screenshots, desktop release when you ask.

### Your checklist after Phase Q
* With the cloud switch off, check that Gemini and Soniox cannot be chosen. Turn it on, add a Gemini key, summarise a meeting and ask a question. Add a Soniox key, record a short call, check that words and speakers appear live, then turn off Wi-Fi mid-meeting and check that it carries on locally. On the PC, summarise a meeting with a local model and compare the time with before.

### Risks
* Prices and model names change often; the guide shows the date they were checked and is only a guide.
* Soniox's speaker labels are per meeting, so the same person is "Speaker 1" in one meeting and may be "Speaker 2" in the next until renamed.
* A Soniox key is needed; Soniox's site did not state free credits. Live transcription costs about $0.12 an hour while recording.
* The Vulkan cross-build may not work from the Mac (see PQ3). Even when it does, the speed gain depends on the PC's graphics and needs a check on the real PC.
* Turning the cloud switch on sends transcripts or audio off this computer, which is the trade-off the owner accepted for speed; it stays a per-provider, opt-in choice.

### Phase Q deviations (2026-11-30)
* **Q3 Soniox: set aside, then brought back.** After Q1 and Q2 the owner asked why cloud transcription was needed when cheap cloud summaries now work (the summary models read text only; transcription is local and free) and first chose to skip it. They then asked to see the speech-to-text services and prices too, and chose Soniox live only. Built as a transcription provider inside the existing line-by-line pipeline: the live preview streams the open line's speech to Soniox and shows Soniox's words as they arrive, and the end of a line sends only what was not yet sent (when the line starts with exactly what was streamed; otherwise the streamed part is closed and dropped and the whole line is sent), then a finalize returns the line with its speaker number. Silence is never sent; the connection stays open for the meeting, so the settings say to budget per hour of meeting. A failure at the start or mid-meeting moves the rest of the recording to Parakeet, said once; with the cloud switch off or no key, Soniox chosen behaves as Parakeet. Speakers are applied when the meeting is saved, through the same path as speaker detection, only when at least 80 % of the saved lines match Soniox's lines by start time; voices are not remembered for those meetings (run Detect speakers for that). Review fixes: turning the cloud switch off mid-recording, or any give-up, closes the stream at once; a preview that ran past the line's end no longer makes the line send twice; the person is told at the start when no local fallback model is loaded; speaker labels wait for their own meeting instead of being used up by an import that finalizes first; a late reply keeps the preview generation of the line it was streamed for. The Transcription settings show the speech-to-text price sheet from the same price file. The network lint now recognises WebSocket connections.
* **Q2 the cheapest models are always offered.** The built-in model lists for OpenAI and Claude predate the cheapest models, so the priced models are listed first (cheapest first) whatever the provider returns.
* **Q4 cross-built on the Mac after all.** llama.cpp's Vulkan build needs only the headers, the shader compiler and an import library for Windows' Vulkan loader; the first two come from Homebrew and the third is generated with llvm-dlltool (`desktop/scripts/vulkan-for-windows.sh`). The graphics-card engine imports only three Vulkan functions directly, all present in every Windows Vulkan loader, and looks up the rest at run time. It is added to the installer through the cross-build's config override, so the PC's own build (`build_installer_windows.bat`) is unchanged and still makes a processor-only installer.
* **Q4 model guide.** A Windows PC with an NVIDIA card now gets Qwen 3.5 4B (16 GB or more) or 2B, with "Use Test speed to check", instead of the advice to install Ollama or LM Studio. Other graphics cards are not detected by the guide but are still used by the engine when Vulkan finds them.
* **Q5 review fixes.** The independent review found the fallback caught only a crash: a model that failed to load on the card, or a hung driver, kept failing every time. Now any failure of a request on the graphics-card engine (stop, error reply or time-out), unless the person cancelled it, switches to the processor engine for the session and runs the same request again there once. The engine also counts only separate graphics cards (integrated graphics share system memory and can be slower than the processor), offloads the whole model when it and its cache fit instead of capping at an estimated layer count, and the health and idle loops of an earlier engine process now stop when a new one starts. The Windows cross-build was checked: the installer holds `llama-gpu-helper.exe` next to `llama-helper.exe`, keeps the templates and ONNX Runtime, and has no home-folder paths. Left as is: the model lists fetch on each keystroke of a typed key (the existing pattern, only with the cloud switch on), and a dated preview model name shows "No price on file".
* **Not verified on a real PC yet.** The graphics-card engine has only been built and inspected on the Mac; whether it starts, how much faster it is, and the fallback on a PC without a Vulkan driver need a check on Windows.

## Phase G. The people map: who meets with whom, what each person committed to, shared topics

Status: PG1, PG3, PG4 and PG5 chosen by the owner on 2026-11-30, all as recommended; PG2 and PG6 as recommended; approved by the owner on 2026-11-30 ("Approve and build"). Asked for by the owner after trying the Phase Q build ("a network map from the people, for cross correlation in meetings"). Desktop only in this phase. Branch `enhance/quire-people-map`. Same rules: tests first, one commit per item, independent review, made-up fixtures only (no real names anywhere in tests, screenshots or the repository).

### What the research found (shapes the plan)
* Most of the data already exists. `people` is the directory and `meeting_speakers` links each meeting's speaker slots to a person, so "who was in which meeting" is one query. The People page (`components/People/PeopleView.tsx`) already shows a person's notes, voice memory, meetings and a search of what they said. It does not show who they meet with, what they committed to, or what they talk about.
* Commitments need no AI. Every built-in template with action items writes them as a table with an **Owner** column (for example `| **Owner** | Task | Due | ... |` in `standard_meeting.json`), so they can be read from the saved summary and matched to people by name.
* People are also *mentioned* in meetings they did not attend ("ask Sam about the tap"). A person's name, as typed in People, can be found in transcript lines with a whole-word match. A first name shared by two people is ambiguous and has to be shown as such, never guessed.
* Topics need the model. The desktop already makes a separate short call for names (`summary/naming.rs`); a similar call can list a meeting's main topics (projects, organisations, recurring subjects). On a small local model it takes seconds per meeting and adds noise, so it is a separate, later step.
* No graph library is installed. `d3-force` (ISC licence, small, no DOM of its own) can lay out the people while the app draws the SVG itself from the design tokens, so light and dark, contrast and keyboard focus follow the existing rules.
* The map is only as good as the speaker names: a meeting where speakers are still "Speaker 1" adds no one. The map has to say how many meetings it cannot use and why.
* This is sensitive. A picture of who meets whom, and what they promised, is more revealing than any one meeting. It is computed on this computer from data already here; nothing new is sent anywhere, and nothing is added to the vault.

### Decisions for you at this gate
* **PG1. What links two people.** Recommended: a line between two people for each meeting they were both in (thicker for more meetings), and optionally a dashed line when one *mentioned* the other in a meeting. Clicking a line lists the meetings behind it, newest first. Alternative: meetings only, no mentions.
* **PG2. The person page.** Recommended: add three sections to the existing page: "Meets most with" (people and meeting counts), "Committed to" (action items naming them as owner, with the meeting, the due date, and a link to the line it came from), and "Mentioned in" (meetings they were talked about but not in). Alternative: a separate dashboard screen.
* **PG3. The map screen.** Recommended: a "Map" view on the People page: a force-laid-out graph of people, sized by number of meetings; filters for a date range, a folder and a minimum number of shared meetings; click a person to open their page, hover or focus a line to see the meetings. "You" (the person marked as yourself) can be hidden, since you are in almost every meeting and would sit in the middle of everything. A table view of the same links is beside it for keyboard and screen reader use (WCAG). Alternative: the table view only, no graph.
* **PG4. Topics.** Recommended: in a later step (G5), opt-in: "Find topics" asks the chosen model for up to five topics per meeting, stored on this computer and editable; topics then link meetings on the map and on person pages ("Sam and Alex both talk about the pond budget"). Off until you turn it on. Alternative: no topics in this phase.
* **PG5. Ask across meetings.** Recommended: later, not in this phase. Questions like "What has Sam promised this month?" need answers drawn from many meetings at once, with the same citation checks as Ask, and deserve their own plan once the map shows what is worth asking. Alternative: include a first version now.
* **PG6. Privacy.** Recommended: the map, mentions, commitments and topics stay on this computer; they are derived from meetings and are rebuilt when a meeting changes or is deleted, so a deleted meeting leaves nothing behind in the map. Nothing goes into the vault or to the iPhone in this phase. The People page says this in one sentence.

### Order of work
* **G1** the link data in Rust: shared meetings per pair, mentions with whole-word matching and ambiguous names marked, action-item owners read from summaries; all with made-up fixtures, rebuilt on meeting change and delete (PG1, PG6); **G2** the person page sections (PG2); **G3** the map and its table view, filters, "hide me" (PG3); **G4** close-out of the map: verify, independent review, screenshots in both themes; **G5** topics, opt-in (PG4), with its own review; **G6** a desktop release when you ask.

### Your checklist after Phase G
* Name the speakers in a few real meetings, then open People, Map: check the lines match who was in which meeting, click a line and a person, hide yourself, filter to one folder. Open a person and check "Committed to" against their meetings' action items. Turn on topics, run "Find topics" on a few meetings and correct one.

### Risks
* Unnamed speakers leave people out; the map counts the meetings it cannot use and links to naming them.
* Owners in action items are written by the model ("Sam", "Sam B.", "the treasurer"); only names that match one person are linked, the rest are listed as "not matched".
* A first name shared by two people cannot be resolved from a mention; such mentions are shown as ambiguous rather than guessed.
* A graph with hundreds of people gets crowded; the minimum-shared-meetings filter and the date range keep it readable, and the table view always works.

### Phase G deviations (2026-11-30)
* **Computed, not stored.** The plan said the links are "rebuilt when a meeting changes"; they are computed on each request from the meetings already in the database, so there is nothing to rebuild and nothing can go stale. A test deletes a meeting and checks nothing of it remains.
* **Review fixes (G1 to G3).** Independent review: no privacy or data-safety problem; fixed with tests:
  * Mentions are scanned only in the meetings the filter selects, and the person page reads only lines containing one of the person's names; the screens say when the 200,000-line limit is reached.
  * The date filter uses your local days, sent as instants, and every stored time form is read.
  * A name that is also an everyday word ("Will", "Mark", "May") does not count at the start of a sentence; possessives ("Sam's") count; accented names match.
  * An action item's owner is matched by first name only when nothing but an initial follows, so "Sam Smith" never claims Sam Brown's task; "Sam And Alex" splits.
  * Tables with Deliverable or Planned Work columns count as commitments; owners matching no one are listed on the map, as the plan's risk note promised.
  * Names are found with Aho-Corasick instead of one large regular expression, which could exceed its size limit and slow down on non-ASCII lines; a test runs 3,000 people.
  * A shared name with one of its people in the room is not counted as ambiguous.
  * Hide me hides only you; "me" comes from the server, so the switch works when you are not on the current map; merging away the person marked as you keeps the mark.
  * The map: people come before lines in the tab order, lines get a focus ring and grow when hovered, focused or chosen, a mention between two people who also met is bowed so the lines do not overlap, and hovering a person shows a ring in both themes.
  * The person page reloads its links after a rename; filter changes wait a quarter second before searching.
* **G5 topics: the button is the opt-in.** The plan said topics are "off until you turn it on". There is no separate switch: nothing is asked of the model until you press Find topics in People, Map, Topics, which says which model is used and that a cloud model receives the transcript. Topics are edited by renaming (which merges) and removing in that list, not on each meeting's page.
* **G5 review fixes.** Independent review of topics: the cloud switch already refuses a cloud model (through the summary call's guard) and topics go with their meeting; fixed with tests: removing a topic asks first and says how many meetings in all it leaves, including those outside the filters, and renaming asks when it reaches beyond them; numbers in a topic stay ("2027 roadmap", "3D printing") and only list markers are stripped; "The maintenance budget" and "Surety bonds" are no longer taken for chatter; letter case is folded the same way as the database, so what shows as one topic is renamed or removed as one; a topic removed or renamed away in a meeting never returns there, the person's topics plus the model's never exceed five, and Look again (after a confirmation) asks the model about every meeting in the filter again; only the newest answer is shown after a filter change; Stop says it is stopping, focus returns to the control used, a meeting is never sent twice; the prompt's fence is case-insensitive and a very long first line is cut, not dropped; pressing Enter to rename no longer closes the confirmation it opens.

## Release versions (the owner's request, 2026-12-01)

Every release so far was "0.4.1" with a commit code in its tag, so neither the installer nor the app said which build it was. From the next release each has its own version, three numbers, set in one place:
* `node frontend/scripts/lint/versions.mjs set 0.5.0` changes the app (`tauri.conf.json`), the npm package, the Rust crate and its `Cargo.lock` entry together; a lint check (`versions`) fails if they differ or are not three plain numbers (tests in `tests/lint/versions.test.ts`).
* `release.sh` tags `v0.5.0`, titles the release "Quire 0.5.0", names the installers `Quire-0.5.0-mac-arm64.dmg` and `Quire-0.5.0-windows-x64-setup.exe`, and still attaches fixed-name copies so the "latest" links in the README keep working. It refuses a version that is already released, so a new release needs a raised number.
* The version shows in Quire (sidebar foot, About), in Windows' installed apps list, and in the log file's first line. Older releases keep their names.
* The next release is 0.5.0.

## Fixes after Phase G (2026-12-01)

The owner's report from Windows with Parakeet: words shown as a live draft sometimes never became a line. On this Mac the live path loses nothing: tests with a made-up monologue spoken by the Mac's voice (24.6 s, no pauses) show every second reaching the transcriber with and without the 14 s cuts and when stopping mid-sentence after a cut, and, with the real Parakeet model, every piece transcribed. One transcription worker holds the model exclusively, and the window keeps every line it receives. So the loss is a finished piece coming back empty or failing on that PC, which could not be seen because an installed Windows app had no log. Fixed (PR 8, released as quire-v0.4.1-76bc0f6):
* **Words seen are kept.** When a finished piece comes back empty, fails, or finds the model unloaded, the last draft shown for that line becomes the line; final text always wins, and nothing is made up without a draft. A piece is no longer dropped silently when the model is not loaded.
* **A log file** (`%LOCALAPPDATA%\com.openedtools.notes\logs\quire.log`; on a Mac `~/Library/Logs/com.openedtools.notes/quire.log`), at most about 10 MB, counts, timings and errors only.
* **Soniox could not start.** The check before recording knew only Whisper and Parakeet; Soniox is ready when its Parakeet fallback is.

## Phase C2. Continue recording

Status: asked for by the owner on 2026-12-01 ("you can't continue a recording once you've stopped it; especially unhelpful for recording thoughts"), with four choices, all as recommended: Continue on the meeting page and on Home; a divider, times running on; the summary or prompt made again; with earlier audio already deleted, only the new audio kept. Desktop here (branch `enhance/quire-continue`); the iPhone follows in `plan-ios.md`.

### What the research found
* A recording is one session: the recorder writes its own folder and audio file, the window saves its lines as a new meeting at Stop, and finalizing decides retention once. A meeting has one audio file, which speaker detection, retranscription and retention rely on.
* A notes-first meeting already points the next recording at an existing meeting through the record target and the usual auto-start; a continuation uses the same route and differs only at the save.

### What was built
* **C1, the save** (`continuation.rs`): the new part's lines follow the earlier ones on one timeline (from the end of the earlier audio, or of the last line when the audio is gone); a `meeting_parts` row records where the part starts and when it was recorded; its audio is joined to the meeting's file with FFmpeg, silence standing in for earlier audio already deleted so times and audio stay in step; the audio's state and deadline are worked out again from the latest stop, keeping the meeting's retention (Off deletes at once, as after a first recording). A transcript-only meeting continues transcript only, whatever Settings says. Only a meeting recorded on this computer can be continued.
* **C2, the window:** Continue on the meeting page (meetings recorded here) and "Continue 'name'" on Home for the most recent recording; thoughts stay thoughts (no consent reminder); the save goes to the meeting, notes typed meanwhile join its notes, and the summary or prompt is made again from the whole transcript when automatic summaries are on; a "Continued at 14:05" divider marks each part.

### Review record
Independent review, fixed with tests:
* **Enhance could have deleted earlier lines.** It replaces every line from the audio file, which for a continued meeting may hold silence or not every part; it is refused and hidden for continued meetings. Speaker detection is refused when silence stood in for deleted audio or a part's audio is kept apart.
* **The transcript-only override could reach a later recording** after a start that failed early. It is now an argument of the start command, set and cleared within that one call.
* **A part never starts before lines already there:** the later of the audio's end and the last line's end, with silence filling any gap in the join.
* **The sweep cannot delete the audio being joined:** its old deadline is held until the new one is set; a refused deletion keeps the audio, as after a first recording.
* **A part's own folder is removed only when it is safe:** after a successful join, inside a recordings folder, used by no meeting, and holding no audio pieces never merged; a join that fails keeps it and records where. A folder left by an earlier failed save can no longer be picked up.
* **A reload no longer makes the summary again:** the page address loses its "continued" mark once the summary starts.
* **Smaller items:**
  * Home offers the most recent recording, not the most recently edited meeting.
  * Soniox's speaker numbers are cleared.
  * A failed join leaves no temporary file.
  * The Continue button has a spoken label.

### Known limits
* Speakers are not detected again for a continued part: its lines stay unlabelled until named (or detected from the Speakers menu when all its audio is there), so names already given are never lost.
* A summary edited by hand is made again too, when automatic summaries are on (the owner's choice).
* Each continuation re-encodes the meeting's audio once, at a good bitrate.
* A continuation interrupted by a crash is offered by recovery as its own meeting, not added to the earlier one; nothing is lost.

## Copy options (the owner's request, 2026-12-01)

Asked for after trying 0.5.0: when copying a transcript, choose whether it has timestamps, speaker names and so on, or is just the words. Both apps, one set of choices, kept between uses; the default is what copying always produced.
* **Desktop:** a small button beside Copy on a meeting's transcript opens three tick boxes (Timestamps, Speaker names, Title and date) with an example line that changes as you choose. With all three off the copy is only the words, one line each. Copy notes + transcript uses the same timestamp and speaker choices for its transcript block (and drops the Speakers line when names are off).
* **iPhone:** the Copy on the Transcript tab becomes a menu with the same Timestamps and Speaker names choices (no heading on the phone).
* Summaries, answers and notes copy as before. Copying is the person's own action; nothing is sent anywhere.

## Paragraphs (the owner's request, 2026-12-01)

Asked after trying 0.6.0: one sentence was often split into several lines, each with its own time. Cause: the speech detector closes a line after half a second of quiet. Chosen path: group for reading and copying (a longer pause threshold is a separate, later trial).
* Lines of one speaker with at most 2.5 s between them show as one paragraph under the first line's time; limits of 60 s, 700 characters and continued-part breaks; a live-streaming line stands alone. Lines are unchanged underneath, so each can still be edited (the Edit mark floats beside the text) and Ask still jumps to a line.
* Copy gains "Join into paragraphs" (on by default) for Copy and Copy notes + transcript.
* Shared rules and cases: `docs/vault-fixtures/paragraphs.json`, read by both apps' tests. Requirement F-COPY-2, acceptance AC-COPY-2.

## No jump back after saving (the owner's report, 2026-12-02)

After Stop, saving and summarising take a while, and two seconds after the save the app opened the saved meeting wherever the person had gone (for example into Settings). Now the meeting opens by itself only if the person is still on the screen where they pressed Stop (and the same for opening a recovered meeting); otherwise they stay where they are and the "View Meeting" button in the notice remains. Unit-tested in `tests/lib/auto-navigate.test.ts`.
## New meeting in a folder (the owner's request, 2026-12-02)

Asked for while setting up for a call: start a new meeting directly inside an existing folder instead of dragging it there afterwards.
* **Desktop:** a "+" on each folder row (shown on hover and on keyboard focus, like Rename and Delete) runs the existing New meeting flow, files the meeting in that folder, opens the folder and the meeting. Recording stays a separate, explicit step (the Record button in the meeting), so nothing records by surprise. Requirement F-NM-8, acceptance AC-NM-5.
* **iPhone:** the same in the folder's menu (plan-ios.md IM).

## Phase U. A built-in updater, so the security prompts appear only on the first install

Status: approved by the owner on 2026-11-30 at the plan gate, UP1 to UP4 as recommended. Asked for after installing the Phase P release: Windows shows "Windows protected your PC" and needs "Run anyway" on every install, and the Mac needs right-click, Open. Desktop only (Mac and Windows). Branch `enhance/quire-phase-u`. Same rules: tests first, one commit per item, independent review, made-up fixtures only.

### What the research found (shapes the plan)
* The prompts come from the installers being unsigned and downloaded by a browser, which marks the file as coming from the internet (Windows Mark of the Web, the Mac quarantine attribute). A code-signing certificate would remove them, but every certificate shows the owner's verified legal name in the installer, which the no-personal-data rule forbids. Ruled out.
* A file the app downloads itself is not marked by a browser. Tauri 2 (this app uses 2.6.2) has an official updater plugin that downloads a new build, checks its signature against a public key built into the app, installs it and restarts. Its signature uses a minisign key pair that names no one.
* Phase K removed the upstream updater on purpose: it carried the upstream project's key and called the upstream endpoint (plan Phase K item 2; spec AC-HK-5 "no network call to the updater endpoint"). The spec's NF-1 says the app is offline by default: with sync and the cloud switch off, the only traffic is something the person starts, and every outbound call site carries a `// net:` tag (`scripts/lint/network.mjs`, AC-HK-3).
* Releases (`frontend/scripts/release.sh`) build the Mac dmg and a Windows NSIS installer cross-built on the Mac, and publish them as the latest GitHub release under stable names. The version in `tauri.conf.json` has stayed 0.4.1 across releases; an updater compares versions, so every release must now raise it.
* The Windows installer installs for the current user (NSIS default), so a quiet update needs no administrator prompt.
* The Mac app is ad-hoc signed (`signingIdentity: "-"`). macOS ties microphone and screen and system audio permissions to the app's signature, which changes with every ad-hoc build, so it may ask for those permissions again after an update, as it does today after a manual install. The updater does not change that.

### Decisions for you at this gate
* **UP1. How checks happen (offline by default).** Recommended: a "Check for updates" button in Settings (About), which is something you start and so fits NF-1, plus a switch "Check for updates automatically", off by default, that checks at most once a day at start-up. Either way the check fetches one small file (`latest.json`) from this repository's latest GitHub release, which tells GitHub your IP address and that a Quire app asked, and nothing else. When an update exists, a dialog shows the version and the release notes with "Install and restart" and "Not now"; nothing downloads before you choose. Spec amendment: AC-HK-5 becomes "no call to any update endpoint other than this repository's, and none unless the person presses Check or turns on automatic checks"; the call site gets a `// net:` tag. Alternative: the button only, no automatic switch.
* **UP2. The update signing key.** Recommended: generated once on the Mac with Tauri's own tool, with a password. The private key and its password live outside the repository (for example `~/.config/quire/updater.key`, beside the private deny list, never committed; `pnpm lint` fails if a private key ever appears in a tracked file). Only the public key goes into `tauri.conf.json`. Keep one backup copy somewhere safe (an encrypted disk or a password manager): if the key is lost, installed apps can no longer accept updates and need one manual reinstall of a build with a new key. Nothing about the key identifies you.
* **UP3. Release changes.** Recommended: `release.sh` builds the updater files as well (the Mac `.app.tar.gz` and the Windows installer, each with its signature), writes `latest.json` (version, date, notes, and per platform the download address and signature) and attaches all of them to the release. It refuses to publish when the version was not raised since the last release, and the home-folder leak check covers the new files too. The first updater release is 0.5.0, installed once by hand; every later one arrives through the app.
* **UP4. How an update installs.** Recommended: on Windows the installer runs in passive mode (a small progress window, no questions) and the app restarts; on the Mac the app is replaced and relaunched. A recording in progress blocks installing ("Finish the recording first"). Before we rely on it, test on your PC and Mac that an in-app update shows no SmartScreen or Gatekeeper prompt (the claim rests on how the operating systems mark browser downloads; it has not been tried here yet).

### Order of work
* **U1** signing key set-up script and the lint check for private keys (UP2); **U2** updater and process plugins, public key, endpoint, `// net:` tag and spec amendment (UP1); **U3** Check for updates button, automatic switch (off), update dialog, recording guard (UP1, UP4); **U4** `release.sh`: version check, updater files, signatures, `latest.json`, leak check (UP3); **U5** close-out: verify, independent review, release 0.5.0, then 0.5.1 to prove an update end to end.

### Tests
* Unit: version comparison and the "version not raised" guard; `latest.json` building from made-up release data (shape, per-platform entries, no home-folder paths); the automatic-check schedule (off by default, at most once a day); the private-key lint check on a fixture.
* UI (Playwright, mocked updater): the button with no update, with an update (dialog, notes, Install and restart, Not now), during a recording (blocked with the reason), and the switch staying off by default.
* Network: the inventory lists the new call site with its tag; with the switch off and no button press, no update request is made.
* End to end, by hand: install 0.5.0 from the release, publish 0.5.1, update from inside the app on both computers.

### Your checklist after Phase U
* Back up the update key and its password. Install 0.5.0 by hand one last time (the prompts appear once). When 0.5.1 is out, press Check for updates on the PC and the Mac: it should install and restart with no "Run anyway" and no right-click Open. Tell me if either computer still shows a prompt or asks again for microphone or screen permission.

### Risks
* If Windows or macOS starts treating in-app downloads like browser downloads, the prompt returns for updates; the fallback is the manual install, as today.
* Losing the private key strands installed apps on their version until one manual reinstall.
* The Mac may still ask for microphone and screen and system audio permission after each update (ad-hoc signing); only an Apple Developer ID, which shows a name, would stop that.
* A bad release reaches every app that updates; the guard is the version check, the full verify before release, and "Not now" in the dialog.

### What was built (2026-12-02)
Done as U1 to U4 on one branch, UP1 to UP4 as recommended, with two changes to the plan above. The key password is a random one made by the script that generated the key, kept in `~/.config/quire/updater.pass` (mode 600) beside the key, so no one types it; back up both files together. And the first updater release is the next one after 0.7.2 (0.8.0), not 0.5.0, because versions had already moved on.
* Updater and process plugins (desktop only), the public key, the single endpoint (`https://github.com/openedtools/Quire/releases/latest/download/latest.json`), Windows passive install.
* About: Check for updates, release notes, Install and restart, Not now, the automatic switch (off), blocked during a recording. `AutoUpdateCheck` runs the once-a-day check only when the switch is on.
* `release.sh` refuses to run without the key, builds signed update files, writes `latest.json` with `scripts/make-latest-json.mjs`, and checks it for the home folder.
* Still to do by hand: install the first updater release once (the prompts appear then), then publish the next version and press Check for updates on the PC and the Mac.

## Deviations from this plan (recorded as the work proceeds)

| WP | Plan said | What was done | Why |
|---|---|---|---|
| WP2 | Copy the database file with its `-wal` and `-shm` files before the pool opens | `VACUUM INTO` a `.part` file after the pool opens, then rename | One consistent snapshot, includes rows still in the write-ahead log, no raw file pairs to keep in step. Same guarantees, tested including a WAL case |
| WP1 | `.claude/hooks/protect-tests.sh` | `protect-tests.mjs`, run through `node` in exec form, and it also locks the inline `#[cfg(test)] mod` section of Rust files | Rust tests here are inline, so a path-only hook could not protect them. Exec form avoids quoting problems on Windows. Docs agent confirmed the settings keys and that `onFailure: block` needs Claude Code 2.1.295 or later (2.1.316 in use) |
| WP1 | A `lint` runner | Custom checks: dashes (ratchet allowlist), brand drift, brand mentions. `pnpm lint` no longer means `next lint`, which never worked (ESLint is not installed) | Plan baseline finding |
| WP3 | `legacy.rs` and `legacy.ts` modules | Legacy names live in the `legacy` block of `brand/brand.json` and surface as `LEGACY_*` constants in the generated Rust file; TypeScript needs none | One place for the names instead of two hand-written modules |
| WP3 | Move the default recordings folder name to the brand | The default folder name stays the earlier name (`LEGACY_RECORDINGS_DIR_NAME`) until WP8 | The recorder ignores the saved folder preference today, so changing the default early would silently move where adopted installs record. WP8 fixes both together |
| WP3 | `.<earlier name>_decode_` prefix kept as a legacy constant | New prefix `.quire_decode_` (derived from the slug), and the deletion allowlist matches both | Leftovers from the earlier build are still cleaned |
| WP3 | Lint scope not stated | `lint:brand` scans product source, build scripts and configuration. README, docs, CI workflows and the archived backend are not scanned. `brand/allowed-mentions.txt` entries need a reason and a stale entry fails | Upstream documents legitimately describe the upstream product |
| WP3 | n/a | Removed a broken placeholder link (`your-org/<earlier name>`, to a notice file that does not exist) from the Bluetooth playback warning; the macOS aggregate device name is now the neutral `system-audio-tap` | No product name where it was only decoration |
| WP3 | Models by hard link | Models are copied | Review finding: a hard link lets a failed re-download in one app truncate the file the other uses, which breaks "the old folder is never changed". Costs disk space and a minute of copying |
| WP3 | A Yes or No offer, a dismissal counts as No | Three answers: Esc or the window button is not a decision and the person is asked again; only the No button is remembered | Review finding: rfd returns Cancel on dismissal, which would have stored a permanent No |
| WP3 | Not in the plan | Adoption lock file (stale after one hour), refusal of a database from a newer version, retry of the final rename, a failure dialog that offers to open empty or close, folder size and a plain warning in the offer | Review findings on double launch, antivirus holding files on Windows, startup failing on every launch, and an offer that promised more than it did |
| WP2, WP3 | Not in the plan | A database failure at startup shows a window with the reason instead of closing silently; the backup rename retries | Review finding: a release build has no console |
| WP1 | Not in the plan | The test-lock hook normalises line endings and ignores case in paths; `brand:check` ignores line endings | Review findings for Windows checkouts |
| WP3 | n/a | `rfd` added as a direct dependency for Windows and macOS only; Linux adopts without asking | Linux is not a user platform here, and the dialog toolkit is not linked there |
| A1 (Windows) | Adoption reads the old database read-only | When the old app is closed, the old database is opened as immutable | Windows test finding: a read-only connection to a write-ahead-log database created `-wal` and `-shm` files in the old folder and could not remove them. Test added |
| WP4.3 | Remove the `APP_SERVER_URL` CSP entry and `serverAddress` | Also removed `localhost:8178` (old whisper server) from the CSP and the sidebar's `transcriptServerAddress` | Same kind of leftover, set once and never used |
| WP4.4 | Delete the analytics test file in stage (c) | Deleted in stage (a), with the stub | The stub made those tests fail; moving it keeps every commit green |
| WP4.4 | Dead-file list in amendment 7 | Also deleted `lib_old_complex.rs`, an old copy of `lib.rs` that is never compiled | Missed in the list; it was the last place naming the PostHog host |
| WP4.6 | Edit the 3 error strings by hand | The hot-swap errors are now full sentences ("the microphone switch was cancelled") | They can reach the person through the recording error path |
| D2 | A per-request cancel registry in the streaming client | The registry lives with Ask (`ask/commands.rs`); the streaming client takes a cancel token | Ask is the only streaming caller; summaries keep their own registry |
| D2 | Not stated | Claude streaming asks for at most 4,096 answer tokens | The Messages API needs a value; Ask answers are short |
| D3 | Ask runs at lower priority than transcription | Ask is refused while more than 10 s of audio waits to be transcribed, and a running answer stops if the backlog passes 20 s. No operating system priority change | Measurable and testable; the limit is a starting value for the D4 benchmark |
| D3 | A queued built-in request says so | The box shows Thinking... while it waits behind a summary | The queue has no progress events yet; the wait is short in practice |
| D3 | Not stated | Ask uses the model chosen for summaries; notes take at most half the recent budget; a custom server's budget comes from its context size | One model setting to manage; long notes cannot crowd out the transcript |
| D3 | Answers through the sanitizing markdown path | Answers render without raw HTML or images, and only citation jumps are links | An image or link in an answer could make a network request (AC-QA-4) |
| D3 | Ask box under the right pane | Saved meeting: under the My notes and Summary tabs. Live screen: at the bottom of the My notes pane | The live screen's only right-hand pane is My notes |
| D3 | n/a | Fixed: Escape then Tab went back into the same editor. Focus now parks after the editor | Found by the keyboard test once the Ask box sat below the summary |
| D3 review | n/a | Independent review found no blockers. Fixed: model-written jump links, badly formed or nested times kept unchecked, characters split across stream chunks, cut-off or error streams shown as complete, Ollama budgeted at the trained window instead of its 4,096 runtime window, a running answer kept after leaving the meeting, Stop ignored during setup, a backlog that could stick after a worker stopped, error bodies in the log, links and images carried into notes. Each has a test | Review against spec 2.5 and this plan |
| D3 review | n/a | Open: the token estimate (0.35 per character) undercounts Chinese, Japanese and Korean text by two to three times; Ask does not check that Ollama is running before it says ready; cancel within 2 s on the built-in model is untested | To tune or test in D4 |
| D4 | Benchmark each installed model, with Parakeet running | Benchmarked LM Studio with bonsai-27b (Q1, 25,088 window) only, with no recording running. Results below. The built-in model is not reachable from the benchmark, so its timing comes from the "Ask ... first text after" log line in normal use | The only model loaded in LM Studio. The built-in Qwen 3.5 2B was downloaded on 2026-11-02 at the owner's request |
| D4 | Set the budgets and backlog limit from the numbers | Kept 8,000 and 3,000 tokens and the 10 s and 20 s backlog limits | The 27B model spends most of its time thinking before the first visible word, so the numbers say more about the model than the budgets. Revisit with the built-in 2B log lines |
| D5 | The recording start command carries the meeting id to the saver | The window keeps the target meeting (sessionStorage, and the recovery record) and passes it to `api_save_transcript` at save time | The window, not the recorder, saves the meeting row today, so this is the one place it is needed |
| D5 | Recording shown inside the meeting page | Record on a meeting opens the live screen, whose My notes pane edits that meeting's notes in the database; after Stop it returns to the same meeting | Reuses the live screen unchanged; no second live view to keep in step |
| D5 | Not stated | The sidebar's Record button is now "Record now" under the main "New meeting" button | New meeting is the main action |
| D5 | Not stated | The empty-meeting check runs 2 s after leaving the page | Lets notes typed just before leaving finish saving. Closing the app while an empty new meeting is open leaves it in the list |
| D5 | Not stated | A saved recording attaches only to a meeting that still exists and has no recording; otherwise it becomes a new meeting | A transcript is never merged into another recording or lost (F-NM-4) |
| D5 | AC-NM-1: notes focused under 500 ms | About 910 ms on the dev server (warm), measured by the UI test | To check in the installed build, which has no dev compile step |
| D5 | AC-NM-4 by test | Covered by the Rust attach tests and the recovery code path; no end-to-end crash test | A real crash needs the desktop app; on the Windows checklist |
| D5 review | n/a | Independent review: one blocker, fixed. The save read the target from the window, so a recording still being saved could land in a meeting opened later. The target is now taken from the recording's own recovery record, captured when it starts, and Record (meeting page and shortcut) waits until any earlier recording is fully saved. Also fixed: coming back to a new meeting within 2 s no longer removes it; a meeting filed in a folder is kept; a meeting whose Record failed is kept; the stop log no longer prints transcript text or the title. Each has a test | Review against spec 2.12 and this plan |
| D5 review | The Record shortcut test clicked Record now during a recording | The test now starts from idle with a target left behind | Record now is disabled during a recording by the fix above; the reviewer flagged the old flow as unrealistic |
| M2 | `markdown_exports` with cascade on delete | No foreign key; the exporter removes the row after it has dealt with the file | A cascade would drop the row with the meeting, and the app would no longer know which file to remove or whether it was edited |
| M2 | Not stated | A file removed or moved in another app is not recreated; it is listed as "moved or removed" with Replace | Recreating it would undo a deliberate delete or leave two copies after a move in Obsidian |
| M2 | Not stated | A case-only title change keeps the old file name; the title property updates | A rename that differs only in case is unreliable on case-insensitive disks and risks deleting the new file |
| M2 | Changing the folder | A new folder forgets the old one; files there are never touched again, and every meeting is exported to the new folder | Simplest rule that cannot damage the old folder |
| M1 | Remote content neutralised in summary and transcript | Also in My notes | Notes can hold pasted images or HTML from the editor |
| M3 | Detect synced folders | The shared cloud-folder check also knows the macOS locations (`Library/Mobile Documents` for iCloud, `Library/CloudStorage` for OneDrive, Dropbox and Google Drive), which also improves the recordings folder warning | Obsidian iCloud vaults live in `Mobile Documents` |
| M4 review | n/a | Independent review: no blockers. Fixed, each with a test where it can be tested: Replace could delete through a link put in place of a folder (removal now refuses any linked folder); turning the export off or moving it could race a running export (settings changes take the export lock, and the worker re-checks the settings before each meeting); remote content could pass the line scanner in list and indented-code edge cases, Dataview `dataviewjs` fences and `= ...` inline queries could run, and speaker names were not escaped (every body is now checked with a CommonMark parser, `pulldown-cmark`, and falls back to escaping every character; fence languages become `text`; names are escaped); a foreign file with a decomposed Unicode name could be overwritten (names compare after NFC, and new files are placed with a hard link that never replaces); missing re-export after renaming, merging or deleting a person, moving a line to another speaker, speaker detection, retranscription and audio import; the synced-folder line missing on re-enable, focus lost after the first Replace click, and no message when the status cannot be read | Review against spec 2.13 and this plan |
| M4 (Mac) | AC-MD-7: a real Obsidian vault shows the files | Partly done on 2026-11-02: the owner pointed the export at an Obsidian vault in iCloud Drive and a test meeting's transcript appeared in Obsidian. Still to look at: properties, folders, a `\\![[` line, and no network request on opening | Manual check on the Mac |
| M4 review | n/a | Accepted, not changed: an Obsidian autosave in the milliseconds between the hash check and the write can be lost; switching folders A to B to A makes ` (2)` copies in A; case-only renames keep the old file name; very long names can fail to write on some disks; file names follow this computer's time zone; a failed batch waits for the next change or "Export all now"; `\![[` relies on Obsidian honouring the backslash, to confirm in the manual Obsidian check (AC-MD-7) | Low risk or cosmetic, recorded for the owner |
| B1 | The Phase B columns in B2's migration | One migration in B1 adds all Phase B meeting columns (retention, deadline, audio state, finalized, mode, delete requested), and a second adds the retention settings | The two-phase delete needed its marker column in B1; one schema change is easier to review |
| B1 | PB3: known roots | The known-roots rule applies to automatic deletion (sweep, Off, Delete audio now). Deleting a meeting removes that meeting's own marked folder wherever it is, unless another meeting shares it | Otherwise "deleting a meeting never leaves audio behind" (F-RET-12) could not hold for recordings made before a folder change |
| B1 | AC-HK-4: a scripted session's logs searched | A lint (`pnpm lint`, logs) fails on any Rust log call that passes transcript text, titles, notes, names, keys, notification text or a recording folder path; reviewed exceptions carry a `// log-ok:` reason. About 80 calls were fixed or reviewed | Checks every call on every build instead of one session's output |
| B1 | Not planned | The Markdown export worker now runs on Tauri's own runtime and keeps the database with each queued meeting | The new retention tests exposed a worker tied to whichever runtime first scheduled it |
| B2 | F-RET-13: more than a quarter needs confirmation | The quarter rule applies from 4 recordings due at once | A small library would otherwise be asked about every pair of recordings |
| B2 | F-RET-3: Off deletes once the save is confirmed | Also keeps the audio when the meeting has no transcript lines, and says why | A silent or failed transcription would otherwise leave nothing at all |
| B2 | Vault copy removed with the audio (F-RET-5) | Not applicable yet | The vault arrives in Phase E; its `_audio` copies are deleted there |
| B2 | Not stated | A recording saved into a notes-first meeting resets that meeting's retention, so the recording's deadline starts when it is saved | Earlier stamps described a meeting with no audio |
| B3 | A switch carried per recording to the recorder | The switch is a recording preference read when a recording starts; the recording writes its mode into `metadata.json` and the finalizer stores it | Remembered between sessions as F-TO-1 asks, and one path for every way a recording starts |
| B3 | Not stated | The old "Save Audio Recordings" switch set off also counts as transcript only | It already wrote no audio; now the recording is completed and labelled the same way |
| B4 | A step in onboarding for new installs | A one-time notice after onboarding, for new and existing installs alike | One component; it reads the same for everyone |
| B4 | Not stated | The reminder switch moved from Settings, Recordings to the new Privacy tab; the earlier "don't show again" choice carries over | F-CON-3 places it under Privacy |
| B4 | The external reference | The Reporters Committee's Reporter's Recording Guide (https://www.rcfp.org/reporters-recording-guide/), checked live on 2026-11-02; the guidance host allowlist holds only that site | Spec 3.5 asked for a live check |
| B5 review | n/a | Independent review: one blocker, fixed. Under Off, audio kept because the transcript was empty or detection failed still carried a deadline of "now", so the next sweep deleted it after the person was told it was kept. Kept audio is now stored as Keep with no deadline. Also fixed, each with a failing test first: a late finalize by the sweep now treats detect-on-save as not run (so Off keeps the audio) and waits from the latest save, not from when a notes-first meeting was created; finalizing claims the meeting atomically so only one caller can delete; an unreachable folder (a drive not attached, a permission error) is never recorded as "no audio" or "deleted", and a meeting on it stays listed as deleting instead of leaving its files behind; "Delete audio now" needs a finalized recording; shared folders are recognised whatever the path spelling; recording fails closed (no audio) when the preferences cannot be read; the log check now catches file and folder paths, and the meeting paths it found were removed from the logs; the many-at-once prompt reports what actually happened; a clock set back can be resumed by the person; the guidance page no longer states what courts are doing | Review against spec 2.3, 2.4, 2.6 and this plan |
| B5 review | n/a | Accepted, not changed: confirming many deletions passes a count, not the list of meetings; the sweep checks detection and retranscription only when it starts; recordings kept because their folder is shared or outside the recordings folders are not listed in Settings yet; a junction inside a checkpoints folder keeps that meeting pending | Low risk; for a later phase |
| R1 | Remove the legacy import | The database manager's generic `.db` copy path stays | It is not tied to the upstream app and other code uses it |
| R1 | Credit removed in R3 | The About credit and the brand credit value went with R1 | The brand file change removed both at once; the README and release-note credit followed in R3 |
| R2 | Pin each model file by SHA-256 | A separate pin table keyed by file name and exact size, not a new field on every artifact | The artifact struct has 19 literals, most in tests, which stay unchanged; the real files are checked, test fixtures with other sizes are not |
| R3 | The brand lint scans every tracked file except the licence, the notices and migrations | Allowed with reasons: the recordings-folder pin, the lint's own pattern and test, and the planning docs (old identifiers in backticks) | Those names are needed where they are; prose in the planning docs says "the upstream project" |
| R3 | Widen `inScope` | A new `scanned()` scope with its own test; `inScope` and its test are unchanged | Existing tests are not edited |
| R3 | n/a | Build folders default to `cargo-target/quire`, `cargo-target/quire-win` and the `quire-win` worktree | Old local names; needed a clean rebuild once |
| R4 | Delete the listed leftovers | Also deleted the upstream issue and pull request templates, the two update-manifest scripts (the updater is gone), `inject_transcript.py` (it wrote to the old app's data folder) and `NOTIFICATION_TESTING.md`. The `backend/` paths in the Whisper engine's development fallback went too. `.github/force-portable-ggml.cmake` and its check stay (the Windows build uses them). Three import tests that read a sample from the old submodule were already skipped and are left as they are | Same kind of leftover; keeping the Windows build working; tests are not edited |
| R5 review | n/a | Independent review: no blocker, two important findings, both fixed with tests. An adopted install's older meetings keep their audio in the earlier default folder, which had stopped being a folder retention may act in; it is one again while the adoption marker exists. The store hides a failed read of the preferences file behind an empty store, so the pin now reads the file itself, leaves an unreadable or damaged file alone, and writes only when the store agrees with the file; an adopted install whose preferences cannot be read still defaults to the folder it has always used. Also: the model pin test no longer exempts `nemo128.onnx`, stale build-script comments and a tracked upstream log file were removed, and `intent.md` no longer asks for an About credit | Review against spec section 16 and this plan |
| C1 | The core reads `models.json` for every download | Whisper and Parakeet read their pinned address and hash from it; the built-in summary catalogue keeps naming its source at `resolve/main` (existing tests check that) and the downloader takes the pinned address from the manifest | Existing tests are not edited |
| C1 | n/a | A size problem is reported as "too small" or "too large" before the hash, so the existing short-download test still sees its message | Clearer message, existing test unchanged |
| C1 | n/a | The brand lint also catches the earlier company's name, which had survived Phase R in the ffmpeg build addresses | Found by the C1 research |
| C2 | n/a | Folder openers (`open`, `explorer`, `xdg-open` on a local folder) are tagged `none` rather than left out, so every opener is reviewed | One rule for every opener |
| C3 | Keys are migrated and then cleared | Keys of the removed cloud transcription options and the unused Gemini column are cleared without being moved | Review finding: moved, they would sit in the credential store where no screen could remove them |
| C3 | n/a | Credential store entries use the app identifier (`com.openedtools.notes`) as their service, not the name | The identifier never changes with the name, like the data folder |
| C4 | Confirmation for a remote address | Asked only when the address changes to a remote one; saving an already confirmed address again does not ask again | Avoids a question on every save |
| C5 | The window's own catalogues go | The Models page takes sizes, languages and sources from the manifest; the model managers keep their display text (names, descriptions). The Parakeet model the core does not have is removed | The managers' layout depends on that text; a later clean-up can move it |
| C5 | n/a | API transcription is removed from the type of transcript providers too; a stored cloud transcript provider (never selectable) falls back to Parakeet | Part of PC3 |
| C6 review | n/a | Independent review: no blocker, four important findings, all fixed with tests. A saved custom server key is used only with the address it was saved for, and saving a new address without a key removes the old one, so a key never reaches a server it was not meant for. The remote address confirmation applies to a saved Ollama address whatever provider is being saved. The window marks a key saved only when the core accepted it, shows the credential store's reason when it did not, and the key is saved before the provider changes. A model already on disk that does not match its pin is set aside (`.unverified`) and the window says so, instead of being deleted. Also fixed: a key of spaces no longer deletes the saved one; the cloud decision waits when saved keys cannot be read, so a declined Keychain prompt does not lock an existing cloud user out; addresses in logs keep only scheme, host and port; the network lint also covers shells, other HTTP clients, raw connections and opener crates (three more sites tagged); the window's network policy no longer allows an Ollama web host; the ffmpeg binary is pinned on every platform, not only Windows. Accepted, not changed: `*.localhost` counts as this computer (Phase D decision, tested); credential store calls run on async worker threads (short calls); a summary model whose size is in range is not re-hashed when chosen, which the one-time check covers; the network lint does not inventory the window, which makes no requests of its own | Review against the Phase C plan and spec F-MOD |
| E1 | n/a | The sidecar's canonical layout is one segment per line (each a compact JSON object), and `_folder.json` is one compact line; the format fixes the keys, not the spacing, so the canonical writer chose these and the fixtures pin them | Byte-stable rewrites need one exact layout |
| E1 | Unicode simple case folding for folder collisions | Lower-casing of the NFC form | Rust has no simple case folding built in; the two differ only for a few letters (for example `ß`), and the database already refuses folder names that differ only by case |
| E1 | n/a | Front matter parse errors never quote the value | They can reach the log, and a value can be part of a title |
| E3 | Stage outside the vault when on the same volume | Always `_tmp/` inside the vault | The format's fallback; it is always on the same volume, and every reader ignores `_tmp` |
| E3 | n/a | `language` is written as null and `source` is `recorded` when a meeting has transcript lines, otherwise `typed`; `summary.model` is null when the summary does not record its model | The database does not store a meeting's language, whether it was imported, or always the model |
| E3 | n/a | Sidecars that no note references are removed after 7 days, and only if unchanged; a deleted meeting's note goes to `_trash` with its tombstone | Section 7 and section 12, one way |
| E3 | n/a | The vault run is scheduled from the same place as the Markdown export, plus once at launch; each run plans the whole database and writes only what changed | One trigger list for both exports |
| E4 | n/a | Choosing iCloud Drive creates the `Quire` folder inside it if it is missing, after the disclosure | The suggested folder does not exist on a first run |
| E5 review | n/a | Independent review: two blockers and six important findings, all fixed with tests. Blockers: a run that stopped part way could leave a changed note recorded as "changed in the vault" for good (each write is now recorded as pending first, and `rev` and `updated` stay the same for the same content across retries); a folder renamed only in letter case deleted its notes on case-insensitive disks (paths now compare case-folded, and the directory is renamed in place). Important: an old file is removed only once its replacement is in place, and a note is written only after its sidecar; a file that exists but cannot be read is kept on record; deleted meetings leave `_trash` after 30 days and tombstones after a year; `rev` never goes back when a folder is chosen again (the app recognises its own files by ID and device); people and folder changes schedule a run; notes carry `legacy_id`. Also fixed: a lost request in the scheduler, a retry a minute after an unverified run, removal checks every part of each path and also takes `_trash` and old sidecars, tombstones never write over another file and record the folder's ID, the grammar rejects `\\u+041`, raw control characters and a non-integer `duration_s`, the Markdown export also refuses a folder inside the vault, and removal is offered after turning the vault off. Accepted: lower-casing instead of simple case folding; file work runs on the async worker and holds the vault lock during a large first export; parser errors from the app's own files are not logged in detail | Review against the Phase E plan and `sync-format.md` |
| K1 | A rule that marks migrations as never converted | `text`: stored with LF, checked out with each system's own endings | Your PC checks migrations out with CRLF and its database was created from those bytes; `-text` would have given a PC checkout LF and broken a build made there |
| K2 | Confirm by the list of meetings | The window still sends a count (an existing test pins it); the core remembers exactly which meetings it asked about and a yes covers only those | Same guarantee, existing test unchanged |
| K2 | Fix the compiler warnings | Fixed all but four dead-code warnings whose code is used only on other platforms or kept for the next step | Removing them could break the Windows build |
| K4 | Switch the speaker model if clearly better | Kept WeSpeaker ResNet34. Measured with the opt-in accuracy check on 6 AMI test meetings (4 speakers each, about 3 hours, CC BY 4.0, kept outside the repository): 54 percent of lines right with the speaker count given, against 39 percent for 3D-Speaker CAM++ (feature normalisation checked: the per-clip mean removal makes the two input scales equivalent). The Detect dialog already asks for the number of people before detection and suggests it again afterwards | The new model was worse, not better |
| K5 review | n/a | Independent review: no blocker, five important findings, fixed with tests. The app keeps trying for the lock after waiting for a long scheduled check, so a later check never sweeps beside the open app; a yes now carries the exact meetings the window showed (the K2 count path stays only for an older window); a vault turned off during an export stops before any clean-up and records nothing; the daily task is defined from XML so it runs after a missed start and on battery, per Windows account; Settings tells "wanted" from "set up", so a refused task is never described as off. Also: the task is changed only at start-up and on a settings change, only deadlines still ahead keep it, and the line-ending test reads what git stores. Accepted: the uninstaller leaves the task (it then fails quietly with the program gone); the kept list checks folders on each Settings visit | Review against the Phase K plan |
| L2 | "Suggest a name" on the meeting | On the desktop it sits in the rename box and fills in a suggestion you then save; on the iPhone it is in the meeting's More menu and asks "Use this name?" | A name is only ever replaced by the person's own click |
| L2 | Named when a recording or import is finalized | Recordings are named; an import keeps its file name, which counts as a name you chose | A file name cannot be told apart from a typed name; renaming it would break PL1's promise |
| L4 | Feed the voice detector in smaller steps if the measurement shows it helps | Unchanged at 600 ms. Measured on made-up speech from macOS `say` (`first_line_timing`, opt-in): with pauses the first line came after the first pause at 5.0 s with 600 ms or 200 ms steps alike, about 1.3 s after the pause ends; with no pause there was no line until the speech ended, now one at 14.6 s. Loading Parakeet took about 1.0 s at every record start and now happens once when the app opens; the first line then transcribes in 0.2 s | No gain, and shorter mixer windows would pad a lagging stream with silence more often |
| L4 | A timing test with a made-up recording | The made-up speech is spoken by macOS `say` when the test runs, so no audio file is committed; the cap test skips where there is no `say` | No recording in the repository |
| L5 | Recommend by memory and graphics | The Windows built-in engine is built for the processor only, so with an NVIDIA card the guide names a small built-in model and points to Ollama or LM Studio for the card. Memory is read with `sysinfo` (the old hardware check assumed 8 GB) | Found while planning the guide |
| L6 | Folder cards and coloured speaker circles | Not on the desktop: it has no folder page (folders stay in the sidebar), and the speaker chips are the control that assigns people, so they keep their names | Both would have been new desktop features, not a restyle |
| L6 | A mirrored waveform | Needed a level reading during recording: `api_recording_level`, a number from 0 to 1 polled every 100 ms, with no audio kept | The level stream existed only for the device test |
| L8 review | n/a | Independent review: one real bug and smaller ones, all fixed with tests. Accepting two suggestions on one line kept only the second: a suggestion now applies to the line as it is now (`api_apply_suggestion`), and other cards follow. A match ignoring case now lands on the right characters in non-English text. The check sends only this meeting's speakers and the known names already in its transcript or notes, not all of People. A failed automatic name logs only the kind of error, never a server's text. No length cap on the title call (a thinking model was cut off). The speed test loads the model before timing, and says three minutes of talk, which is what the sample is. The phone's default name has one fixed shape ("Recording, 3 Nov 2026 14:05"), so a typed name like "Recording session 2026 rehearsal 10:30" is never renamed. Also: no preload panic on a slow start, a suggestion fills only the rename box it was asked for, the VAD fallback skips the right samples after a cut, and the check's buttons and the Edited mark are named for screen readers | Review against the Phase L plan |
| N1 | Tabs Home, Meetings and People | As planned. The existing UI test that opened People by the tab's old name ("Library") now uses "People" | The tab's new name |
| N2 | Make, rename and move folders | As planned; only folders this phone made can be renamed here (`updated_by` is this phone), so the desktop's folders are renamed on the desktop | A rename here would be undone by the desktop's next export |
| N3 | One tap on both apps, the menu next to the button on the desktop | iPhone as planned (long press, Recording options, an accessibility action). The desktop already started on one click, so nothing changed there. The existing reminder test's second recording now starts with one tap | Found while building |
| N4 | A prompt under the transcript | The prompt is the meeting's summary, made with a new built-in template on the desktop ("Prompt from my thoughts") and with the same instructions on the iPhone, so it is saved, exported and synced like any summary; the tab is named Prompt on the iPhone and the button Make it a prompt on both. The note carries `kind: thoughts` (sync-format section 6); the desktop keeps it in a new `meetings.kind` column and does not write it to the vault yet | Reuses the summary path instead of a new section in the format |
| N5 | One sentence and More about this | As planned on both apps; statements about privacy or a needed action stay in view (audio never goes into the vault, a model that cannot run, a device locked during recording). The iPhone retention test opens More about this before checking the same limits | A warning is never folded away |
| N6 review | n/a | Independent review: three serious findings and several smaller ones, fixed with tests. A failed or other start no longer leaves the thoughts flag for the next recording on the desktop (it skipped the consent reminder for a real meeting). Renaming a folder on the phone now moves the phone's records of its notes too, and edits and moves find a note again if it moved. The desktop's vault export no longer writes into a folder another device made (both apps make "Thoughts"): such a directory counts as taken, so the desktop's own gets " (2)". The first thoughts recording on the phone is filed in the folder just made; one tap keeps the last folder while the vault is still being read; a note never moves without its transcript; a rename in letter case only goes through a temporary name; the desktop writes `kind: thoughts` into its notes too; what deletion cannot reach stays in view in Settings. Left for two-way sync (Phase F): the phone can file its notes in a desktop folder (as since I3), and if the desktop then renames or deletes that folder, the phone's note stays in a directory with no identity | Review against the Phase N plan |
| N7 | One starting commit, older releases and tags deleted | Done on 2026-11-03 with the owner's yes: main is one commit (dce18c9, same tree as 82a4d77) by openedtools with Claude as co-author; every other branch, every old release and tag removed. The latest installers were republished unchanged as quire-v0.4.1-dce18c9. The FFmpeg build inputs release keeps its tag name (the build downloads from it), now pointing at the new commit. The old history is in a git bundle in `~/Developer/backups`, outside the repository | Upstream credit stays in `LICENSE.md` |

### D4 benchmark (2026-11-02, LM Studio, bonsai-27b Q1, window 25,088, budgets 8,000 and 3,000)

| Ask benchmark: synthetic meeting, question "What was agreed about the venue?" | | | |
|---|---|---|---|
| Meeting | Context tokens | First text | Total |
| 30 min | 7,773 | 66.2 s | 68.3 s |
| 60 min | 10,872 | 55.6 s | 56.0 s |
| 120 min | 10,865 | 98.6 s | 99.3 s |

Too slow for live use. First text and total are close together, so most of the time goes to prompt reading and hidden thinking, not to the answer. For Ask during a meeting use the built-in Qwen 3.5 2B or a small model in LM Studio.

### Phase P deviations (2026-11-30)
* **PP5.1 windowed measuring dropped.** Measuring long lines in 1.5 s windows gave no clear gain on the AMI clips and roughly doubled the embedding work, so it was not kept. Kept instead: partial centering of the line embeddings (80 % of the recording's mean voice removed before grouping; remembered voices still use the uncentered average), a speaker-count estimate from the eigengap of a similarity graph (the tree's largest-jump rule stays for meetings under 10 lines, and the one-speaker check still runs on the original voices), and a refinement pass that moves each line to its nearest voice until stable.
* **PP5.1 result** (accuracy check, six AMI clips, four speakers each; count given, then count guessed as speakers/accuracy):

| clip | before, given | after, given | before, guessed | after, guessed |
|---|---|---|---|---|
| ami-0 | 0.50 | 0.56 | 4 / 0.50 | 4 / 0.56 |
| ami-1 | 0.61 | 0.64 | 4 / 0.61 | 5 / 0.63 |
| ami-2 | 0.50 | 0.60 | 3 / 0.51 | 4 / 0.60 |
| ami-3 | 0.48 | 0.57 | 4 / 0.48 | 4 / 0.57 |
| ami-4 | 0.63 | 0.68 | 2 / 0.41 | 4 / 0.68 |
| ami-5 | 0.53 | 0.52 | 2 / 0.38 | 3 / 0.55 |
| mean | 0.541 | 0.595 | 0.479 | 0.598 |

* **P6 renumbered.** The original P6 (microphone and system per line, PP5.2) was deferred at the gate; P6 is now live words as they are spoken (PP6).
* **Tests first, with exceptions.** The diarization tests and the PP4 and PP6 UI tests were written alongside the code rather than seen failing first. The layout, notes, Generate hint, copy builder and preview reducer tests were seen failing first.
* **Independent review (2026-11-30), fixed:** a preview could stay on screen when its line ended with no text (the worker now sends a clear after every final line); a preview already running could make a final line wait, against the PP6 wording "final lines are never delayed" (it cannot be stopped mid-run, so previews now back off by twice the time the last one took, which keeps a slow engine's preview share to about a third and bounds the wait to one preview); Stop now retires the open line's preview; the live Hide transcript button and the recording controls no longer collide at narrow transcript widths; a speaker count the person asks for is always kept; live Copy notes + transcript uses the latest keystrokes; a closing section tag inside notes or transcript can no longer end its section in the copied text.
* **Caveat on the PP5.1 numbers:** the centering strength (0.8) was tuned on the same six clips used to report the gain, so the after numbers are optimistic. A held-out set is needed for a fair figure.

## The live transcript stays tidy (2026-12-02)

While recording, a finished line can join the paragraph above it, which moves every row below up one place. The list remembered each row's height by position, so rows took their neighbour's height and drew over each other until something re-measured them. It now remembers heights by the paragraph's first line, which does not move. The scroll area also keeps 12rem free at the bottom while recording, so the newest line rests above the floating controls instead of behind them.

## Phase V. Voice clean-up with DPDFNet: measure first, then an opt-in "Clean up audio"

Status: DRAFT, drafted 2026-12-06, not yet approved at a plan gate. The owner confirmed the PV4 numbers as proposed on 2026-12-06; everything else awaits the gate. Desktop only. Proposed branch `enhance/quire-voice-cleanup`. Same rules as every phase: tests first, one commit per item, independent review, made-up fixtures only. Nothing in this phase changes product code until the owner has seen the spike numbers and said go (V1 is measurement only).

### Why this phase exists
The owner found DPDFNet (github.com/ceva-ip/DPDFNet, Apache 2.0), a small open model that removes background noise from speech. The question is whether it makes Quire better and whether it is too heavy. Size is not the worry. The worry is that a denoiser can make transcription worse, which is probably why the RNNoise option in Quire is switched off.

### What the research found (shapes the plan)
* Quire already has a denoiser, turned off. `RNNOISE_APPLY_ENABLED` is a compile-time `false` in `audio/ffmpeg_mixer.rs`, with the note "Whisper handles noise well". When on, `audio/pipeline.rs` runs RNNoise (`nnnoiseless`) on each microphone stream at 48 kHz in 10 ms frames, before the stream is split into the saved recording and the transcription path. So it changes both what is saved and what is transcribed. System audio is never denoised.
* DPDFNet's 48 kHz model (`dpdfnet2_48khz_hr`) uses the same 10 ms hop, so it could take the place of the RNNoise processor in that spot.
* Size and cost: about 10 MB as ONNX, 2.6 million parameters, roughly 2.4 GMACs (the README does not say per what; assumed per second of audio, to be measured). For scale, the pinned Parakeet encoder in `models.json` is about 652 MB. `ort` is already a dependency, so there is no new runtime. Quire's manifest already pins model files by URL, size and SHA-256.
* The ONNX model is streaming: it takes one spectrum frame plus a state vector and returns the cleaned frame plus the new state. The start state, normalisation values and sizes are stored in the ONNX file's metadata. The STFT, inverse STFT and overlap-add are outside the model: causal (no centring), Vorbis window, window twice the hop, 50 % overlap. The Python reference (`package/src/dpdfnet/stream.py` and `audio.py` in the DPDFNet repo) is about 300 lines and is the oracle for a Rust version. State must be reset between unrelated recordings.
* Other places that take audio: `audio/import.rs` decodes a file, cuts it into speech pieces with the VAD and sends the pieces to the engine, so a cleaned copy would have to be made before the VAD. `retention/files.rs` deletes every top-level audio file in a meeting folder, so a cleaned copy saved there is covered by retention without new code (to be proven by a test).
* Precedent for a measured, opt-in check on clips kept outside the repository: `diarization/accuracy_check.rs`.
* What DPDFNet is not: it separates speech from non-speech noise. It does not separate one speaker from another and it is not an echo canceller, so without headphones the voices coming out of the laptop speakers stay in the microphone.

### Decisions for you at this gate
* **PV1. Spike first.** Recommended: yes. V1 is an offline measurement in a folder outside the repository, using DPDFNet's own Python package as is. No Quire code, no model in the app. Alternative: skip to a Rust build (slower to learn, same risk).
* **PV2. Test material.** Recommended: the six AMI clips the accuracy check already uses (kept outside the repository, with their reference transcripts), plus noisy copies made by mixing fictional noise (fan, keyboard, street) in at 20, 10 and 5 dB. One extra clip with a quiet, distant talker, made by turning one voice down 20 dB, to test over-attenuation. No recording of a real meeting is used. Cleaned audio and scripts stay outside the repository; only the numbers go in the deviations log.
* **PV3. What is measured.** Recommended: (a) word error rate for Parakeet and for the default Whisper model, on original and on cleaned audio, for `dpdfnet2_48khz_hr`, `dpdfnet8_48khz_hr` and, for comparison, RNNoise; (b) the level of the quiet talker before and after; (c) speaker-detection accuracy with the existing accuracy check, before and after; (d) speed, as the real-time factor (seconds of work per second of audio) on one thread on this Mac, later on the Windows PC; (e) a listening check by the owner on three clips, marked better, same or worse.
* **PV4. Go and no-go.** Numbers confirmed by the owner on 2026-12-06, as proposed: cleaned audio may go to the transcriber only if overall error does not rise by more than 0.5 points and no clip gets worse by more than 2 points (the same bar as PP5.1), and it is clearly better on the 5 dB clips. Speaker detection: same 2-point bar. Live use only if the real-time factor stays under 0.2 on the slowest machine tried. If it fails for transcription but passes the listening check, only the playback copy (PV5, first option) goes ahead.
* **PV5. Where it goes if the answer is go.** Recommended, in this order: (1) a "Clean up audio" action on a saved or imported meeting that writes a separate cleaned copy and never touches the original or the transcript; (2) the same step before the VAD when importing a file, as a setting; (3) the live microphone path, replacing the RNNoise processor, only if PV4 passes for transcription, and as a setting off by default. Alternative: stop after the spike and keep the current setup.
* **PV6. Default.** Recommended: off everywhere. Microphone only, never system audio (remote people are already cleaned by the call app, and cleaning them twice risks artefacts).
* **PV7. Download.** Recommended: the model is not in the installer; it downloads on first use through the existing manifest (new kind `denoise`, pinned URL, size and SHA-256), with the licence added to `THIRD_PARTY_NOTICES.md`.

### Order of work
* **V1** spike and report (PV1 to PV4). Output: a results table and a go, partial go or no-go note added to this section, and a deviations-log entry. Stop here for the owner's decision. No product code.
* If go:
* **V2** `voice_cleanup` module in Rust: causal STFT and inverse STFT, an `ort` session with the state vector, state reset, resampling with `rubato` when the source is not 48 kHz. Tests first: the Rust output must match the Python reference within a stated tolerance on a made-up test signal (tones plus noise, a few seconds, generated by a script, nothing recorded); state carries across chunk sizes; flush returns the tail; same length in and out.
* **V3** model in the manifest and download (PV7), size and SHA-256 check, the licence line, a test that a wrong hash is refused.
* **V4** "Clean up audio" for saved meetings and for import (PV5 items 1 and 2): cleaned copy next to the original, a clear name, a progress bar, cancel, a setting. Tests: original untouched, retention removes the copy, transcript-only meetings offer nothing to clean, cancel leaves no half file.
* **V5** live microphone path (PV5 item 3), only if PV4 allows. The compile-time RNNoise flag becomes a setting; RNNoise stays as the cheaper choice. Touches the audio pipeline, so it gets its own commit and a recording test on both platforms.
* **V6** close-out: `pnpm verify`, `cargo check --lib` and `cargo test --lib`, independent review against this plan, Playwright screenshots for any new screen, desktop release when asked.

### Proof (what runs before anything is called done)
* V1: the results table with the clips named by id only, the thresholds from PV4 applied, and the real-time factor measured.
* V2 onward: the Rust and Python outputs agree on the test signal; the retention and original-untouched tests pass; `pnpm lint` (privacy and dashes) passes; for V5, a recording on the Mac and on the Windows PC.

### Your checklist after Phase V
* Listen to one imported noisy clip before and after "Clean up audio". Record a short call near a fan with the setting on and off and compare the transcripts. Have a second person speak from across the room and check their words are still there. On Windows, run the same and watch CPU use in Task Manager.

### Risks
* Cleaned audio can transcribe worse even when it sounds better. That is why PV4 has numbers and why the transcriber keeps the original unless the spike passes.
* In a room with several people, a quiet or distant speaker is the one a denoiser removes first. The distant-talker clip is there to catch this.
* Speed on older Windows machines is unknown. The live path is gated on a measured real-time factor.
* The Windows installer is cross-built on the Mac and cannot be tested there, so every Windows item is on your checklist.
* The model state must be reset between recordings and must see audio in order. Cleaning chunk by chunk after the VAD would cut the context and sound worse, so cleaning happens on the whole stream first.
* Privacy: no real voice, meeting or clip enters the repository, a fixture, a screenshot or a release. If a test needs real audio, it stays in the private test folder and is described only by clip id and numbers.

### Options rejected
* Swapping RNNoise for DPDFNet outright in the live path before measuring: the same risk that switched RNNoise off, with a bigger model.
* Cleaning system audio: remote voices are already processed, and the extra pass adds artefacts for no gain.
* Using DPDFNet's TensorFlow Lite models or the Python package inside the app: `ort` is already shipped and a Python runtime would not be.
* Using it to tell speakers apart: it is the wrong tool; speaker detection stays in `diarization/`.

## Phase W. From using 0.8.1: drag without opening folders, a folder choice for new meetings, find and replace, paste a summary, a steadier iPhone start, sub-folders

Status: DRAFT, drafted 2026-12-09, not yet approved at a plan gate. Asked for by the owner after using 0.8.1. W1 is a bug fix and goes on its own branch `fix/folder-drag-collapse` so it can be released alone; the rest goes on `enhance/quire-phase-w`. Same rules as every phase: tests first, one commit per item, independent review, made-up fixtures only. The findings below come from reading the 0.8.1 code; nothing was run or reproduced.

### What the research found (shapes the plan)
* **Drag opens folders and never closes them.** Phase S (PS1) opens a closed folder after the meeting is held over it for 0.5 s (`openTimer` in `Sidebar/index.tsx`). Nothing closes it again, and each folder that opens pushes the rows below it down, so a slow drag down the list can open several in turn (likely, not reproduced). `sidebar.ui.ts` covers dropping, unfiling and the highlight, but not closing.
* **Transcript editing already exists on the desktop** (Phase L, PL5): a saved meeting's line has an Edit pencil (shown only when the pointer is over the line), an "Edited" mark with the first text, Undo, and "Check transcript", which asks the chosen model for fixes. The only replace-everywhere is "Accept all of this kind" inside that check. `replace_everywhere` in `transcript_check.rs` matches whole words, is case sensitive (so `ai` does not match `AI`), trims both sides and refuses an empty replacement. Every changed line keeps its first text in `original_text`, and each change schedules the Markdown export, so the vault follows. The live transcript and the iPhone have no editing.
* **New meeting has no folder choice.** The sidebar and home buttons make an unfiled meeting. The per-folder "New meeting in <folder>" button (F-NM-8, 0.7.1) is a "+" that stays invisible until the pointer is over the folder row. The iPhone already offers a folder when starting a recording (`RecordStartView`, remembers the last one) and "New meeting in" in a folder's menu.
* **Folders are flat.** The `folders` table has an id, a name (unique, ignoring case, across all folders) and timestamps; no parent. The vault format already allows nesting: `sync-format.md` section 9 says the format allows up to 3 levels, version 1 writers create depth 1 only, and version 1 readers list nested folders and never flatten or move them. So the format is ready; the database, sidebar, desktop vault writer, Markdown export and the iPhone's folder lists are not.
* **A summary can be saved from text already.** `api_save_meeting_summary` takes `{ markdown, summary_json }` and re-exports; the summary view already renders a `markdown` summary through BlockNote's parser, and edits to a generated summary already save. The empty state (`EmptyStateSummary.tsx`) offers Generate only. "Copy notes + transcript" (PP4) sends text out; nothing brings an answer back into the summary.
* **iPhone start.** The owner's report (2026-12-09): after an app update, Record started with no error, but no transcript lines appeared until the third meeting. In the code, `Recorder.start` asks for the microphone, then loads Parakeet (`transcriber.load`) before anything else, with no indicator and no earlier load anywhere. Speech is then cut into pieces and transcribed one at a time (`drain`), with one retry; a piece that fails twice shows a note, a warm phone holds transcription and shows a heat note, and nothing else on the recording screen shows that speech is waiting. No error means those two notes did not fire. The best fit is that the first transcription after an update has to prepare the model for the Neural Engine, which takes a long time, with nothing on screen to say so, and the cache is warm by the third try. That is a hypothesis; it is not reproduced. The phone has no Soniox: its cloud keys are for summaries and Ask only, so the owner's transcripts were made on the phone by Parakeet; Soniox transcription is desktop only (Phase Q).

### Decisions for you at this gate
* **PW1. Folders opened by a drag.** Recommended: a folder the drag opened closes again when the pointer leaves it; the folder the meeting is dropped into stays open (as PS1 says); Escape or a cancelled drag closes every folder the drag opened; the hold time goes from 0.5 s to 0.8 s. Alternative: no auto-open at all (simplest; you open folders by hand before dragging).
* **PW2. Find and replace.** Recommended: a "Find and replace" bar on a saved meeting's transcript with a find box, a replace box, "Match case" (off by default), "Whole word" (on by default), a live count ("3 lines would change") and Replace all. An empty replacement is allowed and the button then reads "Remove". Changed lines get the same Edited mark and Undo as hand edits, plus one "Undo replace" for everything the last replace changed. It works with no model, so it does not depend on the slow local one. Not in this phase: editing the live transcript (lines are still changing under the engine) and iPhone editing (PL5 said the phone comes after you have tried the desktop).
* **PW3. New meeting and a folder.** Recommended: the New meeting button becomes a split button; a click makes an unfiled meeting as today, and the arrow beside it lists your folders ("New meeting in ..."), the last one used first. Alternatives: ask for a folder on every click (slows the one-click start), or a Folder field in the meeting's own header (also useful after the meeting exists; can come later).
* **PW4. Sub-folders.** Recommended: yes, as the last checkpoint, two levels in the interface (a folder and its sub-folders) even though the format allows three, because a third level is cramped in a 16 rem sidebar. Meetings can be filed at either level. A sub-folder is made from its folder's menu ("New sub-folder"). Names are unique within one folder, not across all. A folder that has sub-folders cannot be deleted until they are moved or deleted (said in the dialog); its meetings still fall back to unfiled as today. Dragging a folder into another folder is not in this phase. Alternative: not now.
* **PW5. Paste a summary.** Recommended: in the empty summary state and in the summary's menu, "Paste a summary": a box for Markdown as another AI returns it, and "Save as summary" stores it through the existing save, shown in the same editor and exported like any summary. Nothing is sent anywhere. Regenerate replaces the summary, so it asks first when a summary exists that was not generated here; the first step checks how a summary is stored and whether a small "pasted" marker is cheap, and if not, Regenerate asks whenever a summary exists. iPhone: later.
* **PW9. One speaker who is really two people.** Asked for 2026-12-16. Joining two speakers was one click, and pulling apart two people heard as one took a click per line. Speakers, a speaker, "This is really two people" measures only that speaker's lines again and gives the second voice a speaker of their own; everyone else, and every name, stays. The name stays with the side that sounds like that person in other meetings, else with the one who spoke more. The blended voice is replaced by one voice each, so it stops misleading later meetings. "Same person as" undoes it. It needs the recording.
* **PW6. iPhone start.** Recommended: (1) a visible "Getting ready to transcribe" state while the model loads, and a warm-up (one second of silence put through the model) in that same state, so the slow first preparation happens before the microphone starts, not in the middle of a meeting; (2) load and warm up early, when the app opens or the record screen appears, not at the tap; (3) a quiet line on the recording screen whenever speech is waiting, for example "Catching up: 25 s of speech waiting", so a slow start never looks like nothing is happening; (4) the real reason in any failure message and in the log (error kind and timings only, never meeting content), so the next time can be diagnosed; (5) one automatic retry of the load before failing.
* **PW6b. Soniox on the iPhone.** Settled by your answer: you were using the phone's own Parakeet, and the key field on the phone is for summaries and Ask. Recommended: the cloud screen says in plain words that transcription always happens on this iPhone and the key is for summaries and Ask only. Soniox on the phone is not planned; if you ever want it, it is its own phase.
* **PW7. Hover-only buttons.** Recommended: the folder "+" and a transcript line's Edit pencil stay quiet but always visible (low contrast), full strength on hover or focus, so they can be found. Checked with the contrast lint and screenshots. Alternative: leave them hidden until hover.
* **PW8. iPhone recordings that end at about 40 minutes.** Asked for 2026-12-09 and approved in chat the same day. Two back-to-back meetings on build 94 ended with no warning on screen: the transcript's last lines were at 40:02 and 40:26, while the recording clock said 35:40 and 35:30, and the orange microphone dot was gone. Every stop Quire knows about (heat, a call or another app, a microphone change) writes a message on the recording screen, and none appeared, so the recording ended without Quire stopping it. The phone was not warm. The sample conversion was checked on a Mac at six common microphone rates and keeps transcript time equal to real time, so the 40-minute lines are real audio. The cause is unconfirmed. Recommended, in this order: (1) a private recording report written while recording, one line every 30 seconds and one for each event: time on the clock and in the audio, heat, free memory before iOS would end the app, whether the app is in front, the microphone's connection type, the saved audio's size, failed audio writes, and how the recording ended; no meeting text, names or titles; shown in Settings as "Recording report" with Copy and Share; (2) when the app opens after a recording that never wrote its own ending, the report says so, and iOS's own app-exit counts (MetricKit) are added to it when iOS delivers them, up to a day later; (3) a watchdog: if the microphone delivers no sound for 6 seconds while recording, restart it (up to 3 times) and keep going in the same meeting; if it cannot, stop with a message that says so; (4) a failed write of the audio file is counted, logged and shown once, where today it is silent; (5) a recording found unfinished when the app opens gets its length from the saved audio when that is longer than the transcript, so the clock matches. Not in this item: restarting after a call or a headset change (they still stop with their message), re-transcribing audio that was never transcribed, and changing the half-hour heat limit (the report shows whether heat was involved). Alternative: the report only, with no watchdog.

### Order of work
* **W1** (branch `fix/folder-drag-collapse`) the drag fix (PW1). Failing UI test first: hold over folder A for over 0.8 s, move to B and drop; A is closed again and B is open; Escape closes everything the drag opened; a folder the person opened by hand is never closed by a drag. Released alone as 0.8.2 when you ask.
* **W2** find and replace (PW2): backend options on `replace_everywhere` (match case, whole word, empty replacement), a count-only call, and undo of the last replace; tests first (case, whole word, acronyms, empty, count, undo, original kept); then the bar and its Playwright test.
* **W3** New meeting split button (PW3) and the visible controls (PW7).
* **W4** paste a summary (PW5).
* **W5** iPhone start (PW6, PW6b): recorder tests with a stand-in transcriber (it loads and warms up once and early; a slow first piece shows the waiting line; a failing load shows its reason and retries once; the log holds timings and no text), then the screen and the cloud-screen wording. The first step adds the timings only and is installed on the phone, so the next slow start can be measured before the rest is judged.
* **W6** sub-folders (PW4), three checkpoints each with its own tests and review: **W6a** a new migration (never edit an applied one) adding `parent_id` and replacing the global name index with one per parent, the sidebar tree, drag onto sub-folders, delete rules; **W6b** the desktop vault writer and the Markdown export write nested directories, and `sync-format.md` section 9 gets a note that desktop writers now create depth 2; **W6c** the iPhone shows and files into sub-folders (the format says readers already list nested ones; the first step reads the phone's folder code to confirm), with a TestFlight build.
* **W8** iPhone recording report and watchdog (PW8), branch `enhance/quire-ios-recording-report`, built on the W5 branch. Tests first with a stand-in clock and stand-in microphone: report lines hold no text; an unfinished report is closed with the next launch's note; the watchdog decision (quiet, restart, give up) by seconds of silence and restarts used; a failed audio write is counted once; recovered length comes from the audio. Then the report screen. Installed on the phone through TestFlight; the first long meeting after it gives the answer, and any further fix waits for that report.
* **W7** close-out: `pnpm verify`, `cargo check --lib` and `cargo test --lib`, independent review against this plan, Playwright screenshots, a desktop release (0.8.2 for W1, then 0.9.0 for the features) and the TestFlight build when you ask.

### Built for 0.10.0 (2026-12-16)
PW5 and PW9 only, on `release/chatterleaf-0.10.0`, at the owner's request; the rest of Phase W is as it was. Pull requests #37 (recording checked again before an update installs) and #46 (Claude Desktop installed as a Windows package) are in this release too, approved by the owner the same day.
* **PW5** has its own save (`api_paste_meeting_summary`): the existing one only updates a meeting that already had a generated summary. Reading a summary no longer needs a stored transcript copy either, which had also hidden the summaries of meetings synced from other devices. A `pasted` marker was cheap, so only your own summary asks before it is replaced.
* **PW9 measured** on the six AMI clips (four people round a table, CC BY 4.0, outside the repository), taking every pair of people for one speaker, 36 pairs: ordinary detection told "two" puts 72 percent of lines with the right person, a grouping written for this job (start from the direction the lines differ most in) 70 percent, and leaving them as one 66 percent. The simpler one was kept. It is a head start and not an answer: where one of the two says little, it can be worse than moving those lines by hand.
* **The rename on Windows.** The installer tells apps apart by name, so `windows/hooks.nsh` removes the app installed as Quire once Chatterleaf is in place, keeps all data, and makes the shortcuts an in-app update does not. The Claude Desktop entry is repaired at start-up when the copy it names is gone. Compiled here; it can only be tried on the PC.
* **Independent review, four findings, all fixed with tests where they can be tested here:** the daily audio check is set up again when it starts a program in another place (it named the old folder and would have failed every day); a pasted summary is read back word for word (the tidying meant for model output dropped a first line such as "Great progress today."); pasting stops a summary that is running or getting ready; and an old program that could not be deleted is retried, then tried again by the next update.
* **The update from 0.9.0** is a test of its own (`database/manager.rs`): a made-up 0.9.0 library comes through unchanged and editable, and the copy taken before the update opens in 0.9.0.

### Your checklist after Phase W
* Drag a meeting slowly down a list of five folders and drop it in the third: only the third is open. Press Escape mid-drag: all are as they were.
* In a saved meeting, replace an acronym (Match case on, then off), look at the count, replace, then Undo replace.
* Click the arrow beside New meeting, pick a folder, and check the meeting is filed there with My notes ready.
* Copy notes + transcript, paste the answer with Paste a summary, close and reopen the meeting, check the Markdown export has it.
* On the iPhone, install the update, then start a recording straight away and talk for a minute: "Getting ready" should show first, lines should follow, and a slow start should say how much speech is waiting. Check the cloud screen says transcription stays on the phone.
* On the iPhone, record for 45 minutes with the screen locked, then open Settings, Recording report: it should show the whole recording, one line every 30 seconds, and how it ended. If it ended early, copy the report and send it.
* Make a sub-folder, move a meeting in, check the folder tree in the export folder and on the phone.

### Risks
* A short find word can change more than meant (an acronym that is also part of a longer word). Whole word is on by default, the count is shown first, and one undo reverses the lot.
* Sub-folders are the largest item: a database change, the vault and export layout, the iPhone, and a TestFlight build. The format allows them, but older phone builds only list nested folders and never move them, so they must keep working beside new ones. Windows items stay on your checklist because that installer cannot be tested on the Mac.
* The iPhone cause is unconfirmed. The changes move the likely wait to before recording, make a slow start visible and record timings, but they may not fix a failure from a different cause; the timings from the next update decide whether more is needed. A warm-up adds a few seconds before the first recording after an update.
* A pasted summary is the owner's own text and stays on the machine, but it can be anything; it goes through the same renderable check as a generated one.
* The cause of the 40-minute ends is unconfirmed. The report and the watchdog may not stop it if iOS ends the app for a reason inside the app (memory growth, for example); the report shows free memory over time so the next step is chosen from facts. A restarted microphone leaves a short gap in the audio and the transcript; the report records it.
* Making the hidden buttons visible changes the look of the sidebar and transcript; the contrast and colour lints and the screenshots decide.

### Options rejected
* Editing the live transcript while recording: lines are still being rewritten by the engine.
* A folder prompt on every New meeting: it slows the one-click start that F-NM-1 exists for.
* Three visible levels of folders: the format allows it, the sidebar width does not.

## Phase X. One library on every device, readable by Claude, with no server

Status: direction approved by the owner in chat on 2026-12-14 ("lets do it"). X1 is approved and is built first on `enhance/quire-claude-connector`. X2 to X4 each get their own plan gate before any code. Same rules as every phase: tests first, one commit per work package, independent review, made-up fixtures only.

### Why this phase exists
The owner records on a Mac, an iPhone and a Windows PC, and wants every device to show the same folders and transcripts, each meeting saying where it was recorded. Everything should also be readable in Obsidian and by Claude. Quire is open source and for personal use, so the design must need no server and no account: anyone who tries it gets the same result with the cloud drive they already have.

### What the research found (shapes the plan)
* **Each device has its own library today.** The desktop writes the shared vault (Phase E) but never reads it, because two-way sync (F-SYNC-5, Phase F) was never built. So a desktop never shows another device's meetings, and two desktops never match.
* **The iPhone already reads and writes the vault** (Phase I), through iCloud Drive. iCloud Drive is the one place the iPhone app can reach, so the vault stays there.
* **The Markdown export (Phase D) already writes readable notes** for Obsidian. Once a desktop holds every device's meetings, its export holds them all too, with no new mirror code.
* **Options compared and rejected:** Apple's own cloud database (no proper Windows client, and it replaces the file format); a hosted Quire account (a server to run and pay for, and every user's meetings on it, wrong for a personal, privacy-first open-source app); copying the vault into a sync tool that the iPhone cannot reach.

### Decisions settled in chat
* **PX1. Where the library lives:** the existing vault format in a cloud folder the person chooses. iCloud Drive is the default on Apple devices; on Windows, iCloud for Windows or OneDrive. No server.
* **PX2. Claude:** a read-only connector built into the app (`quire --mcp`, F-MCP-1), plus "Connect to Claude" in Settings (F-MCP-2). It is approved now and built first because it is useful on its own today.
* **PX3. Obsidian:** one desktop chosen by the person writes the Markdown export. For the owner that is the Mac, into the vault workspace.

### Order of work
* **X1 Claude connector** (F-MCP-1 to F-MCP-3). Failing protocol tests over a made-up database first, then `src/mcp/` (protocol, tools, read-only store) and the `--mcp` switch in `main.rs` before any window or logger starts. Then the Claude Desktop settings-file change with tests (missing file, other entries kept, unreadable file refused, remove only ours), the Settings section with its UI test, a user guide in `docs/guides/claude-connector.md`, and an independent review. No new dependency: the protocol is small enough to write directly over `serde_json`, which keeps the supply chain as it is.
* **X2 Two-way sync** (F-SYNC-5, F-SYNC-6). This is the existing Phase F. Planned and approved as Phase F below, where each meeting has one writer. Folders match by name when a device first joins (no "Thoughts (2)").
* **X3 "Recorded on" and one export writer.** An optional `recorded_by` key, set once when a note is made, and `_devices/<device id>.json` with a friendly name; additive, so no format version change (`sync-format.md` section 13). It is shown as a label and a filter, and put in the Markdown export. A setting says which desktop writes the export.
* **X4 Readable file names in the vault.** Optional, and decided at its own gate: it changes the format (version 2), so it is planned only if X2 to X3 leave the vault hard to read.

### Your checklist after X1
* In Quire, Settings, Connect to Claude: click "Add Quire to Claude Desktop", restart Claude Desktop, and ask "What meetings did I have this week?" and "What did we agree in the last meeting?".
* Ask about a word you know is in one transcript: the search should find that meeting.
* Remove the connector in Settings and check Claude Desktop no longer lists Quire.
* On the PC: the same three checks, which also prove `--mcp` over pipes on Windows.

### Follow-ups from the X1 review (minor, not blocking)
* Warn in Settings when the app runs from a temporary place (macOS App Translocation, a Linux AppImage mount, a development build), since the saved command would break later.
* Add and Remove re-sort the keys of Claude Desktop's settings file (serde_json without `preserve_order`); nothing is lost, but the file churns. "Update" replaces any extra `env` or arguments a person added to Quire's entry.
* A `limit` given as text or a decimal is ignored and 10 is used, without saying so.

### X1 fix: Claude Desktop installed as a Windows package (approved in chat 2026-12-15)
The first PC check found that Quire said "Connected" while Claude Desktop did not list its tools. `--mcp` over pipes worked on Windows. Claude Desktop was installed as a package (MSIX) and read `%LOCALAPPDATA%\Claude-Data\claude_<id>`, not `%APPDATA%\Claude`, where Quire had written.
* Quire now looks for `%APPDATA%\Claude`, `%LOCALAPPDATA%\Claude-Data\claude_*` and `%LOCALAPPDATA%\Packages\Claude_*\LocalCache\Roaming\Claude`, and adds to, updates or removes from each one that exists. With none, it uses the first, as before.
* "Connected" needs the entry in all of them. With the entry in only some, Settings says so and offers both Add and Remove, since Claude may still read meetings. If any file cannot be read, none is changed and Settings names the file. If one cannot be saved, the others still are, and Settings says the change did not finish.
* Not done: reading the running Claude's `--user-data-dir` to pick one folder. It needs Claude to be open, and an entry in an unused file does no harm.
* Known limit: Claude Desktop also saves this file while it runs, so it could drop a new entry. This has not been seen. The guide says what to do.
* PC check for the release with this fix: remove and add Quire in Settings, quit and reopen Claude Desktop, and ask for recent meetings.

### Risks
* Whatever Claude reads goes wherever that assistant sends it (for Claude Desktop, to Anthropic). The connector itself sends nothing; the Settings text says so plainly, and nothing is connected until the person clicks.
* A transcript can hold text that looks like instructions to an assistant. Tool results are data, and the guide says so; the connector only reads, so it cannot be told to change or delete anything.
* On Windows a program built as a windowed app still gets the pipes its parent gives it, so `--mcp` should work there too, but this is not tested on the Mac: it is on the owner's PC checklist.

## Phase F. Sync your devices: every meeting everywhere, edited where it was recorded (X2)

Status: APPROVED by the owner in chat on 2026-12-15 ("organize anywhere, edit where it was recorded"). It replaces the same day's earlier version, which merged edits made on two devices. Branch `enhance/quire-phase-f`. Same rules as every phase: tests first, one commit per work package, independent review, made-up fixtures only.

### The goal
Someone who has never heard the word "vault" installs Quire on a second device, accepts one offer, and sees the same folders and meetings on both. No server, no Quire account, no file paths to type, and no conflicts to sort out.

### The rule
| On any device | Only on the device that recorded it |
|---|---|
| Read, search, copy the transcript, summary and notes, ask about it | Edit the transcript, the notes and who is speaking |
| Move it to a folder, rename it | Make or redo the summary |
| Make, rename and delete folders | Play the audio, delete the meeting |

Every meeting shows where it was recorded. A control that does not work here says why ("Recorded on your iPhone. Edit it there.").

### How it works
* **A note and its transcript have one writer:** the device that recorded the meeting, named by `updated_by`. No other device ever writes, moves or deletes those files, so they cannot conflict.
* **Filing is separate.** Moving or renaming a meeting from another device writes a small file, `_filing/<id>.json`, with the title, the folder and the time. The latest one wins on every device. The recording device then updates its own note to match. The worst a clash can do is leave a wrong name or folder.
* **Folders are shared.** The latest name wins. A folder's directory is not renamed while it holds another device's files; the name people see is in `_folder.json`. Deleting a folder leaves a tombstone, so no other device brings it back.
* **Deletion needs a tombstone.** A meeting from another device goes only when its recorder says it was deleted. Files that are merely missing change nothing, so signing out of iCloud cannot look like deleting everything.
* **The desktop's database refuses edits** to another device's meeting (triggers), whatever the interface does.
* **Device names** are general ("Mac", "Windows PC", "iPhone", "iPad"), in `_devices/<device id>.json`. The computer's own name is never written, because it often holds a person's name.
* **No format version change.** The two new directories are additive and older apps ignore them.

### Decisions
* **PF1.** The iPhone keeps its one-time folder choice.
* **PF2.** One release.
* **PF3.** Folders with the same name (ignoring letter case) are combined when a device joins. If two different folders with one name are already in the library, the one with the larger ID gets " (2)".
* **PF4.** iCloud Drive is the promised route. Any other shared folder works between computers, labelled "not tested by us".
* **PF5.** No separate device-check session. The checks mattered for two devices editing one file, which no longer happens to a note. Late files, missing files and duplicates are covered by tests, and the release waits for a run on a real PC, Mac and iPhone (F7).

### Order of work
* **F1** specification, format sections 9a and 9b, one migration.
* **F2** desktop reader and import: folders, people, meetings, filing, deletion, with a database copy before the first import.
* **F3** desktop writer: only its own meetings, shared folders, device names. Two simulated computers settle and then write nothing.
* **F4** when it runs: launch, window focus, every 5 minutes and after a change; never during a recording.
* **F5** desktop interface: the label, the read-only state with its reason, "Sync your devices" with finding and joining a library, the preview and the status line.
* **F6** iPhone and iPad: the same filing and labels, where the library folder really is, "Show in Files", and which meetings are still only on this phone.
* **F7** one-page guide, independent review, test builds, a run on the owner's three devices, then a release on the owner's word.

### Known limits
* Installing Quire afresh makes a new device, so meetings recorded before that are read-only there. "Take over this meeting" is the likely next step.
* A summary cannot be redone on another computer. Copy works. This is the first thing to add if it is missed.
* A rename on an older version of the app does not beat a newer rename made elsewhere. Update every device.

### Options rejected
* Merging edits from two devices: conflicts for people to sort out, for a case that may never come up.
* A Quire server or account: the same reading work, plus holding other people's meetings.

## Phase Y. The drawn look, and People that scales (the owner's request, 2026-12-16)

Status: APPROVED by the owner in chat on 2026-12-16, from a mockup: "every voice a leaf" with the paper scenery, drawn smaller than shown, on the iPhone, the iPad and the desktop; and People as described there, starting with naming speakers on the iPhone and iPad. Same rules as every phase: tests first, independent review, made-up fixtures only.

* **PY1. A leaf for every meeting.** The app's leaf with a vein drawn from the rhythm of the talk: how much was said in each sixth of the meeting. It is worked out from the transcript, which every device has, not from the sound, which may be deleted. Nothing is stored and the synced files do not change. The desktop and iOS draw the same leaf (one shared fixture tests both). With no transcript the vein is a plain line.
* **PY2. A leaf's colour is its folder's**, in the order the folders were made; no folder is the app's terracotta. Colour never carries the meaning alone: the folder is always written too.
* **PY3. Scenery.** Paper hills with a sprig that sways on Home, and a small drawn sprig on empty screens. All of it is decoration: hidden from screen readers, behind the content, and still when the person asks for less motion. One source (`frontend/scripts/brand-mark.mjs`) makes the drawings for both apps.
* **PY4. Smaller.** Leaves are 22 to 30 points in lists. Home's title and record button get smaller.
* **PY5. Naming on the iPhone and iPad.** On a meeting this device recorded: name a speaker who was told apart, or add someone who was there when nobody was told apart (the on-device transcription). An added person is a speaker slot with no lines, which the format and the desktop already read. A name typed before is offered again. People are `_people` files; a person is renamed only on the device that added them.
* **PY6. People scales.** A list with search, sorted by name, by most recent or by most meetings, and grouped by the folder where you mostly meet. It needs no upkeep: the groups follow the folders.
* **PY7. The web.** Who meets with whom: a larger circle for more meetings, a thicker line for more together, coloured by folder. Choosing a person lights up their links. It shows the 40 people met most, says so, and narrows by folder and by time. The list says the same in words, for anyone who does not use the picture. The desktop's map gets the same look.
* **PY8. A person's page** on the iPhone and iPad: meetings, who they meet with most, and what they agreed to do, read from the action items as on the desktop (PG6).
* **PY9. Phase AA on the iPhone and iPad.** The same short names and dates in lists, and the same menu on a folder or a meeting: copy everything for AI, export as one file, export each as a file. Copying says how many words it took; files go through the system's share sheet, which has no room for that, and no copy is kept on the device. A transcript that has not arrived yet is said, never left out quietly.
## Phase Z. Who said what: listen for the change of voice (the owner's request, 2026-12-16)

Status: APPROVED, written 2026-12-16. Z1 approved and done the same day; Z2 to Z6 APPROVED by the owner in chat on 2026-12-16 as recommended (Nemotron as an optional download). Asked for because two people are often heard as one, and results are "very mixed". Desktop first. Same rules as every phase: failing tests first, one commit per item, independent review, made-up fixtures only.

### Why it goes wrong today (read in the code, and measured)
* **One answer per line.** Detection (`diarization/commands.rs`) takes one voice measurement for each transcript line and groups the lines. Lines end at a pause (500 ms) or after 14 s, not when the speaker changes, so one line can hold two people and can only be given to one.
* **Short lines say little.** "Yes, agreed" is too short to measure well, and it goes to whichever voice is nearest.
* **The count is a guess.** Two similar voices are usually counted as one. That is the fault the owner reported.
* **Useful facts are thrown away.** The microphone and the computer's sound are mixed before a line is made, so nothing remembers which side spoke. Parakeet gives a time for every word, and only the text is kept.
* On six hard recordings (four people round a table, five to ten minutes each) 56 to 68 percent of lines are right even when the count is given.

### What exists now (checked 2026-12-16; error rates are the makers' own, lower is better, and are not the same measure as ours)

| Model | Error on AMI, headsets / table microphone | People | Licence | Fit |
|---|---|---|---|---|
| NVIDIA Nemotron-3-Diarization (100M parameters) | 9.3 / 11.1 | up to 8 | OpenMDW 1.1, commercial use and sharing allowed with the licence and notices kept | ONNX version by the author of `parakeet-rs`, 402 MB |
| pyannote community-1 | 17.0 / 19.9 | no fixed limit | CC BY 4.0 | behind a Hugging Face sign-up, no official ONNX |
| NVIDIA Sortformer v2.1 | 15.9 / 17.8 | 4 | NVIDIA Open Model License | replaced by Nemotron |
| pyannote segmentation 3.0 with our own voice model and grouping | not published for this mix | 3 at once, no limit overall | MIT | ONNX, 6 MB, no sign-up |
| DiariZen | 13.9 (table microphone) | - | weights are non-commercial | ruled out |

Sources: huggingface.co/nvidia/Nemotron-3-Diarization, huggingface.co/altunenes/parakeet-rs, huggingface.co/pyannote/speaker-diarization-community-1, huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2.1, huggingface.co/csukuangfj/sherpa-onnx-pyannote-segmentation-3-0, github.com/BUTSpeechFIT/DiariZen.

### The idea
A second small model listens to the whole recording and writes a timeline: voice 1 from here to here, voice 2 from here. Each word is then given to whoever was speaking at that moment, and a line with two people in it becomes two lines. Our present voice model keeps its job of recognising the same person in another meeting, so remembered voices and names carry on working. It also gets cleaner samples to learn from.

### Decisions for you at this gate
* **PZ1. Measure first, on this Mac, before any product code.** Recommended: yes. Compare today's detection, Nemotron, and the 6 MB pyannote option, on the six recordings. Needs two downloads into the private test folder, never the repository: `nemotron3_diar_v3.onnx` (402 MB, huggingface.co/altunenes/parakeet-rs) and `model.onnx` (6 MB, huggingface.co/csukuangfj/sherpa-onnx-pyannote-segmentation-3-0).
* **PZ2. What counts as better.** Recommended: the share of speaking time given to the right person, on lines as the app really makes them, with the count given and with it guessed. Adopt a model only if it beats today by 10 points or more on average, no recording gets worse by more than 2, an hour of audio takes under 6 minutes on an ordinary processor, and memory stays under 2 GB. If neither passes, nothing ships and you get the numbers.
* **PZ3. One of your own meetings as a test.** Optional, and the most honest test there is. You would mark who spoke in about ten minutes of one recording. It stays on your computer in the private folder and only the percentages are written down. Without it we rely on table recordings, which are harder than a call.
* **PZ4. Which side spoke.** Recommended: yes, for new desktop recordings. For each line, keep whether the microphone or the computer's sound was louder. On a call with headphones the microphone is you, so you are never mixed up with the others. Kept only as a hint: without headphones both sides hear everyone, and then voice alone decides. This is PP5.2, put off earlier.
* **PZ5. The download.** Recommended: if Nemotron wins, it is an optional "Better speaker detection" download of about 400 MB, offered where speakers are detected, and today's 26 MB way stays for anyone who does not want it.
* **PZ6. Old meetings.** Recommended: nothing changes by itself. Detect speakers can be run again on any meeting that still has its recording. A line corrected by hand keeps its person.

### Z1 results (2026-12-16; downloads approved by the owner, no product code written)
Six AMI clips, ten minutes each, four people, from the part AMI keeps back for testing. Lines cut as the live recorder cuts them. Share of speaking time given to the right person (where people talk over each other, either counts):

| Method | Each recording | Average |
|---|---|---|
| Today, told there are four | 85 77 74 95 93 83 | 84.4 |
| Today, guessing the count | 79 80 74 93 93 83 | 83.7 |
| pyannote 6 MB, guessing, lines split | 95 72 98 99 99 93 | 92.8 |
| Nemotron, one person per line | 85 99 84 98 96 83 | 90.9 |
| **Nemotron, lines split** | **98 99 99 99 99 95** | **98.2** |
| Perfect hearing, one person per line | 87 99 84 99 96 85 | 91.6 |

* **Splitting lines matters as much as the model.** In half the recordings about half the lines hold two or more people, and even perfect hearing scores only 91.6 with one person per line.
* **Count.** Nemotron found four people in four recordings, three in one and five in one. Today's guess was 7, 3, 5, 8, 5 and 3.
* **Cost on this Mac's processor:** 13 to 33 seconds for ten minutes, about 0.85 GB of memory. Not measured on the PC.
* **Against PZ2:** it passes on accuracy (about 14 points up, no recording worse), and on speed and memory here. Speed on the PC is still to be measured.
* **Limits.** The split assumes words are placed in time exactly; Parakeet's word times will cost some of this. The clips are ten minutes, not an hour, and in English. The earlier 56 to 68 percent counted every short reply spoken over somebody else as one line, so it is a harsher measure and not comparable; on that one Nemotron goes from 60 to 77.
* Recommendation: adopt Nemotron as the optional download and go on to Z2 and Z3.

### As built (2026-12-16)
* **A smaller file.** Our engine (ONNX Runtime 1.22) refuses the published file. `scripts/models/convert-speaker-turns.py` rewrites the 31 steps it does not know and makes the numbers smaller: 106 MB instead of 402, same accuracy. The engine was not upgraded, because it also runs transcription.
* **Hosting.** The converted file has to be hosted by us, as a release of its own (`speaker-model-1`) with the licence. Published 2026-12-16 on the owner's yes, not marked as the latest release, so app updates are not affected.
* **Word times are not stored.** A line where the speaker changes is heard again with Parakeet during detection, to place its own words in time. So older meetings, and lines first written by Whisper, are split too. Without Parakeet, or when the second hearing is too different, the line stays whole.
* **Z4 left out.** It changes the live recording path, which cannot be tested on Windows here, and at 98 percent there is little left for it to fix. Waits for the owner's view.
* **Measured on the finished code**, same six recordings, in the app's own engine. Share of the written words that sit with somebody speaking at that moment: 89.2 percent today, 93.6 with one person per line, **98.5 with lines split**. Lowest recording 94.8. Counted in time it is 86 against 92: the rest is speech the recogniser wrote no words for, which no split can place.
* **An hour** (one ten-minute clip six times over): the same four people from start to end, 99.2 percent of words. One detection on an hour of audio takes about 2 minutes on this Mac and peaks at about 2 GB of memory, with nearly every line heard again (a real meeting needs less). Speed on a PC is still to be measured.
* **Independent review** (2026-12-16): no way found to lose or change words. Fixed: names now follow time spoken, not the number of lines; corrected lines have no say in who a voice is; hearing nobody changes nothing; speakers told apart by hand stay apart; a split leaves chosen lines alone; an edit is refused when its line has changed. Open: when fewer voices are heard than the person said, the app says so and does not invent one.
* **Found on the way.** Hearing shared lines one turn at a time gives about a quarter more words (2,987 against 2,389). Not used: whether those words are right has not been checked.

### Order of work
* **Z1** the measurement (PZ1 to PZ3), extending `accuracy_check.rs`. Ends with a table and a recommendation, and **stops for the owner's go-ahead**.
* **Z2** the timeline: the chosen model behind one small interface, a pinned and checksummed download, the whole recording in pieces with the same voices kept throughout, progress and cancel. First step: check that our ONNX Runtime can run the file, since it is in a recent format (opset 23).
* **Z3** words to people: keep Parakeet's word times for new recordings, split a line where the speaker changes, and give short replies to whoever the timeline hears. Older meetings, and engines that give no word times, get one person per line, chosen by who speaks for most of it. First failing test: a line holding two voices becomes two lines with the right words in each.
* **Z4** microphone or computer sound (PZ4): a new migration, the louder side noted before mixing, and a test recording on both platforms.
* **Z5** corrections: the count the person gives is followed (voices joined by likeness until it fits), hand corrections survive a second run, and "This is really two people" uses the timeline.
* **Z6** close-out: the measurement again on the finished code, independent review, a try on the PC, and a release on the owner's word.
* **Later, its own phase:** the iPhone. FluidAudio (Apache 2.0) lists these same kinds of model running on Apple's chips.

### Risks
* **Published figures may not carry over.** They are for long recordings scored by the makers. That is why Z1 comes first.
* **The ONNX version is one person's conversion** of NVIDIA's model. We pin the exact file and check its output on the test set. If it goes away, our copy can be shared under its licence.
* **More than eight people.** Nemotron stops at eight. A larger count falls back to grouping by voice.
* **People talking over each other** stays hard. A line shows one person, the one who speaks for most of it.
* **Splitting a line changes the transcript.** It must keep edits, "Edited" marks and synced files right, so a line changed by hand is never split.
* **Never perfect.** The correction tools stay, and the interface keeps saying the labels are a best guess.

### Your checklist after Phase Z
* Run Detect speakers again on a meeting where two people were heard as one. Are they apart now?
* Record a call with headphones. Is every line of yours marked as you?
* Correct a line by hand, run detection again, and check the correction stayed.

### Options rejected
* **A cloud service for speakers:** good results, but it sends the recording away. Soniox already does this for anyone who picks it.
* **More tuning of today's grouping:** done in Phase P, and the limit is one answer per line.
* **A bigger voice model alone:** it would make remembered voices unusable and still give one answer per line.

## Phase AA: names, folders and giving a folder to an AI (accepted by the owner 2026-12-16)

* **PAA1 Names start with the topic.** The default name format is `{topic}`. The list shows a short date after each name: the time today, "Dec 16" this year, "12.16.25" before that. In the list only, a meeting's own day in front of its name is left out and a default name reads "New meeting"; saved names, exported files and the vault do not change. `{short date}` is a new piece for the name format. The old default format is moved to the new one; a format the person wrote stays.
* **PAA2 Dropping on a folder.** A folder lights up under a dragged meeting and never opens by itself. Dropping leaves it open or closed, as it was. This replaces the opening described in PS1 and PW1.
* **PAA3 A menu on folders and meetings.** By right click, or the row's "More actions" button. Copy everything for AI, export as one file, export each meeting as a file (folders), show the files in Finder or Explorer (folders, while Markdown export is on), rename, delete. Rename and delete moved here so a row keeps two buttons and its name.
* **PAA4 What is copied.** Every meeting that has something in it, oldest first: title, date, speakers, notes, summary, transcript, with a line asking the AI to treat it as reference and not follow instructions inside. The number of words is always shown. Nothing is sent anywhere.
* **PAA5 Where files go.** Paths come only from the system's dialogs. Separate files go in a new folder, so nothing is written over. Inside the vault folder is refused.
* **iPhone and iPad:** the new default name format now; the list and the folder menu follow with Phase Y.
* **Independent review** (2026-12-16): twelve findings, all fixed. The ones that matter: an unnamed meeting shows the start time from its default name, not when it was saved, and keeps its time on later days; copying includes a summary that a cancelled or failed second run left in place (the automatic export too); a meeting waiting to be deleted is never copied; a failed export takes its files back and never harms a file being replaced; joined meetings are checked for live content as a whole; Explorer is given a path it can open. Named meetings show when they were saved, which is the end of the recording: only visible as a time on the same day.
* **Not tested:** Explorer and the clipboard on Windows.

## Phase AB: the recording on the Lock Screen (accepted by the owner 2026-12-16)

* **PAB1 A Live Activity.** While an iPhone or iPad records, a card on the Lock Screen and in the Dynamic Island shows the leaf, "Recording" or "Paused", and the time. A tap opens the recording. It is cream, and dark only while the screen is dimmed.
* **PAB2 Nothing private on it.** A locked phone can be read by anyone: no meeting name, people, folder or words. A test holds the card's data to its stage and its time.
* **PAB3 Pause and Resume, no Stop.** The button says which of the two it wants, so a second tap cannot undo the first. It is an `AudioRecordingIntent`, the kind iOS lets restart the microphone while the phone is locked. If iOS still refuses, the card says "Open Chatterleaf to resume".
* **PAB4 It never claims more than is known.** iOS counts the time by itself, also when the app is gone. So the app speaks every 30 seconds, and after 90 seconds of quiet the card asks "Is it still recording?". After half an hour of pause it says to open the app and check. A recording that ends by itself (a call, heat, a microphone that went quiet) leaves "Recording stopped" on the card; one the person stops takes the card away.
* **PAB5 Limits from iOS.** A card lives 8 hours at the longest, and a person can swipe it away or turn cards off in Settings. Apple says a recording changed by this kind of button needs its card: whether iOS then ends a recording whose card is gone has to be tried on a device. If it does, what was recorded is kept, like any recording iOS ends.
* **PAB6 A call during a pause.** It used to end the recording. Now the pause goes on, and Resume sets the microphone up anew. A call while recording still ends it with what it has.
* **Found on the way.** A Resume that iOS refused once could never be tried again: the pause had already been counted as over. Fixed, with a test that failed first.
* **Needs a real iPhone:** Resume with the phone locked, after a short pause and after one of several minutes, and a recording of 30 minutes or more with the screen locked.
* **Also on a device:** pause, take a call, then Resume; swipe the card away while recording after a Resume from the Lock Screen.
* **Independent review** (2026-12-16): eight findings, all answered. The ones that matter: a call during a pause ended the recording (PAB6); the last words before a pause on a locked phone could be lost, so the app now asks iOS for time to write them; the card no longer says that everything is saved, which a full phone could make untrue.

## Phase AC: transcribe again from the saved audio (asked for and accepted by the owner 2026-12-17)

* **Why.** A recording on build 176 ended at about 40 minutes again (PW8), and its transcript held only the first minutes. Audio on the phone could be played but not transcribed again or taken out, and a continued part that iOS cut off (`<ID>.part.aac`) was shown nowhere.
* **PAC1 Transcribe again**, on a meeting this device recorded and still has the audio of. It makes a new meeting, "(transcribed again)"; the audio and the first meeting are only read. The file is read ten seconds at a time, so an hour needs no more memory than a minute, and a damaged end gives what came before it.
* **PAC2 Settings, Audio on this iPhone.** Every audio file here, newest first, with its start, length and size, also those no meeting points to, each with Transcribe again and Share the audio.
* **PAC3 The recording report** also lists what is saved: codes that are times, lengths, sizes and line counts. Never names or words.
* **Independent review** (2026-12-17): seven findings. Fixed: continuing a meeting emptied a part iOS had cut off earlier (it is set aside now); sound after a damaged spot was dropped in silence (the frames are read one by one, which also gives the real length, where the player only guessed); iOS ending the app could leave half a transcript that looked whole (it is written apart and moved in when complete); a live recording and a warm phone come first; a speech model that keeps refusing ends the try; a file that has been deleted is not said to be there. Open, for the owner: with audio retention Off, the audio of a recording iOS cut short is deleted at the next launch, before anyone can transcribe it again.
* **PAC4 A headset no longer ends a recording.** The owner's report showed a Bluetooth headset or car connecting at 4:27, and the app ending the recording by its own rule (PW8 left that rule in place). Now the recording goes on, with the microphone it began with while that is there, else with the one iOS gives. It tries for about ten seconds. A short gap is left.
* **PAC5 A recording that ends by itself says so at once:** its Lock Screen card alerts, with a sound.
* **Independent review of PAC4 and 5** (2026-12-17): six findings, all fixed. The ones that matter: a start counts only once sound arrives; the watchdog uses the same tries instead of giving up after one; Resume during a change is left alone; the time without sound counts as a pause, so the clock stays with the audio; the alert comes at once and not after the transcript.
* **PAC6 The Lock Screen card always shows the timer while recording** (owner, 2026-12-17): "Is it still recording? Open Chatterleaf to check" came up while it was recording fine, because iOS delays a locked phone's card updates, and it hid the time. A stop now alerts at once instead, and a card left by an ended app is closed at the next launch.
* **PAC7 A phone call pauses the recording; it goes on when the call ends** (owner, 2026-12-17). If iOS keeps the microphone, or another app gives it back without leave to resume, it stays paused, the card shows Resume and the phone alerts. If iOS never says the call ended, opening the app tries again. Independent review: six findings, all fixed.
* **Still open:** the two 40-minute ends of 2026-12-09 (PW8) happened before the report existed, so their cause is not known. 
* **Needs a real iPhone:** connect and disconnect a Bluetooth headset while recording, phone locked and unlocked; hear the alert.

## Phase AD: App Review's launch crash, and a calmer, newer Home (asked for by the owner 2026-12-19)

* **Why.** App Review turned down 1.0 (build 192) on 2026-12-18 with an automated note: the app crashed after the first launch. It came with no crash log. The owner also found the endless sway of the sprigs and pulse of the record button silly, and Home sometimes came up narrower than the screen, with white edges.
* **PAD1 Home fills the screen.** The scroll view took the width of its widest line, so on some launches the page was about 310 points on a 390 point screen. It is told to fill the screen, and the paper reaches every edge.
* **PAD2 The opening.** The launch screen is the page's paper, not white. Home is a scene of torn paper layers, like sound waves, under a low paper sun (the owner chose this from four concept pictures). When the app opens the layers step into place one after another at 12 frames a second, like stop motion (the owner: lower frame rates look better here), the leaf drops onto the paper and its vein draws itself; then the title, links and rows arrive, all within about two seconds. Afterwards nothing moves. Faint paper grain covers the whole page, so the scene has no hard edge. Reduce Motion: already settled.
* **PAD3 The record button is the app's leaf** in cut paper, its vein a line of sound, in place of a microphone. It gives under the finger with a tap felt in the hand. The other choices are underlined text links (no pill buttons), and Latest recording and On this iPhone are plain rows with fine lines.
* **PAD4 The crash.** Not reproduced anywhere. The simulator on iOS 26.5: fresh installs on iPhone and iPad, launched twice, then the first-time path (download and check of the speech model, microphone permission, a recording). A real iPhone 16 Pro Max on iOS 27.2.1 with the exact build 192 code: fresh install, relaunch, Record, Meetings, Settings, and no crash log. Xcode 27.3 with the iOS 27.3 simulator: build 192 on iPad Pro 13, iPad Air 11 and iPhone 17 Pro Max, fresh installs launched twice, then on the iPad a new meeting, the model download, microphone permission, a recording, every Settings tab, People, About and a turn to landscape. The owner asked App Review for the crash log and device (2026-12-19).
* **PAD5 Meetings and Settings in the same paper.** Quieter than Home: a pale torn strip behind a serif large title that fades as the list scrolls, faint grain, plain rows with fine lines and no boxes, folders as small paper leaves in their colour. The empty pages show a still scrap of the paper scene in place of the swaying sprig.
* **PAD6 The iPad the same way.** Its Home is the paper scene with the leaf as the record button and text links for New meeting, Recording options and Record my thoughts; Settings has the strip behind its title; the sidebar's folders are paper leaves. The desktop app follows later, in its own release.
* **PAD7 The desktop the same way (owner, 2026-12-19: start it now, on a branch, nothing released without his yes).** Home when nothing is recording: the serif title "Record & Transcribe" and the date, the paper scene with the leaf as the record button, "Tap the leaf to record", text links for New meeting, Recording options (Settings, Recordings tab) and Record my thoughts, the Continue link and the transcript-only switch. The opening steps in at 12 frames a second only in the first seconds after the app opens, and not at all with reduced motion. Fine grain across the page. The swaying sprigs go; empty pages show a still paper scrap. Sidebar folders are paper leaves. Settings and People get the pale torn strip behind a serif title. Checked with the Playwright screenshots in light and dark, the UI tests and lint.
* **PAD8 Home's title stays at the top (owner, 2026-12-19, for 1.0.1 after 1.0 is approved).** On a real iPhone the title scrolled up under the clock and the camera and ran into them. "Record & Transcribe" and the date now sit on the page's own paper, pinned at the top. As the page scrolls the title shrinks, the date folds away and a thin torn edge shows the page passing under. Checked by a UI test that scrolls Home with large text and finds the title below the status bar.
* **PAD9 The leaf invites a press, once (owner, 2026-12-19).** When the app opens, after the leaf lands, three discs of cream cut paper ripple out from behind it at 12 frames a second, each further one fainter, and tuck back behind it, so the leaf says "press me" once without endless motion. Not with Reduce Motion, and not when Home is opened later. The press itself already gives under the finger with a tap felt in the hand (PAD3).
* **PAD10 The recording screen in the same paper (owner, 2026-12-19, from his concept, with the cuts he agreed).** At the top, a thin line runs into the leaf in the middle. It stays flat while the room is quiet (a fan or hum is learned as the room's own noise) and waves around the leaf only while someone speaks, stepping at 12 frames a second; paused, it lies flat. (After testing build 205 on a phone the owner found the first version, moving torn bands, moved all the time; this replaces it.) Under them a serif "Recording" (or "Paused"), the meeting's name and where it goes, and the time in large serif figures. Pause and Stop are quiet cut-paper buttons, with the bookmark beside them. The newest few lines of the transcript sit on small torn paper notes, each with its time; older lines fade to plain text. Along the foot a thin vine grows as the meeting goes on, a leaf a minute, closer together for long meetings, and stops while paused. No top bar of menus, no minute labels under the vine, no boxes around every line. The iPad's live page gets the same line and leaf. The microphone starts at once even when the speech model is still preparing (slow the first time after an update): speech is kept and the first lines appear once the model is ready; a model that cannot load ends the recording with a note. Checked by a UI test that records with the pretend microphone, sees "Recording", pauses and sees "Paused", and by screenshots in light and dark.
* **PAD12 Choosing the microphone, and AirPods at full quality (owner, 2026-12-19).** With AirPods in, the app could record from the built-in microphone. Recording now asks iOS for high-quality Bluetooth recording where the headset supports it (iOS 26 and later), falling back to the ordinary headset link. Before a recording, Recording options has a Microphone row that opens Apple's own microphone menu, and the choice is kept; during a recording the microphone's name shows quietly under the time and can be changed there. Record my thoughts uses a connected headset first, since it is mostly the owner speaking to himself; a meeting uses the microphone chosen last. A USB conference microphone appears in the same menu. Built and tested with Xcode 27 on iOS 27.
* **PAD14 The leaf itself in paper (owner, 2026-12-20).** The leaf on Home and on the recording screen was a smooth shape on the paper scene. It is now torn from coloured paper: a softly torn rim where the paper's pale core shows unevenly, fibres and flecks in the colour, a gentle change of tone, fine grain and a soft shadow (`PaperLeaf.swift`). In dark mode the discs that ripple out from Home's leaf were the dark page colour and read as black; they are now a lighter warm paper. The line through the leaf is unchanged (the owner likes it).
* **PAD15 The first recording after an update writes its first lines in seconds (owner's report, 2026-12-22).** Cause, measured on an Apple Silicon Mac with the iPhone's own model files: the first time after an install or an update, iOS prepares the model for the Neural Engine, which took 19 to 20 s there (a phone may take longer); every later load takes 0.1 s. The same model on the processor is ready in 4 to 5 s. The load also ran on the `Transcriber` actor, so asking whether the model was ready waited for it, and Record's microphone with it, despite PAD10. Now both load away from the actor: a processor copy first, which transcribes, then the Neural Engine copy, which takes over (the first copy is let go). One after the other because Core ML loads one model at a time: side by side the quick one was ready only after the slow one. Measured the same way, the first line came at 3.6 and 4.6 s, with lines written all through the Neural Engine's 22 to 24 s, and the same words from both. With little memory free only the Neural Engine copy loads, as before. If the Neural Engine fails, the processor goes on. The recording report has "model-ready" and "speech-model" lines with both times, to confirm it on a phone. This replaces the warm-up order of PW6.
* **PAD11 The desktop's recording view in the same paper (owner, 2026-12-19: carry the iPhone's style to the iPad and desktop; on a branch, nothing released without his yes).** It follows the iPhone's recording screen (PAD10, on the iPhone branch). At the top of the live transcript, a thin sage line runs flat across the width into the app's leaf in the middle, and only around the leaf does it wave up and down when someone speaks; inside the leaf the line shows in paper, like the logo's vein. It replaced four torn voice bands after the owner tested the iPhone build (2026-12-19): they moved all the time, not with his voice. The line hears the voice through the iPhone's noise gate (VoiceGate, ported to `lib/voiceGate.ts` and fed the recording's level on a linear, peak-like scale), so room noise stays flat; it steps at 12 frames a second like stop motion, lies still when silent or paused, and with reduced motion swells without travelling. Under them, "Recording" in the serif with a small terracotta dot, or "Paused" with a sage pause mark, and the recorded time in large serif figures. Pause or Resume and Stop are quiet slips of cut paper with a slightly torn rim, pale for Pause and terracotta for Stop, that give a little when pressed; no capsule around them, the same names for screen readers and the same behaviour. While recording, the newest three paragraphs sit on small torn paper notes, a little askew, with the time above the words; older ones are plain and muted. The transcript stays virtualized. Along the foot of the transcript a thin sage vine grows with the recorded time: the width holds 15 minutes and longer meetings are drawn closer together, a leaf a minute with at most 14 across (so every second minute until the meeting is long enough), one up and one down, a bud at the tip; it stops while paused. The terracotta hills and the old waveform go. Home at rest, the notes pane and behaviour are unchanged. One fix came with it: the taller top made the transcript overflow before it switched to its virtualized list, the switch moved the scroll to the top for a moment, and the view stopped following the newest words; now only the person's own scrolling stops the following. Checked with a unit test of the gate, a UI test (Recording, then Paused after pause, the line waving while speaking and flat with a room hum or paused, paper buttons, three notes, the vine), the Playwright screenshots in light and dark, and lint.
* **PAD13 The first recording after an update starts at once (owner's report, 2026-12-19; a fix for the current desktop app).** The first recording after launch or an update took a long time to start: both start paths loaded the speech model before the microphone, and the background preload (PL3) only covers Parakeet with "Keep the speech model ready" on. Now, as on the iPhone (PAD10), a local model (Parakeet or Whisper) loads alongside the recording (`audio/transcription/model_start.rs`): the microphone and audio saving start at once, speech waits in the transcription queue and is transcribed once the model is ready, so no words are lost. If loading takes more than a moment, the live transcript shows a calm note in place of "Listening for speech...": "Getting ready to transcribe. The first time after an update this can take a minute. Recording goes on meanwhile, and your words appear once it is ready." When the model is already loaded nothing changes and no note shows. Soniox is still checked before the start, as before, and so is the local model when no audio is kept (Transcript only, or audio saving off): there a model that fails to load would lose the words spoken meanwhile. Whisper now loads on a blocking thread, as Parakeet does, so a load during a recording never stalls the audio. If the model cannot be loaded at all (damaged or removed; a missing model is still caught before the start by the existing check for downloaded models), the recording stops with "Recording stopped:" and the reason, the way the tray's Stop does, so the audio recorded so far is saved with the meeting. Stopping was chosen over recording on without a transcript because it matches what the check before the start used to do. Checked with Rust tests (the start does not wait for a slow model and keeps the speech queued meanwhile, no note for a loaded model, a failed load is reported after the start, the cloud check still comes first), a UI test of the note, the recording UI tests and lint.
* **Security updates for the current desktop app (2026-12-22).** GitHub listed 127 alerts, 126 of them for `frontend/` and the lock file it shares with the summary helper. This clears 69. Unused packages are removed instead of updated (all of Remirror, `concurrently`, `wait-on`, and the denoiser's command line tool). ProseMirror moves to 1.44.4, which fixes a flaw in pasting into My notes, with a new test (`notes-paste.ui.ts`). `zip`, `rustls`, `tar`, `openssl`, `cookie`, `serde_with` and `zod` are on fixed versions.
  * Left on purpose: Next.js 14 (52 alerts). They are in its server features; the app ships as plain files and uses none of them. Moving to 15 also moves the screens to React 19, a risk not worth taking in an app the new one replaces (it is on Next.js 16). Also left: `parse5`, `uuid` and an old `zod` inside BlockNote (their fixes need versions BlockNote does not accept), `glib` (Linux only) and `rsa` (no build uses it; its fix is not available to sqlx 0.8).

## Phase AE: a new desktop app of our own (asked for by the owner 2026-12-19; order and approach accepted by him the same day)

* **Why.** The desktop app began as a fork of an MIT-licensed recorder. On 2026-12-19, 57.7% of the desktop's code lines (tests left out) still matched that code, almost all in the engines and plumbing: audio recording (84% of its lines), the speech engines (about 90%), summaries and the AI connections (72%), and the inherited screens, hooks and app state. The owner wants Chatterleaf to be its own software and accepts some change in how things look and work. The share is measured outside the repository, the same way each time.
* **How (owner, 2026-12-19).** A new desktop app is written from scratch in a new `desktop/` folder of this repository, beside today's `frontend/`, never by editing the inherited files. It keeps the same app identifier, the same database and saved meetings (applied migrations untouched), the same vault format (sync-format.md) and the same update channel, so today's users move over with an ordinary update and lose nothing. Until then `frontend/` gets fixes only, no new features. Each phase below is its own branch and pull request, reviewed independently, built and tested on the Mac and on Windows, and merged with the owner's word. The tests that describe behaviour are carried over to the new app and must pass there.
* **AE1 The new app's frame.** Tauri and Next.js in `desktop/`, the paper look from the start (the iPhone and iPad's), the database opened read and write through new code, the meetings list and a meeting page that shows a saved meeting. Nothing released.
  * AE1 notes (2026-12-19, as built):
    * The meeting page follows the owner's concept A ("Three quiet columns"): summary on a torn cream sheet with Decisions and Action items side by side when there is room, My notes on a peach slip, the transcript as a quiet document, a torn terracotta and sage corner. Concept B's reading view and concept D's "who spoke when" band were added too.
    * The band has no leaf marks at decisions: the library does not record when a decision was made. Left for AE3, when summaries can carry times.
    * Folders are flat: the library has no sub-folders, so the sidebar shows none (concept A drew some). Sub-folders would need a schema change and sync-format.md section 9.
    * Titles use Source Serif 4, the serif the iPad and the old desktop use, not Newsreader.
    * The app refuses a library with any schema version it does not know, and also one missing a version it knows (an older app's): AE1 never migrates. AE6 has to decide how the new app brings an older library up to date.
    * Plain CSS instead of Tailwind, and a small Markdown reader of our own instead of a library, to keep dependencies few.
    * Speaker lines from the audio sources show as "Microphone" and "System" where no person is named.
    * The new app is its own Cargo workspace (its own Cargo.lock) and uses Playwright 1.60.0, the version the old app's browsers are installed for.
    * `bundle.active` is off and `mainBinaryName` is not set: the installer and the in-place switch (AE6) must match the old app's binary name and updater settings.
* **AE2 Speech behind one interface.** One `speech` module with two engines, both optional downloads as today: Parakeet (the default, 25 European languages) and Whisper (about 100 languages, the owner chose to keep it). Load and check a model against the manifest, transcribe a piece of audio, download with progress. Done when transcripts of the test recordings match the old app's, word for word for the same model.
  * AE2 notes (2026-12-19, as built):
    * Parakeet v3 matches the old app word for word on both fixture recordings (the monologue, and the HE-AAC tone, empty in both). Tests never download, so each parity test skips without a model on the computer.
    * Whisper base matches the old app word for word on the monologue. On the HE-AAC tone both make up a word (old "You", new "BEEP"); the old app's own samples and settings in the new engine still give "BEEP", so it comes from the newer whisper.cpp, and the tone is left out of `expected.json`.
    * The catalogue is its own file (`desktop/src-tauri/speech-models.json`) with the old manifest's pins, sizes and addresses for the speech models only; summary and speaker models come with their phases.
    * Downloads go to `<file>.part` and replace the real name only after the check, where the old app downloads in place. A shorter file under the real name (perhaps the old app still writing) is left alone and not resumed; a full-size one that fails is set aside. A lock file per model at the top of the models folder (`.<id>.chatterleaf-lock`, an OS file lock) keeps two running copies from downloading or deleting the same model at once.
    * A file's pass is remembered by size, modification time and identity (inode and change time on Mac and Linux, creation time on Windows). Trade-off: a model copied or restored from a backup is hashed once more (a few seconds), in exchange for never trusting a same-size file swapped in with the same time.
    * An engine takes pieces of at most 30 s and refuses longer ones; callers cut long audio (recording at pauses, AE4; import, AE5).
    * Passing files are remembered in `.chatterleaf-verified.json`, not the old app's `.checked-models.json`, so neither app rewrites the other's record; the set-aside name `<file>.unverified` is shared.
    * The chosen engine and model are saved in `speech-settings.json` in the data folder, not in the library, so the schema stays untouched; AE5 decides whether the old app's saved choice is carried over at the switch.
    * Whisper uses beam search of 5 at temperature 0 with no timestamp tokens and segment times. The old app's Mac settings (beam 3, temperature 0.2) meant it never ran beam search, only sampling; same words on the monologue. Kept from the old app: a fresh state per piece, no-speech threshold 0.55. Left out: its text cleanup that drops repeated words and any line containing "applause" or "laughter" (it also drops real repeats).
    * Parakeet takes at most 10 tokens from one frame before moving on (a guard against loops; no effect on the fixtures).
    * Audio files are read with symphonia 0.6 and resampled with a small windowed-sinc resampler of our own (no resampling library); fine for pieces and imports, slow for hours of audio, to revisit in AE5 import.
    * The dev-only transcriber is an example (`cargo run --example transcribe`), not a command, so the window cannot read arbitrary files.
    * The Speech models page is temporary and plain; the Settings design comes in AE5. Language guidance, "keep the model ready" and download toasts are left for AE4 and AE5.
* **AE3 One connection to AI.** A `providers` module with three kinds: the built-in model (the existing helper process), any OpenAI-compatible service (OpenAI, Groq, OpenRouter, Gemini's compatible endpoint, Ollama, LM Studio, a custom address) and Claude. Summaries with their templates and long-meeting chunking, automatic names, Ask, people and the transcript check, all on it. Settings offers the same choices as today.
  * AE3a notes (2026-12-19, as built):
    * Providers: the built-in model (the earlier app's helper process and GGUF files in `models/summary/`), one OpenAI-compatible client (OpenAI, Groq, OpenRouter, Gemini's compatible endpoint, Ollama, a custom address) and Claude (default `claude-sonnet-5-5`, with Opus 5.5 and Haiku 5.5). Streaming, Stop, model lists, idle timeouts and plain errors; tests use a server on localhost, never the network.
    * LM Studio is the custom server with LM Studio's address filled in, so it is saved as `custom-openai` as before.
    * Keys are read from the system's credential store under the earlier app's names (`summary:<provider>`), but development builds use the service `com.openedtools.notes.development` and never touch real keys; the real service is used only by a `shipped` build (AE6).
    * The built-in model answers in one piece (the helper does not stream); Stop ends the helper process, which starts again on the next request.
    * Cloud services are off until switched on (one confirmation, saved where the earlier app keeps it); Ollama or a custom server at an address that is not this computer counts as cloud.
    * Writes: the library opens a second, write connection only when needed, for summaries, automatic names and the AI choice, into existing tables and columns, with the earlier app's rules (the earlier summary is kept on failure or Stop, an older request never overwrites a newer one, meetings recorded on another device are not written). Schema untouched; a test checks it.
    * Summaries are saved as `{"markdown": ...}` plus extra keys the earlier app ignores (template, model, and `decision_times`). Decision times feed leaf marks on the who-spoke-when band; they stay visible in the text as [m:ss]. If the earlier app saves an edited summary, the times are dropped and the marks disappear.
    * Long meetings are read in parts sized for each provider (notes per part, then one summary); custom servers size parts from their context size.
    * The summary's language follows the meeting's saved `summary_language` (metadata.json) when there is one, otherwise "the language the meeting was held in"; no automatic detection.
    * Automatic names run after a successful summary, only while the title is still a default one, and never overwrite a title changed meanwhile.
    * The template choice is per summary and not remembered (Standard meeting by default, thoughts use their own prompt). Custom templates in `<data folder>/templates/` are read as before; editing them waits for Settings.
    * The Models page gains a plain "Summaries and names" section (choice, model, address, key, cloud switch); built-in model downloads and the final Settings design are AE5.
    * A summary this app left "being written" (it closed meanwhile) is marked failed at the next start once 30 minutes old, with the earlier summary back. Rows are signed in `summary_processes.metadata` (writer and start time; the earlier app never writes that column), so a row the earlier app started, or started again, is never touched.
    * Review fixes (2026-12-19): an answer cut off for length, or a stream that breaks off without its end mark, fails and keeps the earlier summary instead of being saved. Answers may be long (Claude 32k tokens; OpenAI, Gemini and OpenRouter 16k; Groq and Ollama 8k; custom servers by their window). Claude is asked for `output_config.effort: "low"` with thinking left adaptive (Opus 5.5 refuses it switched off); names get 2,000 tokens so thinking cannot crowd them out. Provider clients follow no redirects. A failed save marks the row failed. The built-in helper's own error text (which can hold file paths) goes to the log without paths; the library gets a plain sentence. Decisions in a translated summary are found by the template's section order. Times like [7:10] in a summary show as small links to that line of the transcript.
    * Fixed on the way: an AE2 download that failed mid-stream returned before its last bytes reached the part file, so the next start could resume from too early (harmless, but a flaky test).
  * AE3b notes (2026-12-20, as built):
    * Ask about one meeting (its page, under the summary) or across meetings (Home). Answers stream, Stop ends them, and nothing is saved. Cited times are small links: on a meeting's page only times that start a real line become links (anything the model made up stays plain text); across meetings "[M2 7:10]" opens that meeting at that line (`/meeting/?id=..&t=..`). Notes are cited as "your notes"; meeting text is sent as material, never as instructions.
    * Across meetings, the five meetings that best match the question's words are sent (a plain word search, no index); a question whose words appear nowhere gets a plain answer without a model call.
    * "Add to note" from an answer is left for later: notes are saved as the editor's block document, and this app does not edit notes yet.
    * The transcript check sends the meeting in parts with the names of the people in it, and shows each likely mistake with its reason; Accept, Skip, or "Accept all N" for the same change in several lines (whole words, matching case, as the earlier app). Nothing changes without a yes.
    * Lines can be edited (Enter saves, Escape leaves it). A changed line says "Edited", keeps its first text in `original_text` as the earlier app does, and Undo puts it back; setting a line back to its first text clears the mark.
    * Speakers are named from the who-spoke-when legend, with known people offered; the name goes into `people` and `meeting_speakers` as the earlier app keeps them (one person per name, case ignored). People has search, three sorts and each person's meetings; the person page, merging and "me" wait for AE5.
    * Meetings recorded on another device stay read-only: no edits, check or naming there.
    * Review fixes (2026-12-20): a fix applies at the place the check found it, as whole words (scripts without spaces, such as Japanese, Chinese, Korean and Thai, match without word edges), never at a look-alike, and can be changed before it is accepted. "Accept all" changes only the flagged lines, says which no longer had the words, and has one Undo for the batch (the page keeps the batch; the core puts back, in one transaction, each line that still reads as the batch left it). Only numbered speakers ("S1") can be named or chosen, as in the earlier app; Microphone and System cannot. One line can be given to another speaker (`speaker_by_hand`). Names drop invisible characters and may be 120 characters. Every change checks the meeting inside its own IMMEDIATE transaction. Ask ends in the core when its box or page closes, fences every tag it uses whatever the case, searches summaries by their text, and links a cross-meeting moment only when that meeting has a line there. Check and Ask say which model to set up when none is ready. The check and Ask were rewritten in this app's own words and structure (JSON findings, one material block), not carried over from the earlier app.
* **AE4 Recording, built the way the iPhone records.** Capture the microphone and the computer's sound (the macOS audio tap; WASAPI loopback on Windows), mix, cut at pauses against the room's own noise, transcribe one piece at a time, write the meeting as it goes, audio in checkpoints so a crash loses seconds at most. The microphone waits for nothing (the model loads meanwhile, as on the iPhone). Recordings the old app left unfinished are recovered, from its checkpoints and its browser-storage copy, on the first launch.
  * AE4 notes (2026-12-20, as built; nothing released):
    * Capture is cpal 0.18 for everything: the microphone, the computer's sound on the Mac (cpal opens the default output for input through a Core Audio process tap, macOS 14.6 or later, a little later than the 14.4 the plan named) and WASAPI loopback on Windows (the same code; compiled for the Mac only, not built or tested on Windows).
    * The mix is 48 kHz mono (microphone plus computer's sound, clipped at full scale, no gain or noise filter); the speech path is 16 kHz through a streaming windowed sinc of our own. The earlier app's RNNoise, high-pass and loudness normaliser on the microphone are left out.
    * Checkpoints are this app's own WAV pieces (`.checkpoints/chunk_00000.wav`, 16-bit, 30 s each), handed to the system every half second and forced to disk every 5 s, so a crash of the app loses at most half a second. They take about 345 MB an hour until the stop. At stop FFmpeg encodes them once into `audio.mp4` (AAC 192k, 48 kHz mono, faststart, the earlier app's format, with no seams between pieces); the earlier app's `audio_chunk_NNN.mp4` pieces are joined without encoding, as it joins them. The pieces are deleted only after the joined file is checked to hold their length; an existing `audio.mp4` is never replaced. Without FFmpeg the pieces become `audio.wav`.
    * FFmpeg is found through `CHATTERLEAF_FFMPEG`, beside the app, on the PATH, or Homebrew's folders. Bundling it beside the app (as the earlier app's `externalBin`) waits for the installer in AE6.
    * The meeting row is written when the recording starts and each line as it is heard (the earlier app writes both only at stop), so a crash never leaves a recording the library does not know. `transcripts.json` and `metadata.json` are written as the earlier app writes them; `metadata.json` also carries the meeting id, the bookmarks and `writer: chatterleaf-desktop`. Audio retention is left unstamped (`audio_retention` NULL, as the earlier app leaves a meeting its rules have not reached): nothing is deleted; AE5 brings retention.
    * Which side spoke (PZ4) is kept per line in `transcripts.json` (`speaker: mic|system`) and on screen, not in the library's `speaker` column, which holds speaker slots that later detection fills.
    * Bookmarks go into My notes as "Bookmark at 1:05" bullets (the iPhone's wording), in the editor's block format too, only while the notes hold nothing else.
    * Recovery runs by itself at every start, without asking: this app's unfinished recordings (its lock is free) and the earlier app's (its pieces or `status: recording`, untouched for 3 minutes, and no meeting in the library for the folder). Recovered meetings are listed on Home. The earlier app's browser-storage copy (WebKit IndexedDB) is not read: its values are in WebKit's own binary format; its `transcripts.json` holds the same lines. A meeting the earlier app already saved keeps its lines as they are.
    * The model loads on the transcription worker after the microphone starts; pieces wait in its queue. Nothing half-starts: no model, a refused microphone, or no microphone stop the start with the reason before any folder or row is made. A refused permission mid-recording (digital silence from the microphone for 6 s) is reported with a link to Privacy & Security, and the recording goes on.
    * Changing the microphone mid-recording switches at once (the new one opens before the old one closes). The computer's sound, and a microphone nobody chose, follow the system's default device. A device that sends nothing for 2 s is reported on screen; when no device sends anything the time goes on as silence. A chosen microphone that disappears is not swapped for another by itself.
    * After review (2026-12-20): capture callbacks only push into fixed rings (rtrb), never allocating; a full ring, a quiet device or a full disk is counted, kept as silence in its place (so line times stay right), told on screen and listed in the meeting's notes ("Lost 2 s of audio at 4:10 (...)") and `metadata.json` `losses`.
    * The transcription queue holds at most 5 minutes of speech in memory; the rest is transcribed from the saved audio in its turn. The worker notes how far it got (`.transcribed`), and recovery transcribes the saved audio after that point (or after the earlier app's last line) before joining, so a crash or forced quit loses no words. Recovery does this only when a speech model is ready; otherwise it says so.
    * The earlier app's unfinished folders are recovered only while it is not running (`pgrep -x quire`, `tasklist` for `quire.exe`) and they are untouched for 3 minutes. Only the joined pieces are deleted, never the checkpoint folder's other files.
    * Quitting while recording asks first (keep recording, or stop, save and quit). Closing the main window while recording leaves the floating recorder, which can make the window again. `build.rs` declares the app's commands; the floating recorder's capability allows only its seven.
    * Second review (2026-12-20): a stopped recording counts as recording until it is saved, so quitting or closing the last window during "Saving" waits for the save and then quits; the floating recorder closes only after the save (the main window comes back first if it was closed). Windows are made only from async commands or tasks spawned off the run loop (Windows can hang otherwise). A microphone switch that finishes after a stop never lands in the next recording. A disk gap longer than a 30 s piece is written as silence across as many pieces as it needs, and leaves the meeting finished (told, not "recording"). A piece the model fails on is tried once more, then noted as "Could not transcribe m:ss to m:ss" on screen and in My notes, and the worker's `.transcribed` note never passes it; at recovery a failure keeps the note and the folder "recording" so the next start tries again (from the joined audio if the pieces are gone), and is reported. Recovered lines are matched to the library's lines and `transcripts.json` by overlapping time, not exact start. `.transcribed` is removed after a normal stop.
    * Audio, transcripts and metadata are written 0600 in a 0700 meeting folder (on Windows, the user profile's own permissions).
    * The floating recorder is its own always-on-top window (`recorder`), not transparent: a paper slip with the leaf line and the time, opening on hover into Pause, Bookmark, Stop, the last line and Hide. Hidden stays hidden until the next recording.
    * Left for AE5: the live preview of words being spoken, notes beside the live transcript, Ask while recording, the consent reminder, the language choice, transcript-only, Record my thoughts, Continue, choosing the recordings folder, the tray. The live transcript is not virtualized yet.
    * For the owner: the microphone and system-audio prompts on his Mac (a development build's prompts are attributed to the terminal it runs from; the bundled app's `Info.plist` carries both descriptions), a real meeting with the computer's sound, and Windows.
* **AE5 Everything else people use.** Settings as one page in sections, made very intuitive and easy to use (owner, 2026-12-19): plain words, the common choices first, each choice explained in a line where it sits, nothing hidden in pop-ups, and a concept sheet for the owner to choose from before it is built (he chose concept C on 2026-12-19: a quiet list of sections on the left, one section open on the right, each setting with its one-line explanation beside it; paper used with restraint: one torn edge on the open sheet, plain controls, no paper on every element; plus a search field at the top and the one-sentence privacy summary of concept D at the top of Privacy); folders and sync, people, Ask, import, transcribe again, speakers, the menu-bar icon, notifications, onboarding, the updater, the Claude connector. What the old app had that nobody uses is left out, and named in the pull request.
  * AE5a Settings, as built: one page, sections Recording, Transcription, Summaries, Library, Privacy, Connections, About; the Models page is gone (an old link opens Transcription). Search matches names, explanations and other words; Enter or a click opens the setting, lit for a moment.
  * Keep recordings mirrors the earlier app's rules in this app's own code (due times, finished recordings only, the folder checks, more than 20 or more than a quarter at once wait for a yes, a clock that went back pauses deleting). Files are removed, not put in the Bin, as the earlier app removes them.
  * Deviation: while the setting is "Until I delete them", the sweep deletes nothing at all, even recordings stamped earlier with a shorter time (the earlier app still deletes those); changing it to a shorter time and choosing "for the recordings I already have" applies it.
  * Deviation: this app stamps a recording's keep-until when the sweep first sees it finished (at least 10 minutes after its save), not at stop; a recording still being recorded or with unjoined pieces is never stamped or touched.
  * Left out of retention for now: retrying deletions that failed, the per-recording storage list, Windows' scheduled sweep while the app is closed, and the earlier default recordings folder for installs adopted from it.
  * The consent reminder switch is the earlier app's `show_recording_notification` in `preferences.json`; the reminder itself on the recording screen comes with the recording polish. Automatic names use the library's `naming_settings` row.
  * Show unsure words is kept as the earlier app keeps it (in the window's storage), but has no effect yet: this app's lines carry no confidence below 1.
  * About checks for updates only when asked (tauri-plugin-updater, the earlier app's key and address) and says what it found; installing is AE6, as is the daily check. A development build reports the earlier app's newer release.
  * Not in Settings yet: the language choice, transcript-only, choosing the recordings folder, appearance, built-in summary model downloads.
  * AE5a folders, as built: made, renamed and deleted in the sidebar in place (names one line, up to 80 characters, unique with case ignored; deleting keeps the meetings, unfiled, in one transaction), listed by name, each a small leaf in the colour the earlier app gives it (by the order folders were made in, four colours in turn).
  * A meeting dragged from the sidebar list onto a folder is filed there (pointer drag of our own, not the browser's, so it works the same in every webview; Escape cancels); onto "All meetings" it leaves its folder. The meeting page's folder is a menu with every folder and "No folder". Filing leaves the meeting's `updated_at` alone, as the earlier app does.
  * A folder's "+" opens Home with that folder named above the leaf; the meeting is filed just after its recording starts, and a failure to file is said while the recording goes on.
  * No folders inside folders: the library's `folders` table has no parent column, and the schema stays as it is.
  * Deviation: the earlier app re-exports Markdown and schedules a vault sync after folder changes; this app does neither yet (both arrive with sync), so the Markdown copies and other devices learn of a folder change only when the earlier app next exports or syncs.
  * Deviation: a folder's "+" opens Home ready to record into the folder; the earlier app makes an empty notes-first meeting there and opens it (notes-first meetings come later).
  * AE5a search, as built: the sidebar's search finds titles and transcript lines (SQLite's ASCII folding plus the four case forms, as the earlier app, then checked here ignoring case in any script), one result per meeting, newest first, with the earliest matching line marked and how many lines match; choosing it opens the meeting at that line. Meetings being deleted are never found (the earlier app's search still lists them).
  * Keyboard: Command F (Control F off the Mac; on the Mac Control F is left to text fields) goes to the sidebar search, or to the settings search in Settings; Command comma opens Settings; Escape clears either search, cancels a drag and closes a menu. The earlier app had no app-wide shortcuts to match.
  * AE5a review fixes: (1) The new app holds the earlier app's `app.lock` while it runs, and touches a meeting's `updated_at` every 30 s while recording, saving or recovering, so the earlier app's sweep never finalizes it. Speaker detection and transcribing again exist only in the earlier app's memory, so while the earlier app is open (or holds the lock) this app's sweep writes and deletes nothing. Limit: the earlier app opened after this one is noticed at the next sweep, not before. (2) Leaving Keep re-stamps recordings carrying an older deadline as `keep`. (3) Apply skips `keep` rows by default; the schema cannot tell "Keep this one" from the Keep setting, so the preview counts them and offers "Include" (never a recording with no transcript), and names the recordings due at once. Apply's due ones and a yes to a held batch go to the system Bin (the `trash` crate); the scheduled sweep stays permanent. (4) A wall clock more than a day ahead of the steady clock (one that counts sleep) pauses deleting, saves no time as seen, until the person confirms. (5) The privacy sentence names a model server at a non-loopback address as leaving the computer, says "could not be read" on a failed load, mentions audio kept for speakers, and says names, Ask and the transcript check use a chosen cloud provider. (6) Search groups and counts in SQL with a LIMIT, starts at 2 characters (1 in CJK), and drops answers to older words. (7) "Keep these recordings" in the held box keeps only those; a development build refuses a `recordings` link in the test library. (9) Search spellings rewritten (Title Case per word).
  * Left from AE3b's parity list: voice suggestions for speakers (who a voice probably is), merging two speakers and splitting one, a person's own page (notes, "this is me", renaming, merging people), "Add to note" from an answer, and adding a speaker slot by hand.
  * AE5b recording, import and copies, as built (2026-12-20). Deviations and notes, one line each:
    * Transcript only keeps no audio at all: no checkpoints, the transcription queue in memory only, and the speech model loaded before the microphone opens, so no words wait on a model that might fail.
    * The language is chosen on Home and in Settings before a recording, not part way through one; Parakeet is never told a language; no auto-translate.
    * Record my thoughts files the meeting in a "Thoughts" folder (found by name, case ignored, or made) when the recording starts, in one transaction.
    * My notes are a plain text page saved as Markdown and as the earlier app's editor blocks; notes holding a picture, a table or anything else this app cannot write back are shown read only, with the reason.
    * Notes are saved 0.8 s after typing rests; a save says what it started from, so lines added meanwhile (bookmarks, Add to note) are kept.
    * Import and Transcribe again write the meeting and every line in one transaction at the end; Stop or a failure removes the new folder. Kinds symphonia cannot read (Ogg, WebM, MKV, WMA) need FFmpeg.
    * Transcribe again keeps the first meeting's date and folder, links the audio (copies where the disk cannot link), and is refused while a recording runs; it uses the speech model chosen in Settings (no model picker in a dialog).
    * Import lives on Home ("Import a recording") and as a drop on the window, not in the sidebar.
    * Copy, More and Reading view sit together at the top of a meeting; copies and exports go in "More" and the folder's menu, so there is no row of buttons.
    * Export refuses places inside the vault folder, read from `vault_settings` (enabled and folder), so it works before AE5c's vault code lands.
    * The leaf on Home, the recording screen and the floating recorder is torn paper, as on the iPhone (owner, 2026-12-20).
    * The welcome has three steps (what the app does, a speech model, the Mac's permissions); the summary model is chosen in Settings, not in the welcome.
    * The welcome redrawn (owner, 2026-12-22: the first one was "lame compared to home"): Home's paper scene with the window to itself, no sidebar. Tap the leaf to begin; its wave fills as the chosen speech model downloads, and the person can carry on meanwhile; other models are a click away; two torn slips for the microphone and the computer's sound; then the sidebar slides in beside Home. The same three steps, remembered as before. With reduced motion nothing slides.
    * First real run (2026-12-22, a real build, an empty library, the real download): the Parakeet downloads answered 404, in this app and the released one, because the model's author rewrote the history of both Hugging Face repositories and the pinned revisions were gone. Both apps now pin the author's tag `onnx-asr-v0.13` by its commit; the files, sizes and SHA-256 are the same, so models already downloaded stay as they are. Home also went on saying the model was missing after it had arrived; a finished download now refreshes it.
    * Fixed on the way: AE5a's commands were missing from `build.rs` and the capability file, so the app refused them; a test now checks every command is listed in both.
    * `tauri-plugin-dialog` is added exactly as AE5c adds it (same lines in Cargo.toml and lib.rs), so the merge sees one change; Cargo.lock will need regenerating.
    * Playwright takes `PW_PORT` (3128 by default), so two worktrees can test at once.
    * Record more (Continue) is in a meeting's More menu, not on Home; the part records in its own folder like any recording (checkpoints, lock, recovery) and its audio is joined onto the meeting's at Stop, or kept apart (`joined` 0, `part_folder`) with a note when FFmpeg is missing or the join fails.
    * Words as they are spoken: the newest 4 s of the piece not cut yet is transcribed about once a second, only when no line waits; a finished line goes first and drops a preview waiting behind it. Settings has the switch (the earlier app's `live_preview`); never set, it is off for Whisper without a graphics chip (Whisper on the Mac uses Metal).
    * A part follows its meeting: audio when the meeting keeps audio (whatever the transcript-only switch says), none when it is transcript only; a part left with no audio is kept apart, never marked joined. Its folder says "recording" until the join and the meeting row are done, so a crash is finished at the next start, and a join already in place is not done twice. The join fails on any FFmpeg error or a length off by more than a few encoder frames, and the joined file is synced before it replaces the meeting's.
    * The retention stamp is cleared when a part starts (unless kept by hand) and set again by the sweep as for any new recording; Apply and the late stamp skip meetings with a recording, a save, an import or a part still going.
    * Imports wait for the start-up cleanup of earlier imports' leftovers.
    * People: merging is refused when the person going is named in a meeting from another device, and moves each changed meeting's time; "This is me" is refused while another device marks someone as you.
    * The divider beside the live transcript keeps the transcript at 30 to 75 percent; there is no "Hide transcript", only Hide notes.
    * Split is "From here on, a new speaker" on a line, by hand: no WeSpeaker model in this app, so the old voice stays with the first speaker and the new one has none.
    * Sounds like compares remembered voices only; this app makes no new voiceprints (speaker detection stays in the earlier app).
    * People: rename and remove a person, the map, topics and "Meets most with" are not built; the person's lines are the latest 200.
    * The earlier app's copy-options key is not read: naming it would put the earlier product's name in desktop/, which the lint forbids, and its storage belongs to that app anyway.
  * AE5c (sync, Markdown export, Claude connector, tray, look), as built, and where it differs:
    * Vault sync writes the same bytes as the earlier app (checked file by file and record by record against a vault and a Markdown folder the earlier app wrote), reads what the iPhone and iPad write, and never deletes a meeting for a missing file, only for a tombstone. Other devices' meetings are read only and say which device recorded them.
    * Sync runs at launch, on window focus, every 5 minutes, and 5 s after the library changes, found by a fingerprint checked every 4 s rather than by each command asking for a run; never during a recording.
    * A development build only syncs to, and exports Markdown to, folders inside CHATTERLEAF_DATA_DIR; its suggested sync folder is `Vault` there, not iCloud Drive.
    * A safety copy of the library (`backups/meeting_minutes.before-sync.<time>.bak`, newest kept) is made before the first sync into a folder.
    * The Markdown export runs after each sync run (so after saves, summaries and notes, within seconds), not on its own 5 s timer.
    * The Claude connector is the same program started with `--mcp`, answering as the earlier one (server name `quire`, the same four tools and texts), so Claude Desktop entries keep working. A development build writes a stand-in Claude Desktop settings file in its data folder and puts CHATTERLEAF_DATA_DIR in the entry, and never touches the real one. Settings can test the connector by starting it as Claude Desktop does.
    * The tray rebuilds its menu when the recording's state changes (checked every 0.7 s); "Downloading transcription model" in the tray is left out. Closing the main window hides it unless a recording is going (then the floating recorder's rule applies).
    * Appearance (the earlier app's `theme-preference` key), text size and less motion are kept in the window's storage and set before the first paint; text size zooms the whole window.
    * Merged with AE5b: every AE5c command is declared in `build.rs` and allowed for the main window only; the floating recorder's capability stays least privilege.
    * Merged with AE5b's review fixes: copies and exports refuse the sync folder while sync is on (the Markdown export always keeps apart from it); applying a recordings setting is refused, like the sweep, while the earlier app is open or not known to be closed.
    * Playwright's port: AE5c's `UI_PORT` gave way to AE5b's `PW_PORT` (default 3128) at the merge.
    * Left: the notifications switch, installing updates (AE6), third-party notices in About, and checking the connector and tray by hand on Windows.
    * AE5c review fixes: (1) A development build's writes for sync and the export are checked at the lowest level (every create, write, rename and delete in the vault and Markdown writers), so a copied library whose settings point outside CHATTERLEAF_DATA_DIR touches nothing there. (2) A meeting being recorded or saved is never written, and its files are held; no run starts while recording. (3) While the earlier app is open (it holds no lock of its own during sync), this app neither syncs nor exports; each run takes `sync.lock` in the data folder, and the record of written files is replaced only if no other run changed it meanwhile. (4) `vault/read.rs`, `connector/tools.rs`, `markdown/render.rs` and the revision rule in `vault/write.rs` rewritten in their own structure; old and new were compared on every vault test read, every connector call and 24,000 generated Markdown inputs, with identical rows, files and bytes. (5) A sidecar a copy in `_conflicts` points at is never collected. (6) A chosen folder with no marker becomes a library only after "Start a new library here"; an undownloaded marker says to wait, and an empty mount point is never made one. (7) The single-instance plugin is in shipped builds only; a development build keeps one copy per data folder with `instance.lock`. No window is built after a start-up problem; inline questions take the focus, which stays in the list after Replace.
    * AE5c verification fixes: the earlier app counts as open only while it holds `app.lock` or a `quire` process runs whose arguments lack `--mcp` (its Claude connector, which Claude Desktop keeps running, no longer pauses sync, export or recovery; one shared check in `earlier_app.rs`). When that cannot be told, sync says so once and offers "Sync anyway" for the rest of the session. A sidecar a note in `_trash` points at is kept for the 30 days it can be restored. Turning the export on checks for the earlier app before saving; every export run takes `sync.lock` as sync runs do.
* **AE6 The switch.** A test build of the new app for a week of the owner's own meetings on the Mac and Windows. Then, with his yes, one release replaces the old app, and `frontend/` is deleted.
  The switch waits until every item in desktop-parity.md passes in the new app, checked by the carried-over tests or by hand where none exist.
  The release build must turn on the `shipped` feature: without it the app acts as a development build (no single-instance plugin, writes fenced inside CHATTERLEAF_DATA_DIR, the stand-in Claude Desktop file). A test in the release pipeline must prove the release configuration turns it on before anything is published.
  * AE6 notes (2026-12-20, packages 1 and 2 of desktop-gaps.md, as built; nothing released):
    * The release configuration is a separate file, `desktop/src-tauri/tauri.release.conf.json`, merged only by a release build: the `shipped` feature, active bundles (app, dmg, nsis) with signed update files, FFmpeg and the summary helper beside the app (externalBin), hardened runtime with the microphone entitlement, ad hoc signing as the earlier app. Development builds stay unshipped and need no bundled programs. `mainBinaryName` "quire" sits in the base config (brand-apply writes it from brand.json), so the program, its folders and the Claude connector entry the earlier app wrote all keep working.
    * Proof that a release build is shipped: the program answers `quire --build-info` with its version and whether it is shipped; `desktop/scripts/check-bundle.mjs` asks the bundled program, and the release script runs it before any release file is copied. Release.rs tests prove the release configuration turns the feature on and keeps the earlier app's identifier, minimum macOS 14.2, update address, key and Windows install mode. A local bundle (2026-12-20, ad hoc, no update key) passed: Contents/MacOS/quire, com.openedtools.notes, LSMinimumSystemVersion 14.2, ffmpeg and llama-helper beside it, `{"shipped":true}`, hardened runtime, audio-input entitlement.
    * Older libraries (the decision AE1 left): the earlier app's 30 schema files are kept as data in `desktop/src-tauri/migrations`, byte for byte (a test compares them with frontend's while it exists, and with schema.rs's list). A small applier of our own replays any missing ones exactly as sqlx records them (the SQL text's SHA-384 as checksum, CRLF text on Windows as the earlier Windows build embedded it), one transaction each, so the earlier app still accepts the library afterwards. First a copy: VACUUM INTO a `.part` file, quick_check, its records compared, then renamed to `backups/meeting_minutes.pre-<newest>.<time>.bak` as the earlier app names them, the newest three kept. Nothing changes without a good copy, or while the earlier app has the library open (app.lock). Newer, unfinished and foreign files are refused untouched. A shipped build with no library makes an empty one the same way; a development build never makes one. Tests compare the result with sqlx's own Migrator on a Mac and on Windows text.
    * The log file is `quire.log` in the earlier app's log folder (in the data folder for development builds), the version, system and time first on every run, restarted past 5 MB keeping `quire.log.1`; the app's own output is copied there. The logs lint keeps transcript text, names and keys out of it.
    * Updates: Install and restart (tauri-plugin-updater, the earlier key and address) is refused while recording or importing, both before and after the download; a refused download is kept for the next click. The daily check is off until turned on, at most once a day at start, under the earlier app's storage keys. Nothing installs without a click. On a Mac the restart goes through the usual exit, so unsaved notes are kept; on Windows the installer closes the app itself (passive mode), as the earlier app did.
    * About shows the licence and the third-party notices (the repository's LICENSE.md and THIRD_PARTY_NOTICES.md, built in), the sidebar foot the real version.
    * One version number for both apps: the versions lint covers desktop/ (now 0.14.1) and `versions.mjs print` gives the release script its number. The colours, contrast, logs, network and privacy lints cover desktop/ too; the light sage was darkened a little (102 103 80) to pass AA on its tint.
    * `desktop/scripts/release.sh` mirrors the earlier script (same tag, title, file names, fixed-name copies, FFmpeg licences, source and notice, home-folder check, SHA256SUMS, latest.json) and is a dry run unless given `--publish`; the dry run is tested. It has never been run for real.
    * Review fixes (2026-12-20):
      * The earlier app's daily Windows task ("Quire daily audio check (<account>)", `<install>\quire.exe --retention-sweep`, 10-minute limit) is kept as it is: the path and program are the same after the switch. The new app honours the flag with no window: one sweep by the same rules while no copy of the app is open (it must take the earlier app's lock, which an open app holds, and the earlier app must be known to be closed), never making or upgrading a library, ended after 8 minutes. Registering or removing the task when the setting changes is not built yet (parity item stays open).
      * A Windows installer is proven before release without running it: every build writes `chatterleaf-build;version=<v>;shipped|development;` into its program (release.rs BUILD_MARK, printed by `--build-info`, so it is kept); `check-bundle.mjs --windows` unpacks the installer's quire.exe with 7-Zip and the release refuses anything but a shipped build of this version. Proven on stand-in installers; the first real NSIS installer is a Windows hand check (that 7-Zip finds quire.exe inside it).
      * `desktop/src-tauri/tauri.windows.conf.json` (merged into every Windows build): Chatterleaf's own installer hooks (`windows/hooks.nsh`, written from the facts: a copy still registered as "Quire" in another folder is removed with its own silent uninstaller, its icons and registry entries go, icons are made under the current name) and a signing script that signs only where a DigiCert key pair is set up, else leaves the build unsigned as the earlier installers are. makensis does not run on this Mac, so compiling the hooks is a Windows hand check.
      * ONNX Runtime on Windows: unlike the earlier app (ort rc.10 with `load-dynamic` and onnxruntime.dll shipped beside it, to avoid an older copy in System32), this app's ort (2.0.0-rc.15, `download-binaries`) links ONNX Runtime statically on Windows, so there is no onnxruntime.dll to clash and no `load-dynamic` or resource is needed. No `directml` feature is enabled, and the app never asks for the DirectML provider, but pyke's x64 Windows runtimes are all built with DirectML and ort-sys links `DirectML`, `D3D12`, `DXGI` and `DXCORE` on every Windows build, so quire.exe imports DirectML.dll at load. Windows hand check, on the PC after the release build: `dumpbin /dependents quire.exe` should list DirectML.dll; check whether the build left a DirectML.dll beside quire.exe (copy-dylibs). If it did, bundle it beside the app (a `bundle.resources` entry in tauri.windows.conf.json) so the newer copy is loaded; if not, the system's copy (Windows 10 1903 and later) must load: start the installed app and transcribe a short recording.
      * Verification fixes: the closed-app sweep checks only for a running earlier app once it holds the lock itself (it had asked the open-app check, which saw its own lock as someone else's and never swept); a test runs the whole path with the real process check and a recording past its time. It stops between recordings at its deadline and closes the library. Replacing an empty library takes the lock first and removes its leftover journal files. At start a shipped Windows build points the earlier app's daily task at its own program when the task starts another (copies installed as "Quire" lived in a folder the installer removes); it never makes or removes the task. Windows hand check: the task's command after an update from a "Quire" copy.
      * The upgrade waits up to 8 seconds for the earlier app's lock (it may be restarting after the update), holds it through the change and keeps it while the app runs. A zero-byte library or one with no tables is made afresh by a shipped build, as the earlier app did. The 30 schema files' SHA-384 are pinned in a test that needs no `frontend/`.
    * Left for the owner: the real release (his yes after the test week); Apple Developer ID signing and notarization if wanted (the earlier app is ad hoc signed and not notarized, so neither is this one); Windows code signing (the earlier installers are unsigned) and building the Windows installer and summary helper (Vulkan) on the PC; the update signing key stays on his computer.
  * AE6 meetings (2026-12-20, desktop-gaps.md packages 3, 7, 8 and the old summaries of 6). Built: New meeting (sidebar, Home, a folder's "+") makes a meeting with notes only and opens My notes ready to type; an empty one (default name, no notes, folder, lines or summary) goes away 2 s after leaving it, only if made in this window. Each meeting's menu ("...", right click, Shift F10 or the menu key): Rename in place, Copy everything for AI, Save as a Markdown file, Delete after a yes. Delete follows the earlier app: refused for another device's meeting and while anything writes the folder (checked again after marking); marked, the recording's own files removed (markers kept while any audio stays), then the rows in one transaction; a file in use or a drive away leaves it hidden and waiting, tried again 20 s after start and hourly while the earlier app is closed. Sync writes the tombstone by itself when the row goes. The sidebar's width (192 to 480, 236 by default, at most half the window) and the meeting page's split (20 to 80 percent, 48 by default) are dragged or moved with the keys, reset by a double-click and kept on this computer; Hide transcript is kept too. `vault-synced` reloads the list. The saved page: lines of one speaker read as paragraphs (2.5 s pause, 60 s, 700 characters, never across a part), each line editable; a "Continued at 15:05" divider per part; the first 400 lines, then pages of 1000 (`meeting_open`, `meeting_lines`); the audio in words with Keep this one and Delete audio now; Open recording folder; Record into a notes-first meeting (`StartOptions.into`), refused while another recording runs; a summary edited by hand (`summary_save`, stored as `{"markdown"}` keeping `pasted` and the decision times). Summaries in the editor's blocks and the legacy sections read as Markdown (`summary_formats.rs`); thinking marks hide one, as in the earlier app.
    * Deviations: Delete audio now sends the audio to the Bin (the earlier app removes it), says so, and with a file in use changes nothing and asks to try again. Rename has no "Suggest a name" yet, and no length limit beyond 300 characters. The Markdown export and the vault still read only `{"markdown"}` summaries (they must match the earlier app byte for byte). Default names still read "Meeting, <date>" in the list.
    * Second review (2026-12-20): the empty-meeting tidy-up skips a meeting whose notes are unsaved, failed to save or are saving, or that Record is starting on, and the core checks every table (notes with blocks, topics) in one transaction; Delete is refused while the earlier app is open; Delete audio now refuses an unfinished recording or one whose pieces are its only sound, sees other meetings' part folders as shared, and refuses a path through a link; a failed start gives a notes-first meeting back its Record and removes its lock; `{"summary_json", "markdown": ""}` is hidden as in the earlier app, and a summary with a picture is shown but not edited; lines are paged after the last line read (not by offset), and a `?t=` link reads pages up to its moment.
    * Third review (2026-12-20): a second `?t=` link into the meeting already open goes there too; deleting a meeting removes files only inside a recordings folder (the sweep's roots, the earlier app's chosen folder among them) with no link on the way, and otherwise deletes the meeting and says where its recording was left; the earlier-app check is `delete_gate`, tested for open, unknown and closed; a failed start puts back the meeting's mode and kind too.
    * Tests: `meetings_tests.rs` (26), `summary_formats.rs`, `tests/unit/meetings.test.ts`, `tests/ui/ae6-meetings.spec.ts` with `mock-ae6.ts`. The folder "+" test in folders.spec.ts follows the new behaviour.
  * AE6 package 5, speakers from saved audio (2026-12-20), in `desktop/src-tauri/src/who_spoke/`:
    * The earlier app's speaker model (WeSpeaker ResNet34, pinned and SHA-256 checked in `speaker-models.json`, kept in `models/speaker/` so its download is reused), the same features, voiceprints, grouping (average linkage, eigengap count, refining) and rows (`meeting_speakers` with voiceprints, `transcripts.speaker`), so names stay with voices that still match, hand-chosen lines stay, and remembered voices feed Sounds like. Rewritten from this project's own Phase P speaker code in `frontend/` (people.rs, cluster.rs, labeling.rs, fbank.rs), which is the project's own work, not inherited upstream code: `apply.rs`, `group.rs`, `label.rs` and `fbank.rs` follow it closely, in places nearly line for line. Checked against that code on two fictional fixtures (`tests/speakers/`, two and three macOS voices; the expected output comes from the earlier app's ignored test `speaker_fixture_expected_for_new_app`): same speakers, estimated and told the number; voiceprint values within 0.0005 (the sound features are bit for bit the same; the two apps' ONNX Runtime builds differ by up to 0.00025).
    * One detection at a time, its model on at most half the cores; refused while recording or importing; Stop, or a recording starting, ends it before anything is written; the retention sweep waits while it reads audio. "Detect speakers when a recording ends" (`retention_state.detect_on_save`) runs after the save, and then the recording is stamped as the earlier app's finalize does: with "right after save" the audio goes once detection finished, and is kept, saying why, when it did not; the sweep leaves it unstamped while detection is pending.
    * Combined with the release and meetings work (2026-12-20): the closed-app Windows sweep uses the same guards and detection-aware stamping, and leaves a recording whose detection on save was cut short unstamped for the open app (it cannot run detection itself, and stamping it there would keep the audio for good without a word). A delete never touches audio a detection is reading: deleting a meeting, Delete audio now, the retried deletes, the sweep and the stamp after detection each hold `AudioDelete` (refused while a detection runs, or while detection on save has yet to run on that meeting), and a detection starting meanwhile waits for them.
    * Fresh review of the combined work (2026-12-22): detection on save counts as finished only when detected speakers reach the meeting's last line that could carry one (words and a time in the audio; lines in between that detection left bare do not count), so a part recorded onto a meeting that already had speakers, with the app quit before detection, keeps its audio (the old labels had let both sweeps delete it under "right after save"). Applying a setting to the recordings already kept is refused while a detection runs and holds detection off through its own sweep, waiting up to a minute for a sweep already going, so what was agreed to goes to the Bin and not, an hour later, for good. Detection cut short runs again in turn, one recording per sweep, so one that can never finish (a drive away) does not keep the others waiting. The sidebar's edge and the split bar show the focus ring.
    * Speech model kept ready (2026-12-22, PL3 in the new app): the new app loaded Parakeet from the start for every recording, so the first words waited. Measured on an Apple Silicon Mac with the release build: about 4.5 s a load, nearly all of it ONNX Runtime 1.31 ordering the encoder's network (reading the file takes 0.1 s, the first check of the files 0.4 s; optimization level, prepacking, thread count and loading from memory make no difference). Now `speech/ready.rs` loads it in the background at launch and lends it to recordings, imports and recovery, which give it back; one copy is kept. "Keep the speech model ready" in Settings, Recording uses the earlier app's `keep_speech_model_ready` key, on unless turned off. As before, Parakeet only: Whisper still loads with each recording. A recording started within those first seconds waits for the same load, and its speech is kept meanwhile. Quitting during a load hides the windows and waits for it to end: exiting in the middle crashed (ONNX Runtime frees at exit what the load is using).
    * A yes to deleting audio is never dropped (2026-12-22): Apply and "Delete their audio" first get past speaker detection and any sweep already going (up to a minute, and the page says it may wait), then change anything. If they cannot, nothing changes and the reason is shown. Before, a held batch's yes was dropped silently, and an Apply that waited too long left recordings stamped for a later sweep to delete for good instead of to the Bin.
    * Counting people (2026-12-24): the eigengap (PP5.1) gave way to the number of groups that fits best (mean silhouette on lines of 2 s or more), without groups holding under 3% of those lines. Six AMI clips of four people: the right number in four, both ways (now 5, 3, 4, 4, 4, 4 in place of 4, 5, 4, 4, 4, 3). Nine recordings of computer voices, one to six people: nine right in place of six. The silhouette alone, or without the 2 s rule, found up to seven people on the AMI clips, so computer voices are not enough to judge a rule by. The iPhone and iPad count the same way, with the same result on the same recordings. `nalgebra` is no longer needed. A guessed number is then cut so that many groups are each a person (`cut_to_people`), because a laugh left out of the count had kept a group of its own and pushed two people into one. Told the number, nothing changed.
    * Left: Better detection (the optional Nemotron model, moment-to-moment turns and lines cut at word times) is pinned but not built or offered.
  * AE6 parity (2026-12-22): the open items of desktop-parity.md, built in four parts and joined.
    * Built once where two parts had made the same thing: the name format is the one in `SummaryHabits.tsx`, which Suggest a name uses too.
    * Checked after joining: 646 core tests, all screen tests, and one summary of a made-up meeting written by the app's own summary code with the real Qwen 3.5 4B model through `chatterleaf-model`.
    * Not checked: the joined app's window by eye, a recording, Windows, Soniox with a real key, real notifications. These wait for the week's trial.
    * A new recording that keeps its default name is named by the model that writes summaries, a cloud one only if cloud services are on.
* **AE7 Measure.** The goal is under 5% matching lines. The measure counts only lines inherited from the upstream project (those `git blame` traces to upstream's code, up to its release commit `a2cb62e`), never this project's own later code in `frontend/` (such as the Phase P speaker code that `desktop/src-tauri/src/who_spoke/` was rewritten from). No measuring script exists yet (checked 2026-12-20); the one AE7 writes must work this way. The owner then decides whether the inherited code's licence notice goes (only if none of its code is left) or stays as a thank-you.
  * AE7 measured (2026-12-22, on the branch without the earlier app, against the upstream project at `a2cb62e`): 4.1% of the core's lines and 2 to 3% of the window's match one line somewhere in upstream's code, nearly all of them lines any such program has (closing brackets with a word, imports, test headings). No run of matching lines is longer than 10. The longest are the names of stored fields in `foundation.sql` and in a recording's `metadata.json`, kept so existing libraries and recordings still open. No function was found copied. The script compares line by line, so it reads higher than the `git blame` way above.
