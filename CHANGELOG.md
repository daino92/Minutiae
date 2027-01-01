# Changelog

Versions follow [SemVer](https://semver.org).

## 0.1.0

The first version. It is early: recording a real call on Windows has not been tried yet.

- Records microphone and system audio as two tracks, from any app.
- Records a window or a screen as video too, if you want.
- Transcribes on your computer with Whisper. You download the model yourself; the README says where it goes.
- Writes notes with decisions and action items through a language model server of your choice. It asks before it sends a transcript to another computer.
- Saves everything in a folder you choose.

For Windows there is an installer (`-setup.exe`) and a version that needs no installation (`-portable.zip`). Neither is signed, so Windows warns about them. On macOS, build the app from source.

Get everyone's consent before you record.
