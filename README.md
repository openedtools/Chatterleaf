<div align="center">

<img src="brand/source/mark.svg" width="96" alt="" />

# Chatterleaf

Meeting notes that stay on your computer.

**[Download for Mac (Apple silicon)](https://github.com/openedtools/Quire/releases/latest/download/Chatterleaf-mac-arm64.dmg)** · **[Download for Windows (64-bit)](https://github.com/openedtools/Quire/releases/latest/download/Chatterleaf-windows-x64-setup.exe)** · [All releases](https://github.com/openedtools/Quire/releases)

</div>

Chatterleaf is a private, local-first meeting recorder for the desktop, with an iPhone companion app. It records your microphone and your computer's audio, transcribes on your own computer, and keeps your notes, summaries and transcripts in a database on that computer. Nothing leaves it unless you switch on a cloud service or choose a synced folder. The cloud switch is off on a fresh install.

## What it does

**Recording and transcription**

* **Transcribes locally** with Parakeet or Whisper models that you download once, with words showing live as they are spoken.
* **Optional live cloud transcription with Soniox**: add your own Soniox key under Transcription and the speech in your recordings streams to Soniox during the meeting, with its speaker labels. It is labelled "Sends audio to Soniox", is unavailable while the cloud switch is off, and carries on with the local model if the connection drops. Local Parakeet stays the default.
* **Record my thoughts**: a second way to start that saves a short thought as a normal meeting, then offers to turn it into one clear prompt.
* **Continue recording** onto a meeting you already stopped; a divider marks the join and the summary can be made again.
* **Speakers and people**: detect who spoke, name them once, and find every meeting a person was in. A people map shows who meets with whom, what each person committed to, and topics shared across meetings, found only when you ask.

**Notes, summaries and questions**

* **My notes**: free-form notes you type before, during and after a meeting, with pictures (add, paste or drop an image). Summaries build on them.
* **Summaries and Ask**: summarise a meeting or ask questions about it, and answers cite the times they came from. Use the built-in local model, Ollama, LM Studio or another server you run, or switch on the cloud and bring your own key for **OpenAI, Claude, Gemini, Groq or OpenRouter**. A cost guide shows the rough price of one hour-long meeting for each provider and model, with the date the prices were checked.
* **Which model suits this computer**: a guide that reads your memory and graphics and has a Test speed button. On Windows, summaries can use a graphics card through Vulkan and fall back to the processor; that part has not been tested on a real PC yet.
* **Automatic names** for meetings, with a pattern you set, and **Check transcript**, a list of likely mistakes you accept or skip.
* **Copy notes + transcript** in one click, to give to another AI, with options for timestamps, speaker names and paragraphs.

**Organising and keeping**

* **Folders** to organise meetings: drag meetings in, resize the sidebar, and pick a folder when you start a **New meeting** to take notes before you record.
* **Markdown export**: every meeting as a readable `.md` file in a folder you choose, for Obsidian or another notes app. Files you edit there are never overwritten.
* **Your audio, your rules**: keep recordings, delete them after a number of days, or keep the transcript only. A consent reminder shows before you record.
* **Sync your devices**: the same meetings and folders on your Mac, PC, iPhone and iPad through a folder you choose, such as iCloud Drive, with no account and no server. Organise anywhere; edit a meeting on the device that recorded it. [How to set it up](docs/guides/sync-your-devices.md).
* **Ask Claude about your meetings**: let the Claude app search and read them on your computer, never change them. [How to set it up](docs/guides/claude-connector.md).
* **The iPhone app** records and transcribes on the phone with a speech model that runs there (or live with Soniox and your own key, if you allow it), can summarise and answer questions with your own cloud key, and keeps meetings in a vault folder you choose. It is not on the App Store: you build it from `ios/` or test it through TestFlight.
* **Updates inside the app**: open About and press Check for updates. Each update is checked against a signing key built into the app.
* A calm paper look in light and dark.

**What leaves your computer.** With the cloud switch off, nothing does except what you start yourself, such as a model download or Check for updates (automatic update checks are off unless you turn them on). With it on, summaries and questions send the transcript and your notes to the provider you choose, and Soniox, if chosen, gets the speech. Keys are kept in the Mac Keychain or Windows Credential Manager, never in the database. Recordings stay on this computer.

## Installing

The installers are not code-signed yet.

* **Mac**: open the `.dmg` and drag Chatterleaf to Applications. The first time, right-click Chatterleaf, choose Open, then Open again.
* **Windows**: run the setup file. If SmartScreen warns, choose More info, then Run anyway.

Each release lists its changes and SHA-256 checksums.

## Use responsibly

Chatterleaf is for personal use. Do not record anything you are not allowed to record or keep on a personal computer. Recording and transcription rules differ by place, and some apply even when no audio is kept: tell people when you record them, get a clear yes, and follow your organisation's policy. This is not legal advice.

## Status

Built in phases, each with its own spec, plan, tests and independent review (`intent/private-meeting-recorder/`):

| Phase | Content | State |
|---|---|---|
| A, R, K | Own identity, data folder, paper look, clean-up | Done |
| D, M | My notes, Ask, Markdown export for Obsidian | Done |
| B | Audio retention, transcript-only mode, consent reminder | Done |
| C | Models screen, cloud switch, keys in the system credential store | Done |
| Q | Gemini and a cost guide, live transcription with Soniox, graphics card on Windows | Done (graphics card not yet tested on a real PC) |
| E | Vault export for the iPhone app | Done |
| L, N, P, S | Automatic names, model guide, Check transcript, thought mode, one-tap record, free-form notes, copy for another AI, drag into folders | Done |
| G, C2 | People map, Continue recording | Done |
| U | Check for updates inside the app | Done |
| iPhone | Recording and transcription on the phone, retention, cloud summaries, folders, Continue recording | Done, tested through TestFlight |
| F | Sync between computers, iPhone and iPad: organise anywhere, edit where it was recorded | Built, being tested on real devices |
| W | Fixes from using 0.8.1: the folder drag, a steadier iPhone start, an iPhone recording report | Done (0.8.3); find and replace, paste a summary and sub-folders are planned |
| V | Voice clean-up with DPDFNet, measured first | Draft, not approved |

## Building from source

See [CLAUDE.md](CLAUDE.md) for the commands and the Windows, Linux and macOS setup. `frontend/scripts/release.sh` builds both installers on a Mac and publishes a release; each release has its own version number (see CLAUDE.md), shown in Chatterleaf's sidebar and About page and in the installer's file name.

## Licence

See [LICENSE.md](LICENSE.md) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). The installers include FFmpeg as a separate program under the GNU GPL; each release carries its licence, source code and notes.
