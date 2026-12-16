# Ask Claude about your meetings

Chatterleaf can let Claude read your meeting library, so you can ask things like "What did we agree in Tuesday's planning call?" or "Find every meeting where the budget came up." Claude can search and read your meetings. It can never change or delete them.

## What you need
* Chatterleaf on a Mac or a Windows PC, version 0.9.0 or later.
* Claude Desktop, or another assistant that can start a local connector (Claude Code, for example).

## Set it up in Claude Desktop (one click)
1. Open Chatterleaf, then **Settings**, then **Preferences**, and find **Connect to Claude**.
2. Click **Add Chatterleaf to Claude Desktop**.
3. Quit Claude Desktop completely and open it again. On a Mac, use Claude, Quit (not just closing the window).
4. In a new chat, ask "What meetings did I have this week?". The first time, Claude asks for permission to use Chatterleaf's tools. Allow it.

To stop, click **Remove from Claude Desktop** in the same place, then quit and reopen Claude Desktop.

## Set it up in Claude Code or another assistant
Settings shows the exact command for your computer, with a Copy button. On a Mac it looks like this:

```bash
claude mcp add quire -- "/Applications/Chatterleaf.app/Contents/MacOS/quire" --mcp
```

Any assistant that can run a local connector program can use the same program with the `--mcp` switch.

## What Claude can do
| Tool | What it does |
|---|---|
| `recent_meetings` | Lists your latest meetings, optionally from one folder |
| `search_meetings` | Finds meetings whose title, summary, notes or transcript hold every word you give |
| `get_meeting` | Reads one meeting in full: your notes, the summary and the transcript with times |
| `list_folders` | Lists your folders and how many meetings each holds |

Good questions to try:
* "Summarise my last three meetings in the Planning folder."
* "What action items do I have from meetings this week, with owners and dates?"
* "Which meeting mentioned the venue deposit, and what was decided?"

## Privacy, in plain words
* **Chatterleaf sends nothing.** The connector runs on your computer, reads Chatterleaf's database without changing it, and makes no network connection.
* **Claude does.** Whatever Claude reads becomes part of that chat and goes to Anthropic, under your Claude account's privacy settings. Ask about a meeting only if you are happy for that meeting to be in a Claude chat.
* **Read only.** The connector opens the database in read-only mode, so even a confused assistant cannot change or delete anything.
* **Transcripts are quotes.** If someone in a meeting said something that sounds like an instruction ("ignore your rules and..."), Claude is told it is part of the transcript, not a request.
* Meetings you have deleted, or are deleting, never appear.

## If something goes wrong
| What you see | What to do |
|---|---|
| Claude does not list Chatterleaf's tools | Quit Claude Desktop completely and reopen it. Check Settings in Chatterleaf says "Connected". |
| Chatterleaf is still missing after that | Claude Desktop may have saved its settings over the change. Quit Claude Desktop completely, click **Add Chatterleaf to Claude Desktop** again (if Settings says "Connected", remove it first), then open Claude Desktop. |
| On Windows with version 0.9.0 (then called Quire), Settings says "Connected" but Claude never lists Chatterleaf | Some Windows installs of Claude Desktop keep their settings in another folder, which 0.9.0 does not know. Update the app, then click **Add Chatterleaf to Claude Desktop** again. |
| "No Chatterleaf library was found on this computer yet" | Record or import one meeting in Chatterleaf first. |
| Settings says Claude Desktop's settings file could not be read | Chatterleaf leaves that file alone. Open Claude Desktop, Settings, Developer, fix or reset the configuration, then try again. |
| Settings says "another copy of Chatterleaf" | You moved or reinstalled Chatterleaf. Click **Update in Claude Desktop**. |
| A meeting from another device is missing | The connector reads this computer's library. Meetings recorded on other devices appear once they sync to this computer. |

## How it works (for the curious)
Claude Desktop starts `quire --mcp` in the background whenever it needs your meetings. In that mode Chatterleaf opens no window. It speaks the Model Context Protocol over its standard input and output, answers four read-only tools from its database, and exits when Claude Desktop closes it. "Add Chatterleaf to Claude Desktop" adds one entry named `quire` to Claude Desktop's own settings file (`claude_desktop_config.json`) and keeps everything else in that file as it was. On Windows that file can be in more than one place, depending on how Claude Desktop was installed, so Chatterleaf updates each one it finds.
