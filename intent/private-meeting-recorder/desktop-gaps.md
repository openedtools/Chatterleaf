# Desktop gaps: what is left before the switch (AE6)

> The earlier app (0.14 and before) was removed from this repository when the new one replaced it, so paths under `frontend/` below name files that are no longer here.

Made on 2026-12-20 by auditing every unticked item of `desktop-parity.md` against the new app's code and tests (`desktop/src`, `desktop/src-tauri/src`, `desktop/tests`). After the audit, 66 more items are ticked, 49 are partly there (marked "partly" in the checklist) and 46 are not in the new app. Items are named by their bold title in `desktop-parity.md`.

The earlier app's files are named for the facts only (what it does, its wording, its data). The new app is written anew: `frontend/scripts/lint/desktop.mjs` refuses code that reaches into `frontend/src`, and plan AE forbids carrying inherited code over.

Sizes: S is a day or less, M a few days, L a week or more.

## Work packages, most important for the switch first

### 1. Release plumbing for the switch
Done 2026-12-20 (branch desktop/ae6-release; plan AE6 notes). Left for the owner: the real release, Apple and Windows signing, the Windows build.
Make the new app installable over the old one, updating itself, with a log, and with the connector entry still working.
- Items: **The connector keeps working across the switch**, **Install and restart**, **Signed updates from the same channel**, **Check for updates** (the daily check), **Backup before a newer migration set**, **Log file**, **Version at the sidebar foot**, **About** (third-party notices, the upstream MIT notice).
- Read: `frontend/src-tauri/tauri.conf.json` (`mainBinaryName`, updater), `frontend/src/components/AutoUpdateCheck.tsx`, `UpdateSection.tsx`, `lib/updater.ts`, `frontend/src-tauri/src/database/backup.rs`, `log_file.rs`, `frontend/src/components/About.tsx`, `frontend/scripts/release.sh`, plan AE6.
- Size: L.
- Risks: data (the switch opens the owner's real library; a backup must come before any migration, and the new app refuses unknown schema versions today); the update signing key and channel must stay the same or installed copies stop updating; the `shipped` feature must be proven on in the release build (plan AE6).

### 2. Repository checks cover desktop/
Done 2026-12-20 (branch desktop/ae6-release; plan AE6 notes).
Point the lints and tests that guard the old app at `desktop/` too.
- Items: **Nothing leaves without a choice** (network lint), **No private text in logs** (logs lint), **Paper look in light and dark** (colours and contrast lints), **Brand from one file**, **No em dashes, no personal data, versions in step** (versions lint), **Every page usable from the keyboard** (a whole-app keyboard test).
- Read: `frontend/scripts/lint/*.mjs` (each `inScope`), `frontend/tests/lint/*`, `frontend/scripts/brand-apply.mjs`, `frontend/tests/ui/keyboard.ui.ts`.
- Size: M.
- Risks: privacy (these lints are what keep keys, transcripts and names out of logs and network calls); the versions lint must keep one version across both apps until `frontend/` is deleted.

### 3. Meetings in the sidebar: make, rename, delete, menu, width
The everyday list actions the new sidebar lacks.
- Items: **New meeting** (sidebar), **Row menu**, **Rename a meeting**, **Delete a meeting**, **Resize the sidebar**, **Navigation** (collapse to an icon bar), **Rows** (leaf per row, dates, default names), **Renames from elsewhere show at once** (reload after sync), **Folder menu** (Show in Finder or Explorer), **Moving or renaming works on any device's meeting**.
- Read: `frontend/src/components/Sidebar/index.tsx`, `Sidebar/RowMenu.tsx`, `NewMeetingButton.tsx`, `lib/sidebarWidth.ts`, `lib/meetingLabel.ts`, `lib/leaf.ts`, spec F-RET-12, PS2, PAA1 to PAA3, PL1.
- Size: L.
- Risks: data (delete removes files, notes, summary and audio; a locked file must be retried; another device's meeting is refused); the vault needs a tombstone for a deleted meeting (sync-format.md section 12); a rename must reach the vault and the Markdown export.

### 4. Audio of one meeting, and the rest of retention
Say on each meeting what happened to its audio, act on one meeting, and finish the retention rules.
- Items: **Audio status in words**, **Keep this one / Delete audio now**, **Open recording folder**, **Retention setting** (what deletion cannot do, Off against transcript only), **The sweep** (retry a failed deletion), **Storage lists**, **Daily audio check on Windows**.
- Read: `frontend/src/components/MeetingDetails/AudioStatus.tsx`, `frontend/src/components/RetentionSettings.tsx`, `frontend/src-tauri/src/retention/` (`scheduled.rs` for `--retention-sweep`), spec F-RET-1 to F-RET-14, plan AE5a deviations.
- Size: M.
- Risks: data (deletes audio; must keep the earlier app's safety rules and the plan's deviations); Windows scheduled task must be removed when the setting goes back to Keep.

### 5. Speaker detection from saved audio
Find who spoke each line from the recording, with an optional larger model, and the features built on it.
- Items: **Detect speakers**, **Better detection download**, **Speaker model download**, **This is really two people** (from the recording), **Detect speakers when a recording ends**, **Transcript-only meetings say why detection is off**.
- Read: `frontend/src/components/Speakers/DetectSpeakersDialog.tsx`, `Speakers/SpeakersMenu.tsx`, `frontend/src-tauri/src/diarization/`, the speaker models in the earlier app's model manifest, spec PZ5, PW9, F-RET-14, F-TO-3.
- Size: L.
- Risks: privacy (voiceprints stay on the computer and never go to the vault, sync-format.md); model downloads pinned and checked by SHA-256 as the speech models are; detection must finish before an Off retention deletes the audio (**Off waits for the save**).

### 6. Summaries: old ones, editing, pasting, language, automatic
- Items: **Old-format summaries still show**, **Edit, save, copy the summary**, **Paste my own summary**, **Regenerate** (asks first for a pasted one), **Uses your notes** (button wording, points from notes marked), **Summary language** (picker, default, Auto), **Automatic summary after a recording**, **Model settings from the meeting**.
- Read: `frontend/src/components/AISummary/index.tsx`, `AISummary/BlockNoteSummaryView.tsx`, `MeetingDetails/PasteSummaryDialog.tsx`, `MeetingDetails/SummaryPanel.tsx`, `LanguagePickerPopover.tsx`, `SummaryLanguageSettings.tsx`, `lib/summary-language-preferences.ts`, `lib/summary-content.ts`, `SummaryModelSettings.tsx`, spec PW5, F-NOTE-3, F-NOTE-6.
- Size: L.
- Risks: data (today `desktop/src-tauri/src/library.rs` reads only `{"markdown": ...}`, so a summary saved in the legacy section format shows as no summary at all; an edit must keep the earlier app's backup column and the newer-request rule); money (an automatic summary with a cloud model spends without a click, so it must say so where it is switched on).

### 7. Notes-first meetings
A meeting with no recording, typed into first, recorded into later.
- Items: **New meeting from Home**, **Notes-only meeting**, **Empty new meeting goes away**, **New meeting in a folder** (make it and open it, as the earlier app does).
- Read: `frontend/src/components/HomePaper.tsx`, `NewMeetingButton.tsx`, `MeetingDetails/NoRecordingPanel.tsx`, `lib/notesFirst.ts`, spec F-NM-1 to F-NM-8.
- Size: M.
- Risks: data (an empty meeting is removed only when it has no notes, no recording and its default title; never another device's).

### 8. The saved meeting page: split, paragraphs, parts
- Items: **Resizable split**, **Hide and show the transcript**, **Paragraphs**, **Continued parts**, **Long transcripts load in pages**, **Notes beside the live transcript** (Hide transcript), **A growing transcript never overlaps the controls**.
- Read: `frontend/src/components/MeetingDetails/useSplitLayout.tsx`, `lib/paragraphs.ts`, `hooks/usePaginatedTranscripts.ts`, `frontend/tests/ui/layout.ui.ts`, `paragraphs.ui.ts`, `continue.ui.ts`.
- Size: M.
- Risks: none beyond layout; fits the owner's concept A columns rather than the earlier tabs.

### 9. Recording polish
- Items: **Continue the latest recording from Home**, **Transcription language for this recording**, **Confidence dots**, **Recordings folder missing**, **Saving progress** ("View meeting" from another page), **Choose devices** (level meters, system audio device), **Keep the speech model ready**, **Where the models come from** (show the source link), **Model download progress** (toasts), **Recover interrupted meetings** (a list with a preview), **Tray icon menu** (the model download state), **Record shortcut before setup**.
- Read: `frontend/src/components/HomePaper.tsx`, `frontend/src/app/_components/TranscriptPanel.tsx`, `LanguageSelection.tsx`, `ConfidenceIndicator.tsx`, `frontend/src/contexts/RecordingStateContext.tsx`, `app/_components/StatusOverlays.tsx`, `DeviceSelection.tsx`, `AudioLevelMeter.tsx`, `KeepModelReadySwitch.tsx`, `ModelSources.tsx`, `shared/DownloadProgressToast.tsx`, `TranscriptRecovery/TranscriptRecovery.tsx`, `frontend/src-tauri/src/tray.rs`, `frontend/src/app/layout.tsx`.
- Size: M.
- Risks: data (a missing recordings folder must save somewhere and say where, never drop the recording); a language change mid-recording must not reach Parakeet.

### 10. AI provider setup
- Items: **Built-in model** (download, delete, recommendation), **Graphics card on Windows**, **Ollama** (pull, delete), **Custom OpenAI-compatible server (LM Studio and others)** (max tokens, temperature, top P, Test connection), **Cost guide**, **Model guide**.
- Read: `frontend/src/components/BuiltInModelManager.tsx`, `ModelSettingsModal.tsx`, `ModelGuide.tsx`, `lib/cloudPrices.ts`, the earlier app's model manifest (summary models), `frontend/src-tauri/src` `builtin_ai_*` commands, `.github/force-portable-ggml.cmake`, spec F-MOD-9, F-MOD-10, PD3, PL4.
- Size: L.
- Risks: money (the cost guide must carry its date and stay true; a wrong price misleads); model downloads pinned and checked; the Vulkan helper is a build and installer job (AE6).

### 11. People: page, links, map, topics
- Items: **A person's page** (rename, remove), **Search what they said**, **Meets most with, Committed to, Mentioned in, Talks about**, **The map**, **Table view of the map**, **Topics**.
- Read: `frontend/src/components/People/PeopleView.tsx`, `People/PersonLinksSections.tsx`, `People/PeopleMapView.tsx`, `People/TopicsPanel.tsx`, `lib/peopleList.ts`, spec F-MAP-2 to F-MAP-5, PY7, `frontend/tests/ui/people-map.ui.ts`.
- Size: L.
- Risks: privacy (topics send meeting text to the chosen model, so they follow the cloud switch); data (renaming or removing a person from another device is refused).

### 12. Notices, settings and Home extras
- Items: **Library offer on Home**, **Upgrade notice**, **First-run notice** (readable under Privacy), **Consent guidance page** ("State by state" link through the allowlist), **Notifications switch**, **Meeting names** (name format), **Empty pages show a still paper scrap**.
- Read: `frontend/src/components/LibraryOffer.tsx`, `CloudNotice.tsx`, `FirstRunNotice.tsx`, `frontend/src/app/consent/page.tsx`, `NamingSettings.tsx`, `PreferenceSettings.tsx`, `frontend/src-tauri/src/notifications/`, `HomePaper.tsx` (PaperScrap), spec F-SYNC-11, F-CON-4, F-CON-6, PL2.
- Size: M.
- Risks: privacy (the upgrade notice tells someone already using a cloud provider; it must not turn cloud off or on by itself); the consent link must stay on the allowlist (network lint).

### 13. Pictures in notes
- Items: **Images in notes**.
- Read: `frontend/src/components/Notes/NotesEditor.tsx`, `api_save_note_image`, spec F-NOTE-8, `frontend/tests/ui/note-images.ui.ts`.
- Size: M.
- Risks: data (notes are stored as the earlier editor's blocks; a picture must round-trip without loss); copies show `[image]`, never a path.

### 14. Soniox live transcription (cloud)
- Items: **Soniox live transcription**, **Speech-to-text price sheet**.
- Read: `frontend/src/components/SonioxSettings.tsx`, `TranscriptSettings.tsx`, spec PQ2, `frontend/tests/ui/cloud.ui.ts`.
- Size: L.
- Risks: privacy (sends meeting audio to a company, only with cloud services on and a key, said on the choice); money (billed per minute; the price sheet needs a date); a failure mid-meeting must fall back to the local model with nothing lost.

## Needs the owner

Decisions (each item stays unticked until he chooses):
- **Audio capture method on macOS**: the new app has one method (the Core Audio tap). Drop the choice, or build it?
- **Save audio recordings switch**: is "Transcript only" in Settings enough, or keep a separate switch?
- **Recover interrupted meetings**: accept recovery by itself at start (listed on Home afterwards) instead of a list to choose from?
- **Replace everywhere**: keep "Accept all" to the flagged lines (safer, as built) or every line, as the earlier app?
- **Beta: Import audio and retranscribe** switch and **More about this** folded explanations: drop them (concept C keeps one line per setting) or build them?
- **Hide and show the transcript**, **Navigation** icon bar and **Rows** date form: is the reading view and the new date form an accepted change?
- **Backup before a newer migration set**: how the new app brings an older library up to date (plan AE6).
- **Soniox** and the cloud provider price lists: whether to carry them over at all (they spend his money and send audio out).

Hand checks on the Mac and on Windows (code is there; ticked with "hand check still to do"): **Microphone and computer sound together**, **Microphone changes mid-recording**, **Old app's unfinished recordings**, **When it runs** (sync), **When it exports**, **Closing the window hides it to the tray**, **One copy at a time**, **Clear start-up errors**, **Same identifier, database and recordings**, plus every AE5b item still marked "still to be done by hand on Windows", and the tray menu.

Accounts and keys: the updater's private signing key (release, package 1); a Soniox key and cloud provider keys if package 14 or provider tests on real services are wanted; Apple signing and notarisation for the shipped build if the switch release is signed.
