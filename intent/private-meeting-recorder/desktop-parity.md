# Desktop parity checklist (gate for Phase AE6)

The new desktop app in `desktop/` replaces the old one in `frontend/` only when every item below passes in the new app (plan.md, AE6). The list was made on 2026-12-19 by reading the old app: every route in `frontend/src/app`, the components they reach, every Tauri command the window invokes (223 of the 269 registered in `src-tauri/src/lib.rs`), every event it listens to, the tray, the command-line switches, the settings it stores, `spec.md`, `plan.md` and `sync-format.md`.

How to read an item: what the person can do, in plain words, then where it lives in the old app or which spec or plan id promised it, then the test that checks it today. Tests named `*.ui.ts` are Playwright tests in `frontend/tests/ui`; `*.test.ts` are bun tests in `frontend/tests/lib`, `hooks` or `keys`. "none" means it is checked by hand. Rust behaviour also has inline `cargo test --lib` tests in the module named as the source; they carry over with the code they test.

An item passes when the carried-over test passes in the new app, or, where there is none, when it is done by hand on the Mac and on Windows and ticked here with the date.

## Home and starting a recording

- [ ] **Home at rest.** See the serif title "Record & Transcribe", today's date, the paper scene and the leaf as the record button, with "Tap the leaf to record" (source: HomePaper.tsx, PAD7; test: drawn.ui.ts, look.ui.ts, screens.ui.ts)
- [ ] **One-tap record.** Click the leaf and recording starts at once with the last choices used (source: HomePaper.tsx, PN3; test: drawn.ui.ts)
- [ ] **Record will not start, and says why.** With no speech model, a model still downloading, no microphone or no permission, the reason is shown and nothing half-starts (source: useRecordingStart.ts, lib/startError.ts, SettingsModal.tsx "Speech Recognition Setup Required"; test: drawn.ui.ts, transcription-model-readiness.test.ts)
- [ ] **New meeting from Home.** Make a meeting with no recording, opened with My notes ready to type (source: HomePaper.tsx, F-NM-1; test: notes-first.ui.ts)
- [x] **Recording options link.** Opens Settings on the Recordings tab (source: HomePaper.tsx, settings/page.tsx `?tab=`; test: drawn.ui.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-recording.spec.ts; still to be done by hand on Windows)*
- [x] **Record my thoughts.** Start a Thoughts recording: named "Thoughts, <date time>", filed in a Thoughts folder, no consent reminder, no speaker detection (source: lib/thoughts.ts, PN4; test: thoughts.ui.ts, thoughts.test.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-recording.spec.ts, recording::options tests; still to be done by hand on Windows)*
- [ ] **Continue the latest recording from Home.** "Record more onto your most recent recording" adds a part to it (source: HomePaper.tsx, F-CONT-1; test: continue.ui.ts)
- [x] **Transcript-only switch beside Record.** "Transcript only: do not save audio", remembered between sessions, with its wording on consent (source: TranscriptOnlySwitch.tsx, F-TO-1, F-TO-4; test: transcript-only.ui.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-recording.spec.ts, ae5b-settings.spec.ts, recording::tests; still to be done by hand on Windows)*
- [ ] **Opening animation.** The paper layers step in at 12 frames a second only just after launch; with reduced motion Home starts settled (source: HomePaper.tsx, PAD7; test: drawn.ui.ts)
- [ ] **Library offer on Home.** When a library is found in iCloud Drive, Home offers to join it; "Not now" is remembered (source: LibraryOffer.tsx, F-SYNC-11; test: vault.ui.ts)
- [x] **Permission warning on Home.** Missing microphone or system audio permission is shown with how to fix it and a Recheck (source: PermissionWarning.tsx; test: none) *(AE5b, 2026-12-20: built in the new app; RecordChoices.tsx; by hand; still to be done by hand on Windows)*

## Recording screen

- [ ] **Recording heading.** "Recording" with a terracotta dot or "Paused" with a sage mark, and the recorded time in large serif figures (source: RecordingPaper.tsx, PAD11; test: recording-paper.ui.ts, look.ui.ts)
- [ ] **Voice line into the leaf.** A flat sage line into the leaf that waves only when someone speaks (through the voice gate), flat with room hum or while paused (source: RecordingPaper.tsx, lib/voiceGate.ts, PAD11; test: recording-paper.ui.ts, voice-gate.test.ts)
- [ ] **Vine of recorded time.** A vine grows along the foot, a leaf a minute up to 14 across, stopping while paused (source: RecordingPaper.tsx, PAD11; test: recording-paper.ui.ts)
- [ ] **Pause and Resume.** Pause the recording and resume it into the same meeting (source: RecordingControls.tsx `pause_recording`, `resume_recording`; test: recording-paper.ui.ts)
- [ ] **Stop and save.** Stop ends the recording, saves it and opens the saved meeting if the person stayed on that screen (source: useRecordingStop.ts, lib/autoNavigate.ts; test: auto-navigate.test.ts)
- [ ] **Live transcript.** Lines appear while recording; the newest three paragraphs sit on torn paper notes, older ones plain; the view follows new words until the person scrolls (source: TranscriptView.tsx, VirtualizedTranscriptView.tsx, PAD11; test: layout.ui.ts, recording-paper.ui.ts)
- [x] **Words as they are spoken.** The open line is shown in lighter text about once a second and replaced by the final line; a preview with no final text goes away (source: lib/livePreview.ts, PP6, `transcript-preview` events; test: layout.ui.ts, live-preview.test.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-live.spec.ts, queue and segmenter preview tests; still to be done by hand on Windows)*
- [ ] **Notes beside the live transcript.** My notes open when the recording starts, with a draggable divider and Hide transcript (source: NotesPanels.tsx, useSplitLayout.tsx, PP1; test: layout.ui.ts) *(AE5b, 2026-12-20: notes open beside it with a draggable divider, ae5b-live.spec.ts; Hide transcript not built yet)*
- [x] **Copy notes + transcript while recording.** (source: CopyForAIButton.tsx, PP4; test: layout.ui.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-copy.spec.ts; still to be done by hand on Windows)*
- [x] **Ask while recording.** (source: AskBox.tsx in NotesPanels.tsx, F-QA-1; test: ask.ui.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-recording.spec.ts; still to be done by hand on Windows)*
- [x] **Consent reminder.** A small card after Record with "Got it", "Never show this again" and "Read more"; never blocks the start (source: ConsentReminder.tsx, F-CON-1 to 3; test: consent.ui.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-recording.spec.ts; still to be done by hand on Windows)*
- [ ] **Transcription language for this recording.** The Language button on the live transcript sets the language (Whisper; Parakeet is automatic) (source: app/_components/TranscriptPanel.tsx, LanguageSelection.tsx, `set_language_preference`; test: none)
- [ ] **Confidence dots.** Optional coloured dots for transcription confidence on live lines, switched in the model setup window (source: ConfidenceIndicator.tsx, ConfigContext `showConfidenceIndicator`; test: none)
- [ ] **Microphone changes mid-recording.** A new or lost microphone is switched to or reported (switched, swap failed, unavailable, gave up) and the recording goes on where possible (source: RecordingStateContext.tsx, `mic-*` events, audio/device_monitor.rs; test: none)
- [ ] **Audio overload warning.** A warning when audio chunks are dropped (source: useModalState.ts `chunk-drop-warning`; test: none)
- [ ] **Recordings folder missing.** If the folder is not available, the person is told where this recording is saved instead (source: RecordingStateContext.tsx `recordings-folder-unavailable`; test: none)
- [ ] **Saving progress.** "Processing recording..." while the meeting is saved, then a "View Meeting" action (source: StatusOverlays.tsx, useRecordingStop.ts; test: none)
- [ ] **A growing transcript never overlaps the controls.** (source: 2026-12-02 fix; test: layout.ui.ts)

## Audio capture and recovery

- [ ] **Microphone and computer sound together.** Record the microphone and the system audio, mixed, with VAD-cut pieces sent to transcription (source: audio/pipeline.rs, AE4; test: none)
- [ ] **Choose devices.** Default microphone and system audio device in Settings, Recordings, with live level meters (source: DeviceSelection.tsx, AudioLevelMeter.tsx, `get_audio_devices`, `start_audio_level_monitoring`; test: none)
- [ ] **Audio capture method on macOS.** Choose the system audio backend (source: AudioBackendSelector.tsx, `set_audio_backend`; test: none)
- [x] **Recordings folder.** Pick where recordings are saved, with a warning for a cloud-synced folder; earlier recordings stay put (source: RecordingSettings.tsx, F-HK-7; test: none) *(AE5b, 2026-12-20: built in the new app; ae5b-settings.spec.ts, recording::place tests; still to be done by hand on Windows)*
- [ ] **Save audio recordings switch.** Turn saving audio files on or off (source: RecordingSettings.tsx `auto_save`; test: none)
- [ ] **Crash-safe checkpoints.** Audio is written in checkpoints so a crash loses seconds at most (source: audio/, AE4; test: none)
- [ ] **Recover interrupted meetings.** On launch, meetings that never finished are listed with a preview and whether audio is there, and can be recovered, including notes typed live (source: TranscriptRecovery.tsx, useTranscriptRecovery.ts, `recover_audio_from_checkpoints`, F-NOTE-2; test: user-notes.test.ts)
- [ ] **Old app's unfinished recordings.** On the new app's first launch, recordings the old app left unfinished are recovered from its checkpoints and its browser-storage copy (source: AE4; test: none)
- [ ] **Which side spoke.** For new recordings each line keeps whether the microphone or the computer's sound was louder (source: PZ4; test: none)

## Speech engines and transcription settings

- [ ] **Parakeet.** Download, cancel, retry, delete, load and check against the manifest; the default engine, 25 European languages (source: ParakeetModelManager.tsx, lib/parakeet.ts, AE2; test: models.ui.ts, models.test.ts)
- [ ] **Whisper.** The same for every Whisper model, about 100 languages (source: WhisperModelManager.tsx, lib/whisper.ts, AE2; test: models.ui.ts, models.test.ts)
- [ ] **Soniox live transcription.** Choose Soniox ("Sends audio to Soniox"), only with cloud services on and a key; with the switch off or no key the local model is used and the person is told once; failure mid-meeting falls back locally; Soniox speakers become the meeting's speakers (source: SonioxSettings.tsx, TranscriptSettings.tsx, PQ2; test: cloud.ui.ts)
- [ ] **Speech-to-text price sheet.** Compare services under Transcription (source: SonioxSettings.tsx; test: cloud.ui.ts)
- [ ] **Keep the speech model ready.** Parakeet stays loaded while the app is open so recording starts at once (source: KeepModelReadySwitch.tsx, PL3; test: none)
- [x] **Show words as they are spoken switch.** On by default, applies from the next recording (source: KeepModelReadySwitch.tsx LivePreviewSwitch, PP6; test: layout.ui.ts) *(AE5b, 2026-12-20: in Settings, Recording; off by default only for Whisper without a graphics chip; ae5b-settings.spec.ts, prefs tests)*
- [x] **Language guidance.** A meeting language outside Parakeet's list recommends a Whisper model (source: LanguageGuidance.tsx, F-MOD-2; test: models.ui.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-recording.spec.ts, languages.test.ts; still to be done by hand on Windows)*
- [ ] **Where the models come from.** Each model with size, languages and its pinned source link; every download checked by SHA-256 (source: ModelSources.tsx, model_manifest.rs, F-MOD-8; test: models.ui.ts, models.test.ts)
- [ ] **A model that fails its check is set aside** and the person is told it needs downloading again (source: ModelNotice.tsx, `models-set-aside`; test: none)
- [ ] **Model download progress** as toasts and in the model rows, with cancel (source: DownloadProgressToast.tsx; test: none)

## Saved meeting page

- [ ] **Open a saved meeting.** Transcript on the left, My notes and Summary on the right as tabs (source: meeting-details/page-content.tsx, NotesAndSummaryPane.tsx; test: screens.ui.ts, look.ui.ts)
- [ ] **Resizable split.** Drag the divider from 20 to 80 percent, double-click to reset, remembered; keyboard arrows move it (source: useSplitLayout.tsx, PP1; test: layout.ui.ts)
- [ ] **Hide and show the transcript.** Notes take the whole window and the transcript comes back (source: useSplitLayout.tsx; test: layout.ui.ts)
- [ ] **Paragraphs.** Lines of one speaker with short pauses read as one paragraph under one time; each line inside still editable (source: lib/paragraphs.ts, F-COPY-2; test: paragraphs.ui.ts, paragraphs.test.ts)
- [ ] **Continued parts.** A divider with when each part was recorded (source: F-CONT-1; test: continue.ui.ts)
- [ ] **Long transcripts load in pages** without mixing meetings when switching fast (source: usePaginatedTranscripts.ts; test: paginated-transcripts.test.tsx, meeting-details-refresh.test.tsx)
- [ ] **Audio status in words.** "Audio kept", "Audio deleted on <date>", "No audio saved", "deletion pending" (source: AudioStatus.tsx, F-RET-9; test: retention.ui.ts)
- [ ] **Keep this one / Delete audio now** for a single meeting, with confirmation and the shared-folder and outside-folder cases explained (source: AudioStatus.tsx, F-RET-8; test: retention.ui.ts)
- [ ] **Open recording folder.** (source: TranscriptButtonGroup.tsx `open_meeting_folder`; test: none)
- [ ] **Notes-only meeting.** "No recording yet" with a Record button that records into this meeting; refused while another recording runs (source: NoRecordingPanel.tsx, F-NM-3, F-NM-4; test: notes-first.ui.ts, notes-first-review.ui.ts)
- [x] **Continue recording a saved meeting.** Adds a part with its lines after the earlier ones, audio joined, nothing earlier changed (source: TranscriptButtonGroup.tsx, `api_continue_prepare`, `api_continue_save`, F-CONT-1, F-CONT-2; test: continue.ui.ts, continue-recording.test.ts) *(AE5b, 2026-12-20: built in the new app; "Record more" in a meeting's More menu; ae5b-continue.spec.ts, recording::continuing tests; still to be done by hand on Windows)*
- [ ] **Recorded on another device.** The meeting says which device recorded it; only reading, copying, moving and renaming are offered, and other actions say where to do them (source: lib/recordedOn.ts, F-SYNC-6; test: recorded-on.ui.ts, recorded-on.test.ts)
- [ ] **Old-format summaries still show.** Summaries saved in the legacy section format render and can be edited (source: AISummary/index.tsx via BlockNoteSummaryView.tsx; test: summary-content.test.ts)

## Transcript editing, checking and transcribing again

- [ ] **Edit a line.** Pencil on each saved line (quiet but visible), Enter saves, Escape leaves it as it was (source: TranscriptEditing.tsx, PL5, PW7; test: transcript-check.ui.ts)
- [ ] **Edited mark and Undo.** A changed line shows "Edited" with its first text and can be undone (source: TranscriptEditing.tsx, `api_undo_transcript_line`; test: transcript-check.ui.ts, transcript-edits.test.ts)
- [ ] **Check transcript.** The chosen model suggests fixes (misheard words, names from People and notes); accept, edit or skip each; "Accept all" with one Undo; repeated fixes offered together (source: CheckTranscriptDialog.tsx, transcript_check.rs, PL5; test: transcript-check.ui.ts, transcript-edits.test.ts)
- [ ] **Replace everywhere.** Accepting a repeated kind replaces it in every line (whole words, case sensitive), each keeping its first text (source: `api_replace_in_transcript`, transcript_check.rs; test: transcript-edits.test.ts)
- [x] **Transcribe again (Enhance).** Re-transcribe a meeting's saved audio with a chosen model and language, with progress and Cancel; warns about lines edited by hand; off for transcript-only, continued and other-device meetings (source: RetranscribeDialog.tsx, `start_retranscription_command`, AE5; test: none) *(AE5b, 2026-12-20: built in the new app; ae5b-import.spec.ts, import tests; makes a new meeting, per the owner; still to be done by hand on Windows)*

## Speakers

- [ ] **Detect speakers.** Find who spoke each line from the saved audio, with the number of speakers given or "Not sure (estimate it)", progress and Stop (source: DetectSpeakersDialog.tsx, diarization/; test: speaker-detection.ui.ts)
- [ ] **Better detection download.** An optional larger model, its size shown; the ordinary way still works without it; not offered once installed (source: DetectSpeakersDialog.tsx, PZ5; test: speaker-detection.ui.ts)
- [ ] **Speaker model download.** (source: `speaker_model_download`, `speaker_model_status`; test: speaker-detection.ui.ts)
- [x] **Name a speaker.** Type a name or pick a saved person; voice matches from earlier meetings are suggested ("Sounds like ...") and can be accepted (source: SpeakerChip.tsx, `api_get_speaker_suggestions`, `api_assign_speaker_person`; test: none) *(AE5b, 2026-12-20: built in the new app; Sounds like under the name; ae5b-speakers.spec.ts, speakers tests; still to be done by hand on Windows)*
- [ ] **Change one line's speaker.** (source: useMeetingSpeakers.ts `api_set_transcript_speaker`; test: none)
- [x] **Add a speaker** to a meeting (source: `api_add_meeting_speaker`; test: none) *(AE5b, 2026-12-20: built in the new app; as "New speaker" on a line, and speaker_add; speakers tests; still to be done by hand on Windows)*
- [x] **Merge speakers.** (source: SpeakersMenu.tsx `api_merge_meeting_speakers`; test: none) *(AE5b, 2026-12-20: built in the new app; "Same person as"; ae5b-speakers.spec.ts, speakers tests; still to be done by hand on Windows)*
- [x] **Remove a speaker.** (source: SpeakersMenu.tsx `api_delete_meeting_speaker`; test: none) *(AE5b, 2026-12-20: built in the new app; ae5b-speakers.spec.ts, speakers tests; still to be done by hand on Windows)*
- [ ] **This is really two people.** Split one speaker in two from the recording; says so when only one voice is heard; off without a recording (source: SpeakersMenu.tsx `api_split_meeting_speaker`, PW9; test: own-summary-and-split.ui.ts)
- [ ] **Detect speakers when a recording ends.** Optional setting, off by default (source: RetentionSettings.tsx, F-RET-14; test: retention.ui.ts)
- [ ] **Transcript-only meetings say why detection is off.** (source: F-TO-3; test: transcript-only.ui.ts)

## My notes

- [x] **Notes editor.** A plain page with no block handles or slash hint, "Write your notes...", saves by itself (source: NotesEditor.tsx, PP2, F-NOTE-1; test: layout.ui.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-recording.spec.ts, notes tests; still to be done by hand on Windows)*
- [x] **Notes typed live survive.** Saved within 2 seconds, moved to the saved meeting, recovered after a crash (source: lib/userNotes.ts, F-NOTE-2; test: user-notes.test.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-recording.spec.ts, notes tests; still to be done by hand on Windows)*
- [ ] **Images in notes.** Add image, paste or drop (PNG, JPEG, GIF, WebP, up to 20 MB); other files refused; copies show `[image]`, never a path (source: NotesEditor.tsx, `api_save_note_image`, F-NOTE-8; test: note-images.ui.ts, note-images.test.ts)
- [ ] **Leave the editor by keyboard.** Escape, then Tab (source: EditorKeyboardExit.tsx; test: none)
- [ ] **Empty new meeting goes away.** A new meeting left with no notes, no recording and its default title is removed when you leave; one with notes stays (source: lib/notesFirst.ts, F-NM-5; test: notes-first.ui.ts, notes-first-review.ui.ts, notes-first.test.ts)
- [ ] **Notes and summary stay separate.** Making a summary never changes the notes (source: F-NOTE-4; test: none)

## Summaries and templates

- [ ] **Generate a summary** with the chosen model and template, with Stop, and long meetings chunked (source: SummaryGeneratorButtonGroup.tsx, summary/processor.rs, AE3; test: summary-generation.test.tsx)
- [ ] **Uses your notes.** With notes the button says "Generate summary (uses your notes)" and notes lead the outline; points from notes look different (source: PP3, F-NOTE-3, F-NOTE-6, BlockNoteSummaryView.tsx; test: layout.ui.ts, note-lines.test.ts)
- [ ] **Tidy my notes.** A meeting with notes and no transcript can be summarised from the notes (source: F-NM-7, page-content.tsx; test: none)
- [ ] **Templates.** Standard meeting, daily standup, project sync, retrospective, sales or client call, therapy session, and "Prompt from my thoughts" ("Make it a prompt") (source: src-tauri/templates, useTemplates.ts; test: thoughts.ui.ts)
- [ ] **Model settings from the meeting.** Change the summary model without leaving the meeting (source: SummaryGeneratorButtonGroup.tsx, ModelSettingsModal.tsx; test: none)
- [ ] **Edit, save, copy the summary.** Rich editor, Save, Copy Summary, Undo and Redo (source: BlockNoteSummaryView.tsx, SummaryUpdaterButtonGroup.tsx; test: blocknote-markdown.test.ts, summary-content.test.ts)
- [ ] **Regenerate.** Asks first when the summary is your own pasted one (source: SummaryPanel.tsx, PW5; test: own-summary-and-split.ui.ts)
- [ ] **Paste my own summary.** From the empty state and the summary's menu; replaces a running generation; exported like any summary (source: PasteSummaryDialog.tsx, `api_paste_meeting_summary`, PW5; test: own-summary-and-split.ui.ts)
- [ ] **Automatic summary after a recording.** Setting "Auto summary" (source: SummaryModelSettings.tsx, `api_get_auto_generate_setting`; test: none)
- [ ] **Summary language.** Per meeting picker with search, recents and Auto (detects the transcript's language, warns on a bilingual one), a default in Settings, a local fallback when the meeting has no folder (source: SummaryPanel.tsx, LanguagePickerPopover.tsx, SummaryLanguageSettings.tsx, lib/summary-language-preferences.ts; test: summary-language-preferences.test.js)
- [ ] **A failed summary says so** and can be tried again; a returning person sees the right state (source: EmptyStateSummary.tsx, useSummaryGeneration.ts; test: empty-state-summary.test.tsx, summary-generation.test.tsx, meeting-details-refresh.test.tsx)
- [ ] **Summary text is safe.** Model output and pasted text are checked and rendered through the sanitising path (source: lib/summary-content.ts, F-SYNC-7; test: summary-content.test.ts)

## AI providers and models

- [ ] **Built-in model.** List, download with progress, cancel, delete and pick the built-in summary models; recommended model for this computer (source: BuiltInModelManager.tsx, `builtin_ai_*`; test: models.ui.ts)
- [ ] **Graphics card on Windows.** The built-in engine uses Vulkan and falls back to the processor (source: F-MOD-10; test: none)
- [ ] **Ollama.** List local models, pull and delete models, endpoint on localhost by default (source: ModelSettingsModal.tsx, `get_ollama_models`, `pull_ollama_model`, `delete_ollama_model`; test: none)
- [ ] **Custom OpenAI-compatible server (LM Studio and others).** Endpoint, model, optional key, context size (default 8,192), max tokens, temperature, top P, and Test connection (source: ModelSettingsModal.tsx, `api_save_custom_openai_config`, `api_test_custom_openai_connection`, PD3; test: none)
- [ ] **A server on another computer asks first.** (source: lib/cloud.ts, F-MOD-7; test: none)
- [ ] **OpenAI, Claude, Groq, OpenRouter and Gemini.** Each with a key and its model list fetched (source: ModelSettingsModal.tsx, `get_openai_models` and the four others; test: cloud.ui.ts)
- [ ] **Keys are write-only.** Saved in the Keychain or Credential Manager, never shown again; Remove a saved key (source: secrets.rs, `api_has_api_key`, `api_remove_api_key`, F-MOD-6; test: write-only.test.ts)
- [ ] **Cost guide.** Under the picker, the cost of an hour-long meeting per cloud provider, the cheapest model, the date and Gemini's free-tier note (source: lib/cloudPrices.ts, F-MOD-9; test: cloud.ui.ts, cloud-prices.test.ts)
- [ ] **Model guide.** "Which model suits this computer" with a speed test (source: ModelGuide.tsx, `api_model_guide`, `api_model_speed_test`, PL4; test: model-guide.test.ts, look.ui.ts)
- [ ] **One provider choice serves everything.** Summaries, automatic names, Ask, the transcript check and topics all use the chosen model (source: AE3; test: none)

## Ask

- [ ] **Ask box.** Collapsed by default, on saved meetings and while recording (source: AskBox.tsx, F-QA-1; test: ask.ui.ts)
- [ ] **Answers cite times.** A cited time jumps to its line; links the model wrote itself do nothing; hostile answers render inert (source: lib/ask.ts, F-QA-4, F-QA-7; test: ask.ui.ts, ask.test.ts)
- [ ] **Reads notes too.** An answer from notes says "your notes" (source: F-NOTE-5; test: none)
- [ ] **Streams and can be cancelled.** (source: `ask-stream`, `api_cancel_ask`, PD2; test: none)
- [x] **Add to note.** Appends a labelled AI answer to My notes (source: AskBox.tsx, F-QA-6; test: ask.ui.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-recording.spec.ts, notes tests; still to be done by hand on Windows)*
- [ ] **No model, no guess.** With no model, the box asks for a download in Settings; a cloud provider is named (source: F-QA-2, F-QA-8; test: ask.ui.ts)

## Copy, export and handing to another AI

- [x] **Copy transcript with options.** Timestamps, speaker names, title and date heading, join into paragraphs; an example line; remembered; keyboard reachable (source: CopyOptionsMenu.tsx, lib/copyOptions.ts, F-COPY-1; test: copy-options.ui.ts, copy-options.test.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-copy.spec.ts, copying.test.ts; still to be done by hand on Windows)*
- [x] **Copy notes + transcript for another AI.** A summary prompt, notes and transcript, with the word count (source: CopyForAIButton.tsx, lib/copyForAI.ts, PP4; test: layout.ui.ts, copy-for-ai.test.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-copy.spec.ts, copying.test.ts; still to be done by hand on Windows)*
- [x] **Copy everything for AI** from a folder's or a meeting's menu, oldest first, with the reference-only line and the word count (source: RowMenu.tsx, lib/bundle.ts, PAA3, PAA4; test: sidebar.ui.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-copy.spec.ts, copying.test.ts; still to be done by hand on Windows)*
- [x] **Export as one file / each meeting as a file.** Through the system's save dialog; separate files go in a new folder; inside the vault folder is refused (source: RowMenu.tsx, `api_bundle_save_file`, `api_bundle_save_each`, PAA5; test: sidebar.ui.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-copy.spec.ts, handoff tests (the vault-folder refusal reads vault_settings); still to be done by hand on Windows)*

## Meeting list and search (sidebar)

- [ ] **Navigation.** Home, People, Settings; collapse to an icon bar ("Hide meeting list" / "Show meeting list") (source: Sidebar/index.tsx; test: sidebar.ui.ts)
- [ ] **Rows.** Each meeting shows its topic, a short date (time today, "Dec 16" this year, "12.16.25" before), its own leaf in its folder's colour; default names read "New meeting" (source: lib/meetingLabel.ts, lib/leaf.ts, PAA1, PY1, PY2; test: sidebar.ui.ts, drawn.ui.ts, meetingLabel.test.ts, leaf.test.ts)
- [ ] **New meeting** from the sidebar (source: NewMeetingButton.tsx, F-NM-1; test: notes-first.ui.ts)
- [x] **Import audio.** Button in the sidebar, or drop an audio file on the window; MP4, WAV, MP3, FLAC, OGG, MKV, WebM, WMA; title, language and model; progress and Cancel (source: ImportAudioDialog.tsx, ImportDropOverlay.tsx, layout.tsx drag events; test: none) *(AE5b, 2026-12-20: built in the new app; ae5b-import.spec.ts, import tests; on Home, not the sidebar; still to be done by hand on Windows)*
- [ ] **Search meeting content.** Matches in titles and transcripts, with the matching snippet; folders with hits open while searching (source: Sidebar/index.tsx `api_search_transcripts`; test: none)
- [ ] **Row menu.** By right click or "More actions", from the keyboard, without opening the meeting: copy for AI, export, rename, delete (source: RowMenu.tsx, PAA3; test: sidebar.ui.ts)
- [ ] **Rename a meeting** in a dialog, with "Suggest a name" from the model (source: Sidebar/index.tsx `api_save_meeting_title`, `api_suggest_meeting_name`, PL1; test: none)
- [ ] **Delete a meeting** with confirmation; files, notes, summary and audio removed; a locked file leaves it "being deleted" and is retried; refused for another device's meeting (source: Sidebar/index.tsx, F-RET-12; test: screens.ui.ts)
- [ ] **Resize the sidebar.** Drag from about 190 to 480 px, double-click to reset, remembered, arrow keys work, a plain click changes nothing (source: lib/sidebarWidth.ts, PS2; test: sidebar.ui.ts, sidebar-width.test.ts)
- [ ] **Version at the sidebar foot**, and About from the logo (source: Sidebar/index.tsx, Logo.tsx, Info.tsx; test: screens.ui.ts)
- [ ] **Renames from elsewhere show at once.** Automatic names and synced renames update the list (source: `meeting-renamed`, `vault-synced`; test: none)

## Folders and drag and drop

- [ ] **New folder, rename, delete.** Deleting a folder leaves its meetings unfiled (source: FolderNameDialog.tsx, `api_create_folder`, `api_rename_folder`, `api_delete_folder`; test: none)
- [ ] **Folders as paper leaves** in their own colour (source: HomePaper.tsx folder leaf, PAD7, PY2; test: drawn.ui.ts)
- [ ] **Drag a meeting onto a folder.** The folder lights up and never opens by itself; open or closed stays as it was; dropping on its own folder does nothing (source: Sidebar/index.tsx, PS1, PAA2; test: sidebar.ui.ts)
- [ ] **Drop on the "Meeting notes" heading** to take a meeting out of its folder (source: PS1; test: sidebar.ui.ts)
- [ ] **Escape cancels a drag**, and finishing a drag does not open the meeting (source: PS1; test: sidebar.ui.ts)
- [ ] **Move to folder menu.** Pick a folder or "No folder" without dragging; the list stays put under the pointer (source: MoveToFolderMenu.tsx; test: sidebar.ui.ts)
- [ ] **New meeting in a folder.** The folder's "+" (always visible, quiet) makes a meeting filed there and opens it; if filing fails it is still made and the person told; keyboard reachable (source: Sidebar/index.tsx, F-NM-8, PW7; test: sidebar.ui.ts)
- [ ] **Folder menu.** Copy everything for AI, export as one file, export each meeting, Show in Finder or Explorer (while Markdown export is on), rename, delete (source: RowMenu.tsx, PAA3; test: sidebar.ui.ts)
- [ ] **Moving or renaming works on any device's meeting.** (source: plan Phase F rule, `_filing`; test: recorded-on.ui.ts)

## People

- [ ] **People list.** Search by name; sort by name, most recent or most meetings; group by the folder you mostly meet in (source: PeopleView.tsx, lib/peopleList.ts, PY6; test: drawn.ui.ts, peopleList.test.ts, screens.ui.ts)
- [ ] **A person's page.** Their meetings, rename, notes ("Role, organization..."), remove (source: PeopleView.tsx; test: screens.ui.ts)
- [ ] **Search what they said** across all meetings (source: PeopleView.tsx `api_get_person_lines`, `api_search_meetings_by_person`; test: none)
- [x] **Merge people.** (source: PeopleView.tsx `api_merge_people`; test: none) *(AE5b, 2026-12-20: built in the new app; ae5b-people.spec.ts, speakers tests; still to be done by hand on Windows)*
- [x] **Voice memory and Forget voice.** (source: PeopleView.tsx `api_forget_person_voice`; test: none) *(AE5b, 2026-12-20: built in the new app; ae5b-people.spec.ts, speakers tests; still to be done by hand on Windows)*
- [x] **This is me.** Mark at most one person as yourself (source: `api_set_me`, F-MAP-3; test: people-map.ui.ts) *(AE5b, 2026-12-20: built in the new app; ae5b-people.spec.ts, speakers tests; still to be done by hand on Windows)*
- [ ] **Meets most with, Committed to, Mentioned in, Talks about** on the person page, each linking on (source: PersonLinksSections.tsx, F-MAP-2, F-MAP-5; test: people-map.ui.ts)
- [ ] **The map.** Who meets with whom: size by meetings, thicker lines for more together, dashed for mentions, coloured by folder; filters for dates, folder, minimum meetings, Hide me; a line lists its meetings; at most 40 people, saying who is left; reaching a person lights their links (source: PeopleMapView.tsx, F-MAP-3, PY7; test: people-map.ui.ts, drawn.ui.ts)
- [ ] **Table view of the map** and full keyboard use of the map (source: PeopleMapView.tsx, F-MAP-4; test: people-map.ui.ts, keyboard.ui.ts)
- [ ] **Topics.** "Find topics" per meeting with Stop, "Look again", rename (merging into an existing topic), remove; renamed topics are kept (source: TopicsPanel.tsx, F-MAP-5; test: people-map.ui.ts)

## Audio retention

- [ ] **Retention setting.** Off, 24 hours, 7 days, 14 days, 30 days, Keep, each explained; what deletion cannot do is stated; Off against transcript only explained in one sentence (source: RetentionSettings.tsx, F-RET-1, F-RET-10, F-TO-5; test: retention.ui.ts, transcript-only.ui.ts)
- [ ] **Apply to existing recordings.** Shows how many and how much space, asks first (source: RetentionSettings.tsx, F-RET-8; test: retention.ui.ts)
- [ ] **The sweep.** At launch, hourly and on window focus; deletes only verified audio files inside known folders; a locked file is retried (source: retention/, F-RET-4 to 7; test: none)
- [ ] **Many at once wait for a yes.** More than 20 recordings or a quarter of all due at once asks first, listing them (source: RetentionPrompts.tsx, F-RET-13; test: retention.ui.ts, retention-confirm.ui.ts)
- [ ] **Clock went back.** Deletion pauses with a notice and a Resume (source: RetentionPrompts.tsx `retention-clock-paused`; test: none)
- [ ] **Storage lists.** Unmanaged recording folders, recordings kept by the safety rules, past their deadline but kept (source: RetentionSettings.tsx, F-RET-2; test: retention.ui.ts)
- [ ] **Daily audio check on Windows.** `--retention-sweep` as a scheduled task while retention is not Keep, shown in the setting (source: retention/scheduled.rs, PK3, F-RET-11; test: none)
- [ ] **Off waits for the save.** With Off, audio goes only after the transcript (and detection, if on) is safely saved (source: `api_finalize_recording`, F-RET-3; test: none)

## Privacy, consent and cloud

- [ ] **Allow sending data to cloud services.** Off by default; turning on asks once and names what is sent; turning off needs no confirmation; cloud providers are not selectable while off (source: PrivacySettings.tsx, lib/cloud.ts, F-MOD-5; test: cloud.ui.ts)
- [ ] **Upgrade notice.** An install that already used a cloud provider is told once, with one click to turn it off (source: CloudNotice.tsx; test: cloud.ui.ts)
- [ ] **Recording reminder setting.** "Never show again" can be turned back on under Privacy (source: PrivacySettings.tsx, F-CON-3; test: consent.ui.ts)
- [ ] **Consent guidance page.** Plain guidance, copy-ready spoken and invitation lines, "State by state" link through the allowlist (source: app/consent/page.tsx, F-CON-4; test: consent.ui.ts)
- [ ] **First-run notice.** Shown once, readable again under Privacy (source: FirstRunNotice.tsx, F-CON-6; test: consent.ui.ts)
- [ ] **Transcript only saves no audio** at any point, and features that need audio say why they are off (source: F-TO-2, F-TO-3; test: transcript-only.ui.ts)
- [ ] **Nothing leaves without a choice.** With sync and cloud off, the only traffic is a model download the person starts (source: NF-1; test: lint network.test.ts)
- [ ] **No private text in logs.** (source: NF-6; test: lint logs.test.ts)

## Sync with the iPhone, iPad and other computers (vault)

- [x] **Sync your devices.** Choose a library folder (iCloud Drive offered), with the iCloud disclosure before anything is written (source: VaultSettings.tsx, F-SYNC-1, F-SYNC-2; test: vault.ui.ts) New app, 2026-12-20: connections.spec.ts, vault tests in `desktop/src-tauri/src/vault/tests.rs`.
- [x] **Join a library already there.** Found in iCloud Drive, says how many meetings are added and folders combined before anything changes (source: VaultSettings.tsx, lib/joinLibrary.ts, F-SYNC-11; test: vault.ui.ts) New app, 2026-12-20: connections.spec.ts, vault tests.
- [x] **Every device's meetings, folders and people show here**, read from the vault in the `sync-format.md` format version 1 (source: vault/import.rs, F-SYNC-5; test: none) New app, 2026-12-20: vault tests against the iOS fixtures and the earlier app's vault.
- [x] **Writes only its own meetings**, plus shared folders, filing and device names, in the same format; never audio, voiceprints, keys, models or settings (source: vault/export.rs, F-SYNC-10, sync-format.md sections 9a, 9b, 14; test: none) New app, 2026-12-20: vault tests (byte for byte with the earlier app).
- [ ] **When it runs.** Launch, window focus, every 5 minutes and after a change; never during a recording (source: vault/mod.rs, plan F4; test: none) Built in AE5c (launch, focus, every 5 minutes, 5 s after a change, never while recording); to check by hand.
- [x] **Status line.** Says how sync is doing and what was left alone (source: VaultSettings.tsx; test: vault.ui.ts) New app, 2026-12-20: connections.spec.ts.
- [x] **Change folder** says other devices stop following (source: VaultSettings.tsx; test: vault.ui.ts) New app, 2026-12-20: connections.spec.ts.
- [x] **Turn sync off** keeps the files; **Remove this computer** removes the app's files after a confirmation (source: VaultSettings.tsx, F-SYNC-9; test: vault.ui.ts) New app, 2026-12-20: connections.spec.ts, vault tests.
- [x] **Vault content is untrusted** and checked before it reaches the window (source: F-SYNC-7, sync-format.md section 14; test: none) New app, 2026-12-20: vault tests (invalid files skipped, sizes capped, no links followed).
- [ ] **Edits to another device's meeting are refused** by the database itself (source: plan Phase F, triggers; test: none)
- [x] **Deletion only by tombstone.** Missing files never delete a meeting (source: sync-format.md section 12; test: none) New app, 2026-12-20: vault tests.

## Markdown export (Obsidian)

- [x] **Turn on with a folder.** Nothing written until a folder is chosen and confirmed (source: MarkdownExportSettings.tsx, F-MD-1; test: markdown-export.ui.ts) New app, 2026-12-20: connections.spec.ts.
- [x] **One readable file per meeting.** Named by date and title, notes then summary then transcript, Obsidian properties, folders as subfolders (source: markdown_export/, F-MD-2 to 4; test: none) New app, 2026-12-20: markdown tests (byte for byte with the earlier app).
- [ ] **When it exports.** After save, after a summary, 5 s after notes stop changing; "Export all now" (source: F-MD-5; test: none) Built in AE5c, running after each sync run rather than its own 5 s timer (plan.md, AE5c); to check by hand.
- [x] **Never overwrite outside edits.** Files changed in another app are listed with "Replace" after a second click (source: F-MD-6; test: markdown-export.ui.ts) New app, 2026-12-20: connections.spec.ts, markdown tests.
- [x] **Safe paths and content.** Cleaned names, no links followed, atomic writes, remote content as plain text (source: F-MD-7, F-MD-8; test: none) New app, 2026-12-20: markdown tests.

## Claude connector

- [x] **`--mcp` connector.** The app started with `--mcp` answers four read-only tools (folders, recent meetings, search, one meeting in full as Markdown), with the app open or closed, nothing written, no meeting being deleted listed (source: src-tauri/src/mcp/, F-MCP-1, F-MCP-3; test: none in bun or Playwright, Rust tests in mcp/) New app, 2026-12-20: connector tests and `desktop/src-tauri/tests/connector.rs` (the built program on the sample library).
- [x] **Connect to Claude in Settings.** "Add to Claude Desktop" adds one entry and keeps all others; Remove takes only ours; all Windows Claude settings folders kept in step; partial state offers both; an unreadable file is left alone and named; a missing Claude Desktop is mentioned (source: ClaudeConnectorSettings.tsx, mcp/claude_desktop.rs, F-MCP-2; test: claude-connector.ui.ts) New app, 2026-12-20: connections.spec.ts, `connector/claude_desktop.rs` tests.
- [x] **Command for other assistants** shown to copy (source: ClaudeConnectorSettings.tsx; test: claude-connector.ui.ts) New app, 2026-12-20: connections.spec.ts.
- [x] **Entry repaired at start-up** when the copy it names is gone (source: `mcp::commands::repair_connection` in lib.rs; test: none) New app, 2026-12-20: `connector/claude_desktop.rs` tests.
- [ ] **The connector keeps working across the switch.** The entry the old app wrote still starts the new app (same program name and switch), or the new app rewrites it on first launch (source: AE6; test: none)

## Settings, General

- [ ] **Settings tabs.** General, Recordings, Models, Sync, Privacy, Beta, on the pale torn strip with a Back button; a tab can be opened by link (source: settings/page.tsx, PAD7; test: screens.ui.ts, keyboard.ui.ts)
- [ ] **Data storage locations.** Open the database, recordings and models folders (source: PreferenceSettings.tsx, `open_database_folder`, `open_recordings_folder`, `open_models_folder`; test: none)
- [ ] **Notifications switch.** A system notification when a recording starts and ends (source: PreferenceSettings.tsx, notifications/; test: none)
- [x] **Appearance.** System, Light or Dark, applied before the first paint (source: ThemeSettings.tsx, F-UI-2; test: theme.test.ts) New app, 2026-12-20: look.test.ts, connections.spec.ts.
- [ ] **Meeting names.** "Name meetings automatically" from the transcript; a name format from `{date}`, `{time}`, `{topic}`, `{folder}`, `{short date}` with a live preview; a typed name is never replaced (source: NamingSettings.tsx, PL1, PL2, PAA1; test: naming.test.ts)
- [ ] **Beta: Import audio and retranscribe** switch, on by default, which shows or hides Import and Enhance (source: BetaSettings.tsx, types/betaFeatures.ts; test: none)
- [ ] **More about this.** Longer explanations folded away under each setting (source: MoreAbout.tsx, PN5; test: none)

## Onboarding and permissions

- [x] **First launch.** Welcome, Setup overview, Permissions (microphone, system audio, with links to System Settings), downloads of Parakeet and a summary model with progress, retry and "continue while this finishes" (source: onboarding/, OnboardingContext.tsx; test: screens.ui.ts, onboarding-summary-model.test.mjs) *(AE5b, 2026-12-20: built in the new app; ae5b-welcome.spec.ts, onboarding tests; the summary model is chosen later, in Settings; still to be done by hand on Windows)*
- [ ] **Record shortcut before setup** is refused with "Please complete setup first" (source: layout.tsx `request-recording-toggle`; test: none)
- [x] **Existing users skip onboarding.** The switch keeps onboarding state, models, settings and recordings folder (source: AE intro, same identifier; test: none) *(AE5b, 2026-12-20: built in the new app; ae5b-welcome.spec.ts, onboarding tests; still to be done by hand on Windows)*

## Updates and About

- [ ] **About.** Name, version, what runs locally, licence (AGPL 3) and third-party notices including the upstream MIT notice (source: About.tsx, F-ID-5, F-ID-6; test: screens.ui.ts, lint licence.test.ts)
- [ ] **Check for updates.** Nothing is asked until the button is pressed; the automatic daily check is off by default and remembered (source: UpdateSection.tsx, lib/updater.ts, F-UP-1; test: updater.ui.ts, updater.test.ts) AE5c shows a newer version's notes in About.
- [ ] **Install and restart.** Shows the notes; Not now does nothing; refused during a recording, and a recording that starts mid-download stops the install until it ends (source: AutoUpdateCheck.tsx, `update_install_blocked`; test: updater.ui.ts, updater-install.test.ts)
- [ ] **Signed updates from the same channel.** The new app takes over the old app's update channel and key so installed copies update to it (source: F-UP-1, AE intro; test: latest-json.test.ts)

## Tray, window and background

- [ ] **Tray icon menu.** Start Recording, Pause, Resume, Stop with in-between states, "Downloading transcription model...", Open Main Window, Settings, Quit (source: tray.rs; test: none) Built in AE5c without the model download state; to check by hand on the Mac and Windows.
- [ ] **Closing the window hides it to the tray**; recording goes on (source: lib.rs `CloseRequested`; test: none) Built in AE5c; to check by hand.
- [ ] **One copy at a time.** Opening the app again focuses the open window (source: lib.rs single-instance plugin; test: none) Built in AE5c; to check by hand.
- [ ] **Clear start-up errors.** A database that cannot be opened shows a dialog and changes nothing (source: startup_dialog.rs; test: none) Built in AE5c for the data folder checks; a library that cannot be opened is said in the window. To check by hand.

## Look, keyboard and accessibility

- [ ] **Paper look in light and dark.** Tokens only, contrast AA, no raw colours (source: F-UI-1 to 3, PAD7; test: look.ui.ts, screens.ui.ts, lint colors.test.ts, contrast.test.ts)
- [ ] **Every page usable from the keyboard**, with visible focus and no page errors (source: F-UI-8, NF-2; test: keyboard.ui.ts, screens.ui.ts)
- [ ] **Reduced motion respected** everywhere (source: F-UI-8; test: drawn.ui.ts) AE5c adds a Less motion setting on top of the system's; drawn.ui.ts not carried over yet.
- [ ] **Empty pages show a still paper scrap.** (source: HomePaper.tsx PaperScrap, PAD7; test: none)

## Data safety and identity

- [ ] **Same identifier, database and recordings.** The new app opens the old app's database and recording folders as they are, applied migrations untouched (source: AE intro; test: none)
- [ ] **Backup before a newer migration set**, keeping the last three (source: F-HK-9; test: none)
- [ ] **Brand from one file.** Name and identifiers from `brand/brand.json` (source: F-ID-1 to 3; test: brand-apply.test.ts, lint brand-*.test.ts)
- [ ] **Log file** with the version on its first line and no private text (source: log_file.rs, NF-6; test: lint logs.test.ts)
- [ ] **No em dashes, no personal data, versions in step.** (source: CLAUDE.md; test: lint dashes.test.ts, privacy.test.ts, versions.test.ts, secrets.test.ts)

## Not carried over (unused in the old app)

These exist in `frontend/` but nothing a person can reach uses them. The owner can veto any line.

- **Console window toggle** (show, hide, toggle the debug console). Evidence: `ConsoleToggle.tsx` is imported nowhere; the only callers of `show_console`, `hide_console`, `toggle_console` are in it.
- **Bluetooth playback warning.** Evidence: `BluetoothPlaybackWarning.tsx` is imported nowhere; it is the only caller of `get_active_audio_output`.
- **Audio playback of a meeting.** Evidence: `hooks/useAudioPlayer.ts` (the only caller of `read_audio_file`) is imported nowhere; spec section 15 notes the app has no playback.
- **The `/notes/[id]` page.** Evidence: it shows hard-coded sample notes; the sidebar links there only for ids without a dash, and every meeting id is `meeting-<uuid>` (`Sidebar/index.tsx` line 784, `database/repositories/meeting.rs`).
- **The old settings tab dialog** ("Ai Summary", "Preferences", "Transcript", "About" tabs). Evidence: `CustomDialog.tsx` is imported nowhere and `SettingTabs` is imported by the sidebar but never rendered.
- **The legacy "Model Settings" and "Audio Device Settings" pop-ups** in `app/_components/SettingsModal.tsx`. Evidence: no `showModal('modelSettings')` or `showModal('deviceSettings')` exists; the same settings live in Settings.
- **Unreachable modules:** `MainNav`, `ChunkProgressDisplay`, `ModelDownloadProgress`, the `molecules/form-components`, `hooks/useNavigation.ts`, `hooks/useProcessingProgress.ts`, `hooks/meeting-details/useModelConfiguration.ts`, `lib/builtin-ai.ts`, `config/api.ts`, `constants/modelDefaults.ts`, `BlockNoteEditor/BasicBlockNoteTest.tsx`. Evidence: not reachable by import from any page or layout.
- **46 registered commands the window never calls**, among them the parallel Whisper processor (`initialize_parallel_processor` and nine more), system audio monitoring (`start_system_audio_monitoring` and five more), notification test, consent and do-not-disturb commands (`show_test_notification`, `set_manual_dnd` and nine more), `start_recording_with_devices`, `reset_onboarding_status_cmd`, `api_create_person`, `api_get_template_details`, `api_validate_template`, `api_save_auto_generate_setting`, `api_key_store_status`, `get_ollama_model_context`, `is_recording_paused`. Evidence: no string with their name in `frontend/src`. The features they would serve are either listed above under another command or not visible.

## Promised but never built in the old app (not part of this gate)

Listed so nobody mistakes them for parity items. Each needs its own plan gate.

- **Find and replace bar** on a transcript (PW2): only "Accept all of this kind" in Check transcript replaces everywhere today.
- **New meeting split button** with a folder list (PW3).
- **Sub-folders** (PW4, W6): the `folders` table has no parent.
- **Audio in the vault** (F-SYNC-3, PE4): Settings says "Audio is never put in this folder."
- **Clean up audio** with DPDFNet (Phase V).
- **Ask across meetings** (PG5).

## Tests to carry over

Playwright (`frontend/tests/ui`): ask, claude-connector, cloud, consent, continue, copy-options, drawn, keyboard, layout, look, markdown-export, models, note-images, notes-first-review, notes-first, own-summary-and-split, paragraphs, people-map, recorded-on, recording-paper, retention-confirm, retention, screens, sidebar, speaker-detection, thoughts, transcript-check, transcript-only, updater, vault. Each is named above against the items it checks; `mock-tauri.js` must answer the new app's commands.

Bun (`frontend/tests`): `lib/*` and `hooks/*` and `keys/write-only.test.ts` as named above; `lint/*`, `brand/*` and `claude/protect-tests.test.ts` are repository checks that move to cover `desktop/`.

## Owner's decisions (2026-12-19)

* The "not carried over" list above is accepted as it stands.
* The new app also gets what was promised but never built on the desktop: find and replace (PW2), sub-folders (PW4), the split New meeting button (PW3), Clean up audio (Phase V), and audio saved in the synced folder. These come after the switch items, in AE5, and do not hold up the switch.
* "Transcribe again" on the desktop makes a new meeting beside the original, as on the iPhone, so nothing already edited is overwritten.
* The confidence-dots switch moves into Settings.
