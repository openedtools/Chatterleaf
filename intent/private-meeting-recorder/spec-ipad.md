# Spec and plan: Quire for iPad (draft 1)

Status: DRAFT, built overnight on 2026-12-14 at the owner's request ("an iPad-friendly version of Quire that looks format-wise more similar to the desktop app; build on the existing code, do not start over"). The decisions marked **PD** were made without the owner and wait for a yes or a change. It amends `spec-ios.md` section 0, which left iPad layouts out of version 1. `sync-format.md` is unchanged.

## Problem statement

Quire on iPhone is a stack of single-column screens. On an iPad it opens as a small iPhone window, so the transcript, the notes and the summary are never on screen together, and nothing looks like the desktop app the owner uses every day.

## Solution

The same app, with a second layout for wide windows that follows the desktop: a sidebar with the meeting tree, the transcript on the left, My notes and Summary on the right with a divider that can be dragged, and Ask along the bottom. In a narrow window (Split View, Slide Over) it becomes the iPhone layout. The iPhone app does not change.

## User stories

1. As the owner, I want the desktop's sidebar (New meeting, Record now, search, Home, People, folders with meetings, Import, Settings), so that I find things where I already look for them.
2. As the owner, I want the sidebar to fold to a rail of icons, so that the meeting has the whole screen.
3. As the owner, I want transcript and notes side by side, so that I can check what was said while I write.
4. As the owner, I want to drag the divider and have it stay where I left it, so that each screen suits how I read.
5. As the owner, I want to hide the transcript, so that I can just write.
6. As the owner, I want to type My notes before, during and after a recording, saved as I type, so that nothing is lost.
7. As the owner, I want New meeting to open a page of notes at once without the microphone, so that I can take notes when recording is not right.
8. As the owner, I want to record into a meeting I already started typing in, so that there is one meeting, not two.
9. As the owner, I want to look at another meeting while one is recording, so that I can check an earlier decision.
10. As the owner, I want search to look inside transcripts and notes, so that I can find a meeting by what was said.
11. As the owner, I want to drag a meeting onto a folder, so that filing takes one move.
12. As the owner, I want People as a list beside the person's meetings, as on the desktop.
13. As the owner, I want Settings in the desktop's groups.
14. As the owner, I want keyboard shortcuts with a keyboard attached.
15. As the owner, I want the app to say "this iPad" on an iPad, so that what it says about where data stays is true.
16. As someone using VoiceOver or large text, I want every control labelled and the divider adjustable without dragging.

## Requirements and acceptance criteria

| ID | Requirement | Checked by |
|---|---|---|
| F-PAD-1 | One app for iPhone and iPad; all four orientations on iPad, portrait on iPhone | Build settings; UI tests on both |
| F-PAD-2 | A wide window shows the workspace, a narrow one the iPhone layout; a recording survives the change | Layout unit tests; UI test |
| F-PAD-3 | Sidebar: the desktop's items in the desktop's order; folds to a rail; in a window too narrow for both it opens over the page | Unit tests; UI test |
| F-PAD-4 | Meeting tree: folders with counts, then meetings in no folder, newest first; own meetings can be dragged into folders | Unit tests; UI test |
| F-PAD-5 | Search finds words in titles, folders, transcripts and notes, and shows the matching words | Unit tests; UI test |
| F-PAD-6 | Saved meeting: transcript left, My notes and Summary right, opening on Summary when there is one; divider from 20 to 80 percent, remembered; transcript can be hidden | Unit tests; UI test |
| F-PAD-7 | My notes of the iPad's own meetings are typed and saved within 2 seconds of the last key, and when the page closes; the summary is never changed by it; other devices' meetings stay read-only (F-IOS-VAULT-4) | Unit tests; UI test |
| F-PAD-8 | New meeting opens at once with My notes ready; no microphone; nothing is written until it holds something | Unit tests; UI test |
| F-PAD-9 | Recording from such a meeting puts the transcript in that same meeting, notes kept | Unit test |
| F-PAD-10 | While recording, notes can be typed and are saved with the recording; other pages can be opened and the recording goes on | Unit tests; UI test |
| F-PAD-11 | Wording names the device it runs on | Unit test; UI test |
| F-PAD-12 | Every control has a label, the divider can be adjusted with VoiceOver, text pairs pass AA | UI test; contrast test |

## Implementation decisions

Each has a plain two-line version for the owner.

* **PD1. One app, not two.** The iPhone target also builds for iPad.
  ELI5: it is the same toy with a bigger box, not a second toy.
  Fix something once and both devices get the fix.
* **PD2. Native SwiftUI, not the desktop's web screens in a wrapper.** The desktop's UI talks to a Rust core that does not run on iPad.
  ELI5: we are rebuilding the same room with iPad bricks, because the desktop's walls only stand on the desktop's floor.
  It also makes touch, Apple Pencil and the keyboard feel normal.
* **PD3. Our own sidebar instead of Apple's split view.** Apple's does not fold to the desktop's icon rail and draws its own glass look.
  ELI5: Apple sells a ready-made bookshelf, but it does not match your desk.
  We built a small one that does.
* **PD4. Meetings stay plain files in the vault format.** No new database and no change to the format. A typed meeting uses the format's existing `source: "typed"`.
  ELI5: every meeting is still a page in the same notebook.
  The iPad writes on pages the same way the iPhone does.
* **PD5. The layout rules are plain functions, tested without a screen.**
  ELI5: the "does it fit?" maths lives on its own, so a computer can check it in a second.
  The screens just follow the answer.
* **PD6. Notes are plain text (Markdown), not the desktop's rich editor.**
  ELI5: you type words and simple marks like "- ", not fancy formatting.
  That is exactly what the notebook file holds, so nothing is lost between devices.

## Testing decisions

Seams, highest first; existing ones are preferred:
1. The app on an iPad simulator over the shared fictional vault (XCUITest, as the iPhone's tests do).
2. `RecordingKit`: workspace layout, meeting tree and search, notes in a note's body, the recording session.
3. `QuireTests`: the recorder with a stand-in transcriber, contrast pairs, device wording.
Tests state behaviour, with expected values written out, never recomputed the way the code does.

## Order of work

* **IP1** iPad target, orientations, device wording (F-PAD-1, 11)
* **IP2** layout rules, meeting tree and search (F-PAD-2 to 5, logic)
* **IP3** notes and typed meetings in the vault format (F-PAD-7 to 10, logic)
* **IP4** the sidebar, rail and home (F-PAD-2 to 5)
* **IP5** the meeting page (F-PAD-6 to 8)
* **IP6** the recording page (F-PAD-9, 10)
* **IP7** People and Settings
* **IP8** accessibility, screenshots in both themes and all sizes, independent review

## Out of scope

Editing meetings from other devices (waits for two-way sync), deleting meetings, pictures in notes, the people map, summary templates and languages, summaries from notes alone, Apple Pencil handwriting, Mac Catalyst, App Store release.

## Review record

Reviewed 2026-12-14 by four independent readers: the repository's rules, this spec, lost words and
recordings, and then the fixes for what those three found.

Found and fixed:
* Continuing a meeting on iPhone, or in a narrow iPad window, emptied its notes. It was made on this
  branch and never released. `testContinuingAMeetingKeepsItsNotes` failed before the fix.
* Words could be lost when New meeting was tapped twice quickly, when typing right after Stop, when
  typing between Record and the recording's start, when a save was refused, and when an Ask answer was
  added while typing.
* Two recordings could be started at once.
* On a small iPad on its side the keyboard covered the notes.
* The layout rule under test was not the one the screens used.

* On a small iPad the Ask question was lost when the keyboard appeared.

A fifth reading on 2026-12-15, before the first TestFlight build, found and fixed:
* Leaving a meeting and coming back before its save landed started again from the older notes, and the
  next save wrote over the words typed first. Drafts still being saved are now picked up again.
* Notes refused earlier were left out when their meeting was continued, and could then be replaced.
* A continued meeting whose recording never started, with the vault out of reach, could be written as
  a second copy that was never filed.

Added on the owner's yes, 2026-12-15: the desktop's typefaces on iPad, Source Sans 3 and Source Serif 4
(SIL Open Font License 1.1). The licence keeps the name "Source" for Adobe's own releases, so the
converted copies are named Quire Sans and Quire Serif (`ios/scripts/make-fonts.py`). iPhone keeps
Apple's typefaces.

Known limits:
* Words typed while the speech model is still loading are only in memory until the recording starts.
* No UI test makes the iPad window narrow (F-PAD-2) or moves the divider with VoiceOver (F-PAD-12).
  Both were checked only by reading the code.
* The divider keeps each side at least 260 points wide, so on a narrow page its range is less than
  20 to 80 percent (F-PAD-6).
* Continuing a meeting that another device changed since leaves it in the app's own folder, not filed.
  Nothing is lost. The iPhone app already did this before this branch.
* The simulator loses some key presses made with Control, so the sidebar's shortcut still needs a real
  keyboard.
* The pretend microphone is in debug builds only. The real microphone, the speech model and Apple's
  model have not been tried on an iPad.

Not asked for above, but in the build, as on the desktop: an About page, "Meets most with" under People,
and "Copy notes + transcript".

Departures from the rules: IP4 to IP7 went in as one commit, because the sidebar, pages and recording
share one root view and none builds without the others. IP3 and IP8 took more than one. Work began on
the owner's request before PD1 to PD6 were accepted; they still wait for a yes.
