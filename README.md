<div align="center">

<img src="brand/source/mark.svg" width="88" alt="" />

# Chatterleaf

**AI meeting notes, made on your own computer.**

[Website](https://openedtools.github.io/Chatterleaf/) · [Download for Mac](https://github.com/openedtools/Chatterleaf/releases/latest/download/Chatterleaf-mac-arm64.dmg) · [Download for Windows](https://github.com/openedtools/Chatterleaf/releases/latest/download/Chatterleaf-windows-x64-setup.exe) · [Support](https://openedtools.github.io/Chatterleaf/support.html)

<img src="site/img/desktop-meeting.webp" width="860" alt="Chatterleaf on a computer: a transcript with each speaker named, beside a summary with decisions and action items" />

</div>

Chatterleaf records your meetings, writes down who said what, and sums it all up. It is local first: the AI models run on your own device. There is no account and no bot joining the call.

## Download

| | Needs | |
|---|---|---|
| **Mac** | Apple silicon, macOS 14.4 or later | [Download](https://github.com/openedtools/Chatterleaf/releases/latest/download/Chatterleaf-mac-arm64.dmg) |
| **Windows** | 64-bit | [Download](https://github.com/openedtools/Chatterleaf/releases/latest/download/Chatterleaf-windows-x64-setup.exe) |
| **iPhone and iPad** | iOS 26 or iPadOS 26 | [App Store](https://apps.apple.com/app/id6841232896) |

The installers are not signed yet, so your computer asks you to confirm the first time:

* **Mac**: drag Chatterleaf to Applications and open it. When your Mac says it could not check it, choose Done. Then, in System Settings, open Privacy & Security, scroll down and choose Open Anyway.
* **Windows**: run the download. If Windows warns you, choose More info, then Run anyway.

[All releases](https://github.com/openedtools/Chatterleaf/releases), with changes and checksums.

## Local AI, or your own key

You download the models once, inside the app, and they then work offline. Chatterleaf looks at your computer's memory and graphics and recommends one that suits it.

| Job | Models you can download | Size |
|---|---|---|
| Speech to text | Parakeet, or Whisper | 670 MB, or 32 MB to 3.1 GB |
| Telling speakers apart | Nemotron and WeSpeaker | About 130 MB |
| Summaries and answers | Qwen 3.5 or Gemma 3 | 1.1 to 2.7 GB |

Ollama and LM Studio work too. If you would rather use a cloud service, turn it on and add your own API key for OpenAI, Claude, Gemini, Groq or OpenRouter, or Soniox for live transcription.

## What it does

* **Records and transcribes** your microphone and your computer's sound, with the words appearing as people speak.
* **Tells speakers apart**. Name a voice once, and Chatterleaf can suggest it next time.
* **Sums up**: decisions, action items and main points, building on the notes you typed.
* **Answers questions** about a meeting, with the time each answer came from.
* **Shows your people**: what each person agreed to do, and a map of who meets with whom.
* **Keeps it tidy**: folders, search, automatic names, and a list of likely transcript mistakes to accept or skip.
* **Keeps plain files**: every meeting as Markdown, for Obsidian or another notes app.
* **Works with your AI**: copy a meeting or a whole folder in one click, or [let Claude search and read your meetings](docs/guides/claude-connector.md). It can never change them.
* **Shares between your devices** through [a folder you choose](docs/guides/sync-your-devices.md), with no server.
* **Keeps audio as long as you say**: always, for some days, or not at all.

## iPhone and iPad

**[On the App Store](https://apps.apple.com/app/id6841232896).** A native app that records, transcribes and keeps meetings on the device itself, and works with the Mac and Windows apps.

<p align="center">
<img src="site/img/iphone-private.webp" width="24%" alt="iPhone: a recording in progress, with the words appearing" />
<img src="site/img/iphone-remembered.webp" width="24%" alt="iPhone: the summary of a meeting" />
<img src="site/img/iphone-promised.webp" width="24%" alt="iPhone: everything one person agreed to do" />
<img src="site/img/iphone-people.webp" width="24%" alt="iPhone: a web of who meets with whom" />
</p>
<p align="center">
<img src="site/img/ipad-private.webp" width="32%" alt="iPad: a recording in progress, with notes beside it" />
<img src="site/img/ipad-remembered.webp" width="32%" alt="iPad: transcript and summary side by side" />
<img src="site/img/ipad-people.webp" width="32%" alt="iPad: a web of who meets with whom" />
</p>

[See all the pictures and what it can do](https://openedtools.github.io/Chatterleaf/#mobile).

## Privacy

With cloud services off, your recordings, transcripts and notes go nowhere unless you choose a synced folder or connect an assistant. Chatterleaf goes online only for things you start, such as downloading a model or checking for updates.

If you turn cloud services on, you use your own key. Summaries and questions send the transcript and your notes to the provider you pick: OpenAI, Claude, Gemini, Groq or OpenRouter. Sound is sent only if you choose Soniox for live transcription. Keys are kept in the Mac Keychain or Windows Credential Manager. The [privacy policy](PRIVACY_POLICY.md) lists every case.

## How it is built

| Part | Made with |
|---|---|
| Computer app | Rust and [Tauri 2](https://tauri.app), with a Next.js interface (`frontend/`) |
| iPhone and iPad app | Swift and SwiftUI (`ios/`) |
| Speech to text | NVIDIA Parakeet or Whisper on computers, Parakeet through Core ML on iPhone and iPad |
| Summaries and answers | Qwen or Gemma through llama.cpp, Ollama or LM Studio; Apple's on-device model on iPhone and iPad |
| Storage | SQLite on each device; shared meetings are Markdown files in a [documented format](intent/private-meeting-recorder/sync-format.md) |
| Assistants | A read-only Model Context Protocol server inside the app |

Each phase starts with a written plan and ends with tests and a review. Start with [why it exists](intent/private-meeting-recorder/intent.md), then [what it must do](intent/private-meeting-recorder/spec.md) and [the plans](intent/private-meeting-recorder/plan.md).

To build it yourself, see [CLAUDE.md](CLAUDE.md) for the commands and the Mac, Windows and Linux setup.

## Use responsibly

Chatterleaf is for personal use. Tell people when you record them, and get a clear yes. The rules differ from place to place, some apply even when no audio is kept, and your organisation may have its own. This is not legal advice.

## Licence

Copyright (c) 2026 openedtools. Chatterleaf is open source under the [GNU Affero General Public License, version 3](LICENSE.md). You may use it, change it and share it, also at work. If you share a changed version, or let people use one over a network, you have to share its source code under the same licence. Everything published before this change, up to version 0.13.0, was under the MIT licence and stays available under it.

The name Chatterleaf, the leaf mark and the app icon are not part of that licence. [If you make your own version](NAME_AND_LOGO.md), give it its own name and icon.

Parts of the computer app come from an earlier open-source project under the MIT licence. Its notice is in the [third-party notices](THIRD_PARTY_NOTICES.md). The installers include FFmpeg as a separate program under the GNU GPL, and each release carries its licence, source code and notes.

The meetings and people in the pictures are made up.
