# Minutiae

*It keeps the details, so you don't have to.*

A local-first meeting recorder, transcriber and summarizer for macOS and Windows, written in Rust.

> **Status:** early development. A desktop app and a command line tool.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/meeting-dark.png">
  <img src="docs/screenshots/meeting-light.png" alt="A meeting in Minutiae: its notes with decisions and action items, and beside them the transcript">
</picture>

The notes stand beside the transcript, so you can check them against what was said. While you record, you see both sides of the conversation:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/recording-dark.png">
  <img src="docs/screenshots/recording-light.png" alt="A recording in Minutiae: the time, and one lane of sound for you and one for the others">
</picture>

The pictures show made-up meetings.

Get everyone's consent before you record. Recording people without it is illegal in many countries, and your employer may have rules of its own.

## What works

| Step | How | Leaves the computer? |
|---|---|---|
| Record | Microphone and system audio as two tracks, through `cpal` | No |
| Transcribe | Whisper, in process | No |
| Summarize | Any OpenAI-compatible server, such as Ollama with Gemma | Only if you configure a remote server |

With “Record video too”, Minutiae also writes `video.mp4`. This needs macOS 15 or Windows 10, or later. The system asks which window, app (macOS only) or screen to record, and Minutiae sees only that. The movie holds both sides of the conversation. A whole screen takes very roughly 600 MB an hour. On Windows the movie ends if the recorded window is closed; the audio goes on. The command line tool records audio only.

The two tracks tell you apart from the others, but not the others from each other. Use headphones, or the microphone also hears the other participants. A headset that macOS shows as one device for both sound and microphone, as some USB headsets are, cannot be used as the output yet; recording refuses to start.

## Try it on Windows

Each push to `develop` builds the app. Open the latest run of [Windows app](https://github.com/daino92/Minutiae/actions/workflows/installer.yml) while signed in to GitHub and download one of these:

- `minutiae-windows-portable` needs no installation. Unpack all of it and open `Minutiae.exe`. Settings, models and meetings stay in `MinutiaeData` next to it, so you can move the whole folder or delete it.
- `minutiae-windows` is an installer. It installs for your user only, without administrator rights, and keeps its files in `%LOCALAPPDATA%\Minutiae\data`.

Neither is signed, so Windows warns about them. To transcribe, put [`ggml-small.bin`](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin) (466 MB) into the folder `models` inside `MinutiaeData` or `data`; create it if it is missing.

## Build

You need Rust, CMake and a C++ compiler. On Windows you also need LLVM (`libclang`).

The desktop app is built with [Tauri](https://tauri.app) and [Leptos](https://leptos.dev). Its font is [IBM Plex Sans](https://github.com/IBM/plex), under the SIL Open Font License. It also needs [Trunk](https://trunkrs.dev), the target `wasm32-unknown-unknown` and the Tauri command line tool, version 2:

```bash
cd crates/minutiae-desktop
cargo tauri build
```

The command line tool alone:

```bash
cargo build --release -p minutiae-cli
```

Put a [Whisper model](https://huggingface.co/ggerganov/whisper.cpp) where `minutiae paths` says.

## Use the command line tool

```bash
minutiae record "Weekly meeting"
minutiae list
minutiae transcribe <id> --language el
minutiae summarize <id>
minutiae show <id>
```

macOS 14.6 or later asks for permission to use the microphone and to record system audio. The desktop app asks for itself. For the command line tool the permission belongs to the terminal you run it from, and most terminals cannot record system audio.

## Settings

`config.toml`, in the folder that `minutiae paths` shows:

```toml
[storage]
folder = "~/Documents/Meetings"   # Windows: 'D:\Meetings', in single quotes

[whisper]
language = "auto"

[llm]
url = "http://localhost:11434/v1"
model = "gemma3:4b"
# api_key = "..."            # or the variable MINUTIAE_LLM_API_KEY
# ca_cert = "/path/ca.pem"   # for a server with a private certificate
```

Each meeting gets a folder of its own inside `storage.folder`, with its audio, its transcript and its minutes (`minutes.md`). The desktop app changes the folder, the language, and the address, name and key of the model for you. If you choose another server there, it removes the saved key and `ca_cert`, so that the new server never gets them. The app asks before it sends a transcript to another computer. You can edit the minutes: summarizing again keeps the earlier file as `minutes-1.md`. Changing the setting does not move earlier meetings. Files in a folder that iCloud or OneDrive synchronizes are uploaded by that service.

## Development

The rules are in [`.claude/skills`](.claude/skills): [git flow](.claude/skills/git-flow/SKILL.md) and [Rust best practices](.claude/skills/rust-best-practices/SKILL.md).
