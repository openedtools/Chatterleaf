# App Store listing (iPhone and iPad)

Kept here so each release starts from the last one. Limits are Apple's, counted in characters.

## Name (30)

Chatterleaf: Meeting Notes

## Subtitle (30)

Record, transcribe, remember

## Promotional text (170)

Record a meeting, see the words appear, and keep the summary. On your iPhone or iPad, with no cloud service unless you add one. No account, no limits.

## Keywords (100)

transcribe,recorder,transcription,voice,memo,summary,minutes,offline,dictation,lecture,interview,ai

## Description (4000)

Chatterleaf records your meetings and turns them into notes, on your own iPhone or iPad. The words appear as people speak. When you stop, you have a transcript, a summary and a list of who said they would do what.

There is no account to make and nothing to pay. Recordings are transcribed on your device, unless you choose a cloud service with your own key.

RECORD
• One tap to start, and it keeps going when the screen locks
• See the time and pause from the Lock Screen or the Dynamic Island
• See the transcript as you go, and bookmark the moments that matter
• Carry on recording into a meeting you already stopped
• Import a voice memo or another recording
• Save the transcript only, with no audio, when that suits better

REMEMBER
• Summaries with decisions and action items, written by Apple's model on your device
• Ask a question about a meeting and see the moment each answer came from
• Type your own notes, and the summary builds on them
• Record your own thoughts and get them back as one clear piece of text

PEOPLE
• Say who was in a meeting you recorded, and see everyone you meet with and when
• A web of people shows who meets with whom, colored by folder

KEEP IT TIDY
• Folders, search and automatic names
• Copy or export a whole folder, ready for the AI assistant you already use
• Choose how long audio is kept, from not at all to forever
• Copy a transcript or your notes in one tap

YOURS
• Choose a folder, such as one in iCloud Drive, and your meetings are kept there as plain text files
• See them on your other devices, or read them without Chatterleaf
• Works with the free Chatterleaf apps for Mac and Windows
• Open source, so anyone can check what it does

GOOD TO KNOW
• Chatterleaf downloads a speech model of about 480 MB once, before your first recording. After that, recording and transcription work offline.
• Transcription covers 25 European languages, including English. Summaries are written in English.
• Summaries and Ask need a device with Apple Intelligence turned on. Or, if you prefer, add your own API key for Google, OpenAI, Anthropic, Groq or OpenRouter.
• Live transcription with Soniox is there too, with your own key. It sends the sound of your recordings to Soniox.
• Cloud services are off until you turn them on, Chatterleaf asks before it sends anything to one, and the provider may charge you.

Tell people when you record them, and get a clear yes. The rules differ from place to place.

## URLs

* Privacy policy: https://github.com/openedtools/Quire/blob/main/PRIVACY_POLICY.md
* Support: needs a web page (Apple takes a link here, not an address). The page carries the support address the owner already uses for another app (kept out of this repository) and links to https://github.com/openedtools/Quire/issues
* EU trader status: not a trader, the same as the owner's other app
* Marketing: none

## Notes for the reviewer

Chatterleaf needs no account. Before the first recording it downloads a speech model (about 480 MB, from Hugging Face), so please use Wi-Fi: tap Record, and the Record sheet opens with Speech model and a Download button. The model is data for Core ML, pinned to one version and checked against a fixed fingerprint. It contains no code.

To try it: tap Start recording, allow the microphone, speak for half a minute with a pause or two, and tap Stop. The transcript appears on the recording screen after each pause. The summary is made after Stop, on a device with Apple Intelligence on.

Everything else is optional. Choosing a folder in Settings only matters for seeing meetings on another device. Cloud services are off; they use the person's own API key with Google, OpenAI, Anthropic, Groq or OpenRouter for summaries, or Soniox for live transcription, and Chatterleaf names the provider and what is sent, and asks, before anything goes to each. Chatterleaf sells nothing.

Background audio is used only to keep recording when the screen locks or another app is in front. Meanwhile a Live Activity shows the recording, with its time and a Pause button, on the Lock Screen and in the Dynamic Island. It never shows anything about the meeting. Background refresh deletes audio whose keeping time is over.

## Answers in App Store Connect

| Question | Answer |
|---|---|
| Category | Productivity |
| Price | Free |
| Sign-in needed | No |
| App Privacy | Other User Content (the optional cloud provider for summaries) and Audio Data (optional Soniox transcription): app functionality, linked to the person, not for tracking. Nothing else is collected |
| Encryption | Only what iOS provides (exempt; already set in the app) |
| Age rating | None or No throughout |
| Content rights | Contains third-party content (the speech model), with the rights to use it |
