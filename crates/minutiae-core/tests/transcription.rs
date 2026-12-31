//! Transcribes real audio with a real model.
//!
//! ```bash
//! MINUTIAE_TEST_MODEL=<ggml model> MINUTIAE_TEST_WAV=<wav> MINUTIAE_TEST_WORD=<word> \
//!     cargo test -p minutiae-core --test transcription -- --ignored
//! ```

use std::{env, path::PathBuf};

use minutiae_core::{
    audio::import_wav,
    meeting::{Speaker, Track},
    store::MeetingStore,
    transcribe::{Language, Transcriber},
};

#[test]
#[ignore = "needs a Whisper model and a recording"]
fn spoken_words_reach_the_transcript() {
    let variable = |name: &str| env::var(name).unwrap_or_else(|_| panic!("set {name}"));
    let folder = tempfile::tempdir().unwrap();
    let store = MeetingStore::open(folder.path()).unwrap();
    let meeting = store.create("test", jiff::Timestamp::UNIX_EPOCH).unwrap();
    let wav = PathBuf::from(variable("MINUTIAE_TEST_WAV"));
    import_wav(&wav, &store.track_path(&meeting.id, Track::System)).unwrap();

    let model = PathBuf::from(variable("MINUTIAE_TEST_MODEL"));
    let transcriber = Transcriber::load(&model, Language::Auto).unwrap();
    let transcript = transcriber.transcribe(&store, &meeting.id).unwrap();

    let text: String = transcript
        .segments()
        .iter()
        .map(|segment| format!("{} ", segment.text))
        .collect();
    let word = variable("MINUTIAE_TEST_WORD");
    assert!(text.to_lowercase().contains(&word.to_lowercase()), "{text}");
    assert!(
        transcript
            .segments()
            .iter()
            .all(|segment| segment.speaker == Speaker::Others)
    );
    assert_eq!(
        store.load_transcript(&meeting.id).unwrap(),
        Some(transcript)
    );
}
