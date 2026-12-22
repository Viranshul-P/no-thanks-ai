# Switches and code

Adding an app with steps? You do not need this page. See the [short guide](../CONTRIBUTING.md).

## Switches

If the maker documents a Windows policy or a settings file, the app can press the switch for people.
[`apps/notepad.json`](../apps/notepad.json) is the shortest example to copy.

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

- **`registry`** must be a policy path. Tests refuse anything else, so a file can never change other parts of Windows.
- **`file`** changes a JSON settings file instead. See [`apps/vs-code.json`](../apps/vs-code.json).
- **`not_on_home`**: add `true` if the maker does not list Windows Home.
- **`deletes`**: add this if turning it off makes the app delete anything. Say what goes, in plain words.
- **`id`** must never change later. Undo uses it to find the saved settings.

Make sure the maker lists Windows for that policy. In Chrome and Edge, `chrome://policy` shows an error if not.

`found_by` tells the app when to show the card:

| Write | For |
| --- | --- |
| `"file:%ProgramFiles%\\Maker\\App\\app.exe"` | A program |
| `"package:Microsoft.Paint"` | A Microsoft Store app. `Get-AppxPackage *paint*` in PowerShell shows the name |
| `"windows"` | A part of Windows. Always shown |
| `"web"` | A website. Always shown |

Try it in practice mode, then for real. In the pull request, say what you saw before, after, and after undo.

## The code

You need [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

| Command | What it does |
| --- | --- |
| `cargo run -- --practice` | Opens the app. Every button works, but only on copies of your settings |
| `cargo run` | Opens the app and changes your real settings |
| `cargo test` | Runs the tests. They never touch real settings |

| Where | What is there |
| --- | --- |
| `apps/` | One file for each app |
| `ui/` | The window |
| `src/apps.rs` | Reads and checks the app files |
| `src/engine.rs` | Changes settings and puts them back |
| `src/scan.rs` | Finds which apps are on the PC |
| `src/main.rs` | Starts the app and asks Windows for permission |
