# Help out

Thank you for helping. Most tasks need no programming, only a browser and a GitHub account.

| I want to | Go to |
| --- | --- |
| Add an app | [Steps below](#add-an-app) |
| Fix an app that changed | [Steps below](#fix-an-app) |
| Try the app on my PC and say what I saw | [Testing tasks](https://github.com/Viranshul-P/no-thanks-ai/issues?q=is%3Aissue+is%3Aopen+label%3A%22test+on+a+PC%22) |
| Make the app press a switch for people | [Switches](docs/advanced.md#switches) |
| Change the program | [The code](docs/advanced.md#the-code) |

## Add an app

One app is one small file.

1. **Pick an app** from the [task list](https://github.com/Viranshul-P/no-thanks-ai/issues?q=is%3Aissue+is%3Aopen+label%3A%22add+an+app%22)
   and comment "I'll take this one".
2. **Find the maker's own help page** about turning the AI off. Blog posts and forum answers do not count.
3. **Press the link in the task.** It opens a file that is already started. Fill it in.
4. **Press "Commit changes", then "Propose changes", then "Create pull request".** GitHub makes a copy for you if it needs one.

A robot checks your file. If something is wrong, it says what to fix in plain words.

### What a finished file looks like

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

| Line | What to write |
| --- | --- |
| `name` | The app's name |
| `about` | Which AI it has, in one short sentence |
| `found_by` | Leave `["web"]`. It shows the app to everyone |
| `steps` | What to press, with the exact words on the screen |
| `limits` | Only if some AI stays on. Say what |
| `source` | The link to the maker's help page |
| `checked` | Today's date, as year-month-day |

To put a quote mark inside a line, write `\"` as in the example.

## Fix an app

1. Open its file in [`apps/`](apps) and press the pencil.
2. Compare it with the page in `source`, and fix what is different.
3. Set `checked` to today and open a pull request.

## Stuck?

Ask in the task. No question is too small.
