# Spec: Quire for iPhone (draft 1)

Status: accepted by the owner on 2026-11-02, with `plan-ios.md`. Derived from `intent.md`, which is iPhone-first. The desktop spec (`spec.md`) does not cover the phone; `sync-format.md` is the contract between the two apps. Versions and library facts marked "check live" are verified during the build, not assumed.

## 0. Scope

In: a native iPhone app in Swift, distributed to the owner's own phone first (TestFlight later), with the same privacy behaviour as the desktop: on-device transcription, retention, transcript-only, the consent reminder, summaries and Ask on the device, cloud off until switched on, and the shared vault in iCloud Drive.

Out (v1, from intent.md): Android, phone call audio (iOS does not allow it), a server the owner runs, calendar and CRM integrations, App Store release, iPad and Mac layouts.

## 1. Requirements

### 1.1 Recording and transcription (F-IOS-REC)
1. **F-IOS-REC-1 (M)** Record from the microphone with a live transcript. Recording continues with the screen locked (the background audio mode).
2. **F-IOS-REC-2 (M)** Transcription runs on the device with Parakeet v3 through FluidAudio (check live: version, licence, iOS minimum). Nothing is sent anywhere.
3. **F-IOS-REC-3 (S)** Speaker separation on the device (FluidAudio diarization), shown as Speaker 1, Speaker 2; names come from the vault's people.
4. **F-IOS-REC-4 (S)** Import an audio file (a speakerphone or voice memo recording), since phone calls cannot be captured.
5. **F-IOS-REC-5 (M)** A crash or a killed app never loses more than the last few seconds: the transcript is saved as it is made.

### 1.2 Privacy (F-IOS-PRIV), same rules as the desktop
1. **F-IOS-PRIV-1 (M)** Audio retention per recording: Off, 24 hours, 7, 14, 30 days, Keep (the desktop's F-RET values and meaning). The sweep runs at launch, on return to the foreground and in a background task; iOS gives no timer guarantee and the settings text says so.
2. **F-IOS-PRIV-2 (M)** Transcript only: no audio file is ever written.
3. **F-IOS-PRIV-3 (M)** The consent reminder when a recording starts, dismissible, with "Never show this again" and the same plain-language guidance and wording rules as the desktop (spec 3.5).
4. **F-IOS-PRIV-4 (M)** Cloud off by default: no network request except a model download the person starts. A cloud summary provider, when added, sits behind the same "Allow sending data to cloud services" switch.
5. **F-IOS-PRIV-5 (M)** API keys, if any, live in the iOS Keychain, never in files or the vault. On this device only, unless Sync with iCloud is on (F-IOS-VAULT-6): then in iCloud Keychain, and removing one asks first, because it goes from every device.

### 1.3 Summaries and Ask (F-IOS-AI)
1. **F-IOS-AI-1 (M)** A summary after the meeting, made on the device.
2. **F-IOS-AI-2 (M)** Ask a question during or after a meeting and get an answer from the transcript so far, citing times.
3. **F-IOS-AI-3 (M)** The model choice follows plan decision PI4.
5. **F-IOS-REC-6 (S)** Live transcription with Soniox (the owner's request of 2026-12-16, which replaces PW6b). Off by default. The sound is sent only when the cloud switch is on, Soniox is chosen under Transcription, the person has agreed to a question that names Soniox and says audio is sent, and a key is in the Keychain. The recording screen says the audio is being sent, shows words as they are heard, and keeps Soniox's speaker numbers (left out of a continued meeting). If the connection stops, or the switch is turned off, the device's own model transcribes the rest. Imports stay on the device.
6. **F-IOS-REC-7 (S)** (2026-12-16, matching the desktop's PL5 and PW2) On the device that recorded a meeting, its transcript can be corrected: a line by hand, or Find and replace (Match case off, Whole word on, a live count, an empty replacement removes the words, Undo replace). Nothing is written until Save. A correction writes a new transcript file, then the note that points to it, reads both back and only then removes the old file; a note changed elsewhere is left alone. Each corrected line is marked Edited and its first text is kept on that device only, so it can be put back. A line is never emptied. Check for misheard words asks the model in use for likely mistakes (the desktop's instructions and checks) and lists them with Accept, Skip and Accept all of the same change; it names the company when the transcript is sent, sends only names that belong to this meeting, and changes nothing by itself.
4. **F-IOS-AI-4 (S)** Summaries and Ask can use a cloud model (Gemini, OpenAI, Claude, Groq or OpenRouter, the last asked to use only companies that keep nothing) instead, behind the cloud switch (F-IOS-PRIV-4), with the key in the Keychain (F-IOS-PRIV-5) and a cost for an hour-long meeting shown for each model (plan IQ).

### 1.4 The vault (F-IOS-VAULT)
1. **F-IOS-VAULT-1 (M)** The person picks the vault folder in iCloud Drive (the one the desktop writes); the app keeps access with a security-scoped bookmark. Nothing is written until they confirm, with the same iCloud disclosure as the desktop (F-SYNC-2).
2. **F-IOS-VAULT-2 (M)** Read the vault exactly as `sync-format.md` says: the strict grammar, untrusted input (section 14), the shared fixtures in `docs/vault-fixtures` all pass, unknown keys preserved.
3. **F-IOS-VAULT-3 (M)** Meetings recorded on the phone are written to the vault in the same format, with the phone's own device ID.
4. **F-IOS-VAULT-4 (M)** Editing a meeting that came from the desktop, and two-way conflict handling, wait for desktop Phase F (the device checks in `sync-format.md` section 15). Until then desktop meetings are read-only on the phone, and the phone only adds its own.
5. **F-IOS-VAULT-5 (M)** Audio never enters the vault in v1 (audio sync stays off).
6. **F-IOS-VAULT-6 (S)** Sync with iCloud (the owner's request of 2026-12-25): one switch under Library, off by default, with no Chatterleaf account. Turning it on says first what goes to iCloud and what Apple can read. The library is then the app's own folder in iCloud Drive, shown to people as Chatterleaf, and API keys are in iCloud Keychain (F-IOS-PRIV-5). A second device joins the library that is there and never starts another. A folder chosen before can go on holding the meetings, or be copied into iCloud; it is only read. A key that arrives turns nothing on: each device still asks before it sends anything (F-IOS-PRIV-4). Turning it off leaves iCloud as it is and keeps the keys on this device too.

### 1.5 Look and feel (F-IOS-UI)
1. **F-IOS-UI-1 (M)** The desktop's paper look: cream and terracotta with the sage "on this device" accent, light and dark, the same tokens and contrast rules (desktop spec 3.2, WCAG 2.2 AA), Dynamic Type and VoiceOver labels on every control.
2. **F-IOS-UI-2 (M)** Screens: Meetings (folders), Record, Meeting (transcript, summary, notes, Ask), People, Settings (models, retention, privacy, vault).

### 1.6 Non-functional
1. **NF-IOS-1** Battery and heat: a 60-minute live transcription with the screen off uses no more than 25 percent battery on a current iPhone, and the phone never reaches thermal "serious" (the starting thresholds in `spec.md` section 8, measured in the plan).
2. **NF-IOS-2** No personal data in the repository: no real meetings, names, device IDs, Apple team IDs or provisioning profiles; the signing team lives in an untracked local file.

## 2. Acceptance criteria

| ID | Criterion | How | Pass |
|---|---|---|---|
| AC-IOS-1 | Vault conformance | Unit tests over `docs/vault-fixtures` | Every canonical file reads and writes back byte for byte; every grammar fixture is rejected; folder names match `names.json` |
| AC-IOS-2 | Desktop vault | UI test with a generated vault | Meetings, folders, people, transcripts and summaries from the desktop show correctly, read-only |
| AC-IOS-3 | Offline | Network test with cloud off | No request during recording, transcription, summary or Ask |
| AC-IOS-4 | Lock screen | Device test | A 10-minute recording with the screen locked keeps transcribing |
| AC-IOS-4b | Lock Screen card | UI test on the Lock Screen; device test for the microphone | While recording, a card shows the state and time and can pause and resume; it carries nothing about the meeting; it stops claiming to record within 2 minutes of the app ending |
| AC-IOS-5 | Retention | Unit tests with an injected clock | The desktop's AC-RET rules hold (deadlines, mass-expiry guard, clock going back) |
| AC-IOS-6 | Transcript only | Test | No audio file exists at any point |
| AC-IOS-7 | Consent | UI test | The reminder shows at start, never claims compliance, "Never show this again" sticks |
| AC-IOS-8 | Phone meetings in the vault | Test | A phone recording becomes a note and sidecar the desktop's reader accepts |
| AC-IOS-9 | Battery | Device measurement | NF-IOS-1 thresholds met, or the plan records the gap |
| AC-IOS-10 | Accessibility | UI review and contrast check | Every control has a label; text pairs pass AA in both themes |
| AC-IOS-12 | Sync with iCloud | Unit and UI tests with a folder in place of iCloud; two devices for the real thing | Off until agreed to; a second device joins; a chosen folder is copied and left as it was, and a deleted meeting does not come back; no iCloud changes nothing and says what to do; keys sync, stay here when it is turned off, and turn no service on |
| AC-IOS-11 | Cloud summaries | Unit and UI tests with a stand-in provider | With the switch off nothing is sent and Apple's model is used; with it on, requests go only to the chosen provider with its key, errors read in plain words, and each model shows its cost |
