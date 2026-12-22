<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/logo.png">
  <img src="docs/logo-light.png" alt="Audis" width="420">
</picture>

# Audis: free voice dictation for Windows

[![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

**Hold a key. Speak. Let go.** Clean text lands wherever your cursor is.
Use it for essays, code, and talking to your AI. You speak about 3x faster than you type.

## [⬇ Download for Windows](../../releases/latest)

Click the link, then download **Voxa-Windows.zip** under *Assets*.
It runs on Windows 10 and 11 and is free to use.

> **About this download:** it is still the old Electron version, which has the old name, Voxa: the program is `Voxa.exe` and the wake phrase is "Hey Voxa". The new version, described below, is called Audis throughout. Until it is released you can [build it yourself](#build-it-yourself). See [Project status](#project-status).

## How it works

1. **Hold your talk key and speak.** A small pill with live sound waves shows while you talk.
2. **Let go.** Whisper turns your audio into text, either on Groq's servers or on your own PC.
3. **Audis cleans the text up.** It removes filler words, fixes punctuation and applies your dictionary, snippets and style.
4. **The text pastes at your cursor** in whatever app you are using. Audis puts it on the clipboard and presses Ctrl+V (Cmd+V on a Mac) for you.

## Features

| Feature | What it does |
| --- | --- |
| **Hold to talk** | Hold your key, speak, let go. Text pastes at your cursor in any app. |
| **Hands-free** | Double-tap the key to lock recording on. Tap once more to stop. |
| **Auto clean-up** | Removes "um"s and false starts, adds punctuation and capital letters. "um so like send it tomorrow" becomes "Send it tomorrow." |
| **Backtrack** | Change your mind mid-sentence. "Coffee at 2, actually 3" becomes "Coffee at 3." |
| **Smart lists** | Say numbers or "first, second". "one eggs two milk three bread" becomes a 3-line list. |
| **Voice commands** | Say "new line" or "new paragraph". End with "press enter" to hit Enter after pasting. |
| **Command Mode** | Select text, hold your key and say "Hey Audis" plus an instruction, like "Hey Audis, make this more formal". The selection is rewritten. |
| **Styles** | Clean, Email, Chat, AI prompt (for Claude Code, Cursor or ChatGPT), Notes, your own Custom style, or Raw (no AI). |
| **Dictionary** | Teach it names, brands and jargon. "n eight n" becomes "n8n". |
| **Snippets** | Say a short phrase like "my booking link" and the full text pastes. |
| **Languages** | English, Spanish, French, German, Portuguese, Korean, Japanese, Chinese, or auto-detect. |
| **Light and dark mode** | Switch with the sun/moon button in the sidebar, or in Settings. |
| **Recording pill** | A small sound-wave pill shows while you talk. Put it in any corner or at the bottom center, in Settings. |
| **Mic picker** | Choose which microphone it listens to. |
| **History** | Your last 500 dictations are saved, with your words-per-minute. |
| **Usage bar** | Shows how much of Groq's free hourly and daily audio limit you have used, and when it frees up. |

## Setup (2 minutes)

1. **Unzip** the download (right-click it, then **Extract All**) and open the app.
   If Windows shows a blue warning, click **More info**, then **Run anyway**. It shows because the app isn't code-signed.
2. **Paste a free Groq key** into Settings. Get one at [console.groq.com/keys](https://console.groq.com/keys). No account with Audis is needed.
3. **Pick your talk key.** The default is Left Ctrl + Left Alt. To change it, click the Talk key box and press the key you want. That key stops typing while it's bound, so choose one you never use.
4. **Hold the key, speak, release.** Your text pastes at the blinking cursor in any app.

On a Mac, also allow Audis under **System Settings → Privacy & Security → Accessibility**, so it can hear your talk key and paste, and say yes when it asks for the microphone.

Closing the window keeps Audis running in the system tray. Right-click the tray icon and choose **Quit** to close it.

## Speech engines

Pick one in **Settings → Speech engine**.

- **Cloud Whisper via Groq (default).** Fast. It needs a free Groq API key, which has hourly and daily limits; normal dictation rarely hits them. Transcription uses `whisper-large-v3-turbo`. AI clean-up and Command Mode use Groq's `gpt-oss` models with the same key.
- **Local Whisper.** Private: transcription runs on your PC. Enter any command that prints a transcript. `{file}` is replaced by the recording (a 16 kHz WAV). The default command uses [whisper.cpp](https://github.com/ggml-org/whisper.cpp); on Windows it is:

  ```
  whisper-cli -m "%USERPROFILE%\whisper\ggml-base.en.bin" -f "{file}" -nt -np
  ```

  With Local Whisper, AI clean-up and Command Mode are off. The rest of the clean-up (filler words, voice commands, dictionary, snippets) still runs.

## Privacy

- Audis has no account and no analytics.
- With the Groq engine, your audio goes to Groq to be transcribed. The transcript goes to Groq for AI clean-up, and in Command Mode so does the text you selected. All of it is sent with your own key. Choose the **Raw** style to skip AI clean-up.
- With Local Whisper, your audio and text stay on your PC.
- Your settings, history, dictionary and snippets are kept in `audis-data.json`, in the `.audis` folder of your user folder (`%USERPROFILE%\.audis` on Windows, `~/.audis` on a Mac). That file also holds your Groq key, in plain text. The latest recording may be kept in the same folder as a `.wav` file. Delete the folder to remove all of it.
- Coming from Voxa? The first start copies your data from the old `.voxa` folder and leaves the original where it is, so delete that folder too if you want everything gone.

## Troubleshooting

- **Nothing pastes into one app.** If that app runs as administrator, run Audis as administrator too. Windows blocks key presses from a normal app into an admin app.
- **"Groq rate limit reached".** You have used the free hourly or daily audio limit. The usage bar on the Home screen shows when it frees up.
- **Does it work on Mac or Linux?** The download is Windows only. The new version runs on macOS if you build it yourself. Linux code exists but is untested. See *Project status* below.
- **The talk key does nothing on a Mac.** Check that Audis is switched on under Accessibility (see *Setup*). After rebuilding the app, switch it off and on again there.

## Project status

Audis is now written in Rust, in [`src/`](src/). The window is drawn natively with [egui](https://github.com/emilk/egui), so there is no browser engine inside.

| Platform | State of the Rust version |
| --- | --- |
| **macOS** | Runs. Talk key, hands-free, recording, pasting and data import have been tested. |
| **Windows** | The code compiles in a type check, but it has not been built or run on Windows yet. |
| **Linux** | Written for X11 (needs `xdotool`, no tray icon). Not compiled or tested yet. |

Transcription and AI clean-up through Groq have been tested on macOS with a real key. Command Mode has not been tested yet.

The app you download today is still the older Electron app, Voxa. Its source is no longer in this folder.

## Build it yourself

You need [Rust](https://rustup.rs).

```
cargo run              # run a debug build
cargo test             # run the tests
cargo build --release  # build target/release/audis (audis.exe on Windows)
```

On a Mac, build an app you can put in Applications. This is the build to use day to day, because macOS gives microphone and Accessibility access per app:

```
scripts/bundle-macos.sh   # creates dist/Audis.app
```

### Make a release

```
cargo release          # 0.1.15 -> 0.1.16
cargo release minor    # 0.1.15 -> 0.2.0
cargo release 0.3.0    # an exact version
```

This runs the tests, raises the version in `Cargo.toml`, builds the app and puts a package such as `Audis-0.1.16-macos-aarch64.zip` in `dist/`. It packages for the system you run it on, and it does not commit, tag or upload anything. If a step fails, the version goes back to what it was.

## License

Audis is licensed under the [Apache License, Version 2.0](LICENSE).

In short, you may use, copy, change and share Audis, including in commercial products. If you share it or a changed version, you must:

- include a copy of the license,
- keep the existing copyright and license notices, and
- mark the files you changed.

The license also grants you a patent license from the contributors. It does not give you rights to the Audis name or logo, and the software comes with no warranty. This summary is not legal advice; the [LICENSE](LICENSE) file is the full, binding text.

**Contributions:** unless you say otherwise, anything you submit to this project is licensed under the same Apache 2.0 terms (section 5 of the license).

**Third-party material:** the fonts in [`assets/`](assets/) are licensed under the SIL Open Font License 1.1: Source Serif 4, © 2014 The Source Serif 4 Project Authors ([license](assets/SourceSerif4-OFL.txt)), and Hanken Grotesk, © 2021 The Hanken Grotesk Project Authors ([license](assets/HankenGrotesk-OFL.txt)). The Rust crates Audis depends on keep their own licenses.

```
Copyright 2026 The Audis Authors

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
```
