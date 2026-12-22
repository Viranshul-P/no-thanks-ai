# No Thanks AI

Turn off the AI in the apps you already use. One switch for everything, and one click to undo it.

![The No Thanks AI window, with one big switch above a list of apps](docs/window.png)

AI features now sit in browsers, Notepad, Paint, code editors, mail and search. Each one hides its off switch
somewhere else. No Thanks AI finds the apps on your PC and turns off what can be turned off. For the rest, it shows
the steps.

- **It can be undone.** The old value of every setting is saved before it changes. A few switches also make the app
  delete something, such as pictures saved by Recall. Those tell you first, and the big switch never presses them.
- **It says when it can't.** If a maker gives no off switch, or says one may not work on your PC, you see that.
- **It uses the makers' own settings.** Nothing is patched, deleted or blocked.
- **It works offline.** No account, no tracking, no connection of its own.

## Get it

[Download no-thanks-ai.exe](https://github.com/Viranshul-P/no-thanks-ai/releases/latest/download/no-thanks-ai.exe) and
open it. There is nothing to install. It runs on Windows 11.

Windows may say it protected your PC, because the file is new and not signed. Choose "More info", then "Run anyway". If
you would rather not, you can [build it yourself](#build-it).

## What it covers

It can switch AI off in Chrome, Edge, Brave, Firefox, Windows (Recall and Click to Do), Notepad, Paint and VS Code.

It shows the steps for Gmail and Google Workspace, Google Search, Google Photos, Word, Excel and PowerPoint, Adobe
Acrobat, the Copilot app, LinkedIn, DuckDuckGo and WhatsApp.

Each app is one small file in [`apps/`](apps). Is yours missing? [Add it](CONTRIBUTING.md). You do not need to know
how to program.

## Good to know

- Browsers say "Managed by your organization" while their AI is off. That is this app. It goes away when you undo.
- The Copilot button in Edge has to be turned off by hand. The app shows where.
- Microsoft says its Edge switches do not apply when Edge is signed in with a personal Microsoft account.
- Microsoft does not list the Recall and Click to Do switches for Windows Home.
- Updates can turn things back on. Tick "Tell me at sign-in if something comes back on" and the app checks when you sign
  in to Windows. It opens only if something changed. The reminder is off until you tick it.
- Before you delete the app, undo everything and untick the reminder. Only the app can restore your saved settings.

## Build it

You need [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```powershell
cargo run -- --practice
```

Practice mode has every button working, but only on copies of the settings. Leave out `-- --practice` to change your
real settings.

## Licence

[MIT](LICENSE)
