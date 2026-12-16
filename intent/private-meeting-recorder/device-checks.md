# Device checks before two-way sync (AC-SYNC-7, Phase F step F0)

Status: approved with the Phase F plan on 2026-12-15. The Mac's part is started; nothing is answered yet.

These checks answer what Apple does not document and what cannot be tested on one computer. They use a separate folder, `Quire Sync Test`, in iCloud Drive, with made-up files only. Quire itself is not pointed at that folder, and the real library is never touched.

**Who does what.** Claude makes the files and takes the measurements, in one session on the Mac and one on the PC. The owner does the steps marked **You**: about 15 minutes of attention, plus waiting for iCloud.

## Before starting
- [ ] **You:** the PC, Mac and iPhone are on, online and signed in to the same iCloud account, with iCloud Drive on.
- [ ] **You:** start a Claude session on the PC.
- [ ] Claude makes `Quire Sync Test` on the Mac, and confirms that the PC sees it.

## The checks

| # | Question | How | Who | Why it matters |
|---|---|---|---|---|
| 1 | How long does a new file take to arrive? | Write a small file and a 5 MB file on each computer, and time their arrival on the other. Three runs each way | Claude | Sets what the status line says and when |
| 2 | What does a file that is not downloaded look like on Windows? | Right-click one file, "Free up space", then read its attributes and time opening it | **You** click, Claude reads | Quire must wait for it, not treat it as missing |
| 3 | What happens when two devices change one file at once? | Turn off Wi-Fi on the PC, change the same line on the PC and the Mac, turn Wi-Fi on | **You** switch Wi-Fi, Claude edits | Shows how the extra copy is named, so that neither edit is lost |
| 4 | Does renaming a folder of 200 files arrive as one rename? | Rename it on the Mac and log what the PC sees each second. Then the other way round | Claude | Files that vanish for a moment must not count as deleted |
| 5 | Does a file moved in from outside iCloud arrive normally? | Write it in a temporary folder, then rename it into place, on each computer | Claude | This is how Quire saves safely |
| 6 | Are names starting with a dot or an underscore skipped? | Make `.dot-test` and `_underscore-test` on each computer | Claude | The library uses underscore folders |
| 7 | What does the iPhone see? | In the Files app, open the folder, then rename one file and delete another | **You** | Confirms that phone changes reach both computers |
| 8 | What does Windows show when iCloud is closed? | Quit iCloud for Windows and list the folder | **You** quit it, Claude lists | Must never look like "everything was deleted" |
| 9 | Can an iCloud folder owned by the app be seen on both computers? | A small test app makes one; look for it on the Mac and the PC | Claude builds, **You** run it once on the iPhone | Could remove the folder choice on iPhone (PF1) |

Check 9 needs an iCloud setting on the Apple developer account, so Claude asks before making it. If it is declined, PF1 keeps the folder choice and the other checks still count.

## Afterwards
- [ ] Record each answer in `sync-format.md` section 15, with software versions and no device or account names.
- [ ] Change the plan where an answer contradicts it, before any importer code.
- [ ] **You:** agree to deleting `Quire Sync Test`.

## Results

| # | Answer | Date | Software versions |
|---|---|---|---|
| 1 to 9 | Not run yet | | |
