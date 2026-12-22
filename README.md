<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/logo.png">
  <img src="docs/logo-light.png" alt="Audis" width="420">
</picture>

# Audis: free voice dictation

[![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

**Hold a key. Speak. Let go.** Clean text lands wherever your cursor is.
Use it for essays, code, and talking to your AI. You speak about 3x faster than you type.

## How it works

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/how-it-works-dark.png">
  <img src="docs/how-it-works-light.png" alt="How Audis works. Hold your talk key, Ctrl + Alt by default. Speak while a small pill shows. Let go, and Whisper turns your speech into text on Groq or on your computer: 'Um, so, let's meet Friday, actually Thursday.' Audis removes the fillers and slips and applies your style. 'Let's meet Thursday.' pastes at your cursor in any app. Start with 'Hey Audis' and Audis rewrites the text you selected instead.">
</picture>

Audis pastes by putting the text on the clipboard and pressing Ctrl+V (Cmd+V on a Mac) for you.

## Features

- **Hold to talk**, or double-tap the key to go **hands-free** and tap once more to stop.
- **Clean-up:** removes "um"s and false starts and fixes punctuation. It keeps only your correction ("2, actually 3" becomes "3") and turns "one… two…" into a numbered list.
- **Voice commands:** "new line", "new paragraph", and "press enter" at the end to hit Enter after pasting.
- **Command Mode:** select text, hold your key and say "Hey Audis, make this more formal".
- **Styles:** Clean, Email, Chat, AI prompt, Notes, your own Custom style, or Raw (no AI).
- **Dictionary and snippets:** "n eight n" becomes "n8n", and "my booking link" pastes your whole link.
- **Also:** 8 languages or auto-detect, a mic picker, your last 500 dictations in History, a Groq usage bar, light and dark mode, and a recording pill you can move to any corner.

## Getting started

Audis isn't released yet, so build it yourself. You need [Rust](https://rustup.rs) 1.85 or newer.

```
scripts/bundle-macos.sh   # macOS: creates dist/Audis.app (move it to Applications)
cargo build --release     # Windows and Linux: creates target/release/audis (untested, see Status)
```

1. **Open Audis** and paste a free Groq key into Settings. Get one at [console.groq.com/keys](https://console.groq.com/keys).
2. **Pick your talk key.** The default is Left Ctrl + Left Alt. A bound key stops typing in other apps, so pick one you never use.
3. **On a Mac,** turn Audis on under **System Settings → Privacy & Security → Accessibility**, and allow the microphone when it asks.
4. **Hold the key, speak, let go.**

Closing the window keeps Audis running in the tray (the menu bar on a Mac). Choose **Quit** from its icon to close it.

## Speech engines

Choose one under **Settings → Speech engine**.

- **Groq (default):** fast cloud transcription with a free key. Groq also runs AI clean-up and Command Mode. The free key has hourly and daily limits that normal dictation rarely reaches.
- **Local Whisper:** transcription runs on your computer with any command that prints a transcript, such as [whisper.cpp](https://github.com/ggml-org/whisper.cpp). AI clean-up and Command Mode are off; the rest of the clean-up still runs.

## Privacy

- No account and no analytics.
- With Groq, your audio, the transcript and any text you select for Command Mode go to Groq under your own key. With Local Whisper, they stay on your computer.
- Your settings, history, dictionary, snippets and Groq key (in plain text) are saved in `~/.audis`, or `%USERPROFILE%\.audis` on Windows. The latest recording may be kept there too. Delete the folder to remove everything.
- On first start, Audis copies your data from Voxa, its older version, if you used it. The original `.voxa` folder stays where it is.

## Troubleshooting

- **The talk key does nothing on a Mac:** check that Audis is on under Accessibility. After each rebuild, switch it off and on again there.
- **Nothing pastes into one app on Windows:** if that app runs as administrator, run Audis as administrator too.
- **"Groq rate limit reached":** you've used the free hourly or daily limit. The usage bar on the Home screen shows when it frees up.

## Status

Audis is written in Rust, with a native window drawn by [egui](https://github.com/emilk/egui).

| Platform | State |
| --- | --- |
| **macOS** | Runs. Talk key, hands-free, recording, pasting, data import and Groq transcription and clean-up have been tested. |
| **Windows** | Compiles in a type check, but hasn't been built or run yet. |
| **Linux** | Written for X11 (needs `xdotool`, no tray icon). Not compiled or tested yet. |

Command Mode hasn't been tested on any platform yet.

## Development

```
cargo run        # debug build (on a Mac, permissions go to your terminal app)
cargo test       # run the tests
cargo release    # next patch version; or `cargo release minor`, or an exact version like 0.3.0
```

`cargo release` runs the tests, raises the version in `Cargo.toml` and puts a zip for the system you're on in `dist/`. It doesn't commit, tag or upload anything.

## License

Copyright 2026 The Audis Authors. Licensed under the [Apache License 2.0](LICENSE).

You can use, change and share Audis, including commercially. If you share it, include the license, keep the copyright notices and mark the files you changed. The license includes a patent grant, comes with no warranty, and gives no rights to the Audis name or logo. Contributions are accepted under the same license.

The fonts in [`assets/`](assets/), Source Serif 4 and Hanken Grotesk, are under the SIL Open Font License 1.1 ([Source Serif 4](assets/SourceSerif4-OFL.txt), [Hanken Grotesk](assets/HankenGrotesk-OFL.txt)). The Rust crates Audis uses keep their own licenses.
