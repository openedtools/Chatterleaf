# Chatterleaf Privacy Policy

Last updated: 25 December 2026. This policy covers Chatterleaf for iPhone, iPad, Mac and Windows.

**In short:** Chatterleaf has no account, no ads, no tracking and no usage statistics. The people who make Chatterleaf never receive your recordings, transcripts, notes or anything else you put in it. What you record stays on your device unless you turn on sync or a cloud service.

## What Chatterleaf uses

* **The microphone**, and on a computer the computer's own sound, only while you are recording. Your device shows when the microphone is on.
* **What you type and name**: notes, meeting titles, folders and people.
* **Files you open in Chatterleaf**, such as a voice memo you import.

Recordings are turned into text on your device. If you choose live transcription with Soniox, that is the one exception, described below. On a computer, Chatterleaf can also keep voice patterns of people you name, to recognise who is speaking. They stay on that computer and are never synced or sent.

## Where it is kept

* **On your device.** Recordings, transcripts, notes, summaries and settings are in the app's own storage, protected by your device's lock and encryption settings. Your device's own backups may include them.
* **In your iCloud, if you turn on Sync with iCloud** (iPhone and iPad). Your meetings, notes, people and folders are then kept in a Chatterleaf folder in your own iCloud Drive, and your API keys in iCloud Keychain, for your devices where you turn it on. Apple stores them under your Apple Account and its own terms. Keys in iCloud Keychain are end-to-end encrypted. Files in iCloud Drive are too if you use Advanced Data Protection; otherwise Apple holds the encryption keys. Audio and voice patterns are never put there, and we can see none of it.
* **In a folder you choose, if you choose one.** Chatterleaf can keep meetings there as plain files so your other devices can read them. If that folder is in iCloud Drive or another sync service, that service stores the files under its own terms and your account with it. Audio, voice patterns and API keys are never put there.

## When something leaves your device

Chatterleaf contacts another computer only in these cases, and only after you choose it:

* **Summaries, answers and names from a cloud provider.** This is off until you turn on cloud services and choose a provider. On iPhone and iPad the choices are Google (Gemini), OpenAI, Anthropic (Claude), Groq and OpenRouter, and Chatterleaf asks you by name before it first sends anything to each one. OpenRouter passes what it receives on to the company that runs the model you choose; on iPhone and iPad Chatterleaf asks it to use only companies that do not keep it or train on it. Computers also offer an address you enter. Chatterleaf sends the meeting's transcript, your notes and your questions, with your own API key, straight from your device to that provider. Audio is not sent. Automatic names and summaries, made when a recording ends, are included while this is on; each has its own switch in Settings.
* **More that the chosen provider receives on a computer.**
  * Checking a transcript sends the transcript and the names of people in that meeting. Find topics sends the transcript of each meeting it looks at.
  * A question asked across all your meetings sends the titles, dates, saved summaries and matching transcript lines of up to 5 meetings.
  * Listing a provider's models, or testing the connection, sends your key to that provider, without anything from your meetings.
  * If you used a cloud provider with a saved key before Chatterleaf had the cloud services switch, the switch starts on after the update. A notice says so and lets you turn it off.
* **Ollama** (computers only), if you choose it. A model Ollama runs on your computer keeps everything there. Some of Ollama's models run on its own servers instead (their names end in "cloud"); Chatterleaf treats those as a cloud service. When you ask Ollama for a model, it downloads it from Ollama's library, which sees your internet address and the model's name.
* **Live transcription with Soniox.** This is off until you turn on cloud services, choose Soniox and add your own key. On iPhone and iPad Chatterleaf also asks you before any sound is sent. The sound of your recordings then goes straight from your device to Soniox while you record. Soniox says it does not store live audio or the text made from it, and does not train its models on them. If the connection stops, your device transcribes the rest.
* **Downloading a speech, speaker or summary model**, when you ask for one. Files come from Hugging Face (huggingface.co), and the optional better speaker detection from GitHub (github.com). Like any website, they see your internet address. If you choose Apple's speech model on iPhone or iPad, iOS fetches it from Apple. Nothing about your meetings is sent.
* **Claude or another assistant** (computers only), if you connect it to Chatterleaf in Settings. It can then search and read your meetings, and what it reads goes to the company behind it.
* **Updates** (computers only). Chatterleaf looks for a new version when you ask, or once a day if you turn that on, and downloads it when you choose to install it. Both contact GitHub, which sees your internet address.
* **Links you tap**, which open in your browser.

Each provider handles what it receives under its own privacy policy and your agreement with it. Read the provider's policy before you allow it: [Google](https://policies.google.com/privacy), [OpenAI](https://openai.com/policies/privacy-policy), [Anthropic](https://www.anthropic.com/legal/privacy), [Groq](https://groq.com/privacy-policy), [OpenRouter](https://openrouter.ai/privacy), [Soniox](https://soniox.com/policies/privacy-policy).

## Changing your mind

* Turn off cloud services, or stop sending to one provider, in Settings at any time. Nothing more is sent from then on. To have a provider delete what it already received, use that provider's own tools.
* Turn off Sync with iCloud in Settings. Your meetings stay in iCloud Drive until you delete them there, and your keys in iCloud Keychain until you remove them on a device where sync is on.
* Stop using a synced folder in Settings. The files already there stay until you delete them.
* Turn off the microphone for Chatterleaf in your device's settings.

## Keeping and deleting

You decide how long audio is kept: not at all, for a set time, or until you delete it. On a computer, audio that could not be turned into text yet is kept until it is, or until you delete it. Deleting a meeting deletes its recording, transcript, notes and summary from the app and from your synced folder. When you delete it on a computer that uses a synced folder, its notes and summary are first kept in that folder's `_trash` for 30 days and its transcript file for 7 days, and Chatterleaf removes them the next time it runs after that. A small file saying that a meeting was deleted, without its name or content, stays so that your other devices delete it too. Copies in device backups, or in a sync service's recently deleted files, are outside Chatterleaf's control. Deleting the app removes what it stored on that device. API keys stay in the system's key store until you remove them in Settings; while Sync with iCloud is on, removing one removes it from all your devices that sync. Because we never receive your data, we have none to look up or delete for you.

## People you record

The law on recording conversations differs by place. Tell people when you record them and get a clear yes.

## Children

Chatterleaf is not directed at children, and we collect nothing from anyone.

## Changes and contact

Changes to this policy appear on this page with a new date. Chatterleaf is open source, so you can check every statement here against [the code](https://github.com/openedtools/Chatterleaf). Questions: [open an issue on GitHub](https://github.com/openedtools/Chatterleaf/issues). Please leave out anything private, because issues are public.
