# Sync your devices

See the same meetings and folders on your Mac, PC, iPhone and iPad. Chatterleaf has no server and no account: your devices share one folder, and you choose where it is. iCloud Drive is the simplest choice.

## Set it up
**On your first computer**
1. Open Chatterleaf, then **Settings**, then **Sync**.
2. Click **Turn on sync**. Chatterleaf suggests a folder named Chatterleaf in iCloud Drive. On a PC, install iCloud for Windows from the Microsoft Store first and turn on iCloud Drive.

**On each other computer**
1. Open the same page. Chatterleaf says **Found your Chatterleaf library** and how many meetings will be added and shared.
2. Click **Join**. Chatterleaf makes a safety copy of that computer's meetings first.

**Only an iPhone and an iPad**
1. On each one, open Chatterleaf, then **Settings**, **Library**, and turn on **Sync with iCloud**. There is no folder to choose, and your API keys come along.

**An iPhone or iPad with a computer**
1. Open Chatterleaf, then **Settings**, **Library**, and tap **Use a folder instead**, then **Choose the folder**.
2. Pick the folder your computer uses. Its name is in Settings, Sync on the computer.

Chatterleaf syncs when it opens, when you come back to it, after a change and every few minutes. Your cloud drive decides how quickly files travel.

## What you can do where
| On any device | Only on the device that recorded it |
|---|---|
| Read, search and copy the transcript, summary and notes | Edit the transcript, notes and speaker names |
| Move a meeting to a folder, or rename it | Create or redo the summary |
| Make, rename and delete folders | Play the audio, delete the meeting |

A meeting from another device says so, for example "Recorded on your iPhone. Edit it there." If two devices rename or move the same meeting, the latest change wins.

## If something is missing
* **Check that every device uses the same folder.** Compare Settings, Sync on each one. This is the usual cause.
* **Read the status line** in Settings, Sync. It says when meetings are still arriving, or are only on that device so far.
* **If an API key does not arrive,** check that iCloud Keychain is on: in the Settings app, tap your name, then iCloud, then Passwords.
* **On an iPhone, tap Show in Files** to open the folder itself.
* **Open Chatterleaf on the device that recorded the meeting.** A closed app cannot share anything.
* **Update Chatterleaf on every device.** Older versions do not read other devices' meetings.

## Good to know
* Audio, voiceprints, API keys and settings never enter the folder. With Sync with iCloud on, API keys go in iCloud Keychain instead, which Apple cannot read. Each device still asks you before it sends anything to a service.
* Turning Sync with iCloud on when you already use a folder gives you a choice: copy your meetings to iCloud, or keep the folder and sync only the keys.
* The folder holds your transcripts and notes as readable files. Whoever can open the folder can read them.
* Changing the folder on one device leaves the others on the old one. Change it on all of them.
* Reinstalling Chatterleaf on a wiped device makes it a new device. Its earlier meetings are still there to read, but cannot be edited.
* Another shared folder (OneDrive, Dropbox, a network drive) can work between computers, but we have not tested it.
* If you put back an older copy of Chatterleaf's database, newer notes it would replace in the folder are kept in its `_conflicts` folder. A copy from before you first turned on sync has no link to the shared meetings, so joining again adds them a second time.
