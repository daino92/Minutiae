# Minutiae

*It keeps the details, so you don't have to.*

A local-first meeting recorder, transcriber and summarizer for macOS and Windows, written in Rust.

> **Status:** early development. Backend only; the user interface is not decided yet.

Get everyone's consent before you record. Recording people without it is illegal in many countries, and your employer may have rules of its own.

## What works

| Step | How | Leaves the computer? |
|---|---|---|
| Record | Microphone and system audio as two tracks, through `cpal` | No |
| Transcribe | Whisper, in process | No |
| Summarize | Any OpenAI-compatible server, such as Ollama with Gemma | Only if you configure a remote server |

Video is not recorded yet. The two tracks tell you apart from the others, but not the others from each other. Use headphones, or the microphone also hears the other participants. A headset that macOS shows as one device for both sound and microphone, as some USB headsets are, cannot be used as the output yet; recording refuses to start.

## Build

You need Rust, CMake and a C++ compiler. On Windows you also need LLVM (`libclang`).

```bash
cargo build --release
```

Put a [Whisper model](https://huggingface.co/ggerganov/whisper.cpp) where `minutiae paths` says.

## Use

```bash
minutiae record "Weekly meeting"
minutiae list
minutiae transcribe <id> --language el
minutiae summarize <id>
minutiae show <id>
```

macOS 14.6 or later asks for permission to use the microphone and to record system audio. The permission belongs to the terminal you run it from.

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

Each meeting gets a folder of its own inside `storage.folder`, with its audio, its transcript and its minutes (`minutes.md`). You can edit the minutes: summarizing again keeps the earlier file as `minutes-1.md`. Changing the setting does not move earlier meetings. Files in a folder that iCloud or OneDrive synchronizes are uploaded by that service.

## Development

The rules are in [`.claude/skills`](.claude/skills): [git flow](.claude/skills/git-flow/SKILL.md) and [Rust best practices](.claude/skills/rust-best-practices/SKILL.md).
