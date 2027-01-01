//! Records the microphone and the computer's audio at the same time.
//!
//! Each track has an audio callback, which only copies buffers into a bounded
//! channel, and a writer thread, which converts and stores them. On macOS
//! (14.6 or later) and Windows, `cpal` records what an output device plays
//! when an input stream is opened on it.

use std::{
    path::Path,
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use cpal::{
    ErrorKind, FromSample, SampleFormat, SizedSample, Stream, SupportedStreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};

use crate::{
    Error, Result,
    audio::{TrackWriter, to_mono},
    meeting::{MeetingId, Track},
    store::MeetingStore,
    video::{Soundtrack, VideoRecording, VideoSource, VideoState},
};

/// Buffers that may wait for the writer: several seconds of audio.
const QUEUE_BUFFERS: usize = 1024;
/// A shorter lag is normal jitter; a longer one is filled with silence.
const MAX_LAG: Duration = Duration::from_millis(250);
/// How long to wait for the microphone before the clock starts without it.
const MICROPHONE_WAIT: Duration = Duration::from_secs(3);
const FLUSH_INTERVAL: Duration = Duration::from_secs(5);
/// Anything quieter is digital silence.
const SILENCE_PEAK: f32 = 1e-4;

/// States that every participant agreed to be recorded.
///
/// A recording cannot start without it. Create it only after the user has
/// confirmed it for this meeting.
#[derive(Debug)]
pub struct Consent(());

impl Consent {
    /// The user confirmed that everyone agreed.
    #[must_use]
    pub const fn confirmed_by_user() -> Self {
        Self(())
    }
}

/// How the recording of one track went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackReport {
    /// The track.
    pub track: Track,
    /// Buffers lost because the disk was too slow. Silence replaces them.
    pub dropped_buffers: u64,
    /// Nothing at all was heard. For system audio this often means that the
    /// operating system did not give permission.
    pub silent: bool,
    /// Why the device stopped early, if it did.
    pub device_error: Option<String>,
}

/// How loud a track is right now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackLevel {
    /// The track.
    pub track: Track,
    /// The loudest sample since the last call, from 0 to 1.
    pub peak: f32,
    /// Whether anything was heard since the recording started.
    pub heard: bool,
}

/// The result of a finished recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingReport {
    /// Length in milliseconds.
    pub duration_ms: u64,
    /// One report per track.
    pub tracks: Vec<TrackReport>,
    /// Why the movie is missing or ends early, if it does.
    pub video_error: Option<String>,
}

/// The moment that is zero in every track. Audio from before it is left out.
///
/// It is set by the first sound of the microphone, so that the time a device
/// needs to start, or the user to give permission, is not part of the meeting.
type Clock = Arc<OnceLock<Instant>>;

/// A recording in progress. Dropping it stops the devices.
pub struct Recording {
    started: Instant,
    tracks: Vec<TrackRecording>,
    /// The movie, or why it could not start.
    video: Option<std::result::Result<VideoRecording, String>>,
}

impl Recording {
    /// Starts recording all tracks of the meeting, and a movie if `video` is
    /// given. Trouble with the movie never stops the audio; see
    /// [`video_state`](Self::video_state).
    ///
    /// # Errors
    ///
    /// Fails if a device is missing, refuses to start or has no permission.
    pub fn start(
        store: &MeetingStore,
        id: &MeetingId,
        _consent: Consent,
        video: Option<&VideoSource>,
    ) -> Result<Self> {
        let clock = Clock::default();
        let sound = video.and_then(|_| VideoRecording::soundtrack());
        let tracks = Track::ALL
            .into_iter()
            .map(|track| {
                TrackRecording::start(track, &store.track_path(id, track), &clock, sound.clone())
            })
            .collect::<Result<_>>()?;
        let asked = Instant::now();
        while clock.get().is_none() && asked.elapsed() < MICROPHONE_WAIT {
            thread::sleep(Duration::from_millis(10));
        }
        // A muted microphone gives only silence, but the others still count.
        let started = *clock.get_or_init(Instant::now);
        let video = video.map(|source| {
            VideoRecording::start(source, &store.video_path(id), started, sound)
                .map_err(|error| error.to_string())
        });
        Ok(Self {
            started,
            tracks,
            video,
        })
    }

    /// How the movie stands, if there is one.
    #[must_use]
    pub fn video_state(&self) -> Option<VideoState> {
        self.video.as_ref().map(|video| match video {
            Ok(video) => video.state(),
            Err(reason) => VideoState::Failed(reason.clone()),
        })
    }

    /// Time since the start.
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Whether every track is still being recorded. If not, call
    /// [`stop`](Self::stop) to learn why.
    #[must_use]
    pub fn is_healthy(&self) -> bool {
        self.tracks.iter().all(TrackRecording::is_healthy)
    }

    /// The level of every track since the last call.
    #[must_use]
    pub fn levels(&self) -> Vec<TrackLevel> {
        self.tracks
            .iter()
            .map(|recording| recording.health.level(recording.track))
            .collect()
    }

    /// Stops and completes the files.
    ///
    /// # Errors
    ///
    /// Fails if a track could not be written completely.
    pub fn stop(self) -> Result<RecordingReport> {
        let length = self.started.elapsed();
        // Stop every track before reporting the first failure.
        let results: Vec<_> = self
            .tracks
            .into_iter()
            .map(|track| track.stop(length))
            .collect();
        let video_error =
            self.video
                .and_then(|video| match video.map(|video| video.stop(length)) {
                    Ok(VideoState::Failed(reason)) | Err(reason) => Some(reason),
                    Ok(VideoState::Recording | VideoState::WindowClosed) => None,
                });
        Ok(RecordingReport {
            duration_ms: u64::try_from(length.as_millis()).unwrap_or(u64::MAX),
            tracks: results.into_iter().collect::<Result<_>>()?,
            video_error,
        })
    }
}

/// Mono samples and the moment they arrived.
struct Buffer {
    arrived: Duration,
    samples: Vec<f32>,
}

enum Message {
    Audio(Buffer),
    /// Complete the file at this length.
    Finish(Duration),
}

#[derive(Default)]
struct Health {
    dropped: AtomicU64,
    /// The peak since it was last read, in millionths.
    peak: AtomicU32,
    heard: AtomicBool,
    device_error: Mutex<Option<String>>,
}

impl Health {
    /// Returns whether the samples are more than digital silence. Called from
    /// the audio callback, so it must not block.
    fn note_peak(&self, samples: &[f32]) -> bool {
        let peak = samples.iter().fold(0_f32, |peak, s| peak.max(s.abs()));
        self.peak
            .fetch_max((peak.min(1.0) * 1e6) as u32, Ordering::Relaxed);
        let is_sound = peak > SILENCE_PEAK;
        if is_sound {
            self.heard.store(true, Ordering::Relaxed);
        }
        is_sound
    }

    fn level(&self, track: Track) -> TrackLevel {
        TrackLevel {
            track,
            peak: self.peak.swap(0, Ordering::Relaxed) as f32 / 1e6,
            heard: self.heard.load(Ordering::Relaxed),
        }
    }
}

struct TrackRecording {
    track: Track,
    stream: Stream,
    messages: SyncSender<Message>,
    writer: JoinHandle<Result<bool>>,
    health: Arc<Health>,
}

impl TrackRecording {
    fn start(
        track: Track,
        path: &Path,
        clock: &Clock,
        sound: Option<Arc<Soundtrack>>,
    ) -> Result<Self> {
        let device_error = |source| Error::AudioDevice { track, source };
        let host = cpal::default_host();
        let device = match track {
            Track::Microphone => host.default_input_device(),
            Track::System => host.default_output_device(),
        }
        .ok_or(Error::NoAudioDevice(track))?;
        // On such a device `cpal` would record its microphone and not what it
        // plays, so the other participants would be missing without a warning.
        if track == Track::System && device.supports_input() {
            return Err(Error::OutputHasMicrophone);
        }
        let config = match track {
            Track::Microphone => device.default_input_config(),
            Track::System => device.default_output_config(),
        }
        .map_err(device_error)?;

        let (messages, inbox) = sync_channel(QUEUE_BUFFERS);
        let health = Arc::new(Health::default());
        let stream = open_stream(track, &device, &config, clock, messages.clone(), &health)
            .map_err(device_error)?;

        let rate = config.sample_rate();
        let path = path.to_owned();
        let writer = thread::Builder::new()
            .name(format!("write {track}"))
            .spawn(move || {
                write_track(&path, rate, &inbox, |position, samples| {
                    if let Some(sound) = &sound {
                        sound.push(track, rate, position, samples);
                    }
                })
            })
            .map_err(Error::io("writer thread"))?;
        stream.play().map_err(device_error)?;

        Ok(Self {
            track,
            stream,
            messages,
            writer,
            health,
        })
    }

    fn is_healthy(&self) -> bool {
        !self.writer.is_finished() && self.device_error().is_none()
    }

    fn device_error(&self) -> Option<String> {
        self.health
            .device_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn stop(self, length: Duration) -> Result<TrackReport> {
        let device_error = self.device_error();
        drop(self.stream);
        // If the writer is gone, joining it below tells why.
        let _ = self.messages.send(Message::Finish(length));
        let heard = self
            .writer
            .join()
            .map_err(|_| Error::WriterStopped(self.track))??;
        Ok(TrackReport {
            track: self.track,
            dropped_buffers: self.health.dropped.load(Ordering::Relaxed),
            silent: !heard,
            device_error,
        })
    }
}

fn open_stream(
    track: Track,
    device: &cpal::Device,
    config: &SupportedStreamConfig,
    clock: &Clock,
    messages: SyncSender<Message>,
    health: &Arc<Health>,
) -> std::result::Result<Stream, cpal::Error> {
    match config.sample_format() {
        SampleFormat::F32 => open_typed::<f32>(track, device, config, clock, messages, health),
        SampleFormat::I16 => open_typed::<i16>(track, device, config, clock, messages, health),
        SampleFormat::I24 => {
            open_typed::<cpal::I24>(track, device, config, clock, messages, health)
        }
        SampleFormat::I32 => open_typed::<i32>(track, device, config, clock, messages, health),
        SampleFormat::U8 => open_typed::<u8>(track, device, config, clock, messages, health),
        _ => Err(ErrorKind::UnsupportedConfig.into()),
    }
}

fn open_typed<T>(
    track: Track,
    device: &cpal::Device,
    config: &SupportedStreamConfig,
    clock: &Clock,
    messages: SyncSender<Message>,
    health: &Arc<Health>,
) -> std::result::Result<Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = config.channels();
    let on_audio = {
        let health = Arc::clone(health);
        let clock = Arc::clone(clock);
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let samples: Vec<f32> = data.iter().map(|s| f32::from_sample_(*s)).collect();
            let samples = to_mono(&samples, channels);
            let is_sound = health.note_peak(&samples);
            let Some(arrived) = arrival(&clock, track == Track::Microphone && is_sound) else {
                return;
            };
            let buffer = Buffer { arrived, samples };
            if messages.try_send(Message::Audio(buffer)).is_err() {
                health.dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
    };
    let on_error = {
        let health = Arc::clone(health);
        move |error: cpal::Error| {
            // The stream goes on after these.
            if !matches!(
                error.kind(),
                ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied
            ) {
                *health
                    .device_error
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Some(error.to_string());
            }
        }
    };
    device.build_input_stream((*config).into(), on_audio, on_error, None)
}

/// The time on the clock, or `None` while it has not started.
fn arrival(clock: &OnceLock<Instant>, starts_clock: bool) -> Option<Duration> {
    if starts_clock {
        clock.get_or_init(Instant::now);
    }
    clock.get().map(Instant::elapsed)
}

/// Stores a track until told to finish. Returns whether anything was heard.
/// `listen` gets all sound too, with the number of frames before it.
fn write_track(
    path: &Path,
    rate: u32,
    inbox: &Receiver<Message>,
    mut listen: impl FnMut(u64, &[f32]),
) -> Result<bool> {
    let mut writer = TrackWriter::create(path, rate)?;
    let mut written: u64 = 0;
    let mut peak: f32 = 0.0;
    let mut last_flush = Instant::now();

    // The channel also closes when the recording is dropped without `stop`.
    while let Ok(message) = inbox.recv() {
        match message {
            Message::Audio(Buffer { arrived, samples }) => {
                let lag = missing_frames(arrived, rate, written + samples.len() as u64);
                if lag > frames(MAX_LAG, rate) {
                    write_silence(&mut writer, lag, rate)?;
                    written += lag;
                }
                listen(written, &samples);
                writer.write(&samples)?;
                written += samples.len() as u64;
                peak = samples.iter().fold(peak, |peak, s| peak.max(s.abs()));
            }
            Message::Finish(length) => {
                write_silence(&mut writer, missing_frames(length, rate, written), rate)?;
                break;
            }
        }
        if last_flush.elapsed() >= FLUSH_INTERVAL {
            writer.flush()?;
            last_flush = Instant::now();
        }
    }
    writer.finish()?;
    Ok(peak > SILENCE_PEAK)
}

/// Frames that should exist by `time` but do not.
///
/// Windows delivers nothing while the computer is silent. Filling the gap
/// keeps both tracks on the same clock.
fn missing_frames(time: Duration, rate: u32, written: u64) -> u64 {
    frames(time, rate).saturating_sub(written)
}

fn frames(time: Duration, rate: u32) -> u64 {
    u64::try_from(time.as_micros() * u128::from(rate) / 1_000_000).unwrap_or(u64::MAX)
}

fn write_silence(writer: &mut TrackWriter<'_>, mut count: u64, rate: u32) -> Result<()> {
    let second = vec![0.0; rate as usize];
    while count > 0 {
        let part = count.min(u64::from(rate));
        writer.write(&second[..part as usize])?;
        count -= part;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::read_track;

    const RATE: u32 = 48_000;

    fn audio(arrived_ms: u64, frames: usize) -> Message {
        Message::Audio(Buffer {
            arrived: Duration::from_millis(arrived_ms),
            samples: vec![0.5; frames],
        })
    }

    fn write(messages: Vec<Message>) -> (Vec<f32>, bool) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("track.wav");
        let (sender, inbox) = sync_channel(messages.len());
        for message in messages {
            sender.send(message).unwrap();
        }
        drop(sender);
        let heard = write_track(&path, RATE, &inbox, |_, _| {}).unwrap();
        (read_track(&path).unwrap(), heard)
    }

    #[test]
    fn a_gap_becomes_silence_at_the_right_time() {
        // 100 ms of sound, nothing for 800 ms, then 100 ms of sound.
        let (samples, heard) = write(vec![
            audio(100, 4_800),
            audio(1_000, 4_800),
            Message::Finish(Duration::from_secs(1)),
        ]);
        assert!(heard);
        assert_eq!(samples.len(), 16_000);
        assert!(samples[800] > 0.4);
        assert!(samples[8_000].abs() < 0.01);
        assert!(samples[15_200] > 0.4);
    }

    #[test]
    fn only_the_microphone_starts_the_clock() {
        let clock = OnceLock::new();
        assert_eq!(arrival(&clock, false), None);
        assert!(arrival(&clock, true).unwrap() < Duration::from_millis(100));
        let started = *clock.get().unwrap();
        assert!(arrival(&clock, false).is_some());
        arrival(&clock, true);
        assert_eq!(clock.get(), Some(&started));
    }

    #[test]
    fn a_level_is_read_once_but_heard_stays() {
        let health = Health::default();
        health.note_peak(&[0.0, 0.0]);
        assert!(!health.level(Track::System).heard);
        health.note_peak(&[0.1, -0.5]);
        health.note_peak(&[0.2]);
        let level = health.level(Track::System);
        assert!((level.peak - 0.5).abs() < 1e-5 && level.heard);
        let level = health.level(Track::System);
        assert!(level.peak == 0.0 && level.heard);
    }

    #[test]
    fn small_jitter_adds_nothing() {
        let (samples, _) = write(vec![audio(150, 4_800), audio(300, 4_800)]);
        assert_eq!(samples.len(), 3_200);
    }

    #[test]
    fn a_track_without_any_audio_has_full_length_and_is_silent() {
        let (samples, heard) = write(vec![Message::Finish(Duration::from_millis(2_500))]);
        assert!(!heard);
        assert_eq!(samples.len(), 40_000);
    }
}
