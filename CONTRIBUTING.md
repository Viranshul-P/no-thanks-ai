# Add an app

One app is one file in `apps/`. You can add or fix one in the browser on GitHub, without installing anything.

1. Find the maker's own page that says how to turn the AI off. Blog posts and forum answers do not count.
2. Copy the closest file in `apps/` and name yours after the app, such as `apps/zoom.json`.
3. Fill it in and open a pull request with only that file in it.

Tests check your file and tell you in plain words what to fix.

Looking for one to start with? Pick a
[good first issue](https://github.com/Viranshul-P/no-thanks-ai/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22)
and comment that you are taking it.

## Steps a person follows

This is enough for most apps. [`apps/google-photos.json`](apps/google-photos.json) is a good one to copy.

```json
{
  "name": "Google Photos",
  "about": "Ask Photos and other Gemini features.",
  "found_by": ["web"],
  "steps": [
    "In the Google Photos app, tap your profile picture, then Photos settings.",
    "Open Preferences, then Gemini features in Photos.",
    "Turn off \"Use Gemini in Photos\"."
  ],
  "source": "https://support.google.com/photos/answer/15318661?hl=en",
  "checked": "2026-12-22"
}
```

| Field | What to write |
| --- | --- |
| `name` | The app's name |
| `about` | Which AI features it has, in one short sentence |
| `found_by` | How to tell the app is there (see below) |
| `steps` | What to press, using the exact words on the screen |
| `limits` | Optional. What stays on, or when this does not work |
| `source` | The maker's own page |
| `checked` | The day you compared your file with that page |

`found_by` takes one or more of these:

- `"web"` for a website, and `"windows"` for a part of Windows itself. Both are always shown.
- `"file:%ProgramFiles%\\Maker\\App\\app.exe"` for a program.
- `"package:Microsoft.Paint"` for a Microsoft Store app. `Get-AppxPackage *paint*` in PowerShell shows the name.

## Switches the app can press

If the maker documents a policy or a setting, add `switches`. [`apps/notepad.json`](apps/notepad.json) is the
shortest example.

```json
"switches": [
  {
    "id": "ai",
    "name": "All AI features in Notepad",
    "set": [{ "registry": "HKLM\\SOFTWARE\\Policies\\WindowsNotepad", "name": "DisableAIFeatures", "value": 1 }]
  }
],
"then": "Close and reopen Notepad."
```

- `registry` must be a policy path. Tests refuse anything else, so a file can never change other parts of Windows.
- `file` changes a JSON settings file instead, such as [`apps/vs-code.json`](apps/vs-code.json) does.
- Add `"not_on_home": true` to a switch if the maker does not list Windows Home.
- Add `"deletes": "..."` to a switch if turning it off makes the app delete anything. Say what goes, in plain words.
- Check that the maker lists Windows for that policy. In Chrome and Edge, `chrome://policy` shows an error if not.
- Never change an `id` later. Undo uses it to find the saved settings.

Try it with `cargo run -- --practice`, which leaves your real settings alone. Then try it for real, and say in the pull
request what you saw in the app before, after, and after undo.

## Other ways to help

- **Check an old file.** Open its `source`, fix what moved, and set `checked` to today.
- **Apps still missing:** Zoom, Teams, Outlook, Slack, Notion, Discord, Opera, Vivaldi, Cursor, JetBrains IDEs, Canva,
  Photoshop, Grammarly, Facebook, Instagram, X, Snapchat, Reddit, YouTube, Bing.

## Changing the program

```powershell
cargo test
```

`src/apps.rs` reads the app files, `src/engine.rs` changes and restores settings, `src/scan.rs` finds apps, and
`src/main.rs` opens the window in `ui/`. Tests use a private registry key and temporary files. They never touch real
settings.
